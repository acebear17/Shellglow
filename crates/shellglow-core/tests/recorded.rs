// SPDX-License-Identifier: GPL-3.0-only
//! Recorded sessions. Every scenario runs live, is recorded at the transport seam, and is
//! played back through core, which must come to the same screens, listings and answers as the live run.
//!
//! Live runs go to an SSH server made here (and the built-in one, for SFTP), and to a real OpenSSH server
//! when `SHELLGLOW_TEST_SSH_HOST`, `_PORT`, `_USER` and `_KEY` name one (the `openssh` CI job). With
//! `SHELLGLOW_RECORD_FIXTURES` set to a folder, the recordings are written there; the ones kept in
//! `tests/fixtures/ssh` are replayed on every run.
// Test helpers may panic: a failure here is a failed test.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use russh::keys::ssh_key::LineEnding;
use russh::keys::ssh_key::private::Ed25519Keypair;
use russh::server::{Auth, Msg, Session};
use russh::{Channel, ChannelId, ChannelMsg};
use shellglow_core::fs::FileSystem;
use shellglow_core::secret::Secret;
use shellglow_core::session::net::{AnyStream, Dialer, Tcp};
use shellglow_core::session::record::{self, Entry, Recorder, Step};
use shellglow_core::session::ssh::{self, Env, HostKeyPolicy, KeyMaterial, ShellRequest, Target};
use shellglow_core::session::{
    Answer, FromRemote, KnownHosts, Link, MemoryKnownHosts, Prompter, Question, ToRemote,
};
use shellglow_core::terminal::{TermOptions, Terminal};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt};

// ---------------------------------------------------------------------------------------------------------
// A small SSH server with a scripted shell, so the live runs need nothing installed.

const PASSWORD: &str = "fixture-password";
const COLOURS: &str = "printf '\\033[31mred\\033[0m \\033[1;32mgreen\\033[0m\\033[3;12Hmoved\\033[K\\r\\n'";

fn client_key() -> russh::keys::PrivateKey {
    russh::keys::PrivateKey::from(Ed25519Keypair::from_seed(&[5; 32]))
}
fn server_key() -> russh::keys::PrivateKey {
    russh::keys::PrivateKey::from(Ed25519Keypair::from_seed(&[7; 32]))
}

#[derive(Clone, Default)]
struct Scripted {
    /// The line that came back through a remote forward.
    got: Arc<Mutex<Option<String>>>,
}

struct Conn {
    shared: Scripted,
    lines: std::collections::HashMap<ChannelId, Vec<u8>>,
    direct: std::collections::HashSet<ChannelId>,
}

/// Keeps a channel open, reading what nobody else reads.
fn drain(mut channel: Channel<Msg>) {
    tokio::spawn(async move { while channel.wait().await.is_some() {} });
}

