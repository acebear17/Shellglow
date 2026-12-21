// SPDX-License-Identifier: GPL-3.0-only
//! Opening network connections, directly or through a proxy.

use crate::fs::BoxFuture;
use crate::secret::Secret;
use crate::{Error, Result};
use base64::Engine;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub trait Stream: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Stream for T {}
pub type AnyStream = Box<dyn Stream>;

/// Opens connections. Injected, so tests never touch a real network.
pub trait Dialer: Send + Sync {
    fn dial<'a>(&'a self, host: &'a str, port: u16) -> BoxFuture<'a, Result<AnyStream>>;
}

/// The real network.
pub struct Tcp {
    pub timeout: Duration,
}
impl Default for Tcp {
    fn default() -> Self {
        Self { timeout: Duration::from_secs(15) }
    }
}
impl Dialer for Tcp {
    fn dial<'a>(&'a self, host: &'a str, port: u16) -> BoxFuture<'a, Result<AnyStream>> {
        Box::pin(async move {
            let host = host.trim_matches(['[', ']']);
            let s = tokio::time::timeout(self.timeout, tokio::net::TcpStream::connect((host, port)))
                .await
                .map_err(|_| Error::Connect(format!(
                        "{host} did not answer on port {port}. It may be off, or you may need to turn on a VPN"
                    )))?
                .map_err(|e| Error::Connect(format!("{host} port {port}: {e}")))?;
            let _ = s.set_nodelay(true);
            Ok(Box::new(s) as AnyStream)
        })
    }
}

/// A proxy with its sign-in looked up.
#[derive(Clone, Debug)]
pub enum Proxy {
    Socks5 { host: String, port: u16, user: Option<String>, password: Option<Secret> },
    Http { host: String, port: u16, user: Option<String>, password: Option<Secret> },
    Command { command: String },
}

/// Connect to `host:port`, through a proxy when there is one.
pub async fn open(
    d: &dyn Dialer,
    proxy: Option<&Proxy>,
    host: &str,
    port: u16,
    user: &str,
) -> Result<AnyStream> {
    open_within(d, proxy, host, port, user, PROXY_HANDSHAKE).await
}

/// The same, giving a proxy `limit` to agree once it has taken the connection.
async fn open_within(
    d: &dyn Dialer,
    proxy: Option<&Proxy>,
    host: &str,
    port: u16,
    user: &str,
    limit: Duration,
) -> Result<AnyStream> {
    match proxy {
        None => d.dial(host, port).await,
        Some(Proxy::Socks5 { host: ph, port: pp, user, password }) => {
            let mut s = d.dial(ph, *pp).await?;
            in_time(limit, socks5(&mut s, host, port, user.as_deref(), password.as_ref())).await?;
            Ok(s)
        }
        Some(Proxy::Http { host: ph, port: pp, user, password }) => {
            let mut s = d.dial(ph, *pp).await?;
            in_time(limit, http_connect(&mut s, host, port, user.as_deref(), password.as_ref())).await?;
            Ok(s)
        }
        Some(Proxy::Command { command }) => command_stream(&expand_command(command, host, port, user)?),
    }
}

/// How long a proxy has to agree to connect us, once it has taken the connection.
const PROXY_HANDSHAKE: Duration = Duration::from_secs(30);

/// A proxy's side of the conversation, but not for ever.
async fn in_time(limit: Duration, work: impl Future<Output = Result<()>>) -> Result<()> {
    tokio::time::timeout(limit, work)
        .await
        .map_err(|_| Error::Connect("the proxy took the connection but didn't answer".into()))?
}

/// Fill in a proxy command. Values that could change the command's meaning are refused.
pub fn expand_command(command: &str, host: &str, port: u16, user: &str) -> Result<String> {
    // A percent sign is how Windows' shell writes variables.
    let allowed = if cfg!(windows) { ".-_:[]@" } else { ".-_:[]@%" };
    let safe = |s: &str| s.chars().all(|c| c.is_alphanumeric() || allowed.contains(c));
    if !safe(host) || !safe(user) || host.starts_with('-') || user.starts_with('-') {
        return Err(Error::Invalid("the host or user name has characters a proxy command can't take".into()));
    }
    // In one pass, so a `%` in a value is never read again as the start of another token.
    let port = port.to_string();
    let tokens =
        [("%host", host), ("%port", &port), ("%user", user), ("%h", host), ("%p", &port), ("%r", user)];
    let mut out = String::new();
    let mut rest = command;
    while let Some(at) = rest.find('%') {
        let (before, here) = rest.split_at_checked(at).unwrap_or((rest, ""));
        out.push_str(before);
        let used = match tokens.iter().find(|(token, _)| here.starts_with(token)) {
            Some((token, value)) => {
                out.push_str(value);
                token.len()
            }
            None => {
                out.push('%');
                1
            }
        };
        rest = here.get(used..).unwrap_or_default();
    }
    Ok(out + rest)
}

