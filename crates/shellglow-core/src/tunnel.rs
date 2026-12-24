// SPDX-License-Identifier: GPL-3.0-only
//! Port forwarding: local, remote and dynamic (SOCKS).

use crate::model::{Forward, ForwardKind};
use crate::session::net::AnyStream;
use crate::session::ssh::Ssh;
use crate::{Error, Result};
use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::net::TcpListener;
use tokio::sync::{Semaphore, watch};

/// Connections one forward carries at once; more are turned away until some end.
const MAX_OPEN: usize = 256;
/// How long a SOCKS client has to say where it wants to go.
const SOCKS_PATIENCE: Duration = Duration::from_secs(10);

/// What policy allows.
#[derive(Clone, Copy, Debug)]
pub struct Rules {
    pub enabled: bool,
    pub non_loopback: bool,
    /// Whether policy, rather than the person's own setting, keeps forwards on loopback: it says who to ask.
    pub non_loopback_by_policy: bool,
}

/// Why a forward on an address other computers can reach is refused.
fn loopback_only(rules: Rules) -> Error {
    Error::Denied(if rules.non_loopback_by_policy {
        "your organisation only allows forwards on this computer's own address".into()
    } else {
        "forwards listen only on localhost until Allow forwards reachable from the network is turned on in Settings"
            .into()
    })
}

/// What is wrong with a rule as typed: field and reason.
pub fn validate(f: &Forward) -> Vec<(&'static str, &'static str)> {
    let mut v = Vec::new();
    if f.host.is_empty() {
        v.push(("host", "needed"));
    }
    if f.bind_port == 0 && f.kind != ForwardKind::Remote {
        v.push(("bind_port", "needed"));
    }
    if f.kind != ForwardKind::Dynamic {
        if f.target_host.trim().is_empty() {
            v.push(("target_host", "needed"));
        }
        if f.target_port == 0 {
            v.push(("target_port", "needed"));
        }
    }
    if !f.bind_address.is_empty()
        && f.kind != ForwardKind::Remote
        && f.bind_address.parse::<IpAddr>().is_err()
    {
        v.push(("bind_address", "not_an_address"));
    }
    v
}

/// Traffic so far.
#[derive(Default, Debug)]
pub struct Stats {
    pub open: AtomicUsize,
    pub total: AtomicUsize,
    pub sent: AtomicU64,
    pub received: AtomicU64,
}

/// A running forward. Dropping it stops it.
pub struct Running {
    pub rule: Forward,
    /// Where it listens.
    pub port: u16,
    pub stats: Arc<Stats>,
    stop: watch::Sender<bool>,
    remote: Option<(Ssh, String)>,
    ssh: Ssh,
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.stop.send(true);
        // The server would otherwise go on listening for a forward nobody here carries any more.
        if let Some((ssh, bind)) = self.remote.take()
            && let Ok(runtime) = tokio::runtime::Handle::try_current()
        {
            let port = self.port;
            runtime.spawn(async move {
                let _ = tokio::time::timeout(Duration::from_secs(10), ssh.unlisten(&bind, port)).await;
            });
        }
    }
}

impl Running {
    pub fn is_alive(&self) -> bool {
        !self.ssh.is_closed()
    }
    pub async fn stop(mut self) {
        let _ = self.stop.send(true);
        if let Some((ssh, bind)) = self.remote.take() {
            let _ = ssh.unlisten(&bind, self.port).await;
        }
    }
}

/// A connection that counts what passes as it passes, so nothing is lost when it breaks off.
/// What is read from it was sent; what is written to it was received.
struct Counted<S> {
    inner: S,
    stats: Arc<Stats>,
}

impl<S: AsyncRead + Unpin> AsyncRead for Counted<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let before = buf.filled().len();
        let done = Pin::new(&mut self.inner).poll_read(cx, buf);
        let read = buf.filled().len().saturating_sub(before);
        self.stats.sent.fetch_add(read as u64, Ordering::Relaxed);
        done
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Counted<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        let done = Pin::new(&mut self.inner).poll_write(cx, data);
        if let Poll::Ready(Ok(n)) = done {
            self.stats.received.fetch_add(n as u64, Ordering::Relaxed);
        }
        done
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