impl russh::server::Handler for Conn {
    type Error = russh::Error;
    async fn auth_password(&mut self, _: &str, password: &str) -> Result<Auth, Self::Error> {
        Ok(if password == PASSWORD { Auth::Accept } else { Auth::reject() })
    }
    async fn auth_publickey(
        &mut self,
        _: &str,
        key: russh::server::VerifiedPublicKey<'_>,
    ) -> Result<Auth, Self::Error> {
        let ours = client_key().public_key().clone();
        Ok(if *key.public_key == ours { Auth::Accept } else { Auth::reject() })
    }
    async fn channel_open_session(
        &mut self,
        channel: Channel<Msg>,
        reply: russh::server::ChannelOpenHandle,
        _: &mut Session,
    ) -> Result<(), Self::Error> {
        reply.accept().await;
        drain(channel);
        Ok(())
    }
    async fn pty_request(
        &mut self,
        id: ChannelId,
        _: &str,
        _: u32,
        _: u32,
        _: u32,
        _: u32,
        _: &[(russh::Pty, u32)],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        session.channel_success(id)
    }
    async fn shell_request(&mut self, id: ChannelId, session: &mut Session) -> Result<(), Self::Error> {
        session.channel_success(id)?;
        self.lines.insert(id, Vec::new());
        session.data(id, &b"Welcome to the scripted shell\r\n$ "[..])
    }
    async fn exec_request(
        &mut self,
        id: ChannelId,
        command: &[u8],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        session.channel_success(id)?;
        let command = String::from_utf8_lossy(command);
        let out = command.strip_prefix("echo ").map_or_else(|| "?".to_string(), str::to_string);
        session.data(id, format!("{out}\r\n").into_bytes())?;
        session.exit_status_request(id, 0)?;
        session.eof(id)?;
        session.close(id)
    }
    async fn data(&mut self, id: ChannelId, data: &[u8], session: &mut Session) -> Result<(), Self::Error> {
        if self.direct.contains(&id) {
            return session.data(id, data.to_vec());
        }
        let Some(line) = self.lines.get_mut(&id) else { return Ok(()) };
        for &b in data {
            if b != b'\r' {
                line.push(b);
                session.data(id, vec![b])?;
                continue;
            }
            let typed = String::from_utf8_lossy(&std::mem::take(line)).into_owned();
            session.data(id, &b"\r\n"[..])?;
            if typed == "exit" {
                session.exit_status_request(id, 0)?;
                session.eof(id)?;
                return session.close(id);
            }
            if typed.starts_with("printf ") {
                session
                    .data(id, &b"\x1b[31mred\x1b[0m \x1b[1;32mgreen\x1b[0m\x1b[3;12Hmoved\x1b[K\r\n"[..])?;
            } else if let Some(said) = typed.strip_prefix("echo ") {
                session.data(id, format!("{said}\r\n").into_bytes())?;
            }
            session.data(id, &b"$ "[..])?;
        }
        Ok(())
    }
    async fn channel_open_direct_tcpip(
        &mut self,
        channel: Channel<Msg>,
        _: &str,
        _: u32,
        _: &str,
        _: u32,
        reply: russh::server::ChannelOpenHandle,
        _: &mut Session,
    ) -> Result<(), Self::Error> {
        reply.accept().await;
        let id = channel.id();
        self.direct.insert(id);
        // What a real server's own port says first; then it repeats what it is sent.
        tokio::spawn(async move {
            let _ = channel.data(&b"SSH-2.0-Scripted\r\n"[..]).await;
            let mut channel = channel;
            while channel.wait().await.is_some() {}
        });
        Ok(())
    }
    async fn tcpip_forward(
        &mut self,
        address: &str,
        port: &mut u32,
        session: &mut Session,
    ) -> Result<bool, Self::Error> {
        if *port == 0 {
            *port = 40_000;
        }
        let (address, port, handle, got) =
            (address.to_string(), *port, session.handle(), self.shared.got.clone());
        // Someone on the server's side connects to the forwarded port, says a line and reads the answer.
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(200)).await;
            let Ok(mut ch) = handle.channel_open_forwarded_tcpip(address, port, "127.0.0.1", 50_000).await
            else {
                return;
            };
            let _ = ch.data(&b"ping\n"[..]).await;
            let mut back = Vec::new();
            while let Some(m) = ch.wait().await {
                if let ChannelMsg::Data { data } = m {
                    back.extend_from_slice(&data);
                    if back.contains(&b'\n') {
                        break;
                    }
                }
            }
            if let Ok(mut g) = got.lock() {
                *g = Some(String::from_utf8_lossy(&back).trim_end().to_string());
            }
            let _ = ch.close().await;
        });
        Ok(true)
    }
}

async fn scripted_server() -> (u16, Scripted) {
    let config = Arc::new(russh::server::Config {
        methods: russh::MethodSet::from(
            [russh::MethodKind::Password, russh::MethodKind::PublicKey].as_slice(),
        ),
        keys: vec![server_key()],
        auth_rejection_time: Duration::from_millis(10),
        ..Default::default()
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let shared = Scripted::default();
    let s = shared.clone();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let config = config.clone();
            let handler = Conn { shared: s.clone(), lines: Default::default(), direct: Default::default() };
            tokio::spawn(async move {
                if let Ok(session) = russh::server::run_stream(config, stream, handler).await {
                    let _ = session.await;
                }
            });
        }
    });
    (port, shared)
}

// ---------------------------------------------------------------------------------------------------------
// Where a live run goes.

#[derive(Clone)]
struct Place {
    host: String,
    port: u16,
    user: String,
    password: Option<Secret>,
    key: Option<KeyMaterial>,
    /// The scripted server, when this is it.
    scripted: Option<Scripted>,
    /// A port on the server's side that answers with a line first (its own SSH port).
    own_port: u16,
}