/// A command run by the platform's shell.
pub fn shell_command(line: &str) -> tokio::process::Command {
    #[cfg(windows)]
    let mut c = {
        // Windows' own, by its full path; and it mustn't take a program of the same name in the folder
        // it runs in for one of the commands in the line.
        let mut c = tokio::process::Command::new(super::local::system32("cmd.exe"));
        c.env("NoDefaultCurrentDirectoryInExePath", "1");
        // As one piece: quotes inside are the command's own.
        c.raw_arg(format!("/S /C \"{line}\""));
        c
    };
    #[cfg(not(windows))]
    let mut c = {
        // By its full path, like every other shell started here: not whichever `sh` PATH finds first. In a
        // Flatpak, the computer's, outside it, where the line's programs are (ADR 0017, item 7).
        let args = [std::ffi::OsString::from("-c"), line.into()];
        match shellglow_osbind::host::program_and_args("/bin/sh".as_ref(), &args, &[], None) {
            Ok((program, args)) => {
                let mut c = tokio::process::Command::new(program);
                c.args(args);
                c
            }
            Err(_) => {
                let mut c = tokio::process::Command::new("/bin/sh");
                c.args(["-c", line]);
                c
            }
        }
    };
    c.kill_on_drop(true);
    #[cfg(windows)]
    c.creation_flags(0x0800_0000);
    c
}

struct CommandStream {
    _child: tokio::process::Child,
    io: tokio::io::Join<tokio::process::ChildStdout, tokio::process::ChildStdin>,
}
impl AsyncRead for CommandStream {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.io).poll_read(cx, buf)
    }
}
impl AsyncWrite for CommandStream {
    fn poll_write(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        b: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        std::pin::Pin::new(&mut self.io).poll_write(cx, b)
    }
    fn poll_flush(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.io).poll_flush(cx)
    }
    fn poll_shutdown(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.io).poll_shutdown(cx)
    }
}

fn command_stream(line: &str) -> Result<AnyStream> {
    use std::process::Stdio;
    let mut child = shell_command(line)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| Error::Connect(format!("the proxy command didn't start: {e}")))?;
    match (child.stdout.take(), child.stdin.take()) {
        (Some(o), Some(i)) => Ok(Box::new(CommandStream { _child: child, io: tokio::io::join(o, i) })),
        _ => Err(Error::Connect("the proxy command has no input or output".into())),
    }
}

async fn socks5(
    s: &mut AnyStream,
    host: &str,
    port: u16,
    user: Option<&str>,
    pass: Option<&Secret>,
) -> Result<()> {
    let bad = |m: &str| Error::Connect(format!("the SOCKS proxy {m}"));
    let user = user.filter(|u| !u.is_empty());
    s.write_all(if user.is_some() { &[5, 2, 0, 2] } else { &[5, 1, 0] }).await?;
    let mut r = [0u8; 2];
    s.read_exact(&mut r).await?;
    match (r, user) {
        ([5, 0], _) => {}
        ([5, 2], Some(u)) => {
            let p = pass.map_or("", |p| p.expose());
            if u.len() > 255 || p.len() > 255 {
                return Err(bad("sign-in is too long"));
            }
            let mut m = zeroize::Zeroizing::new(vec![1, u.len() as u8]);
            m.extend_from_slice(u.as_bytes());
            m.push(p.len() as u8);
            m.extend_from_slice(p.as_bytes());
            s.write_all(&m).await?;
            s.read_exact(&mut r).await?;
            if r != [1, 0] {
                return Err(bad("refused the sign-in"));
            }
        }
        _ => return Err(bad("wants a kind of sign-in we don't have")),
    }
    let mut m = vec![5, 1, 0];
    match host.trim_matches(['[', ']']).parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(a)) => {
            m.push(1);
            m.extend_from_slice(&a.octets());
        }
        Ok(std::net::IpAddr::V6(a)) => {
            m.push(4);
            m.extend_from_slice(&a.octets());
        }
        Err(_) if host.len() <= 255 => {
            m.extend_from_slice(&[3, host.len() as u8]);
            m.extend_from_slice(host.as_bytes());
        }
        Err(_) => return Err(bad("can't take a name that long")),
    }
    m.extend_from_slice(&port.to_be_bytes());
    s.write_all(&m).await?;
    let mut h = [0u8; 4];
    s.read_exact(&mut h).await?;
    let [_, code, _, kind] = h;
    if code != 0 {
        let why = match code {
            2 => "doesn't allow it",
            3 => "can't reach the network",
            4 => "can't reach the host",
            5 => "was refused by the host",
            6 => "timed out",
            _ => "failed",
        };
        return Err(bad(why));
    }
    let n = match kind {
        1 => 4,
        4 => 16,
        _ => usize::from(s.read_u8().await?),
    };
    let mut rest = vec![0u8; n + 2];
    s.read_exact(&mut rest).await?;
    Ok(())
}