/// A SOCKS request, from a client that has only so long to make it.
async fn socks_within(s: &mut AnyStream, limit: Duration) -> Result<(String, u16)> {
    tokio::time::timeout(limit, socks_request(s))
        .await
        .map_err(|_| Error::Protocol("the SOCKS client said nothing in time".into()))?
}

/// Start a rule over a signed-in connection.
pub async fn start(rule: &Forward, ssh: &Ssh, rules: Rules) -> Result<Running> {
    if !rules.enabled {
        return Err(Error::Denied("your organisation turned port forwarding off".into()));
    }
    if let Some((field, why)) = validate(rule).first() {
        return Err(Error::Invalid(format!("{field}: {why}")));
    }
    let stats = Arc::new(Stats::default());
    let (stop, stopped) = watch::channel(false);
    if rule.kind == ForwardKind::Remote {
        let bind = if rule.bind_address.is_empty() { "localhost" } else { &rule.bind_address };
        if !rules.non_loopback && !matches!(bind, "localhost" | "127.0.0.1" | "::1") {
            return Err(loopback_only(rules));
        }
        let port =
            ssh.listen(bind, rule.bind_port, (rule.target_host.trim().into(), rule.target_port)).await?;
        let remote = Some((ssh.clone(), bind.to_string()));
        return Ok(Running { rule: rule.clone(), port, stats, stop, remote, ssh: ssh.clone() });
    }
    let ip: IpAddr = if rule.bind_address.is_empty() {
        IpAddr::from([127, 0, 0, 1])
    } else {
        rule.bind_address.parse().map_err(|_| Error::Invalid("bind_address".into()))?
    };
    if !rules.non_loopback && !ip.is_loopback() {
        return Err(loopback_only(rules));
    }
    let at = SocketAddr::new(ip, rule.bind_port);
    let listener = TcpListener::bind(at).await.map_err(|e| crate::servers::cannot_listen(at, &e, false))?;
    let port = listener.local_addr()?.port();
    let (kind, host, to) = (rule.kind, rule.target_host.trim().to_string(), rule.target_port);
    let (ssh2, stats2) = (ssh.clone(), stats.clone());
    let room = Arc::new(Semaphore::new(MAX_OPEN));
    tokio::spawn(async move {
        let mut stopped = stopped;
        let ended = ssh2.closed();
        tokio::pin!(ended);
        loop {
            let sock = tokio::select! {
                _ = stopped.changed() => return,
                // Without its connection there is nothing to forward to.
                () = &mut ended => return,
                r = listener.accept() => match r {
                    Ok((s, _)) => s,
                    Err(_) => {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        continue;
                    }
                },
            };
            // Turned away, by closing it, while the forward is full.
            let Ok(place) = room.clone().try_acquire_owned() else { continue };
            let (ssh, stats, host, mut gone) = (ssh2.clone(), stats2.clone(), host.clone(), stopped.clone());
            tokio::spawn(async move {
                let _place = place;
                stats.open.fetch_add(1, Ordering::Relaxed);
                stats.total.fetch_add(1, Ordering::Relaxed);
                let work = async {
                    let mut s: AnyStream = Box::new(sock);
                    let (host, to) = match kind {
                        ForwardKind::Dynamic => socks_within(&mut s, SOCKS_PATIENCE).await?,
                        _ => (host, to),
                    };
                    let opened = ssh.direct(&host, to).await;
                    if kind == ForwardKind::Dynamic {
                        let code = if opened.is_ok() { 0 } else { 5 };
                        s.write_all(&[5, code, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
                    }
                    let mut c = opened?;
                    let mut s = Counted { inner: s, stats: stats.clone() };
                    tokio::io::copy_bidirectional(&mut s, &mut c).await?;
                    Ok::<(), Error>(())
                };
                tokio::select! { _ = gone.changed() => {}, _ = work => {} }
                stats.open.fetch_sub(1, Ordering::Relaxed);
            });
        }
    });
    Ok(Running { rule: rule.clone(), port, stats, stop, remote: None, ssh: ssh.clone() })
}

/// Read a SOCKS5 request (no sign-in) and return where it wants to go.
pub async fn socks_request(s: &mut AnyStream) -> Result<(String, u16)> {
    let bad = || Error::Protocol("not a SOCKS5 request".into());
    let mut h = [0u8; 2];
    s.read_exact(&mut h).await?;
    let [5, n] = h else { return Err(bad()) };
    let mut methods = vec![0u8; usize::from(n)];
    s.read_exact(&mut methods).await?;
    if !methods.contains(&0) {
        s.write_all(&[5, 0xff]).await?;
        return Err(bad());
    }
    s.write_all(&[5, 0]).await?;
    let mut r = [0u8; 4];
    s.read_exact(&mut r).await?;
    let [5, cmd, _, kind] = r else { return Err(bad()) };
    if cmd != 1 {
        s.write_all(&[5, 7, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
        return Err(bad());
    }
    let host = match kind {
        1 => {
            let mut a = [0u8; 4];
            s.read_exact(&mut a).await?;
            IpAddr::from(a).to_string()
        }
        4 => {
            let mut a = [0u8; 16];
            s.read_exact(&mut a).await?;
            IpAddr::from(a).to_string()
        }
        3 => {
            let n = s.read_u8().await?;
            let mut a = vec![0u8; usize::from(n)];
            s.read_exact(&mut a).await?;
            String::from_utf8(a).map_err(|_| bad())?
        }
        _ => return Err(bad()),
    };
    Ok((host, s.read_u16().await?))
}

/// "localhost:8080 → db:5432 through web".
pub fn describe(f: &Forward, host: &str) -> String {
    let bind = if f.bind_address.is_empty() { "localhost" } else { &f.bind_address };
    match f.kind {
        ForwardKind::Local => {
            format!("{bind}:{} → {host} → {}:{}", f.bind_port, f.target_host, f.target_port)
        }
        ForwardKind::Remote => format!("{host} {bind}:{} → {}:{}", f.bind_port, f.target_host, f.target_port),
        ForwardKind::Dynamic => format!("SOCKS {bind}:{} → {host}", f.bind_port),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rules_are_checked() {
        let f = Forward {
            host: "h".into(),
            bind_port: 1,
            target_host: "db".into(),
            target_port: 2,
            ..Default::default()
        };
        assert!(validate(&f).is_empty());
        assert_eq!(validate(&Forward::default()).len(), 4);
        let d =
            Forward { kind: ForwardKind::Dynamic, host: "h".into(), bind_port: 1080, ..Default::default() };
        assert!(validate(&d).is_empty());
        assert_eq!(
            validate(&Forward { bind_address: "x y".into(), ..f }),
            [("bind_address", "not_an_address")]
        );
    }
    #[tokio::test]
    async fn socks_requests_are_read() {
        let (a, mut b) = tokio::io::duplex(256);
        let job = tokio::spawn(async move { socks_request(&mut (Box::new(a) as AnyStream)).await });
        b.write_all(b"\x05\x01\x00\x05\x01\x00\x03\x02db\x15\x38").await.unwrap();
        assert_eq!(job.await.unwrap().unwrap(), ("db".to_string(), 5432));
    }

    #[tokio::test]
    async fn socks_clients_that_say_nothing_are_given_up() {
        let (a, _b) = tokio::io::duplex(256);
        let started = std::time::Instant::now();
        let mut a: AnyStream = Box::new(a);
        assert!(socks_within(&mut a, Duration::from_millis(200)).await.is_err());
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[tokio::test]
    async fn traffic_is_counted_as_it_flows_even_when_it_breaks_off() {
        let stats = Arc::new(Stats::default());
        let (near, mut far) = tokio::io::duplex(256);
        let mut counted = Counted { inner: near, stats: stats.clone() };
        far.write_all(b"abc").await.unwrap();
        let mut got = [0; 3];
        counted.read_exact(&mut got).await.unwrap();
        counted.write_all(b"hello").await.unwrap();
        drop(far);
        assert!(counted.write_all(b"lost").await.is_err());
        assert_eq!(stats.sent.load(Ordering::Relaxed), 3);
        assert_eq!(stats.received.load(Ordering::Relaxed), 5);
    }

    use russh::server::{Auth, ChannelOpenHandle, Msg, Session};
    use std::time::Duration;
    use tokio::sync::mpsc;

    /// A server that forwards anything: echoes what goes through it, and tells which forwards end.
    struct Far(mpsc::UnboundedSender<u32>);
    impl russh::server::Handler for Far {
        type Error = russh::Error;
        async fn auth_password(&mut self, _: &str, _: &str) -> std::result::Result<Auth, Self::Error> {
            Ok(Auth::Accept)
        }
        async fn tcpip_forward(
            &mut self,
            _: &str,
            port: &mut u32,
            _: &mut Session,
        ) -> std::result::Result<bool, Self::Error> {
            if *port == 0 {
                *port = 40_000;
            }
            Ok(true)
        }
        async fn cancel_tcpip_forward(
            &mut self,
            _: &str,
            port: u32,
            _: &mut Session,
        ) -> std::result::Result<bool, Self::Error> {
            let _ = self.0.send(port);
            Ok(true)
        }
        async fn channel_open_direct_tcpip(
            &mut self,
            channel: russh::Channel<Msg>,
            _: &str,
            _: u32,
            _: &str,
            _: u32,
            reply: ChannelOpenHandle,
            _: &mut Session,
        ) -> std::result::Result<(), Self::Error> {
            reply.accept().await;
            tokio::spawn(async move {
                let (mut r, mut w) = tokio::io::split(channel.into_stream());
                let _ = tokio::io::copy(&mut r, &mut w).await;
            });
            Ok(())
        }
    }

    struct Quiet;
    impl crate::session::Prompter for Quiet {
        fn ask(&self, _: crate::session::Question) -> crate::fs::BoxFuture<'_, crate::session::Answer> {
            Box::pin(async { crate::session::Answer::Cancel })
        }
        fn log(&self, _: String) {}
    }

    /// A connection to a server of our own, and the forwards it was told to end.
    async fn far() -> (Ssh, mpsc::UnboundedReceiver<u32>) {
        use russh::keys::ssh_key::private::Ed25519Keypair;
        let mut config = russh::server::Config::default();
        config.methods = russh::MethodSet::from([russh::MethodKind::Password].as_slice());
        config.keys = vec![russh::keys::PrivateKey::from(Ed25519Keypair::from_seed(&[7; 32]))];
        let config = Arc::new(config);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tell, told) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            let (s, _) = listener.accept().await.unwrap();
            if let Ok(session) = russh::server::run_stream(config, s, Far(tell)).await {
                let _ = session.await;
            }
        });
        let target = crate::session::ssh::Target {
            host: "127.0.0.1".into(),
            port,
            user: "jo".into(),
            password: Some(crate::secret::Secret::new("pw")),
            host_keys: crate::session::ssh::HostKeyPolicy::AcceptNew,
            ..Default::default()
        };
        let env = crate::session::ssh::Env {
            dialer: Arc::new(crate::session::net::Tcp::default()),
            known: Arc::new(crate::session::MemoryKnownHosts::default()),
            prompter: Arc::new(Quiet),
            x11: Arc::new(crate::session::x11::ThisComputer),
        };
        (crate::session::ssh::connect(&target, &env).await.unwrap(), told)
    }

    const OPEN: Rules = Rules { enabled: true, non_loopback: false, non_loopback_by_policy: false };

    fn forward(kind: ForwardKind) -> Forward {
        // A port free a moment ago; remote forwards let the server choose.
        let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        Forward {
            kind,
            bind_port: if kind == ForwardKind::Remote { 0 } else { free },
            host: "far".into(),
            target_host: "echo".into(),
            target_port: 7,
            bind_address: "127.0.0.1".into(),
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn what_passes_is_counted_while_it_passes() {
        let (ssh, _) = far().await;
        let running = start(&forward(ForwardKind::Local), &ssh, OPEN).await.unwrap();
        let mut s = tokio::net::TcpStream::connect(("127.0.0.1", running.port)).await.unwrap();
        s.write_all(b"hello").await.unwrap();
        let mut got = [0; 5];
        tokio::time::timeout(Duration::from_secs(10), s.read_exact(&mut got)).await.unwrap().unwrap();
        assert_eq!(&got, b"hello");
        // Still open, and already counted.
        assert_eq!(running.stats.sent.load(Ordering::Relaxed), 5);
        assert_eq!(running.stats.received.load(Ordering::Relaxed), 5);
    }

    #[tokio::test]
    async fn a_remote_forward_dropped_is_ended_on_the_server() {
        let (ssh, mut told) = far().await;
        let running = start(&forward(ForwardKind::Remote), &ssh, OPEN).await.unwrap();
        assert_eq!(running.port, 40_000);
        drop(running);
        let ended = tokio::time::timeout(Duration::from_secs(10), told.recv()).await;
        assert_eq!(ended.ok().flatten(), Some(40_000));
    }

    #[tokio::test]
    async fn a_wide_address_is_refused_by_the_setting_or_by_policy_and_says_which() {
        let (ssh, _) = far().await;
        for kind in [ForwardKind::Local, ForwardKind::Remote] {
            let wide = Forward { bind_address: "0.0.0.0".into(), ..forward(kind) };
            let Err(Error::Denied(why)) = start(&wide, &ssh, OPEN).await else {
                panic!("{kind:?} wasn't refused")
            };
            assert!(why.contains("Allow forwards reachable from the network"), "{why}");
            assert!(!why.contains("organisation"), "{why}");
            let locked = Rules { non_loopback_by_policy: true, ..OPEN };
            let Err(Error::Denied(why)) = start(&wide, &ssh, locked).await else {
                panic!("{kind:?} wasn't refused")
            };
            assert!(why.contains("your organisation"), "{why}");
        }
    }

    #[tokio::test]
    async fn a_forward_stops_listening_as_soon_as_its_connection_ends() {
        let (ssh, _) = far().await;
        let running = start(&forward(ForwardKind::Local), &ssh, OPEN).await.unwrap();
        let port = running.port;
        ssh.close().await;
        tokio::time::timeout(Duration::from_secs(10), ssh.closed()).await.unwrap();
        let started = std::time::Instant::now();
        while TcpListener::bind(("127.0.0.1", port)).await.is_err() {
            assert!(started.elapsed() < Duration::from_secs(2), "it still listens");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(!running.is_alive());
    }

    #[tokio::test]
    async fn a_socks_forward_takes_only_so_many_at_once() {
        let (ssh, _) = far().await;
        let running = start(&forward(ForwardKind::Dynamic), &ssh, OPEN).await.unwrap();
        let mut quiet = Vec::new();
        for _ in 0..MAX_OPEN {
            quiet.push(tokio::net::TcpStream::connect(("127.0.0.1", running.port)).await.unwrap());
        }
        let mut one_more = tokio::net::TcpStream::connect(("127.0.0.1", running.port)).await.unwrap();
        let mut got = [0; 1];
        let answer = tokio::time::timeout(Duration::from_secs(5), one_more.read(&mut got)).await;
        assert!(matches!(answer, Ok(Ok(0) | Err(_))), "{answer:?}");
        assert!(running.stats.open.load(Ordering::Relaxed) <= MAX_OPEN);
    }
}