impl Place {
    async fn scripted() -> Self {
        let (port, s) = scripted_server().await;
        let private = client_key().to_openssh(LineEnding::LF).unwrap();
        Self {
            host: "127.0.0.1".into(),
            port,
            user: "fixture".into(),
            password: Some(Secret::new(PASSWORD)),
            key: Some(KeyMaterial {
                label: "fixture".into(),
                private: Secret::new(private.as_str()),
                passphrase: None,
                certificate: None,
            }),
            scripted: Some(s),
            own_port: 22,
        }
    }

    /// The real server named by the environment, if one is.
    fn openssh() -> Option<Self> {
        let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        let (Some(host), Some(port), Some(user), Some(key)) = (
            var("SHELLGLOW_TEST_SSH_HOST"),
            var("SHELLGLOW_TEST_SSH_PORT"),
            var("SHELLGLOW_TEST_SSH_USER"),
            var("SHELLGLOW_TEST_SSH_KEY"),
        ) else {
            assert!(
                var("SHELLGLOW_TEST_SSH_REQUIRED").is_none(),
                "the openssh job must set SHELLGLOW_TEST_SSH_HOST, _PORT, _USER and _KEY"
            );
            return None;
        };
        let private = std::fs::read_to_string(&key).expect("SHELLGLOW_TEST_SSH_KEY names a private key file");
        Some(Self {
            host,
            port: port.parse().expect("SHELLGLOW_TEST_SSH_PORT is a port"),
            user,
            password: var("SHELLGLOW_TEST_SSH_PASSWORD").map(Secret::new),
            key: Some(KeyMaterial {
                label: "openssh".into(),
                private: Secret::new(private),
                passphrase: None,
                certificate: None,
            }),
            scripted: None,
            own_port: 22,
        })
    }

    fn target(&self, password: bool) -> Target {
        Target {
            label: "fixture".into(),
            host: self.host.clone(),
            port: self.port,
            user: self.user.clone(),
            password: if password { self.password.clone() } else { None },
            keys: if password { Vec::new() } else { self.key.clone().into_iter().collect() },
            host_keys: HostKeyPolicy::AcceptNew,
            ..Target::default()
        }
    }

    /// What must never reach a recording.
    fn secrets(&self) -> Vec<Secret> {
        let mut s: Vec<Secret> = self.password.clone().into_iter().collect();
        s.extend(self.key.iter().map(|k| k.private.clone()));
        s
    }
}

/// Answers nothing, and keeps what it was asked and told.
#[derive(Default)]
struct Asked(Mutex<Vec<String>>);
impl Prompter for Asked {
    fn ask(&self, q: Question) -> shellglow_core::fs::BoxFuture<'_, Answer> {
        if let Ok(mut a) = self.0.lock() {
            a.push(match q {
                Question::HostKey { previous, .. } => {
                    format!("host key changed; it was {}", previous.unwrap_or_else(|| "unknown".into()))
                }
                other => format!("{other:?}"),
            });
        }
        Box::pin(async { Answer::Cancel })
    }
    fn log(&self, line: String) {
        if let Ok(mut a) = self.0.lock() {
            a.push(format!("log: {line}"));
        }
    }
}

fn env(dialer: Arc<dyn Dialer>, known: Arc<dyn KnownHosts>, asked: Arc<Asked>) -> Env {
    Env { dialer, known, prompter: asked, x11: Arc::new(shellglow_core::session::x11::ThisComputer) }
}

fn plain_env() -> Env {
    env(Arc::new(Tcp::default()), Arc::new(MemoryKnownHosts::default()), Arc::new(Asked::default()))
}

// ---------------------------------------------------------------------------------------------------------
// Driving a terminal.

/// What a terminal shows, and what the program asked of it.
fn screen(t: &mut Terminal) -> String {
    format!("{}\ncursor {:?}\nevents {:?}", t.all_text().trim_end(), t.cursor(), t.take_events())
}

/// Feed what arrives until it has been quiet for a while, or the link ends. True once it has ended.
async fn settle(link: &mut Link, t: &mut Terminal, quiet: Duration) -> bool {
    loop {
        match tokio::time::timeout(quiet, link.rx.recv()).await {
            Ok(Some(FromRemote::Data(b))) => t.feed(&b),
            Ok(Some(FromRemote::Closed { .. }) | None) => return true,
            Err(_) => return false,
        }
    }
}