async fn http_connect(
    s: &mut AnyStream,
    host: &str,
    port: u16,
    user: Option<&str>,
    pass: Option<&Secret>,
) -> Result<()> {
    let at = connect_target(host, port)?;
    let mut req = zeroize::Zeroizing::new(format!("CONNECT {at} HTTP/1.1\r\nHost: {at}\r\n"));
    if let Some(u) = user.filter(|u| !u.is_empty()) {
        // Each buffer is as large as it will be from the start: one that grows leaves a copy of the password.
        let pass = pass.map_or("", |p| p.expose());
        let mut pair = zeroize::Zeroizing::new(String::with_capacity(u.len() + 1 + pass.len()));
        pair.extend([u, ":", pass]);
        let enc = zeroize::Zeroizing::new(base64::engine::general_purpose::STANDARD.encode(pair.as_bytes()));
        req.reserve(enc.len() + 64);
        req.push_str("Proxy-Authorization: Basic ");
        req.push_str(&enc);
        req.push_str("\r\n");
    }
    req.push_str("\r\n");
    s.write_all(req.as_bytes()).await?;
    let mut head = Vec::new();
    let mut chunk = [0u8; END.len()];
    while !head.ends_with(END) {
        if head.len() > 16_384 {
            return Err(Error::Connect("the proxy's answer is too long".into()));
        }
        // What follows the answer is the far server's: read no further than the answer could end.
        let room = END.len() - partial_end(&head);
        let n = s.read(chunk.get_mut(..room).unwrap_or_default()).await?;
        if n == 0 {
            return Err(Error::Connect("the proxy closed the connection".into()));
        }
        head.extend_from_slice(chunk.get(..n).unwrap_or_default());
    }
    let text = String::from_utf8_lossy(&head);
    let first = text.lines().next().unwrap_or("");
    match first.split_whitespace().nth(1) {
        Some(c) if c.starts_with('2') => Ok(()),
        Some("407") => Err(Error::Auth("the proxy wants a different sign-in".into())),
        _ => {
            // The proxy's own words: nothing that moves the cursor or turns text around, and not too many.
            let said: String = super::shown(first, false).chars().take(MAX_SAID).collect();
            Err(Error::Connect(format!("the proxy answered \"{said}\"")))
        }
    }
}

/// How an HTTP answer's head ends.
const END: &[u8] = b"\r\n\r\n";
/// How much of a proxy's answer is shown.
const MAX_SAID: usize = 200;

/// How much of [`END`] `head` already ends with.
fn partial_end(head: &[u8]) -> usize {
    (1..END.len()).rev().find(|&n| head.ends_with(END.get(..n).unwrap_or_default())).unwrap_or(0)
}