/// A live terminal: wait for the server, type each line once it is quiet, then read to the end.
async fn drive_live(mut link: Link, typed: &[&str], resize: Option<(u16, u16)>) -> String {
    let mut t = Terminal::new(80, 24, TermOptions::default());
    let quiet = Duration::from_millis(700);
    settle(&mut link, &mut t, quiet).await;
    if let Some((cols, rows)) = resize {
        link.tx.send(ToRemote::Resize { cols, rows }).await.unwrap();
        settle(&mut link, &mut t, quiet).await;
    }
    for line in typed {
        link.tx.send(ToRemote::Data(format!("{line}\r").into_bytes())).await.unwrap();
        if settle(&mut link, &mut t, quiet).await {
            break;
        }
    }
    let ended =
        tokio::time::timeout(Duration::from_secs(10), settle(&mut link, &mut t, Duration::from_secs(10)))
            .await;
    assert!(matches!(ended, Ok(true)), "the session never ended");
    screen(&mut t)
}

/// A replayed terminal: send what was sent, in order, and read to the end.
async fn drive_replay(entries: &[Entry]) -> (String, Vec<String>) {
    let (mut link, differences) = record::play(entries.to_vec());
    for e in entries {
        match &e.step {
            Step::Out(b) => link.tx.send(ToRemote::Data(b.clone())).await.unwrap(),
            Step::Resize { cols, rows } => {
                link.tx.send(ToRemote::Resize { cols: *cols, rows: *rows }).await.unwrap()
            }
            _ => {}
        }
    }
    let mut t = Terminal::new(80, 24, TermOptions::default());
    let ended = settle(&mut link, &mut t, Duration::from_secs(15)).await;
    assert!(ended, "the replay never ended");
    (screen(&mut t), differences.list())
}

// ---------------------------------------------------------------------------------------------------------
// The scenarios, live. Each returns its recording.

async fn shell_session(
    place: &Place,
    password: bool,
    typed: &[&str],
    resize: Option<(u16, u16)>,
) -> Recorder {
    let rec = Recorder::new(place.secrets());
    let asked = Arc::new(Asked::default());
    let e = env(Arc::new(Tcp::default()), Arc::new(MemoryKnownHosts::default()), asked.clone());
    let ssh = ssh::connect(&place.target(password), &e).await.expect("signed in");
    let req =
        ShellRequest { term: "xterm-256color".into(), cols: 80, rows: 24, env: Vec::new(), command: None };
    let link = rec.link(ssh.shell(&req).await.unwrap());
    let shown = drive_live(link, typed, resize).await;
    for line in asked.0.lock().unwrap().iter() {
        rec.note(line.clone());
    }
    rec.seen(shown);
    ssh.close().await;
    rec
}

async fn password_sign_in(place: &Place) -> Option<Recorder> {
    place.password.as_ref()?;
    Some(shell_session(place, true, &["echo signed in with a password", "exit"], None).await)
}

async fn key_sign_in(place: &Place) -> Recorder {
    shell_session(place, false, &["echo signed in with a key", "exit"], None).await
}

async fn pty_colours(place: &Place) -> Recorder {
    shell_session(place, false, &[COLOURS, "exit"], Some((100, 30))).await
}

async fn exec(place: &Place) -> Recorder {
    let rec = Recorder::new(place.secrets());
    let ssh = ssh::connect(&place.target(false), &plain_env()).await.unwrap();
    let req = ShellRequest {
        term: "xterm-256color".into(),
        cols: 80,
        rows: 24,
        env: Vec::new(),
        command: Some("echo hello from exec".into()),
    };
    let link = rec.link(ssh.shell(&req).await.unwrap());
    rec.seen(drive_live(link, &[], None).await);
    ssh.close().await;
    rec
}

async fn keepalive(place: &Place) -> Recorder {
    let rec = Recorder::new(place.secrets());
    let target = Target { keepalive_secs: 1, ..place.target(false) };
    let ssh = ssh::connect(&target, &plain_env()).await.unwrap();
    // Three keepalives go unanswered by anything but the server; the connection must still be there.
    tokio::time::sleep(Duration::from_millis(3500)).await;
    assert!(!ssh.is_closed(), "the keepalives ended the connection");
    rec.note("idle for 3.5 s with a keepalive every second");
    let req = ShellRequest {
        term: "xterm-256color".into(),
        cols: 80,
        rows: 24,
        env: Vec::new(),
        command: Some("echo still connected".into()),
    };
    let link = rec.link(ssh.shell(&req).await.unwrap());
    rec.seen(drive_live(link, &[], None).await);
    ssh.close().await;
    rec
}

/// A different key than the server's, remembered for it.
fn other_key() -> String {
    let k = russh::keys::PrivateKey::from(Ed25519Keypair::from_seed(&[1; 32]));
    k.public_key().to_openssh().unwrap().split(' ').nth(1).unwrap().to_string()
}

async fn changed_host_key(place: &Place) -> Recorder {
    let rec = Recorder::new(place.secrets());
    let known = Arc::new(MemoryKnownHosts::default());
    let old = other_key();
    known.remember(&place.host, place.port, "ssh-ed25519", &old).unwrap();
    let asked = Arc::new(Asked::default());
    let target = Target { host_keys: HostKeyPolicy::Ask, ..place.target(false) };
    let e = env(Arc::new(Tcp::default()), known, asked.clone());
    assert!(ssh::connect(&target, &e).await.is_err(), "connected although the key changed and nobody agreed");
    rec.note(format!("known ssh-ed25519 {old}"));
    for line in asked.0.lock().unwrap().iter().filter(|l| !l.starts_with("log: ")) {
        rec.seen(line.clone());
    }
    rec
}

const NAME: &str = "sg-fixture.txt";
const MOVED: &str = "sg-fixture-moved.txt";

async fn listing(fs: &shellglow_core::transfer::sftp::Sftp) -> String {
    let mut names: Vec<String> = fs
        .list(".")
        .await
        .unwrap()
        .into_iter()
        .filter(|e| e.name.starts_with("sg-fixture"))
        .map(|e| format!("{} {}", e.name, e.size))
        .collect();
    names.sort();
    format!("list: {}", names.join(", "))
}

/// The same file work, live or replayed; what it saw on the way.
async fn file_work(stream: AnyStream) -> Vec<String> {
    let fs = shellglow_core::transfer::sftp::Sftp::over(stream, "fixture").await.unwrap();
    let mut seen = Vec::new();
    fs.write(NAME, 0, b"hello over sftp\n").await.unwrap();
    fs.finish_new(NAME, None).await.unwrap();
    seen.push(listing(&fs).await);
    let read = fs.read(NAME, 0, 100).await.unwrap();
    seen.push(format!("read: {}", String::from_utf8_lossy(&read)));
    fs.rename(NAME, MOVED).await.unwrap();
    seen.push(listing(&fs).await);
    fs.remove(MOVED, false).await.unwrap();
    seen.push(listing(&fs).await);
    seen
}

async fn sftp(place: &Place) -> Recorder {
    // The scripted shell has no SFTP: the built-in server serves it from a folder of its own.
    let (ssh, _server, folder) = match &place.scripted {
        Some(_) => {
            use shellglow_core::servers::{ServerConfig, ServerGuard, ServerKind};
            let folder = std::env::temp_dir().join(format!("sg-recorded-{}", std::process::id()));
            std::fs::create_dir_all(&folder).unwrap();
            let config = ServerConfig {
                user: Some("fixture".into()),
                password: Some(Secret::new(PASSWORD)),
                read_only: false,
                ..ServerConfig::new(ServerKind::Ssh, folder.clone())
            };
            let server = shellglow_core::servers::start(config, ServerGuard::loopback_only()).await.unwrap();
            let target = Target { port: server.addr().port(), ..place.target(true) };
            (ssh::connect(&target, &plain_env()).await.unwrap(), Some(server), Some(folder))
        }
        None => (ssh::connect(&place.target(false), &plain_env()).await.unwrap(), None, None),
    };
    let rec = Recorder::new(place.secrets());
    let stream = rec.stream(ssh.subsystem("sftp").await.unwrap());
    for s in file_work(stream).await {
        rec.seen(s);
    }
    ssh.close().await;
    if let Some(f) = folder {
        let _ = std::fs::remove_dir_all(f);
    }
    rec
}

/// The first line a stream says.
async fn first_line(stream: AnyStream) -> String {
    let mut r = tokio::io::BufReader::new(stream);
    let mut line = String::new();
    tokio::time::timeout(Duration::from_secs(10), r.read_line(&mut line))
        .await
        .expect("the stream said nothing in 10 s")
        .unwrap();
    line.trim_end().to_string()
}

async fn local_forward(place: &Place) -> Recorder {
    let rec = Recorder::new(place.secrets());
    let ssh = ssh::connect(&place.target(false), &plain_env()).await.unwrap();
    let stream = rec.stream(ssh.direct_stream("127.0.0.1", place.own_port).await.unwrap());
    rec.seen(first_line(stream).await);
    ssh.close().await;
    rec
}