/// `host:port` as an HTTP proxy takes it: an IPv6 address in brackets, and nothing that could end the
/// line and add lines of its own.
fn connect_target(host: &str, port: u16) -> Result<String> {
    let bare = host.trim_matches(['[', ']']);
    if bare.is_empty() || host.chars().any(|c| c.is_control() || c.is_whitespace() || "/@\\".contains(c)) {
        return Err(Error::Invalid("that isn't a host name a proxy can take".into()));
    }
    Ok(match bare.parse::<std::net::Ipv6Addr>() {
        Ok(v6) => format!("[{v6}]:{port}"),
        Err(_) if host.contains(['[', ']', ':']) => {
            return Err(Error::Invalid("that isn't a host name a proxy can take".into()));
        }
        Err(_) => format!("{host}:{port}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn proxies_are_asked_for_one_host_only() {
        assert_eq!(connect_target("web", 22).unwrap(), "web:22");
        assert_eq!(connect_target("10.0.0.1", 22).unwrap(), "10.0.0.1:22");
        assert_eq!(connect_target("fe80::1", 22).unwrap(), "[fe80::1]:22");
        assert_eq!(connect_target("[2001:db8::1]", 2222).unwrap(), "[2001:db8::1]:2222");
        for bad in ["web\r\nX-Evil: 1", "web\n", "a b", "", "[]", "web:80", "u@web", "web/x", "we\u{0}b"] {
            assert!(connect_target(bad, 22).is_err(), "{bad:?}");
        }
    }

    #[tokio::test]
    async fn http_proxies_get_brackets_around_ipv6() {
        let d = s(vec![(
            b"CONNECT [fe80::1]:22 HTTP/1.1\r\nHost: [fe80::1]:22\r\n\r\n".to_vec(),
            b"HTTP/1.1 200 Connection established\r\n\r\n".to_vec(),
        )]);
        let p = Proxy::Http { host: "p".into(), port: 3128, user: None, password: None };
        assert!(open(&d, Some(&p), "fe80::1", 22, "").await.is_ok());
        let p = Proxy::Http { host: "p".into(), port: 3128, user: None, password: None };
        let never = s(Vec::new());
        assert!(matches!(open(&never, Some(&p), "web\r\nX: y", 22, "").await, Err(Error::Invalid(_))));
    }

    #[cfg(windows)]
    #[test]
    fn proxy_commands_start_windows_own_shell() {
        let c = shell_command("echo hi");
        let program = std::path::Path::new(c.as_std().get_program());
        assert!(program.is_absolute() && program.ends_with("cmd.exe"), "{}", program.display());
        assert!(
            c.as_std()
                .get_envs()
                .any(|(k, v)| k == "NoDefaultCurrentDirectoryInExePath" && v == Some("1".as_ref()))
        );
    }
    /// Serves one scripted conversation: expected bytes, then the reply.
    type Turns = Vec<(Vec<u8>, Vec<u8>)>;
    struct Scripted(Mutex<Option<Turns>>);
    impl Dialer for Scripted {
        fn dial<'a>(&'a self, _: &'a str, _: u16) -> BoxFuture<'a, Result<AnyStream>> {
            let script = self.0.lock().unwrap().take().unwrap();
            let (a, mut b) = tokio::io::duplex(4096);
            tokio::spawn(async move {
                for (want, reply) in script {
                    let mut got = vec![0; want.len()];
                    b.read_exact(&mut got).await.unwrap();
                    assert_eq!(String::from_utf8_lossy(&got), String::from_utf8_lossy(&want));
                    b.write_all(&reply).await.unwrap();
                }
                tokio::time::sleep(Duration::from_secs(1)).await;
            });
            Box::pin(async move { Ok(Box::new(a) as AnyStream) })
        }
    }
    fn s(v: Vec<(Vec<u8>, Vec<u8>)>) -> Scripted {
        Scripted(Mutex::new(Some(v)))
    }
    #[tokio::test]
    async fn socks5_with_sign_in() {
        let d = s(vec![
            (vec![5, 2, 0, 2], vec![5, 2]),
            (b"\x01\x01u\x01p".to_vec(), vec![1, 0]),
            (b"\x05\x01\x00\x03\x03web\x00\x16".to_vec(), vec![5, 0, 0, 1, 0, 0, 0, 0, 0, 0]),
        ]);
        let p = Proxy::Socks5 {
            host: "p".into(),
            port: 1080,
            user: Some("u".into()),
            password: Some(Secret::new("p")),
        };
        assert!(open(&d, Some(&p), "web", 22, "").await.is_ok());
    }
    #[tokio::test]
    async fn http_proxy_refusal_is_explained() {
        let d = s(vec![(
            b"CONNECT web:22 HTTP/1.1\r\nHost: web:22\r\n\r\n".to_vec(),
            b"HTTP/1.1 407 Proxy Authentication Required\r\n\r\n".to_vec(),
        )]);
        let p = Proxy::Http { host: "p".into(), port: 3128, user: None, password: None };
        assert!(matches!(open(&d, Some(&p), "web", 22, "").await, Err(Error::Auth(_))));
    }
    #[tokio::test]
    async fn a_proxy_status_line_is_shown_safely_and_short() {
        let mut reply = "HTTP/1.1 502 Bad \u{1b}[2J\u{202e}gateway".as_bytes().to_vec();
        reply.extend(std::iter::repeat_n(b'x', 2000));
        reply.extend(b"\r\nServer: p\r\n\r\n");
        let d = s(vec![(b"CONNECT web:22 HTTP/1.1\r\nHost: web:22\r\n\r\n".to_vec(), reply)]);
        let p = Proxy::Http { host: "p".into(), port: 3128, user: None, password: None };
        let Err(Error::Connect(text)) = open(&d, Some(&p), "web", 22, "").await else {
            panic!("the proxy refused")
        };
        assert!(text.contains("502 Bad [2Jgateway"), "{text}");
        assert!(!text.contains('\u{1b}') && !text.contains('\u{202e}'), "{text}");
        assert!(text.chars().count() < 400, "{} characters", text.chars().count());
    }

    #[tokio::test]
    async fn an_http_proxy_answer_is_read_no_further_than_its_end() {
        let (a, mut b) = tokio::io::duplex(4096);
        let server = tokio::spawn(async move {
            let mut got = vec![0; b"CONNECT web:22 HTTP/1.1\r\nHost: web:22\r\n\r\n".len()];
            b.read_exact(&mut got).await.unwrap();
            // The far server speaks first, in the same breath as the proxy.
            b.write_all(b"HTTP/1.1 200 OK\r\n\r\nSSH-2.0-x\r\n").await.unwrap();
            b
        });
        let mut stream: AnyStream = Box::new(a);
        http_connect(&mut stream, "web", 22, None, None).await.unwrap();
        let mut banner = [0u8; 11];
        stream.read_exact(&mut banner).await.unwrap();
        assert_eq!(&banner, b"SSH-2.0-x\r\n");
        drop(server.await.unwrap());
    }

    /// A proxy that takes the connection and then says nothing.
    struct Silent;
    impl Dialer for Silent {
        fn dial<'a>(&'a self, _: &'a str, _: u16) -> BoxFuture<'a, Result<AnyStream>> {
            let (a, b) = tokio::io::duplex(4096);
            tokio::spawn(async move {
                let _keep = b;
                std::future::pending::<()>().await;
            });
            Box::pin(async move { Ok(Box::new(a) as AnyStream) })
        }
    }

    #[tokio::test]
    async fn a_silent_proxy_is_given_up() {
        for p in [
            Proxy::Http { host: "p".into(), port: 3128, user: None, password: None },
            Proxy::Socks5 { host: "p".into(), port: 1080, user: None, password: None },
        ] {
            let opening = open_within(&Silent, Some(&p), "web", 22, "", Duration::from_millis(100));
            let out = tokio::time::timeout(Duration::from_secs(10), opening).await;
            assert!(matches!(out, Ok(Err(Error::Connect(_)))), "{p:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn proxy_commands_start_the_system_shell() {
        let c = shell_command("echo hi");
        assert_eq!(c.as_std().get_program(), "/bin/sh");
    }

    #[test]
    fn proxy_commands_refuse_injection() {
        assert_eq!(expand_command("nc %host %port", "web", 22, "u").unwrap(), "nc web 22");
        assert!(expand_command("nc %h %p", "web;reboot", 22, "u").is_err());
        assert!(expand_command("nc %h %p", "-oX", 22, "u").is_err());
    }

    #[test]
    #[cfg(not(windows))]
    fn a_percent_in_a_value_is_not_read_again() {
        // `%` is allowed in a value (an IPv6 zone), and must stay what it is.
        assert_eq!(expand_command("nc %h %p %r", "%r", 22, "%p").unwrap(), "nc %r 22 %p");
        assert_eq!(
            expand_command("x %hostname %%h 100%", "fe80::1%eth0", 2, "u").unwrap(),
            "x fe80::1%eth0name %fe80::1%eth0 100%"
        );
    }

    #[test]
    fn every_token_fills_in_once() {
        let got = expand_command("%host:%port %user %h:%p %r %x", "web", 2222, "ana").unwrap();
        assert_eq!(got, "web:2222 ana web:2222 ana %x");
    }
}