/// A service on this computer that says back each line it is sent.
async fn echo_service() -> u16 {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((s, _)) = listener.accept().await {
            tokio::spawn(async move {
                let (r, mut w) = s.into_split();
                let mut lines = tokio::io::BufReader::new(r).lines();
                while let Ok(Some(l)) = lines.next_line().await {
                    if w.write_all(format!("{l}\n").as_bytes()).await.is_err() {
                        break;
                    }
                }
            });
        }
    });
    port
}

/// Listen on the server's side, have something there use it, and say what came back.
async fn forward_back(place: &Place, dialer: Arc<dyn Dialer>, to: u16) -> String {
    let e = env(dialer, Arc::new(MemoryKnownHosts::default()), Arc::new(Asked::default()));
    let ssh = ssh::connect(&place.target(false), &e).await.unwrap();
    let port = ssh.listen("127.0.0.1", 0, ("127.0.0.1".into(), to)).await.unwrap();
    let back = match &place.scripted {
        Some(s) => {
            let mut waited = 0;
            loop {
                if let Some(g) = s.got.lock().unwrap().clone() {
                    break g;
                }
                assert!(waited < 100, "nothing came back through the forward");
                waited += 1;
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
        None => {
            let command = format!("bash -c 'exec 3<>/dev/tcp/127.0.0.1/{port}; echo ping >&3; head -n1 <&3'");
            let out = ssh.exec(&command, None, 4096, Duration::from_secs(15)).await.unwrap();
            String::from_utf8_lossy(&out.stdout).trim_end().to_string()
        }
    };
    ssh.close().await;
    back
}

async fn remote_forward(place: &Place) -> Recorder {
    let rec = Recorder::new(place.secrets());
    let to = echo_service().await;
    let dialer = rec.dialer(Arc::new(Tcp::default()), "127.0.0.1", to);
    rec.seen(forward_back(place, dialer, to).await);
    rec
}

// ---------------------------------------------------------------------------------------------------------
// Replaying.

/// Stands in for one service on this computer with a recording; everything else is the real network.
struct PlayingDialer {
    entries: Mutex<Option<Vec<Entry>>>,
    port: u16,
    differences: Mutex<Option<record::Differences>>,
}
impl Dialer for PlayingDialer {
    fn dial<'a>(
        &'a self,
        host: &'a str,
        port: u16,
    ) -> shellglow_core::fs::BoxFuture<'a, shellglow_core::Result<AnyStream>> {
        Box::pin(async move {
            if port == self.port
                && let Some(entries) = self.entries.lock().unwrap().take()
            {
                let (s, d) = record::play_stream(entries);
                *self.differences.lock().unwrap() = Some(d);
                return Ok(s);
            }
            Tcp::default().dial(host, port).await
        })
    }
}

/// Play a recording back through core; what it saw, and where the client drifted from the recording.
async fn replay(name: &str, entries: &[Entry]) -> (Vec<String>, Vec<String>) {
    match name {
        "password-sign-in" | "key-sign-in" | "pty-colours" | "exec" | "keepalive" => {
            let (shown, differences) = drive_replay(entries).await;
            (vec![shown], differences)
        }
        "sftp" => {
            let (stream, differences) = record::play_stream(entries.to_vec());
            (file_work(stream).await, differences.list())
        }
        "local-forward" => {
            let (stream, differences) = record::play_stream(entries.to_vec());
            (vec![first_line(stream).await], differences.list())
        }
        "remote-forward" => {
            // The server's side is the scripted one; the service on this computer is the recording.
            let place = Place::scripted().await;
            let to = 9;
            let dialer = Arc::new(PlayingDialer {
                entries: Mutex::new(Some(entries.to_vec())),
                port: to,
                differences: Mutex::default(),
            });
            let back = forward_back(&place, dialer.clone(), to).await;
            let differences = dialer.differences.lock().unwrap().as_ref().map(record::Differences::list);
            (vec![back], differences.unwrap_or_else(|| vec!["the recording was never dialled".into()]))
        }
        "changed-host-key" => {
            // The key that was known, against any other: core must ask, naming the one it had.
            let old = entries
                .iter()
                .find_map(|e| match &e.step {
                    Step::Note(t) => t.strip_prefix("known ssh-ed25519 ").map(str::to_string),
                    _ => None,
                })
                .expect("the recording names the key that was known");
            let known = MemoryKnownHosts::default();
            known.remember("server", 22, "ssh-ed25519", &old).unwrap();
            let offered =
                server_key().public_key().to_openssh().unwrap().split(' ').nth(1).unwrap().to_string();
            let seen = match known.check("server", 22, "ssh-ed25519", &offered) {
                shellglow_core::session::Known::Changed(previous) => {
                    format!("host key changed; it was {previous}")
                }
                other => format!("{other:?}"),
            };
            (vec![seen], Vec::new())
        }
        other => panic!("no way to replay a recording called {other}"),
    }
}

/// Replay a fresh recording, compare it with the live run, and keep it when asked to.
async fn check(name: &str, rec: &Recorder) {
    let text = rec.to_jsonl();
    let entries = record::parse(&text).unwrap();
    let live = record::seen(&entries);
    assert!(!live.is_empty(), "{name}: the live run saw nothing");
    let (replayed, differences) = replay(name, &entries).await;
    assert_eq!(replayed, live, "{name}: the replay came to something else than the live run");
    assert!(differences.is_empty(), "{name}: {differences:?}");
    if let Some(dir) = std::env::var_os("SHELLGLOW_RECORD_FIXTURES") {
        let dir = PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{name}.jsonl")), text).unwrap();
    }
}

fn kept() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/ssh")
}

// ---------------------------------------------------------------------------------------------------------
// The tests.

#[tokio::test]
async fn signing_in_with_a_password_or_a_key_replays_as_it_ran() {
    let place = Place::scripted().await;
    check("password-sign-in", &password_sign_in(&place).await.unwrap()).await;
    check("key-sign-in", &key_sign_in(&place).await).await;
}

#[tokio::test]
async fn a_changed_host_key_is_asked_about_the_same_way_replayed() {
    let place = Place::scripted().await;
    check("changed-host-key", &changed_host_key(&place).await).await;
}

#[tokio::test]
async fn a_terminal_s_colours_cursor_and_size_replay_as_they_ran() {
    let place = Place::scripted().await;
    check("pty-colours", &pty_colours(&place).await).await;
    check("exec", &exec(&place).await).await;
}

#[tokio::test]
async fn file_work_over_sftp_replays_as_it_ran() {
    let place = Place::scripted().await;
    check("sftp", &sftp(&place).await).await;
}

#[tokio::test]
async fn a_local_forward_replays_as_it_ran() {
    let place = Place::scripted().await;
    check("local-forward", &local_forward(&place).await).await;
}

#[tokio::test]
async fn a_remote_forward_replays_as_it_ran() {
    let place = Place::scripted().await;
    check("remote-forward", &remote_forward(&place).await).await;
}

#[tokio::test]
async fn a_connection_kept_alive_while_idle_replays_as_it_ran() {
    let place = Place::scripted().await;
    check("keepalive", &keepalive(&place).await).await;
}

#[tokio::test]
async fn every_kept_recording_replays_to_what_it_saw() {
    let mut names = Vec::new();
    for entry in std::fs::read_dir(kept()).expect("tests/fixtures/ssh exists") {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "jsonl") {
            names.push(path);
        }
    }
    names.sort();
    assert!(names.len() >= 9, "recordings are missing: {names:?}");
    for path in names {
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        let entries = record::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let (replayed, differences) = replay(&name, &entries).await;
        assert_eq!(replayed, record::seen(&entries), "{name}");
        assert!(differences.is_empty(), "{name}: {differences:?}");
        // Nothing secret was kept.
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains(PASSWORD) && !text.contains("PRIVATE KEY"), "{name} holds a secret");
    }
}

/// The real OpenSSH server of the `openssh` CI job: skipped where none is named.
#[tokio::test]
async fn against_a_real_openssh_server_every_scenario_replays_as_it_ran() {
    let Some(place) = Place::openssh() else { return };
    if let Some(rec) = password_sign_in(&place).await {
        check("password-sign-in", &rec).await;
    }
    check("key-sign-in", &key_sign_in(&place).await).await;
    check("changed-host-key", &changed_host_key(&place).await).await;
    check("pty-colours", &pty_colours(&place).await).await;
    check("exec", &exec(&place).await).await;
    check("sftp", &sftp(&place).await).await;
    check("local-forward", &local_forward(&place).await).await;
    check("remote-forward", &remote_forward(&place).await).await;
    check("keepalive", &keepalive(&place).await).await;
}
