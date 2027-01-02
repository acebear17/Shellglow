// SPDX-License-Identifier: GPL-3.0-only
//! The whole engine against a real SSH server on this computer.
// Test helpers may panic: a failure here is a failed test.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use shellglow_core::Error;
use shellglow_core::access::{Grant, Mode, Scope, SystemClock, Tool};
use shellglow_core::engine::{Core, Event, NotRun, Parts};
use shellglow_core::fs::{BoxFuture, EntryKind, FileSystem, join, parent};
use shellglow_core::live::{Live, RESIZE_SETTLE, State};
use shellglow_core::model::{
    Forward, ForwardKind, Group, Host, KnownHost, Macro, MacroStep, Options, Protocol, Snippet,
};
use shellglow_core::secret::Secret;
use shellglow_core::secrets::MemoryKeychain;
use shellglow_core::servers::{self, EchoShell, ServerConfig, ServerGuard, ServerHandle, ServerKind};
use shellglow_core::session::net::{AnyStream, Dialer, Tcp};
use shellglow_core::session::{Answer, Question};
use shellglow_core::store::Store;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

struct World {
    core: Arc<Core>,
    events: Arc<Mutex<Vec<Event>>>,
    server: ServerHandle,
    root: PathBuf,
    host: String,
    _tidy: Tidy,
}

/// Takes the test's folder away when the test is over.
struct Tidy(PathBuf);

impl Drop for Tidy {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const PASSWORD: &str = "correct horse";

#[tokio::test(flavor = "multi_thread")]
async fn workspace_records_shell_choices_and_host_references_only() {
    let w = world().await;
    let folder = w.root.to_str().unwrap();
    let mut panes = Vec::new();
    for program in w.core.shells() {
        let session = w.core.open_shell(&program.path, Some(folder), (80, 24)).unwrap();
        let pane = w.core.saved_terminal(&session.id).unwrap();
        assert_eq!(pane.shell.as_ref(), Some(&program.path));
        if program.label != "WSL" {
            assert!(pane.folder.is_some());
        }
        w.core.close_session(&session.id);
        panes.push(pane);
    }
    let host = w.core.open_host(&w.host, (80, 24)).unwrap();
    let pane = w.core.saved_terminal(&host.id).unwrap();
    assert_eq!(pane.host.as_ref(), Some(&w.host));
    assert!(pane.shell.is_none());
    panes.push(pane);
    let saved = serde_json::to_string(&panes).unwrap();
    assert!(!saved.contains(PASSWORD));
    assert!(!saved.contains("password"));
    w.core.close_session(&host.id);
    assert!(w.core.open_shell("no such shell", None, (80, 24)).is_err());
    assert!(w.core.open_shell("", Some("missing workspace directory"), (80, 24)).is_err());
}

async fn world() -> World {
    world_with_clock(Arc::new(SystemClock::new())).await
}

async fn world_with_clock(clock: Arc<dyn shellglow_core::access::Clock>) -> World {
    world_over(clock, Arc::new(EchoShell), Arc::new(Tcp::default())).await
}

/// A world whose server opens this shell and is reached over this network.
async fn world_over(
    clock: Arc<dyn shellglow_core::access::Clock>,
    shell: Arc<dyn servers::Shell>,
    dialer: Arc<dyn Dialer>,
) -> World {
    let root = std::env::temp_dir().join(format!("sy-engine-{}", shellglow_core::model::new_id()));
    std::fs::create_dir_all(root.join("srv")).unwrap();
    std::fs::write(root.join("srv/hello.txt"), "hello there").unwrap();
    let mut cfg = ServerConfig::new(ServerKind::Ssh, root.join("srv"));
    cfg.user = Some("ana".into());
    cfg.password = Some(Secret::new(PASSWORD));
    cfg.read_only = false;
    cfg.shell = Some(shell);
    let server = servers::start(cfg, ServerGuard::loopback_only()).await.unwrap();
    let events: Arc<Mutex<Vec<Event>>> = Arc::default();
    let e2 = events.clone();
    let core = Core::new(Parts {
        store: Store::memory().unwrap(),
        policy: Default::default(),
        keychain: Arc::new(MemoryKeychain::new()),
        vault: shellglow_core::secrets::VaultPlace::pretend(root.join("vault")),
        runner: Arc::new(shellglow_core::secrets::NoRunner),
        dialer,
        clock,
        profile: root.join("profile"),
        claims: None,
        tell: Arc::new(move |e| e2.lock().unwrap().push(e)),
        runtime: tokio::runtime::Handle::current(),
        web: None,
        passbolt: None,
        keepassxc: None,
        knock: None,
    })
    .unwrap();
    core.create_vault(&Secret::new("correct horse battery")).unwrap();
    let password = core.keep_secret("ana", Secret::new(PASSWORD)).await.unwrap();
    let host = core
        .save_host(Host {
            label: "test".into(),
            address: "127.0.0.1".into(),
            options: Options {
                port: Some(server.addr().port()),
                username: Some("ana".into()),
                password: Some(password),
                agent_auth: Some(false),
                ..Options::default()
            },
            ..Host::default()
        })
        .unwrap();
    World { core, events, server, _tidy: Tidy(root.clone()), root, host }
}

/// The sign-in question; the one about the server's key is answered by `trusting`.
async fn sign_in_question(core: &Arc<Core>) -> shellglow_core::engine::Pending {
    let find = || core.questions().into_iter().find(|q| matches!(q.question, Question::SignIn { .. }));
    until("the sign-in question", || find().is_some()).await;
    find().unwrap()
}

/// Wait until something is true, or fail.
async fn until(what: &str, f: impl FnMut() -> bool) {
    until_in(400, what, f).await;
}

/// The same, looking this many times: a shell may take long to start on a busy computer.
async fn until_in(times: usize, what: &str, mut f: impl FnMut() -> bool) {
    for _ in 0..times {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("never happened: {what}");
}

/// Answer host-key questions with trust, like a person would on first use.
fn trusting(core: &Arc<Core>) {
    let c = core.clone();
    tokio::spawn(async move {
        loop {
            for q in c.questions() {
                if matches!(q.question, Question::HostKey { .. }) {
                    c.answer(q.id, Answer::Trust);
                }
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    });
}

async fn open(w: &World) -> Arc<Live> {
    let s = w.core.open_host(&w.host, (80, 24)).unwrap();
    until("ready", || s.state() == State::Ready).await;
    s
}

#[tokio::test(flavor = "multi_thread")]
async fn a_session_connects_echoes_and_remembers_the_server() {
    let w = world().await;
    let s = w.core.open_host(&w.host, (80, 24)).unwrap();
    until("the question", || !w.core.questions().is_empty()).await;
    let q = w.core.questions().remove(0);
    let Question::HostKey { previous, fingerprint, .. } = &q.question else { panic!("{q:?}") };
    assert!(previous.is_none() && fingerprint.starts_with("SHA256:"));
    w.core.answer(q.id, Answer::Trust);
    until("ready", || s.state() == State::Ready).await;
    assert!(s.send(b"ping pong".to_vec()));
    until("echo", || s.with(|t| t.all_text()).contains("ping pong")).await;
    assert_eq!(w.core.store.all::<KnownHost>().unwrap().len(), 1);
    // A second session asks nothing.
    let s2 = open(&w).await;
    assert!(w.core.questions().is_empty());
    s2.resize(100, 30);
    assert_eq!(w.core.broadcast(&[s.id.clone(), s2.id.clone()], b"all"), 2);
    until("both", || [&s, &s2].iter().all(|x| x.with(|t| t.all_text()).contains("all"))).await;
    w.core.close_session(&s.id);
    until("ended", || matches!(s.state(), State::Ended(_))).await;
    w.core.shut_down().await;
    w.server.stop().await;
}

/// An echo shell that keeps the size it was opened with, then every one it is told.
#[derive(Clone, Default)]
struct Sizes(Arc<Mutex<Vec<(u16, u16)>>>);

impl Sizes {
    fn told(&self) -> Vec<(u16, u16)> {
        self.0.lock().unwrap().clone()
    }
}

impl servers::Shell for Sizes {
    fn open(&self, request: servers::ShellRequest) -> shellglow_core::Result<servers::ShellIo> {
        self.0.lock().unwrap().extend(request.terminal);
        let told = self.0.clone();
        let echo = EchoShell.open(request)?;
        let resize = Box::new(move |cols, rows| told.lock().unwrap().push((cols, rows)));
        Ok(servers::ShellIo { resize, ..echo })
    }
}

/// The real network, each connection only once it is let through.
struct Gate {
    asked: tokio::sync::Semaphore,
    open: tokio::sync::Semaphore,
}

impl Gate {
    fn new() -> Arc<Self> {
        Arc::new(Self { asked: tokio::sync::Semaphore::new(0), open: tokio::sync::Semaphore::new(0) })
    }
    /// Until a connection is asked for: connecting has begun, and goes no further by itself.
    async fn asked(&self) {
        let asked = tokio::time::timeout(Duration::from_secs(10), self.asked.acquire()).await;
        asked.expect("nothing was connected to").unwrap().forget();
    }
    fn let_through(&self) {
        self.open.add_permits(1);
    }
    /// What has to wait for that.
    async fn pass(&self) {
        self.asked.add_permits(1);
        self.open.acquire().await.unwrap().forget();
    }
}

impl Dialer for Gate {
    fn dial<'a>(&'a self, host: &'a str, port: u16) -> BoxFuture<'a, shellglow_core::Result<AnyStream>> {
        Box::pin(async move {
            self.pass().await;
            Tcp::default().dial(host, port).await
        })
    }
}

/// The window lays a terminal out while its server is still being signed in to. A shell that reads the width only
/// before each line would keep the old one for the whole of its first line.
#[tokio::test(flavor = "multi_thread")]
async fn a_server_is_asked_for_the_size_the_terminal_has_once_signed_in() {
    let shell = Sizes::default();
    let clock = Arc::new(SystemClock::new());
    let w = world_over(clock, Arc::new(shell.clone()), Arc::new(Tcp::default())).await;
    let mut h = w.core.host(&w.host).unwrap();
    h.options.password = None;
    w.core.save_host(h).unwrap();
    let s = w.core.open_host(&w.host, (100, 30)).unwrap();
    until("the question about the server", || !w.core.questions().is_empty()).await;
    s.resize(103, 31);
    w.core.answer(w.core.questions().remove(0).id, Answer::Trust);
    let q = sign_in_question(&w.core).await;
    s.resize(105, 32);
    w.core.answer(q.id, Answer::Text(vec![Secret::new("ana"), Secret::new(PASSWORD)]));
    until("the shell", || !shell.told().is_empty()).await;
    assert_eq!(shell.told()[0], (105, 32), "the size the shell was opened with");
    // It isn't told that one again, only the next.
    tokio::time::sleep(RESIZE_SETTLE * 4).await;
    s.resize(90, 20);
    until("the next size", || shell.told().len() > 1).await;
    assert_eq!(shell.told(), [(105, 32), (90, 20)]);
}

/// The row kept free for Assist's remarks (ADR 0032 §5) is left out of the size asked for, not taken away after.
#[tokio::test(flavor = "multi_thread")]
async fn a_server_is_asked_for_a_terminal_without_the_row_kept_free_for_remarks() {
    use shellglow_core::assist::provider::{CLAUDE_CODE, Fake, Providers};
    use shellglow_policy::Value;
    let shell = Sizes::default();
    let clock = Arc::new(SystemClock::new());
    let w = world_over(clock, Arc::new(shell.clone()), Arc::new(Tcp::default())).await;
    trusting(&w.core);
    w.core.set_assist_providers(Providers::default().with(Fake::new(CLAUDE_CODE)));
    w.core.change_setting("ai_assist.provider", Value::Str(CLAUDE_CODE.into())).unwrap();
    w.core.set_assist_host(&w.host, true).unwrap();
    w.core.assist_turn_on(true).unwrap();
    let s = w.core.open_host(&w.host, (105, 32)).unwrap();
    until("the shell", || !shell.told().is_empty()).await;
    tokio::time::sleep(RESIZE_SETTLE * 4).await;
    assert_eq!(shell.told(), [(105, 31)]);
    w.core.set_assist_host(&w.host, false).unwrap();
    until("the next size", || shell.told().len() > 1).await;
    assert_eq!((shell.told(), s.state()), (vec![(105, 31), (105, 32)], State::Ready));
}

#[tokio::test(flavor = "multi_thread")]
async fn connecting_again_asks_for_the_size_the_terminal_has_by_then() {
    let (shell, gate) = (Sizes::default(), Gate::new());
    let w = world_over(Arc::new(SystemClock::new()), Arc::new(shell.clone()), gate.clone()).await;
    trusting(&w.core);
    let s = w.core.open_host(&w.host, (105, 32)).unwrap();
    gate.asked().await;
    gate.let_through();
    until("ready", || s.state() == State::Ready).await;
    until("the shell", || !shell.told().is_empty()).await;
    assert!(s.send(vec![4]));
    until("the end of the shell", || matches!(s.state(), State::Ended(_))).await;
    w.core.reconnect(&s.id).unwrap();
    gate.asked().await;
    s.resize(90, 20);
    gate.let_through();
    until("the second shell", || shell.told().len() > 1).await;
    tokio::time::sleep(RESIZE_SETTLE * 4).await;
    assert_eq!(shell.told(), [(105, 32), (90, 20)]);
}

/// An SSH server that opens a channel only once it is let through, and keeps the size it is asked for a terminal of,
/// then every one it is told.
struct SlowChannel {
    gate: Arc<Gate>,
    told: Arc<Mutex<Vec<(u32, u32)>>>,
}

impl russh::server::Handler for SlowChannel {
    type Error = russh::Error;
    async fn auth_password(&mut self, _: &str, _: &str) -> Result<russh::server::Auth, Self::Error> {
        Ok(russh::server::Auth::Accept)
    }
    async fn channel_open_session(
        &mut self,
        _: russh::Channel<russh::server::Msg>,
        reply: russh::server::ChannelOpenHandle,
        _: &mut russh::server::Session,
    ) -> Result<(), Self::Error> {
        self.gate.pass().await;
        reply.accept().await;
        Ok(())
    }
    async fn pty_request(
        &mut self,
        _: russh::ChannelId,
        _: &str,
        cols: u32,
        rows: u32,
        _: u32,
        _: u32,
        _: &[(russh::Pty, u32)],
        _: &mut russh::server::Session,
    ) -> Result<(), Self::Error> {
        self.told.lock().unwrap().push((cols, rows));
        Ok(())
    }
    async fn window_change_request(
        &mut self,
        _: russh::ChannelId,
        cols: u32,
        rows: u32,
        _: u32,
        _: u32,
        _: &mut russh::server::Session,
    ) -> Result<(), Self::Error> {
        self.told.lock().unwrap().push((cols, rows));
        Ok(())
    }
}

/// Opening the channel takes a round trip of its own once signed in, and an X server is looked for after that.
#[tokio::test(flavor = "multi_thread")]
async fn a_size_that_changes_while_the_channel_opens_is_the_one_asked_for() {
    use russh::keys::ssh_key::private::Ed25519Keypair;
    let mut config = russh::server::Config::default();
    config.keys = vec![russh::keys::PrivateKey::from(Ed25519Keypair::from_seed(&[7; 32]))];
    let config = Arc::new(config);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (gate, told) = (Gate::new(), Arc::<Mutex<Vec<(u32, u32)>>>::default());
    let handler = SlowChannel { gate: gate.clone(), told: told.clone() };
    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let _ = russh::server::run_stream(config, stream, handler).await.unwrap().await;
    });
    let w = world().await;
    trusting(&w.core);
    let mut h = w.core.host(&w.host).unwrap();
    h.options.port = Some(port);
    // Its system is known, so nothing else is asked of the server.
    h.os = "linux".into();
    w.core.save_host(h).unwrap();
    let s = w.core.open_host(&w.host, (100, 30)).unwrap();
    gate.asked().await;
    s.resize(105, 32);
    gate.let_through();
    until("the size", || !told.lock().unwrap().is_empty()).await;
    tokio::time::sleep(RESIZE_SETTLE * 4).await;
    assert_eq!(*told.lock().unwrap(), [(105, 32)]);
}

/// A terminal over one of the old protocols, to a server that is only a socket here.
fn open_plain(w: &World, protocol: Protocol, server: &tokio::net::TcpListener) -> Arc<Live> {
    let options = Options {
        port: Some(server.local_addr().unwrap().port()),
        username: Some("ana".into()),
        ..Options::default()
    };
    let host = Host { address: "127.0.0.1".into(), protocol, options, ..Host::default() };
    w.core.open_host(&w.core.save_host(host).unwrap(), (100, 30)).unwrap()
}

/// Exactly this is heard next: a size isn't said twice.
async fn hears(stream: &mut tokio::net::TcpStream, expected: &[u8]) {
    let mut said = vec![0; expected.len()];
    stream.read_exact(&mut said).await.unwrap();
    assert_eq!(said, expected);
    let more = tokio::time::timeout(RESIZE_SETTLE * 4, stream.read_u8()).await;
    assert!(more.is_err(), "{more:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn telnet_says_the_size_the_terminal_has_once_connected() {
    let gate = Gate::new();
    let w = world_over(Arc::new(SystemClock::new()), Arc::new(EchoShell), gate.clone()).await;
    let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let s = open_plain(&w, Protocol::Telnet, &server);
    gate.asked().await;
    s.resize(105, 32);
    gate.let_through();
    let (mut stream, _) = server.accept().await.unwrap();
    // Asked for the window's size: yes, and it is this many columns and rows.
    stream.write_all(&[255, 253, 31]).await.unwrap();
    hears(&mut stream, &[255, 251, 31, 255, 250, 31, 0, 105, 0, 32, 255, 240]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn rlogin_says_the_size_the_terminal_has_once_the_server_agrees() {
    let w = world().await;
    let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let s = open_plain(&w, Protocol::Rlogin, &server);
    let (mut stream, _) = server.accept().await.unwrap();
    let mut hello = [0; 30];
    stream.read_exact(&mut hello).await.unwrap();
    assert_eq!(&hello, b"\0ana\0ana\0xterm-256color/38400\0");
    s.resize(105, 32);
    stream.write_all(&[0]).await.unwrap();
    // Rows, then columns.
    hears(&mut stream, &[255, 255, b's', b's', 0, 32, 0, 105, 0, 0, 0, 0]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_changed_server_key_is_a_warning_and_no_means_no() {
    let w = world().await;
    let port = w.server.addr().port();
    let other = "AAAAC3NzaC1lZDI1NTE5AAAAIJdD7y3aLq454yWBdwLWbieU1ebz9/cu7/QEXn9OIeZJ";
    w.core
        .store
        .put(&KnownHost {
            host: format!("[127.0.0.1]:{port}"),
            algorithm: "ssh-ed25519".into(),
            key: other.into(),
            ..KnownHost::default()
        })
        .unwrap();
    let s = w.core.open_host(&w.host, (80, 24)).unwrap();
    until("the question", || !w.core.questions().is_empty()).await;
    let q = w.core.questions().remove(0);
    assert!(matches!(&q.question, Question::HostKey { previous: Some(p), .. } if p.starts_with("SHA256:")));
    w.core.answer(q.id, Answer::Cancel);
    until("refused", || matches!(s.state(), State::Ended(_))).await;
    assert!(matches!(s.state(), State::Ended(m) if m.contains("changed")));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_wrong_password_asks_the_person_again() {
    let w = world().await;
    trusting(&w.core);
    let mut h = w.core.host(&w.host).unwrap();
    h.options.password = None;
    w.core.save_host(h).unwrap();
    let s = w.core.open_host(&w.host, (80, 24)).unwrap();
    let ask = |retry: bool| {
        let w = &w;
        async move {
            let mut id = 0;
            until("password question", || {
                let q = w.core.questions();
                let found =
                    q.iter().find(|q| matches!(q.question, Question::SignIn { retry: r, .. } if r == retry));
                found.inspect(|q| id = q.id).is_some()
            })
            .await;
            id
        }
    };
    let id = ask(false).await;
    w.core.answer(id, Answer::Text(vec![Secret::new("ana"), Secret::new("wrong")]));
    let id = ask(true).await;
    w.core.answer(id, Answer::Text(vec![Secret::new("ana"), Secret::new(PASSWORD)]));
    until("ready", || s.state() == State::Ready).await;
    // Nothing secret reached the events.
    assert!(!format!("{:?}", w.events.lock().unwrap()).contains(PASSWORD));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_name_can_be_changed_where_the_password_is_asked() {
    let w = world().await;
    trusting(&w.core);
    let mut h = w.core.host(&w.host).unwrap();
    h.options.password = None;
    h.options.username = Some("somebody".into());
    w.core.save_host(h).unwrap();
    let s = w.core.open_host(&w.host, (80, 24)).unwrap();
    let q = sign_in_question(&w.core).await;
    assert!(
        matches!(&q.question, Question::SignIn { user, retry: false, .. } if user == "somebody"),
        "{:?}",
        q.question
    );
    // Another name needs another connection, which happens by itself.
    w.core.answer(q.id, Answer::Text(vec![Secret::new("ana"), Secret::new(PASSWORD)]));
    until("ready", || s.state() == State::Ready).await;
    assert!(w.core.questions().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn no_name_asks_for_both_at_once() {
    let w = world().await;
    trusting(&w.core);
    let mut h = w.core.host(&w.host).unwrap();
    h.options.password = None;
    h.options.username = None;
    w.core.save_host(h).unwrap();
    let s = w.core.open_host(&w.host, (80, 24)).unwrap();
    let q = sign_in_question(&w.core).await;
    assert!(matches!(&q.question, Question::SignIn { user, .. } if user.is_empty()));
    w.core.answer(q.id, Answer::Text(vec![Secret::new("ana"), Secret::new(PASSWORD)]));
    until("ready", || s.state() == State::Ready).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_session_can_be_kept_under_its_name() {
    let w = world().await;
    trusting(&w.core);
    let port = w.server.addr().port();
    let q = shellglow_core::cli::parse_quick_connect(&format!("ssh 127.0.0.1 -p {port}")).unwrap();
    let id = w.core.loose_host(q);
    let s = w.core.open_host(&id, (80, 24)).unwrap();
    let q = sign_in_question(&w.core).await;
    w.core.answer(q.id, Answer::Text(vec![Secret::new("ana"), Secret::new(PASSWORD)]));
    until("ready", || s.state() == State::Ready).await;
    // It is in the history, once, with the name typed and no password.
    until("history", || !w.core.visits().is_empty()).await;
    let v = w.core.visits();
    assert_eq!(v.len(), 1);
    let seen = v[0].host.as_ref().unwrap();
    assert_eq!(seen.options.username.as_deref(), Some("ana"));
    assert!(!format!("{v:?}").contains(PASSWORD));
    assert_eq!(w.core.visit_host(&v[0].id), Some(id.clone()));
    let before = w.core.hosts().len();
    let kept = w.core.keep_session(&s.id, "My server").unwrap();
    let h = w.core.store.get::<Host>(&kept).unwrap().unwrap();
    assert_eq!((h.label.as_str(), h.options.username.as_deref()), ("My server", Some("ana")));
    assert!(h.options.password.is_none());
    // Again, with another name: the same host, renamed.
    w.core.keep_session(&s.id, "Better name").unwrap();
    assert_eq!(w.core.hosts().len(), before + 1);
    w.core.forget_visits(None).unwrap();
    assert!(w.core.visits().is_empty());
    assert_eq!(w.core.store.get::<Host>(&kept).unwrap().unwrap().label, "Better name");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_terminal_shows_its_servers_files_without_asking_again() {
    let w = world().await;
    trusting(&w.core);
    let s = w.core.open_host(&w.host, (80, 24)).unwrap();
    until("ready", || s.state() == State::Ready).await;
    let fs = w.core.session_files(&s.id).await.unwrap();
    let home = fs.home().await.unwrap();
    assert!(fs.list(&home).await.unwrap().iter().any(|e| e.name == "hello.txt"));
    assert!(w.core.questions().is_empty());
}

/// A shell that says where it is moves what follows it, but only to folders of this computer.
#[tokio::test(flavor = "multi_thread")]
async fn a_shell_of_this_computer_says_where_it_is() {
    use shellglow_core::session::local::Program;
    let w = world().await;
    let root = w.root.to_string_lossy().replace('\\', "/");
    let open = |told: &str| {
        let (path, args) = if cfg!(windows) {
            let said = format!("[Console]::Write([char]27+']9;9;{told}'+[char]7)");
            ("powershell.exe", vec!["-NoProfile".into(), "-Command".into(), said])
        } else {
            // Not a shell whose folder Linux tells: that comes before what is said.
            ("printf", vec![format!("\\033]9;9;{told}\\007")])
        };
        let p = Program {
            label: "here".into(),
            path: path.into(),
            args,
            folder: Some(root.clone()),
            ..Program::default()
        };
        w.core.open_program(p, (80, 24)).unwrap()
    };
    let inside = format!("{root}/inside");
    std::fs::create_dir(&inside).unwrap();
    let s = open(&inside);
    assert!(s.is_here());
    // Its files need no SFTP.
    w.core.session_files(&s.id).await.unwrap().list(&root).await.unwrap();
    until("told and ended", || s.folder().is_some() && matches!(s.state(), State::Ended(_))).await;
    assert_eq!(w.core.session_folder(&s.id).await.as_deref(), Some(inside.as_str()));
    let s = open(&format!("{root}/not-here"));
    until("told and ended", || s.folder().is_some() && matches!(s.state(), State::Ended(_))).await;
    assert_eq!(w.core.session_folder(&s.id).await, None);
}

/// The shells this computer has say where they are after `cd`, as they are started from the list (ADR 0065).
#[tokio::test(flavor = "multi_thread")]
async fn the_shells_of_this_computer_are_followed() {
    use shellglow_core::session::local;
    // Nothing says where another process is on macOS yet (Linux has /proc), so no shell is followed there.
    if cfg!(target_os = "macos") {
        return;
    }
    let w = world().await;
    let root = w.root.to_string_lossy().replace('\\', "/");
    let inside = format!("{root}/in side é");
    std::fs::create_dir(&inside).unwrap();
    let real = |f: &str| std::fs::canonicalize(f).unwrap();
    let spoof = format!(
        "\x1b]7;file://h/{root}\x07\x1b]9;9;{root}\x07\x1b]1337;ShellglowFolder=;{root}\x07\
         \x1b]1337;ShellglowFolder=0123;{root}\x07sho\x1b[mwn\n"
    );
    std::fs::write(format!("{root}/spoof.txt"), spoof).unwrap();
    let found = local::shells(&local::program_found);
    // Zsh and Fish may ask something at their first start; WSL has files of its own.
    let known = ["PowerShell 7", "PowerShell", "Command Prompt", "Git Bash", "Bash"];
    for mut p in found.into_iter().filter(|p| known.contains(&p.label.as_str())) {
        let name = p.label.clone();
        p.folder = Some(root.clone());
        // Bash reads nobody's own startup files there.
        p.env.push(("HOME".into(), root.clone()));
        let s = w.core.open_program(p.clone(), (120, 30)).unwrap();
        let in_folder = async |wanted: &str| {
            for _ in 0..600 {
                // The folder itself: a shell may say the long name of one Windows gave a short one.
                let found = w.core.session_folder(&s.id).await;
                if found.is_some_and(|f| real(&f) == real(wanted)) {
                    return true;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            false
        };
        let shown = || s.with(|t| t.all_text());
        // Typed only once it listens.
        first_prompt(&s, &name).await;
        assert!(in_folder(&root).await, "{name} starts elsewhere: {:?}", s.folder());
        let mut before = shown();
        // Not typed in full: without a UTF-8 locale, or in one burst to PowerShell on Linux, a shell misreads the é.
        s.send(b"cd in*\r".to_vec());
        assert!(in_folder(&inside).await, "{name} isn't followed: {:?} {:?}", s.folder(), shown());
        prompt_after(&s, &before).await;
        before = shown();
        // Nothing shown in the terminal moves it, as a server someone went on to from there could try.
        let show = if name == "Command Prompt" { "type ..\\spoof.txt" } else { "cat ../spoof.txt" };
        s.send(format!("{show}\r").into_bytes());
        prompt_after(&s, &before).await;
        assert!(shown().contains("shown"), "{name}: {}", shown());
        assert!(in_folder(&inside).await, "{name}");
        assert_eq!(s.folder().map(|f| real(&f)), Some(real(&inside)), "{name}");
        // It stays there once the shell has ended.
        s.send(b"exit\r".to_vec());
        until_in(2400, &name, || matches!(s.state(), State::Ended(_))).await;
        assert!(in_folder(&inside).await, "{name} went elsewhere at its end: {:?}", s.folder());
        w.core.close_session(&s.id);
        // Not followed, nothing is added to it.
        if cfg!(windows) {
            w.core.settings.set("sftp.follow_terminal", shellglow_policy::Value::Bool(false)).unwrap();
            let s = w.core.open_program(p, (120, 30)).unwrap();
            until_in(2400, &name, || s.with(|t| t.all_text().contains(['>', '$']))).await;
            assert_eq!(s.folder(), None, "{name}");
            s.close();
            w.core.settings.set("sftp.follow_terminal", shellglow_policy::Value::Bool(true)).unwrap();
        }
    }
}

/// Wait until what takes a look of its own is so in a terminal, or fail with what it shows.
async fn until_so(s: &Live, what: &str, mut so: impl AsyncFnMut() -> bool) {
    for _ in 0..600 {
        if so().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("never happened in {}: {what}: {}", s.title(), s.with(|t| t.all_text()));
}

/// Wait for the prompt after what was sent when `before` was shown: what is typed sooner goes to what still runs.
async fn prompt_after(s: &Live, before: &str) {
    let ends = |before: &str| before.trim_end().ends_with(['$', '#', '%', '>']);
    let at_prompt = || s.with(|t| t.input_area().is_some_and(|a| ends(&a.before)));
    let back = || s.quiet_for() > shellglow_core::assist::screen::QUIET && s.with(|t| t.all_text()) != before;
    until_so(s, "its prompt is back", async || back() && at_prompt()).await;
}

/// Wait until `shell`, which just started, takes what is typed. PowerShell shows its first prompt before it reads any
/// key, and outside Windows an Enter that comes so soon is lost. So there it is sent numbered comments until the newest
/// one has run, as then no older one is still on its way. This needs a prompt of one line that stays the same, as its
/// own is. The app has the same gap when it types there by itself, and these tests don't cover that.
async fn first_prompt(s: &Live, shell: &str) {
    prompt_after(s, "").await;
    // Windows keeps an Enter as the key it is until somebody reads it.
    if cfg!(windows) || !shell.starts_with("PowerShell") {
        return;
    }
    let prompt = s.with(|t| t.question_text());
    let (mut newest, mut sent) = (0, std::time::Instant::now());
    until_so(s, "PowerShell runs what is typed", async || {
        if s.with(|t| t.all_text()).ends_with(&format!("#{newest}\n{prompt}")) {
            return s.quiet_for() > shellglow_core::assist::screen::QUIET;
        }
        // Not while it is busy with the last one.
        if newest == 0 || sent.elapsed().min(s.quiet_for()) > Duration::from_secs(1) {
            (newest, sent) = (newest + 1, std::time::Instant::now());
            assert!(s.send(format!("#{newest}\r").into_bytes()));
        }
        false
    })
    .await;
}

/// The shells of this computer that these tests know, with those that are only listed for somebody who has one for
/// their own. Wherever somebody keeps their start files and history, these have `home` for it.
fn every_shell(home: &str) -> Vec<shellglow_core::session::local::Program> {
    use shellglow_core::session::local::{Program, program_found, shells};
    let mut all = shells(&program_found);
    // An account's own can be any other, or none at all, and WSL has files of its own.
    let windows = ["PowerShell 7", "PowerShell", "Command Prompt", "Git Bash"];
    let others = ["Bash", "Zsh", "Fish", "sh", "dash", "ash", "ksh", "ksh93", "mksh", "yash"];
    all.retain(|p| windows.iter().chain(&others).any(|known| p.label == *known));
    for name in ["ksh", "mksh", "yash"] {
        if cfg!(unix) && all.iter().all(|p| p.label != name) && program_found(name) {
            all.push(Program { label: name.into(), path: name.into(), ..Program::default() });
        }
    }
    for p in &mut all {
        for folder in ["HOME", "ZDOTDIR", "XDG_CONFIG_HOME", "XDG_DATA_HOME"] {
            p.env.push((folder.into(), home.into()));
        }
        for (file, name) in [("INPUTRC", ".inputrc"), ("ENV", ".shrc")] {
            p.env.push((file.into(), format!("{home}/{name}")));
        }
        p.env.push(("HISTFILE".into(), String::new()));
    }
    all
}

/// Something that asks with what could be a prompt and makes a file called what it is told, as one of sh's kin runs it.
const ASKS: &str = "printf \"Name> \"; read a; echo ok >$a.txt";

/// The same with one key, in Bash, and with one that isn't shown.
const ASKS_KEY: &str = "read -n 1 -p \"Name> \" a; echo ok >$a.txt";
const ASKS_HIDDEN: &str = "read -s -n 1 -p \"Name> \" a; echo ok >$a.txt";

/// Change Directory Here in a shell that just started: it goes to `folder`, one of `files`, and what comes next runs
/// there. Nothing is typed into a line that was begun or a command that goes on over more of them, nor run while one of
/// `asks` waits for its answer, as [`ASKS`] does.
async fn goes_to(w: &World, s: &Live, files: Arc<dyn FileSystem>, folder: &str, asks: &[(&str, &str)]) {
    use shellglow_core::assist::screen::QUIET;
    use shellglow_core::session::cd::{How, Outcome, Refused, Wait};
    let change = async |to: &str, how| w.core.change_folder(&s.id, files.clone(), to, how).await;
    let made = async |name: &str| files.stat(&join(folder, name)).await.is_ok();
    let back = parent(folder);
    let shown = || s.with(|t| t.all_text());
    prompt_after(s, "").await;
    let before = shown();
    assert!(s.send(b"(\r".to_vec()));
    let goes_on = || shown() != before && !s.with(|t| t.cursor_text().contains('(')) && s.quiet_for() > QUIET;
    until_so(s, "the rest of the command is asked for", async || goes_on()).await;
    for how in [How::Run, How::Type] {
        let mut r = Outcome::Done;
        // Some shells color what was typed a little later.
        until_so(s, "it rests", async || {
            r = change(folder, how).await.unwrap();
            !matches!(r, Outcome::Waits { why: Wait::Busy, .. })
        })
        .await;
        let left = matches!(r, Outcome::Waits { why: Wait::Typed | Wait::Unsure { looks: false }, .. });
        assert!(left, "{}: {r:?}", s.title());
    }
    let before = shown();
    assert!(s.send(vec![3]));
    prompt_after(s, &before).await;
    // Given up, the line is empty again. A prompt that comes right after the `^C` isn't known as one.
    if s.with(|t| t.cursor_text().contains("^C")) {
        let before = shown();
        assert!(s.send(b"\r".to_vec()));
        prompt_after(s, &before).await;
    }
    let mut before = String::new();
    until_so(s, "it rests at a prompt", async || {
        before = shown();
        match change(folder, How::Run).await.unwrap() {
            Outcome::Done => true,
            Outcome::Waits { .. } => false,
            other => panic!("{}: {other:?}", s.title()),
        }
    })
    .await;
    prompt_after(s, &before).await;
    assert!(s.send(b"echo ok >begun.txt".to_vec()));
    for how in [How::Run, How::Type] {
        let r = change(&back, how).await.unwrap();
        assert!(matches!(r, Outcome::Waits { why: Wait::Typed, .. }), "{}: {r:?}", s.title());
    }
    let before = shown();
    assert!(s.send(b"\r".to_vec()));
    until_so(s, "the line runs as it was begun", async || made("begun.txt").await).await;
    prompt_after(s, &before).await;
    for (ask, answer) in asks {
        assert!(s.send(format!("{ask}\r").into_bytes()));
        let asked =
            || s.with(|t| ["Name>", "read>"].contains(&t.cursor_text().as_str())) && s.quiet_for() > QUIET;
        until_so(s, ask, async || asked()).await;
        let r = change(&back, How::Run).await.unwrap();
        let left = matches!(r, Outcome::Waits { why: Wait::Busy | Wait::Unsure { .. }, .. });
        assert!(left, "{}: {ask}: {r:?}", s.title());
        let before = shown();
        assert!(s.send(answer.as_bytes().to_vec()));
        let file = format!("{}.txt", answer.trim_end());
        until_so(s, "it is told the name alone", async || made(&file).await).await;
        prompt_after(s, &before).await;
    }
    let file = change(&join(folder, "begun.txt"), How::Run).await.unwrap();
    assert_eq!(file, Outcome::Refused(Refused::NotFolder));
    assert!(change(&join(folder, "gone"), How::Run).await.is_err());
    // Of a path that goes up only a server says where it leads.
    if s.is_here() {
        assert!(change(&format!("{folder}/.."), How::Run).await.is_err());
    }
    // A path on the network isn't even looked at: that would sign in to the computer it names. Only this computer's own
    // files have none where it isn't Windows.
    if cfg!(windows) || !s.is_here() {
        let away = change("//server.invalid/share", How::Run).await.unwrap();
        assert_eq!(away, Outcome::Refused(Refused::Elsewhere));
    }
    assert!(s.send(b"exit\r".to_vec()));
    until_so(s, "it ends", async || matches!(s.state(), State::Ended(_))).await;
    assert_eq!(change(&back, How::Run).await.unwrap(), Outcome::Refused(Refused::NotConnected));
}

/// The shells this computer has, whether their folder is followed or not (ADR 0065).
#[tokio::test(flavor = "multi_thread")]
async fn the_shells_of_this_computer_change_folder_for_the_person() {
    let w = world().await;
    let root = w.root.to_string_lossy().replace('\\', "/");
    // Command Prompt shows the lines of a batch file after its prompt, as if it waited there.
    std::fs::write(w.root.join("ask.bat"), "set /p \"a=Name> \"\r\necho ok>%a%.txt\r\n").unwrap();
    let sh = format!("sh -c '{ASKS}'");
    // Zsh has a start file, so it doesn't offer to write one. Those of Windows' own shells are somebody's: this needs
    // the prompt they come with, or one that is marked.
    std::fs::write(w.root.join(".zshrc"), "").unwrap();
    let mut n = 0;
    for follow in [true, false] {
        w.core.settings.set("sftp.follow_terminal", shellglow_policy::Value::Bool(follow)).unwrap();
        if !follow {
            // As people have Fish mark where its prompt starts, for tools that go from one to the next. It says nothing
            // of its questions.
            let marks = "function marks --on-event fish_prompt; printf '\\e]133;A\\a'; end\n";
            std::fs::create_dir_all(w.root.join("fish")).unwrap();
            std::fs::write(w.root.join("fish/config.fish"), marks).unwrap();
        }
        for mut p in every_shell(&root) {
            let mut asks = match p.label.as_str() {
                "Command Prompt" => vec![(r"..\ask.bat", "ana\r")],
                "PowerShell 7" | "PowerShell" => {
                    vec![(r#"[Console]::Write('Name> '); echo ok >"$([Console]::ReadLine()).txt""#, "ana\r")]
                }
                "Fish" => vec![
                    ("read a; echo ok >$a.txt", "ana\r"),
                    ("read -P 'Name> ' a; echo ok >$a.txt", "kim\r"),
                ],
                "Git Bash" | "Bash" => vec![(ASKS, "ana\r"), (ASKS_KEY, "k"), (ASKS_HIDDEN, "s")],
                "Zsh" => vec![
                    (ASKS, "ana\r"),
                    ("read -k 1 '?Name> ' a; echo ok >$a.txt", "k"),
                    ("read -s -k 1 '?Name> ' a; echo ok >$a.txt", "s"),
                ],
                "sh" | "dash" | "ash" | "ksh" | "ksh93" | "mksh" | "yash" => vec![(ASKS, "ana\r")],
                other => panic!("no question for {other}"),
            };
            // A program that asks. Git Bash would make a path of the `/c`.
            let program = if cfg!(windows) && p.label != "Git Bash" { r"cmd /c ..\ask.bat" } else { &sh };
            asks.push((program, "eva\r"));
            n += 1;
            // What Windows allows in a name, and what each shell would otherwise run, expand or end its quotes at.
            let folder = format!("{root}/{n} é 日本 $(id) `x` & ; 'q' “q” [1] {{c,d}} ~");
            // Where anyone may make one, a link to a folder.
            #[cfg(unix)]
            {
                std::fs::create_dir(format!("{root}/{n}")).unwrap();
                std::os::unix::fs::symlink(format!("{root}/{n}"), &folder).unwrap();
            }
            #[cfg(not(unix))]
            std::fs::create_dir(&folder).unwrap();
            p.folder = Some(root.clone());
            let marks_pastes = ["Bash", "Git Bash", "Zsh", "Fish"].contains(&p.label.as_str());
            let s = w.core.open_program(p.clone(), (160, 30)).unwrap();
            if !marks_pastes && follow {
                // As a program leaves it that asked for pastes to be marked, and was cut off. The shell never does.
                s.feed(b"\x1b[?2004h");
            }
            // Below Windows' list of drives the file pane writes a path with a `/` before it.
            let folder = if cfg!(windows) && follow { format!("/{folder}") } else { folder };
            first_prompt(&s, &p.label).await;
            goes_to(&w, &s, w.core.local_files(), &folder, &asks).await;
            w.core.close_session(&s.id);
        }
    }
    assert!(n > 0, "this computer has a shell");
}

/// A folder that the shell may not enter: it says so itself and stays where it is, and the terminal goes on.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_shell_that_may_not_enter_a_folder_stays_where_it_is() {
    use shellglow_core::session::cd::{How, Outcome};
    use std::os::unix::fs::PermissionsExt;
    let w = world().await;
    let root = w.root.to_string_lossy().into_owned();
    let shut = format!("{root}/shut");
    std::fs::create_dir(&shut).unwrap();
    // It may still be listed, so it is taken away with the rest.
    std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o600)).unwrap();
    if std::fs::metadata(format!("{shut}/.")).is_ok() {
        println!("skipped: this account may enter every folder");
        return;
    }
    std::fs::write(w.root.join(".zshrc"), "").unwrap();
    let mut n = 0;
    for mut p in every_shell(&root) {
        // PowerShell says that it is there, and then can do nothing in it.
        if p.label == "PowerShell" {
            continue;
        }
        n += 1;
        p.folder = Some(root.clone());
        let s = w.core.open_program(p, (160, 30)).unwrap();
        let mut before = String::new();
        until_so(&s, "it rests at a prompt", async || {
            before = s.with(|t| t.all_text());
            let r = w.core.change_folder(&s.id, w.core.local_files(), &shut, How::Run).await;
            r.unwrap() == Outcome::Done
        })
        .await;
        prompt_after(&s, &before).await;
        assert!(s.send(format!("echo ok >{n}.txt\r").into_bytes()));
        until_so(&s, "it is where it was", async || w.root.join(format!("{n}.txt")).exists()).await;
        w.core.close_session(&s.id);
    }
    assert!(n > 0, "this computer has a shell");
}

/// Where a shell marks its prompts (OSC 133), a further line of a command is known by that, though it shows the same
/// there. The prompt stays one when the window gets another size, and beside a right prompt.
#[tokio::test(flavor = "multi_thread")]
async fn a_shell_s_marks_tell_its_prompt_from_a_further_line_of_a_command() {
    use shellglow_core::assist::screen::QUIET;
    use shellglow_core::session::cd::{How, Outcome};
    let w = world().await;
    let root = w.root.to_string_lossy().replace('\\', "/");
    std::fs::create_dir(w.root.join("powershell")).unwrap();
    let profile =
        "function prompt { \"`e]133;A`a$ `e]133;B`a\" }\nSet-PSReadLineOption -ContinuationPrompt '$ '\n";
    std::fs::write(w.root.join("powershell/profile.ps1"), profile).unwrap();
    let mut n = 0;
    // The third leaves it unmarked. The last marks where a prompt starts, but not where it ends.
    for (further, end) in [("A;k=s", "B"), ("P;k=s", "B"), ("", "B"), ("A;k=s", "")] {
        let prompts = |open: &str, close: &str| {
            let mark = |mark: &str| match mark {
                "" => String::new(),
                _ => format!(r"{open}\e]133;{mark}\a{close}"),
            };
            let marked = |start: &str, text: &str| match start {
                "" => text.to_string(),
                _ => format!("{}{text}{}", mark(start), mark(end)),
            };
            let [one, more, right] =
                [("A", "$ "), (further, "$ "), ("P;k=r", "web>")].map(|(m, t)| marked(m, t));
            // Ghostty's script marks the second line of the first prompt like that too.
            let one = if further == "P;k=s" { format!(r"{}one\n{more}", mark("A")) } else { one };
            format!("PS1=$'{one}'\nPS2=$'{more}'\nRPS1=$'{right}'\nRPS2=$'{right}'\n")
        };
        std::fs::write(w.root.join(".bash_profile"), prompts(r"\[", r"\]")).unwrap();
        std::fs::write(w.root.join(".zshrc"), prompts("%{", "%}")).unwrap();
        for mut p in every_shell(&root) {
            match &*p.label {
                "Bash" | "Git Bash" | "Zsh" | "Command Prompt" => {}
                // On Windows its start file has a place of its own.
                "PowerShell" if cfg!(unix) && further.is_empty() => {}
                _ => continue,
            }
            // Command Prompt's own.
            p.env.push(("PROMPT".into(), r"$E]133;A$E\$P$G$E]133;B$E\".into()));
            n += 1;
            let folder = format!("{root}/{n}");
            std::fs::create_dir(&folder).unwrap();
            p.folder = Some(root.clone());
            let ahead = further.is_empty() && p.label != "Command Prompt";
            let s = w.core.open_program(p.clone(), (160, 30)).unwrap();
            first_prompt(&s, &p.label).await;
            if ahead {
                // A command is begun and sent before the prompt it is typed at is shown: another one still runs.
                assert!(s.send(b"sleep 1\r(\r".to_vec()));
                let begun = || s.with(|t| t.all_text().contains("$ ("));
                let at_line = || s.with(|t| t.input_area().is_some_and(|a| a.before == "$ "));
                let goes_on = || begun() && at_line() && s.quiet_for() > QUIET;
                for (cols, rows) in [(160, 30), (140, 25)] {
                    s.resize(cols, rows);
                    until_so(&s, "the rest of the command is asked for", async || goes_on()).await;
                    let left = w.core.change_folder(&s.id, w.core.local_files(), &root, How::Run).await;
                    assert!(matches!(left, Ok(Outcome::Waits { .. })), "{} {cols}: {left:?}", s.title());
                }
                let before = s.with(|t| t.all_text());
                assert!(s.send(vec![3]));
                prompt_after(&s, &before).await;
            }
            // The screen has the new size at once, and the shell shows its prompt for it a moment later.
            s.resize(120, 20);
            let mut before = String::new();
            until_so(&s, "it is at its prompt in the new size", async || {
                before = s.with(|t| t.all_text());
                let here = w.core.change_folder(&s.id, w.core.local_files(), &root, How::Run).await;
                here.unwrap() == Outcome::Done
            })
            .await;
            prompt_after(&s, &before).await;
            goes_to(&w, &s, w.core.local_files(), &folder, &[]).await;
            w.core.close_session(&s.id);
        }
    }
    assert!(n > 0, "this computer has one of them");
}

/// Where a shell marks nothing, a further line of a command is known by what its prompt says is open, whatever stands
/// before that, by the backslash that the line above ends in, or by the last row of a prompt of several without the
/// others above it. By that backslash also where both prompts are marked alike. So is a command that the shell put on
/// the line itself, for the person to look at.
#[tokio::test(flavor = "multi_thread")]
async fn a_further_line_of_a_command_is_known_without_a_mark() {
    use shellglow_core::session::cd::{How, Outcome, Wait};
    let w = world().await;
    let root = w.root.to_string_lossy().replace('\\', "/");
    let folders = ["my logs", "my files"].map(|name| format!("{root}/{name}"));
    for folder in &folders {
        std::fs::create_dir(folder).unwrap();
    }
    // As long as it has to be for Zsh to put a right prompt of three letters one blank behind it, at 160 columns.
    let long = format!("echo {}\\", "x".repeat(147));
    // Without one of its own, yash has a start file that sets its prompts.
    for file in [".zshrc", ".yashrc"] {
        std::fs::write(w.root.join(file), "").unwrap();
    }
    std::fs::write(w.root.join(".inputrc"), "set show-mode-in-prompt on\n").unwrap();
    let mut n = 0;
    for mut p in every_shell(&root) {
        // How further lines are asked for, and a command that has one.
        let own = ("PS2='web> '", "echo \\");
        let alike = r#"PS1="$(printf '\033]133;A\007web> \033]133;B\007')"; PS2=$PS1"#;
        let alike = (alike, "echo \\");
        let two_rows = r#"PS1="$(printf 'web\n\342\224\224> ')"; PS2="$(printf '\342\224\224> ')""#;
        let two_rows = format!("bind 'set show-mode-in-prompt off'; {two_rows}");
        let begun = match &*p.label {
            "Zsh" => {
                let right = ("RPS1=web PS2='web> '", "echo \\");
                let near = ("PS1='$ ' RPS1=web PS2='web> '", &*long);
                let alike = (r"PS1=$'%{\e]133;A\a%}web> %{\e]133;B\a%}'; PS2=$PS1", "echo \\");
                vec![
                    ("setopt hist_verify; : #", "!!"),
                    ("PS2='web %_> '", "echo 'a"),
                    ("PS3='web ?# '", "select a in b; do :; done"),
                    own,
                    right,
                    near,
                    alike,
                ]
            }
            "Bash" | "Git Bash" => {
                let arrow = (r#"PS1="$(printf 'web\n| => ')"; PS2='| => '"#, "echo 'a");
                let verify = ("shopt -s histverify; : #", "!!");
                vec![verify, (":", "echo 'a"), (&*two_rows, "echo 'a"), arrow, own, alike]
            }
            "ksh" | "ksh93" => vec![own, alike],
            "sh" | "dash" | "ash" | "mksh" | "yash" => vec![own],
            _ => continue,
        };
        n += 1;
        p.folder = Some(root.clone());
        let s = w.core.open_program(p, (160, 30)).unwrap();
        let shown = || s.with(|t| t.all_text());
        let change =
            async |to: &str, how| w.core.change_folder(&s.id, w.core.local_files(), to, how).await.unwrap();
        let sends = async |keys: &str| {
            let before = shown();
            assert!(s.send(keys.as_bytes().to_vec()));
            prompt_after(&s, &before).await;
        };
        prompt_after(&s, "").await;
        for (set, command) in begun {
            sends(&format!("{set}\r")).await;
            sends(&format!("{command}\r")).await;
            for how in [How::Run, How::Type] {
                let mut r = Outcome::Done;
                // Some shells color what was typed a little later.
                until_so(&s, "it rests", async || {
                    r = change(&folders[0], how).await;
                    !matches!(r, Outcome::Waits { why: Wait::Busy, .. })
                })
                .await;
                let left = matches!(r, Outcome::Waits { why: Wait::Unsure { looks: false }, .. });
                assert!(left, "{}: {command}: {r:?}", s.title());
            }
            sends("\x03").await;
            // A prompt that comes right after the `^C` isn't known as one.
            sends("\r").await;
            // The line for the first folder has a backslash too, and that is right above for the second.
            for folder in &folders {
                let mut before = String::new();
                until_so(&s, "it goes there from its prompt", async || {
                    before = shown();
                    change(folder, How::Run).await == Outcome::Done
                })
                .await;
                prompt_after(&s, &before).await;
            }
            sends("echo ok >made.txt\r").await;
            let made = std::path::PathBuf::from(join(&folders[1], "made.txt"));
            until_so(&s, "what comes next runs in the second", async || made.exists()).await;
            std::fs::remove_file(made).unwrap();
        }
        w.core.close_session(&s.id);
    }
    assert!(n > 0, "this computer has one of them");
}

/// Where nothing tells that a command goes on, the line becomes a part of it. The folder's name is text there too, also
/// in a quote that is still open, though not in every command: one may calculate with what it gets, or run it.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_s_name_is_text_also_in_a_command_that_goes_on() {
    use shellglow_core::session::cd::{How, Outcome};
    use shellglow_core::terminal::ShellMark;
    let w = world().await;
    let root = w.root.to_string_lossy().replace('\\', "/");
    for file in [".zshrc", ".yashrc"] {
        std::fs::write(w.root.join(file), "").unwrap();
    }
    // Folders, the commands that are begun before the shell is to go there, and what ends those.
    let signs = "$(mkdir${IFS}a) '; mkdir b; ' mkdir c `mkdir d` (mkdir e) #";
    let kin = [
        ("x mkdir a", "msg='a", "'"),
        (signs, "msg='a", "'"),
        (signs, "msg=\"a", "\""),
        (signs, ": `:", "`"),
        // These run what they get, and only some shells can write a name so that it stays one there.
        (signs, "env \"A=a", "\" true"),
        (signs, "sh -c \": a", "\""),
    ];
    let signs = "$(mkdir a) '; mkdir b; ' (mkdir c) #";
    let powershell = [(signs, "echo 'a", "'"), (signs, "echo \"a", "\"")];
    let mut n = 0;
    for mut p in every_shell(&root) {
        // How further lines are asked for just like the first one.
        let (alike, begun) = match &*p.label {
            "Bash" | "Git Bash" | "Zsh" | "ksh" | "ksh93" => ("PS2='$ '", &kin[..]),
            "sh" | "dash" | "ash" | "mksh" | "yash" => ("PS2='$ '", &kin[..4]),
            // Somebody's own prompt counts there only where it is marked.
            "PowerShell 7" | "PowerShell" => (
                "$p = \"{0}]133;A{1}web> {0}]133;B{1}\" -f [char]27, [char]7; function prompt { $p }; \
                 Set-PSReadLineOption -ContinuationPrompt $p",
                &powershell[..],
            ),
            _ => continue,
        };
        n += 1;
        let from = w.root.join(n.to_string());
        for (name, ..) in begun {
            std::fs::create_dir_all(from.join(name)).unwrap();
        }
        let there = || std::fs::read_dir(&from).unwrap().count();
        let before = there();
        p.folder = Some(format!("{root}/{n}"));
        let s = w.core.open_program(p.clone(), (160, 30)).unwrap();
        let sends = async |keys: &str| {
            let before = s.with(|t| t.all_text());
            assert!(s.send(keys.as_bytes().to_vec()));
            prompt_after(&s, &before).await;
        };
        first_prompt(&s, &p.label).await;
        // Zsh marks its prompts by itself from version 5.10 on, so there the line isn't typed.
        if s.with(|t| *t.shell_mark() != ShellMark::None) {
            w.core.close_session(&s.id);
            continue;
        }
        sends(&format!("{alike}\r")).await;
        for (name, begin, end) in begun {
            let to = format!("{root}/{n}/{name}");
            sends(&format!("{begin}\r")).await;
            let mut before = String::new();
            until_so(&s, "the line is typed", async || {
                before = s.with(|t| t.all_text());
                let r = w.core.change_folder(&s.id, w.core.local_files(), &to, How::Run).await;
                r.unwrap() == Outcome::Done
            })
            .await;
            prompt_after(&s, &before).await;
            // The person goes on with their command.
            sends(&format!("{end}\r")).await;
        }
        assert!(s.send(b"echo ok >after\r".to_vec()));
        until_so(&s, "it is where it was", async || from.join("after").exists()).await;
        assert_eq!(there(), before + 1, "{}: {}", s.title(), s.with(|t| t.all_text()));
        w.core.close_session(&s.id);
    }
    assert!(n > 0, "this computer has one of them");
}

/// A macro that ended a program before it changed folder does both when it is played: what comes after the key that
/// ends a program isn't lost.
#[tokio::test(flavor = "multi_thread")]
async fn a_macro_ends_a_program_and_then_changes_folder() {
    use shellglow_core::assist::screen::QUIET;
    use shellglow_core::session::cd::{How, Outcome};
    // Nothing says where another process is there.
    if cfg!(target_os = "macos") {
        return;
    }
    let w = world().await;
    let root = w.root.to_string_lossy().replace('\\', "/");
    std::fs::write(w.root.join(".zshrc"), "").unwrap();
    let real = |f: &str| std::fs::canonicalize(f).unwrap();
    let mut n = 0;
    for mut p in every_shell(&root) {
        let reads = match p.label.as_str() {
            "Command Prompt" => "set /p \"a=Reads:\"",
            "PowerShell 7" | "PowerShell" => "Read-Host Reads",
            "Git Bash" | "Bash" | "Zsh" | "Fish" => "printf Reads:; cat",
            // The others show their prompt right after the `^C`, on the same line.
            _ => continue,
        };
        n += 1;
        let folder = format!("{root}/{n}");
        std::fs::create_dir(&folder).unwrap();
        p.folder = Some(root.clone());
        let s = w.core.open_program(p.clone(), (160, 30)).unwrap();
        let shown = || s.with(|t| t.all_text());
        let there = async |to: &str| w.core.session_folder(&s.id).await.is_some_and(|f| real(&f) == real(to));
        let goes = async |to: &str| {
            let mut before = String::new();
            until_so(&s, "it rests at a prompt", async || {
                before = shown();
                let r = w.core.change_folder(&s.id, w.core.local_files(), to, How::Run).await;
                r.unwrap() == Outcome::Done
            })
            .await;
            prompt_after(&s, &before).await;
            until_so(&s, "it goes there", async || there(to).await).await;
        };
        let runs = async || {
            assert!(s.send(format!("{reads}\r").into_bytes()));
            let waits = || s.with(|t| t.cursor_text() == "Reads:") && s.quiet_for() > QUIET;
            until_so(&s, "it reads", async || waits()).await;
        };
        first_prompt(&s, &p.label).await;
        goes(&root).await;
        runs().await;
        w.core.record_macro(&s.id, true).unwrap();
        let before = shown();
        assert!(s.send(vec![3]));
        prompt_after(&s, &before).await;
        goes(&folder).await;
        let made = w.core.record_macro(&s.id, false).unwrap().unwrap();
        goes(&root).await;
        runs().await;
        w.core.play_macro(&w.core.store.put(&made).unwrap(), &s.id).await.unwrap();
        until_so(&s, "the macro takes it there", async || there(&folder).await).await;
        w.core.close_session(&s.id);
    }
    assert!(n > 0, "this computer has a shell");
}

/// A macro keeps a line that takes several rows as it was typed.
#[tokio::test(flavor = "multi_thread")]
async fn a_macro_keeps_a_line_that_goes_on_in_further_rows() {
    let w = world().await;
    let root = w.root.to_string_lossy().replace('\\', "/");
    std::fs::write(w.root.join(".zshrc"), "").unwrap();
    let mut n = 0;
    for mut p in every_shell(&root) {
        // It shows only a part of such a line.
        if p.label == "mksh" {
            continue;
        }
        n += 1;
        p.folder = Some(root.clone());
        let s = w.core.open_program(p.clone(), (100, 30)).unwrap();
        first_prompt(&s, &p.label).await;
        // Its first row ends in a blank, where Fish breaks a line itself, and the last one ends in the middle.
        let first = 99 - s.with(|t| t.input_area().unwrap_or_default().col);
        let line = format!("{} {}", "x".repeat(first.max(1)), "y".repeat(150));
        w.core.record_macro(&s.id, true).unwrap();
        assert!(line.as_bytes().chunks(8).all(|keys| s.send(keys.to_vec())));
        until_so(&s, "it is shown", async || s.with(|t| t.cursor_line().before.ends_with(&line))).await;
        assert!(s.send(b"\r".to_vec()));
        let made = w.core.record_macro(&s.id, false).unwrap().unwrap();
        // On a slow computer there is a pause before the Enter.
        let typed = made.steps.iter().filter_map(|step| match step {
            MacroStep::Type { text } => Some(text.as_str()),
            _ => None,
        });
        assert_eq!(typed.collect::<String>(), format!("{line}\r"), "{}", s.title());
        w.core.close_session(&s.id);
    }
    assert!(n > 0, "this computer has a shell");
}

/// With vi's keys a line editor may wait for commands of its own, and nothing shows it: the shell stays where it is
/// then, and nothing else happens.
#[tokio::test(flavor = "multi_thread")]
async fn a_line_editor_that_waits_for_its_own_commands_makes_nothing_of_a_folder_s_name() {
    use shellglow_core::session::cd::{How, Outcome};
    let w = world().await;
    let root = w.root.to_string_lossy().replace('\\', "/");
    for file in [".shrc", ".yashrc"] {
        std::fs::write(w.root.join(file), "set -o vi\n").unwrap();
    }
    // It leaves pastes unmarked, as Zsh takes a marked one for text all the same.
    std::fs::write(w.root.join(".zshrc"), "bindkey -v\nunset zle_bracketed_paste\n").unwrap();
    let mut n = 0;
    // Bash has them marked from version 5.1 on.
    for marks in ["on", "off"] {
        let inputrc = format!("set editing-mode vi\nset enable-bracketed-paste {marks}\n");
        std::fs::write(w.root.join(".inputrc"), inputrc).unwrap();
        for mut p in every_shell(&root) {
            let bash = matches!(&*p.label, "Bash" | "Git Bash");
            if !(bash || marks == "off" && matches!(&*p.label, "Zsh" | "ksh" | "mksh" | "yash")) {
                continue;
            }
            n += 1;
            let from = w.root.join(n.to_string());
            p.folder = Some(format!("{root}/{n}"));
            std::fs::create_dir(&from).unwrap();
            let s = w.core.open_program(p, (160, 30)).unwrap();
            prompt_after(&s, "").await;
            for (folder, after) in [("x; mkdir made; '", "after"), ("old", "later")] {
                let to = format!("{root}/{n}/{folder}");
                std::fs::create_dir(&to).unwrap();
                // An older command that names it.
                let before = s.with(|t| t.all_text());
                assert!(s.send(format!(": \"{to}\"\r").into_bytes()));
                prompt_after(&s, &before).await;
                // The Enter ends a search, which leaves the editor waiting for a command, not the line.
                assert!(s.send(b"\x1b/nothing\r".to_vec()));
                until_so(&s, "the line is typed", async || {
                    w.core.change_folder(&s.id, w.core.local_files(), &to, How::Run).await.unwrap()
                        == Outcome::Done
                })
                .await;
                // The next line, whichever the editor waits for now: its command before text is `i`. Zsh drops the key
                // that comes right after an Escape.
                let before = s.with(|t| t.all_text());
                assert!(s.send(format!("\x1bximkdir {after}\r").into_bytes()));
                until_so(&s, "it is where it was", async || from.join(after).exists()).await;
                prompt_after(&s, &before).await;
            }
            assert!(!from.join("made").exists(), "{}", s.title());
            w.core.close_session(&s.id);
        }
    }
    assert!(n > 0 || cfg!(windows), "this computer has Bash");
}

/// Only a folder of the terminal's own files is typed there, as a paste where that is asked for.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_is_typed_only_into_the_terminal_whose_files_it_is_one_of() {
    use shellglow_core::assist::screen::QUIET;
    use shellglow_core::session::cd::{How, Outcome, Refused, Wait};
    let w = world().await;
    trusting(&w.core);
    let here = w.root.to_string_lossy().replace('\\', "/");
    std::fs::create_dir(w.root.join("srv/made")).unwrap();
    let s = open(&w).await;
    let files = w.core.session_files(&s.id).await.unwrap();
    let mut echo = s.watch_output();
    s.feed(b"\x1b[?2004h$ ");
    until("it rests", || s.quiet_for() > QUIET).await;
    for how in [How::Run, How::Type] {
        let r = w.core.change_folder(&s.id, w.core.local_files(), &here, how).await.unwrap();
        assert_eq!(r, Outcome::Refused(Refused::Elsewhere));
    }
    let (link, _end) = shellglow_core::session::link();
    let telnet = w.core.open_link_as("switch", link, (80, 24), Protocol::Telnet);
    let r = w.core.change_folder(&telnet.id, files.clone(), "/", How::Type).await.unwrap();
    assert_eq!(r, Outcome::Refused(Refused::Elsewhere));
    // This server doesn't say what reads in the terminal, so nothing runs by itself.
    let r = w.core.change_folder(&s.id, files.clone(), "/", How::Run).await.unwrap();
    assert!(matches!(r, Outcome::Waits { why: Wait::Unsure { looks: true }, .. }), "{r:?}");
    // The server says where a path leads that goes up or starts in the person's home folder.
    for (path, folder) in [("/", "/"), ("made", "/made"), ("/made/../made", "/made")] {
        let r = w.core.change_folder(&s.id, files.clone(), path, How::Type).await.unwrap();
        assert_eq!(r, Outcome::Done, "{path}");
        assert!(s.send(vec![3]));
        let (typed, mut text) = (format!("\x1b[200~cd '{folder}'\x1b[201~\x03"), String::new());
        while text.len() < typed.len() {
            let more = tokio::time::timeout(Duration::from_secs(20), echo.recv()).await;
            text.push_str(&more.expect("the server sends back what it gets").unwrap());
        }
        assert_eq!(text, typed);
        until("it is shown", || s.with(|t| t.cursor_text().contains(folder))).await;
        s.feed(b"\r\n$ ");
        until("it rests", || s.quiet_for() > QUIET).await;
    }
}

/// The real OpenSSH server of the `openssh` CI job, as in `recorded.rs`: skipped where none is named.
#[tokio::test(flavor = "multi_thread")]
async fn against_a_real_openssh_server_a_terminal_changes_folder_for_the_person() {
    use shellglow_core::session::cd::{How, Outcome};
    let var = |k: &str| std::env::var(format!("SHELLGLOW_TEST_SSH_{k}")).ok().filter(|v| !v.is_empty());
    let (Some(address), Some(port), Some(user), Some(password)) =
        (var("HOST"), var("PORT"), var("USER"), var("PASSWORD"))
    else {
        assert!(
            var("REQUIRED").is_none(),
            "the openssh job must set SHELLGLOW_TEST_SSH_HOST, _PORT, _USER and _PASSWORD"
        );
        return;
    };
    let w = world().await;
    trusting(&w.core);
    let mut h = w.core.host(&w.host).unwrap();
    h.address = address;
    h.options.port = Some(port.parse().unwrap());
    h.options.username = Some(user);
    h.options.password = Some(w.core.keep_secret("openssh", Secret::new(password)).await.unwrap());
    w.core.save_host(h).unwrap();
    let s = open(&w).await;
    let files = w.core.session_files(&s.id).await.unwrap();
    let name = format!("cd-{}", shellglow_core::model::new_id());
    let home = join(&files.home().await.unwrap(), &name);
    let folder = join(&home, "é 日本 $(id) `x` & ; 'q' \"q\" \\ * ? < > | ! %41 [1] {c,d} ~");
    files.mkdir(&home).await.unwrap();
    files.mkdir(&folder).await.unwrap();
    // A path that goes up after a link leads where the link does, though a shell would go by its text. And one may
    // start in the person's home folder.
    for made in ["a", "a/b", "a/c", "c"] {
        files.mkdir(&join(&home, made)).await.unwrap();
    }
    prompt_after(&s, "").await;
    assert!(s.send(format!("ln -s a/b {home}/l\r").into_bytes()));
    until_so(&s, "the link is there", async || files.stat(&join(&home, "l")).await.is_ok()).await;
    for (path, leads) in [(join(&home, "l/../c"), "a/c"), (join(&name, "a"), "a")] {
        let mut before = String::new();
        until_so(&s, "it rests at a prompt", async || {
            before = s.with(|t| t.all_text());
            w.core.change_folder(&s.id, files.clone(), &path, How::Run).await.unwrap() == Outcome::Done
        })
        .await;
        prompt_after(&s, &before).await;
        assert!(s.send(b"echo ok >there.txt\r".to_vec()));
        let there = join(&join(&home, leads), "there.txt");
        until_so(&s, "it is there", async || files.stat(&there).await.is_ok()).await;
    }
    // Of its name `/proc` has a line that reads like the shell's, and it has its terminal set as a line editor does.
    let named = r#"printf "\n$PPID (sh" >/proc/$$/comm; stty -icanon -echo -iexten"#;
    let named = format!("sh -c '{named}; {ASKS}; stty sane'");
    let started = format!("sh -c '{ASKS}'");
    let asks =
        [(ASKS, "ana\r"), (ASKS_KEY, "k"), (ASKS_HIDDEN, "s"), (&*started, "eva\r"), (&*named, "kim\r")];
    goes_to(&w, &s, files.clone(), &folder, &asks).await;
    files.remove(&home, true).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_here_is_compared_with_one_on_a_server() {
    use shellglow_core::tools::{Cancel, run};
    let w = world().await;
    trusting(&w.core);
    let there = w.core.files(&w.host).await.unwrap();
    let here = w.core.local_files();
    let home = there.home().await.unwrap();
    let far = shellglow_core::fs::join(&home, "hello.txt");
    let local = w.root.join("mine.txt");
    std::fs::write(&local, "hello there").unwrap();
    let near = local.to_string_lossy().replace('\\', "/");
    assert_eq!(run::compare_files((&*here, &near), (&*there, &far)).await.unwrap(), "=\n");
    std::fs::write(&local, "hello you").unwrap();
    let text = run::compare_files((&*here, &near), (&*there, &far)).await.unwrap();
    assert!(text.contains("-hello you") && text.contains("+hello there"), "{text}");
    let folder = w.root.join("srv").to_string_lossy().replace('\\', "/");
    let cancel = Cancel::new();
    let same = run::compare_folders((&*here, &folder), (&*there, &home), &cancel).await.unwrap();
    assert_eq!(same, "=\n");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_typed_sign_in_is_kept_when_asked_and_reused_on_reconnect() {
    let w = world().await;
    trusting(&w.core);
    let mut h = w.core.host(&w.host).unwrap();
    h.options.password = None;
    w.core.save_host(h).unwrap();
    let from = w.core.basis(&w.core.host(&w.host).unwrap());
    let s = w.core.open_host(&w.host, (80, 24)).unwrap();
    let q = sign_in_question(&w.core).await;
    w.core.answer(q.id, Answer::Text(vec![Secret::new("ana"), Secret::new(PASSWORD)]));
    until("ready", || s.state() == State::Ready).await;
    // Not asked to keep it: nothing is kept, but this tab can connect again by itself.
    assert!(w.core.host(&w.host).unwrap().options.password.is_none());
    let c = s.ssh.lock().unwrap().clone().unwrap();
    c.close().await;
    until("lost", || s.state() != State::Ready).await;
    let _ = w.core.reconnect(&s.id);
    until("ready again", || s.state() == State::Ready).await;
    assert!(w.core.questions().is_empty());
    // Kept on request, in the vault only.
    w.core.keep_sign_in(&s.id, &from, "ana".into(), Secret::new(PASSWORD)).await.unwrap();
    let kept = w.core.host(&w.host).unwrap().options;
    assert!(matches!(kept.password, Some(shellglow_core::secret::SecretRef::Vault(_))));
    assert!(!serde_json::to_string(&kept).unwrap().contains(PASSWORD));
    // Locking forgets what was typed.
    w.core.forget_typed();
    assert!(s.typed.lock().unwrap().is_none());
}

/// A host without the system found once connected, which is noted on its own (#179) whenever the probe ends.
fn but_os(h: Host) -> Host {
    Host { os: String::new(), ..h }
}

/// A connected session whose host has no password saved, as one that asked for it, and what it started from.
async fn signed_in(w: &World) -> (Arc<Live>, shellglow_core::hosts::Basis) {
    trusting(&w.core);
    let mut h = w.core.host(&w.host).unwrap();
    h.options.password = None;
    w.core.save_host(h).unwrap();
    let from = w.core.basis(&w.core.host(&w.host).unwrap());
    let s = w.core.open_host(&w.host, (80, 24)).unwrap();
    let q = sign_in_question(&w.core).await;
    w.core.answer(q.id, Answer::Text(vec![Secret::new("ana"), Secret::new(PASSWORD)]));
    until("ready", || s.state() == State::Ready).await;
    (s, from)
}

/// The person edits the host while the sign-in it asked to keep is still being kept (#180): it was read in one step
/// and written whole in another, so what was saved between was lost.
#[tokio::test(flavor = "multi_thread")]
async fn a_sign_in_kept_late_keeps_what_was_edited_meanwhile() {
    let w = world().await;
    let (s, from) = signed_in(&w).await;
    let group = w.core.save_group(Group { name: "web".into(), ..Group::default() }).unwrap();
    // Everything that doesn't change where it goes or how it signs in, in two edits one after the other.
    let mut h = w.core.host(&w.host).unwrap();
    h.label = "renamed".into();
    h.group = Some(group.clone());
    h.color = "teal".into();
    h.options.term = Some("vt100".into());
    h.options.keepalive_secs = Some(15);
    w.core.save_host(h).unwrap();
    let mut h = w.core.host(&w.host).unwrap();
    h.extra.insert("note".into(), "second edit".into());
    w.core.save_host(h).unwrap();
    let edited = w.core.host(&w.host).unwrap();
    w.core.keep_sign_in(&s.id, &from, "ana".into(), Secret::new(PASSWORD)).await.unwrap();
    let now = w.core.host(&w.host).unwrap();
    assert!(matches!(now.options.password, Some(shellglow_core::secret::SecretRef::Vault(_))));
    assert_eq!(now.options.username.as_deref(), Some("ana"));
    // Everything else as the person left it.
    let mut expected = edited;
    expected.options.username.clone_from(&now.options.username);
    expected.options.password.clone_from(&now.options.password);
    assert_eq!(but_os(now), but_os(expected));
}

/// Edited meanwhile to reach another server, or to sign in another way: what was typed for the first isn't given
/// to it, and what the person saved stays as they saved it.
#[tokio::test(flavor = "multi_thread")]
async fn a_sign_in_isn_t_kept_for_a_host_edited_meanwhile_to_go_elsewhere() {
    let w = world().await;
    let (s, _) = signed_in(&w).await;
    type Change = fn(&mut Host);
    let changes: [(&str, Change); 6] = [
        ("address", |h| h.address = "localhost".into()),
        ("port", |h| h.options.port = h.options.port.map(|p| p + 1)),
        ("user", |h| h.options.username = Some("bea".into())),
        ("password", |h| {
            h.options.password =
                Some(shellglow_core::secret::SecretRef::OnePassword("op://vault/web/password".into()))
        }),
        ("protocol", |h| h.protocol = Protocol::Telnet),
        ("jump host", |h| h.options.jump = Some(vec!["gone-around".into()])),
    ];
    let before = w.core.host(&w.host).unwrap();
    for (what, change) in changes {
        w.core.save_host(before.clone()).unwrap();
        let from = w.core.basis(&w.core.host(&w.host).unwrap());
        let mut h = w.core.host(&w.host).unwrap();
        change(&mut h);
        h.label = format!("edited {what}");
        w.core.store.put(&h).unwrap();
        let edited = w.core.host(&w.host).unwrap();
        let kept = w.core.keep_sign_in(&s.id, &from, "ana".into(), Secret::new(PASSWORD)).await;
        assert!(
            matches!(&kept, Err(Error::Invalid(m)) if m == shellglow_core::engine::CHANGED_WHILE_CONNECTING),
            "{what}: {kept:?}"
        );
        assert_eq!(but_os(w.core.host(&w.host).unwrap()), but_os(edited), "{what}");
    }
}

/// Two sign-ins kept in the other order than they began: the one for the host as it was before is refused, the
/// one for the host as it is now is kept.
#[tokio::test(flavor = "multi_thread")]
async fn sign_ins_kept_out_of_order_leave_the_newest() {
    let w = world().await;
    let (s, first) = signed_in(&w).await;
    let mut h = w.core.host(&w.host).unwrap();
    h.options.username = Some("bea".into());
    w.core.save_host(h).unwrap();
    let second = w.core.basis(&w.core.host(&w.host).unwrap());
    w.core.keep_sign_in(&s.id, &second, "bea".into(), Secret::new("second")).await.unwrap();
    let newest = w.core.host(&w.host).unwrap();
    assert!(w.core.keep_sign_in(&s.id, &first, "ana".into(), Secret::new(PASSWORD)).await.is_err());
    assert_eq!(but_os(w.core.host(&w.host).unwrap()), but_os(newest.clone()));
    assert_eq!(newest.options.username.as_deref(), Some("bea"));
}

/// Removed while its sign-in was being kept: it stays removed.
#[tokio::test(flavor = "multi_thread")]
async fn a_host_removed_while_its_sign_in_is_kept_stays_removed() {
    let w = world().await;
    let (s, from) = signed_in(&w).await;
    w.core.remove_hosts(std::slice::from_ref(&w.host)).unwrap();
    let kept = w.core.keep_sign_in(&s.id, &from, "ana".into(), Secret::new(PASSWORD)).await;
    assert!(matches!(kept, Err(Error::NotFound(_))), "{kept:?}");
    assert!(w.core.store.get::<Host>(&w.host).unwrap().is_none());
    assert!(w.core.hosts().iter().all(|h| h.address != "127.0.0.1"));
}

/// Opening a host notes when, on the host as it is saved: nothing else of it is written, and a later time already
/// saved isn't put back.
#[tokio::test(flavor = "multi_thread")]
async fn opening_a_host_notes_only_when_and_never_earlier() {
    // The system found once connected is noted on its own; it isn't what this is about.
    let apart = |h: Host| Host { os: String::new(), last_used: 0, ..h };
    let w = world().await;
    trusting(&w.core);
    let later = w.core.now() + 3_600;
    let mut h = w.core.host(&w.host).unwrap();
    h.last_used = later;
    h.label = "kept as it is".into();
    w.core.save_host(h).unwrap();
    let saved = w.core.host(&w.host).unwrap();
    let s = w.core.open_host(&w.host, (80, 24)).unwrap();
    let now = w.core.host(&w.host).unwrap();
    assert_eq!(now.last_used, later, "an earlier time wrote over a later one");
    assert_eq!(apart(now), apart(saved.clone()));
    w.core.close_session(&s.id);
    // A time not later than what is saved: only that is written.
    let mut h = w.core.host(&w.host).unwrap();
    h.last_used = 0;
    w.core.save_host(h).unwrap();
    let s = w.core.open_host(&w.host, (80, 24)).unwrap();
    let now = w.core.host(&w.host).unwrap();
    assert!(now.last_used > 0 && now.last_used < later);
    assert_eq!(apart(now), apart(saved));
    w.core.close_session(&s.id);
}

#[tokio::test(flavor = "multi_thread")]
async fn files_are_listed_read_written_and_removed() {
    let w = world().await;
    trusting(&w.core);
    let fs = w.core.files(&w.host).await.unwrap();
    let home = fs.home().await.unwrap();
    let names = |v: Vec<shellglow_core::fs::Entry>| v.into_iter().map(|e| e.name).collect::<Vec<_>>();
    assert!(names(fs.list(&home).await.unwrap()).contains(&"hello.txt".to_string()));
    let at = |n: &str| shellglow_core::fs::join(&home, n);
    assert_eq!(fs.read(&at("hello.txt"), 6, 100).await.unwrap(), b"there");
    let big: Vec<u8> = (0..700_000u32).map(|i| i as u8).collect();
    for (i, part) in big.chunks(256 * 1024).enumerate() {
        fs.write(&at("big.bin"), (i * 256 * 1024) as u64, part).await.unwrap();
    }
    fs.finish(&at("big.bin")).await.unwrap();
    assert_eq!(fs.stat(&at("big.bin")).await.unwrap().size, 700_000);
    let mut back = Vec::new();
    loop {
        let part = fs.read(&at("big.bin"), back.len() as u64, 256 * 1024).await.unwrap();
        if part.is_empty() {
            break;
        }
        back.extend(part);
    }
    assert_eq!(back, big);
    fs.mkdir(&at("d")).await.unwrap();
    fs.rename(&at("big.bin"), &at("d/x.bin")).await.unwrap();
    assert_eq!(fs.stat(&at("d")).await.unwrap().kind, EntryKind::Folder);
    fs.remove(&at("d"), true).await.unwrap();
    assert!(fs.stat(&at("d")).await.is_err());
    assert_eq!(std::fs::read(w.root.join("srv/hello.txt")).unwrap(), b"hello there");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_forward_on_a_network_address_is_refused_and_names_the_setting() {
    let w = world().await;
    trusting(&w.core);
    let rule = Forward {
        label: "db".into(),
        kind: ForwardKind::Dynamic,
        host: w.host.clone(),
        bind_address: "0.0.0.0".into(),
        bind_port: 45_871,
        ..Forward::default()
    };
    let id = w.core.store.put(&rule).unwrap();
    let e = w.core.start_forward(&id).await.unwrap_err();
    // No policy here: the person's own setting keeps forwards on loopback, so it is the one named.
    assert!(e.to_string().contains("Allow forwards reachable from the network"), "{e}");
    assert!(w.core.running_forwards().await.is_empty());
}

/// Counts bytes written over dialed SSH connections so forward probes can tell
/// whether a local listener still dispatches through this test's SSH session.
struct CountingStream {
    inner: AnyStream,
    written: Arc<std::sync::atomic::AtomicU64>,
}

impl tokio::io::AsyncRead for CountingStream {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

impl tokio::io::AsyncWrite for CountingStream {
    fn poll_write(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        let res = std::pin::Pin::new(&mut self.inner).poll_write(cx, buf);
        if let std::task::Poll::Ready(Ok(n)) = res {
            self.written.fetch_add(n as u64, std::sync::atomic::Ordering::SeqCst);
        }
        res
    }
    fn poll_flush(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.inner).poll_flush(cx)
    }
    fn poll_shutdown(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

struct CountingDialer {
    inner: Tcp,
    written: Arc<std::sync::atomic::AtomicU64>,
}

impl Dialer for CountingDialer {
    fn dial<'a>(&'a self, host: &'a str, port: u16) -> BoxFuture<'a, shellglow_core::Result<AnyStream>> {
        let written = self.written.clone();
        Box::pin(async move {
            let inner = self.inner.dial(host, port).await?;
            Ok(Box::new(CountingStream { inner, written }) as AnyStream)
        })
    }
}

/// Returns whether `e` is a local address-in-use bind failure.
fn is_addr_in_use(e: &Error) -> bool {
    matches!(e, Error::Connect(msg) if msg.contains("already in use"))
}

enum PortCloseOutcome {
    /// Confirmed `ErrorKind::ConnectionRefused` — listener is closed.
    Closed,
    /// Listener still accepted connections, and positive evidence showed a foreign
    /// server now owns the port (zero bytes sent over our SSH session, non-empty
    /// foreign protocol banner received).
    TakenByForeign { banner: String },
    /// Listener still accepted connections and triggered traffic on our SSH session.
    StillOwnedByForward { ssh_delta: u64, probe: String },
    /// Listener still accepted connections (or probes timed out) without positive
    /// proof that a foreign server took over the port.
    Unresolved { detail: String },
    /// Unexpected socket error (anything other than `ConnectionRefused`).
    UnexpectedError { kind: std::io::ErrorKind, err: String },
}

/// Verifies within a bounded overall deadline that `127.0.0.1:port` refuses connections.
/// Only `ErrorKind::ConnectionRefused` counts as closed; if connections keep succeeding
/// past the teardown grace window, classifies listener ownership so a leaked forward cannot be masked.
async fn wait_port_closed(port: u16, ssh_written: &std::sync::atomic::AtomicU64) -> PortCloseOutcome {
    use std::io::ErrorKind;
    use std::sync::atomic::Ordering;
    // Windows loopback SYN retry takes ~2 s before delivering WSAECONNREFUSED, so each probe
    // needs a multi-second budget while still staying well below an unbounded OS connect timeout.
    const CLOSE_DEADLINE: Duration = Duration::from_secs(5);
    const PROBE_TIMEOUT: Duration = Duration::from_secs(3);
    const OPEN_GRACE: Duration = Duration::from_millis(500);
    const POLL_INTERVAL: Duration = Duration::from_millis(25);
    const IDENTITY_READ_TIMEOUT: Duration = Duration::from_millis(250);

    let started = tokio::time::Instant::now();
    let deadline = started + CLOSE_DEADLINE;
    let open_deadline = started + OPEN_GRACE;
    tokio::task::yield_now().await;
    loop {
        let now = tokio::time::Instant::now();
        let remaining = deadline.saturating_duration_since(now);
        if remaining.is_zero() {
            break;
        }
        let budget = remaining.min(PROBE_TIMEOUT);
        match tokio::time::timeout(budget, tokio::net::TcpStream::connect(("127.0.0.1", port))).await {
            Ok(Err(e)) if e.kind() == ErrorKind::ConnectionRefused => {
                return PortCloseOutcome::Closed;
            }
            // On Linux, closing a listening socket while a probe sits in its accept queue
            // resets the in-flight connect (ECONNRESET / ECONNABORTED). Never treat that as
            // closed; keep polling so a subsequent probe confirms ConnectionRefused.
            Ok(Err(e)) if matches!(e.kind(), ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted) => {
                if tokio::time::Instant::now() >= open_deadline {
                    return PortCloseOutcome::UnexpectedError { kind: e.kind(), err: e.to_string() };
                }
            }
            Ok(Err(e)) => {
                return PortCloseOutcome::UnexpectedError { kind: e.kind(), err: e.to_string() };
            }
            Ok(Ok(stream)) => {
                drop(stream);
                if tokio::time::Instant::now() >= open_deadline {
                    break;
                }
            }
            Err(_) => {
                return PortCloseOutcome::Unresolved {
                    detail: format!("teardown connect probe timed out after {budget:?}"),
                };
            }
        }
        let sleep_for = open_deadline
            .min(deadline)
            .saturating_duration_since(tokio::time::Instant::now())
            .min(POLL_INTERVAL);
        if sleep_for.is_zero() {
            break;
        }
        tokio::time::sleep(sleep_for).await;
    }

    // Open-grace expired while port kept accepting connections: probe listener ownership
    // within the remaining overall deadline before deciding.
    let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
    let connect_budget = remaining.min(PROBE_TIMEOUT);
    if connect_budget.is_zero() {
        return PortCloseOutcome::Unresolved {
            detail: format!("overall teardown deadline ({CLOSE_DEADLINE:?}) exhausted"),
        };
    }
    let ssh_before = ssh_written.load(Ordering::SeqCst);
    let mut stream =
        match tokio::time::timeout(connect_budget, tokio::net::TcpStream::connect(("127.0.0.1", port))).await
        {
            Ok(Err(e)) if e.kind() == ErrorKind::ConnectionRefused => return PortCloseOutcome::Closed,
            Ok(Err(e)) => {
                return PortCloseOutcome::UnexpectedError { kind: e.kind(), err: e.to_string() };
            }
            Err(_) => {
                return PortCloseOutcome::Unresolved {
                    detail: format!("ownership probe connect timed out after {connect_budget:?}"),
                };
            }
            Ok(Ok(stream)) => stream,
        };
    let mut buf = [0u8; 32];
    let read_res = tokio::time::timeout(IDENTITY_READ_TIMEOUT, stream.read(&mut buf)).await;
    drop(stream);
    tokio::task::yield_now().await;
    let ssh_delta = ssh_written.load(Ordering::SeqCst).saturating_sub(ssh_before);
    let probe_summary = match &read_res {
        Ok(Ok(n)) => format!("read {n} bytes ({:?})", String::from_utf8_lossy(&buf[..*n])),
        Ok(Err(e)) => format!("read err ({:?}: {e})", e.kind()),
        Err(_) => format!("read timed out after {IDENTITY_READ_TIMEOUT:?}"),
    };
    if ssh_delta > 0 {
        return PortCloseOutcome::StillOwnedByForward { ssh_delta, probe: probe_summary };
    }
    if let Ok(Ok(n)) = read_res
        && n > 0
    {
        return PortCloseOutcome::TakenByForeign { banner: String::from_utf8_lossy(&buf[..n]).into_owned() };
    }
    PortCloseOutcome::Unresolved { detail: format!("ssh_delta=0, {probe_summary}") }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_forward_starts_listens_and_stops() {
    use std::sync::atomic::{AtomicU64, Ordering};
    const MAX_ATTEMPTS: usize = 3;
    const ACTIVE_TIMEOUT: Duration = Duration::from_secs(5);
    let ssh_written = Arc::new(AtomicU64::new(0));
    let dialer = Arc::new(CountingDialer { inner: Tcp::default(), written: ssh_written.clone() });
    let w = world_over(Arc::new(SystemClock::new()), Arc::new(EchoShell), dialer).await;
    trusting(&w.core);
    let mut notes = Vec::new();
    for attempt in 1..=MAX_ATTEMPTS {
        let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let rule = Forward {
            kind: ForwardKind::Local,
            host: w.host.clone(),
            bind_port: free,
            target_host: "127.0.0.1".into(),
            target_port: 9,
            ..Forward::default()
        };
        let id = w.core.store.put(&rule).unwrap();
        match w.core.start_forward(&id).await {
            Ok(port) => assert_eq!(port, free),
            Err(e) if is_addr_in_use(&e) && attempt < MAX_ATTEMPTS => {
                notes.push(format!("attempt {attempt} (port {free}): {e}"));
                continue;
            }
            Err(e) => {
                panic!("start_forward failed on attempt {attempt} (port {free}): {e}; prior: {notes:?}");
            }
        }
        // Our test server refuses forwarding: the local end must close, not hang,
        // and the attempt must traverse our SSH session.
        let ssh_before = ssh_written.load(Ordering::SeqCst);
        let mut c = tokio::time::timeout(ACTIVE_TIMEOUT, tokio::net::TcpStream::connect(("127.0.0.1", free)))
            .await
            .unwrap_or_else(|_| panic!("attempt {attempt} (port {free}): active connect timed out"))
            .unwrap_or_else(|e| panic!("attempt {attempt} (port {free}): active connect failed: {e}"));
        let _ = c.write_all(b"x").await;
        let mut b = [0u8; 1];
        let r = tokio::time::timeout(ACTIVE_TIMEOUT, c.read(&mut b)).await.unwrap();
        assert!(matches!(r, Ok(0) | Err(_)), "attempt {attempt} (port {free}): unexpected read {r:?}");
        assert!(
            ssh_written.load(Ordering::SeqCst) > ssh_before,
            "attempt {attempt} (port {free}): active probe did not traverse our SSH session"
        );
        drop(c);

        w.core.stop_forward(&id).await;
        assert!(w.core.running_forwards().await.is_empty());
        match wait_port_closed(free, &ssh_written).await {
            PortCloseOutcome::Closed => return,
            PortCloseOutcome::TakenByForeign { banner } if attempt < MAX_ATTEMPTS => {
                notes.push(format!(
                    "attempt {attempt} (port {free}): port reassigned to foreign listener ({banner:?})"
                ));
            }
            PortCloseOutcome::TakenByForeign { banner } => {
                panic!(
                    "attempt {attempt} (port {free}): port reassigned to foreign listener ({banner:?}) \
                     on final attempt without a confirmed clean teardown; prior: {notes:?}"
                );
            }
            PortCloseOutcome::StillOwnedByForward { ssh_delta, probe } => {
                panic!(
                    "attempt {attempt} (port {free}): forward listener remained active after stop_forward \
                     (ssh_delta={ssh_delta}, {probe}); prior: {notes:?}"
                );
            }
            PortCloseOutcome::Unresolved { detail } => {
                panic!(
                    "attempt {attempt} (port {free}): port remained open after stop_forward with unresolved \
                     listener ownership ({detail}); prior: {notes:?}"
                );
            }
            PortCloseOutcome::UnexpectedError { kind, err } => {
                panic!(
                    "attempt {attempt} (port {free}): unexpected connect error while verifying teardown \
                     (kind={kind:?}, err={err}); prior: {notes:?}"
                );
            }
        }
    }
    panic!("forward port check did not finish cleanly after {MAX_ATTEMPTS} attempts: {notes:?}");
}

/// The host runs this when it connects.
fn runs_at_start(w: &World, snippet: Option<&str>, recorded: Option<&str>) {
    let mut h = w.core.host(&w.host).unwrap();
    h.options.startup_snippet = snippet.map(String::from);
    h.options.startup_macro = recorded.map(String::from);
    h.options.log_output = Some(true);
    w.core.save_host(h).unwrap();
}
/// How often the server printed this: in the log, since on the screen a line typed twice covers itself.
fn printed(w: &World, s: &Live, what: &str) -> usize {
    s.flush_recording();
    let logs = w.core.store.logs().unwrap();
    let text = |path: &str| shellglow_core::logs::plain(&std::fs::read(path).unwrap_or_default());
    logs.iter().map(|l| text(&l.path).matches(what).count()).sum()
}
fn not_run(w: &World) -> Vec<NotRun> {
    let events = w.events.lock().unwrap();
    events
        .iter()
        .filter_map(|e| if let Event::NotRun(_, why) = e { Some(why.clone()) } else { None })
        .collect()
}
fn shown(s: &Live) -> String {
    s.with(|t| t.all_text())
}

#[tokio::test(flavor = "multi_thread")]
async fn the_snippet_run_when_connected_is_filled_in_as_one_run_by_hand() {
    let w = world().await;
    trusting(&w.core);
    let script = "echo '{{host}}' {{user}} {{folder:/tmp}} {{.Names}}\r\n";
    let snippet = Snippet { label: "hello".into(), script: script.into(), ..Snippet::default() };
    let id = w.core.store.put(&snippet).unwrap();
    runs_at_start(&w, Some(&id), None);
    let s = open(&w).await;
    until("typed", || printed(&w, &s, "{{.Names}}") > 0).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let by_hand =
        w.core.snippet_here(&s.id, script, &[("folder".to_string(), "/tmp".to_string())].into()).unwrap();
    let first = by_hand.trim();
    assert!(first.contains("SG_HOST=test") && first.contains("/tmp"), "{first}");
    // Joined again where the terminal wrapped it.
    let flat = |t: &str| t.replace(['\r', '\n'], "");
    assert!(flat(&shown(&s)).contains(&flat(first)), "{}", shown(&s));
    assert_eq!(printed(&w, &s, first), 1, "once for the connection");
    assert!(not_run(&w).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_snippet_that_can_t_run_by_itself_is_never_typed_and_says_why() {
    let w = world().await;
    trusting(&w.core);
    let put = |script: &str| {
        let s = Snippet { label: "restart".into(), script: script.into(), ..Snippet::default() };
        w.core.store.put(&s).unwrap()
    };
    let cases = [
        (
            put("restart {{service}} {{when}} {{folder:/tmp}}"),
            NotRun::Asks { snippet: "restart".into(), variables: vec!["service".into(), "when".into()] },
        ),
        ("removed since".to_string(), NotRun::SnippetGone),
    ];
    for (id, why) in cases {
        runs_at_start(&w, Some(&id), None);
        w.events.lock().unwrap().clear();
        let s = open(&w).await;
        until("the reason", || !not_run(&w).is_empty()).await;
        assert_eq!(not_run(&w), [why]);
        assert_eq!(shown(&s).trim(), "", "nothing is typed");
        w.core.close_session(&s.id);
    }
    // A name that can't safely go into a script is refused as it is by hand.
    let mut h = w.core.host(&w.host).unwrap();
    h.label = "web; reboot".into();
    w.core.save_host(h).unwrap();
    runs_at_start(&w, Some(&put("echo {{host}}")), None);
    w.events.lock().unwrap().clear();
    let s = open(&w).await;
    until("the reason", || !not_run(&w).is_empty()).await;
    assert!(matches!(&not_run(&w)[..], [NotRun::Refused { name, .. }] if name == "restart"));
    assert_eq!(shown(&s).trim(), "");
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_runs_when_connected_where_snippets_and_macros_are_turned_off() {
    let w = world().await;
    trusting(&w.core);
    let snippet = Snippet { label: "hello".into(), script: "echo hello".into(), ..Snippet::default() };
    let id = w.core.store.put(&snippet).unwrap();
    let steps = vec![MacroStep::Type { text: "polo".into() }];
    let m = w.core.store.put(&Macro { label: "greet".into(), steps, ..Macro::default() }).unwrap();
    runs_at_start(&w, Some(&id), Some(&m));
    for key in ["snippets.enabled", "macros.enabled"] {
        w.core.change_setting(key, shellglow_policy::Value::Bool(false)).unwrap();
    }
    let s = open(&w).await;
    until("both reasons", || not_run(&w).len() == 2).await;
    assert_eq!(not_run(&w), [NotRun::SnippetsOff("hello".into()), NotRun::MacrosOff("greet".into())]);
    assert_eq!(shown(&s).trim(), "");
}

#[tokio::test(flavor = "multi_thread")]
async fn connecting_again_runs_it_once_more_and_says_a_reason_only_the_first_time() {
    let w = world().await;
    trusting(&w.core);
    let snippet = Snippet { label: "hello".into(), script: "echo hello".into(), ..Snippet::default() };
    let id = w.core.store.put(&snippet).unwrap();
    runs_at_start(&w, Some(&id), Some("removed since"));
    let s = open(&w).await;
    until("the first", || printed(&w, &s, "echo hello") == 1).await;
    until("the reason", || not_run(&w) == [NotRun::MacroGone]).await;
    // The shell ends: connecting again in the same tab is a new connection, and runs it again, once.
    s.send(vec![4]);
    until("ended", || matches!(s.state(), State::Ended(_))).await;
    w.core.reconnect(&s.id).unwrap();
    until("the second", || printed(&w, &s, "echo hello") == 2).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(printed(&w, &s, "echo hello"), 2);
    assert_eq!(not_run(&w), [NotRun::MacroGone]);
}

#[tokio::test(flavor = "multi_thread")]
async fn macros_record_and_play_and_logs_keep_output() {
    let w = world().await;
    trusting(&w.core);
    let s = open(&w).await;
    w.core.record(&s.id, true).unwrap();
    w.core.record_macro(&s.id, true).unwrap();
    // Typed, so it shows before its Enter. This shell has no prompt, so a whole line sent at once could be an
    // answer to anything, and is left out.
    s.send(b"uptime".to_vec());
    until("echo", || s.with(|t| t.all_text()).contains("uptime")).await;
    s.send(b"\r".to_vec());
    s.send(b"hunter2\r".to_vec());
    // It goes on in the next row, and is stopped before its Enter.
    s.send(format!("echo {}", "x".repeat(100)).into_bytes());
    until("echo of all rows", || s.with(|t| t.question_text()).ends_with(&"x".repeat(100))).await;
    let m = w.core.record_macro(&s.id, false).unwrap().unwrap();
    assert!(m.steps.iter().any(|x| matches!(x, MacroStep::Type { text } if text.contains("uptime"))));
    assert!(m.steps.iter().any(|x| matches!(x, MacroStep::Type { text } if text.contains("echo x"))));
    assert!(!m.steps.iter().any(|x| matches!(x, MacroStep::Type { text } if text.contains("hunter2"))));
    let steps = vec![
        MacroStep::Type { text: "marco".into() },
        MacroStep::Expect { text: "marco".into(), timeout_ms: 5000 },
        MacroStep::Type { text: "polo".into() },
    ];
    let id = w.core.store.put(&Macro { label: "m".into(), steps, ..Macro::default() }).unwrap();
    w.core.play_macro(&id, &s.id).await.unwrap();
    until("played", || s.with(|t| t.all_text()).contains("polo")).await;
    w.core.record(&s.id, false).unwrap();
    let log = w.core.store.logs().unwrap().remove(0);
    assert!(shellglow_core::logs::plain(&std::fs::read(&log.path).unwrap()).contains("polo"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_program_whose_settings_could_not_be_written_keeps_the_key_it_had() {
    let w = world().await;
    let hash = |id: &str| w.core.programs().into_iter().find(|p| p.id == id).map(|p| p.key_hash);
    let mut given = String::new();
    w.core
        .connect_program_with("codex", "Codex", |k| {
            given = k.to_string();
            Ok(())
        })
        .unwrap();
    let before = hash("codex");
    assert!(before.is_some() && !given.is_empty());
    // It is connected with that key right now.
    let gate = w.core.gate().unwrap();
    let _open = gate.connected(gate.program("codex").as_ref());
    assert!(gate.is_here(Some("codex")));
    let failed = || Err(shellglow_core::Error::Invalid("the settings could not be written".into()));
    assert!(w.core.connect_program_with("codex", "Codex", |_| failed()).is_err());
    assert_eq!(hash("codex"), before, "the key it has still opens");
    // Nothing was saved, so nothing about it changed: the connection it has is still its own.
    assert_eq!(gate.program("codex").map(|p| p.key_hash), before);
    assert!(gate.is_here(Some("codex")));
    assert!(w.core.connect_program_with("cursor", "Cursor", |_| failed()).is_err());
    assert_eq!(hash("cursor"), None, "a key it never got opens nothing");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_ai_access_page_is_told_when_a_program_connects_while_it_is_open() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let w = world().await;
    let told = Arc::new(AtomicUsize::new(0));
    let count = told.clone();
    w.core
        .watch_ai(move || {
            count.fetch_add(1, Ordering::SeqCst);
        })
        .unwrap();
    w.core.connect_program_with("codex", "Codex", |_| Ok(())).unwrap();
    until("told it was set up", || told.load(Ordering::SeqCst) > 0).await;
    assert!(!w.core.program_seen("codex"));
    let before = told.load(Ordering::SeqCst);
    // As the MCP side does when it comes in with its key.
    let gate = w.core.gate().unwrap();
    gate.saw(&gate.program("codex").unwrap());
    until("told it came in", || told.load(Ordering::SeqCst) > before).await;
    assert!(w.core.program_seen("codex"));
}

#[tokio::test(flavor = "multi_thread")]
async fn ai_access_is_off_then_asks_then_stops() {
    let w = world().await;
    trusting(&w.core);
    let gate = w.core.gate().unwrap();
    assert!(gate.call("list_hosts", serde_json::json!({})).await.is_err());
    w.core.settings.set("ai_access.max_mode", shellglow_policy::Value::Str("ask".into())).unwrap();
    w.core
        .set_grants(vec![Grant {
            scope: Scope::All,
            tools: [Tool::ListHosts, Tool::ListFiles, Tool::RunCommand].into(),
            mode: Mode::Ask,
            ..Grant::default()
        }])
        .unwrap();
    w.core.set_ai(true).unwrap();
    let hosts = gate.call("list_hosts", serde_json::json!({})).await.unwrap().to_string();
    assert!(hosts.contains("127.0.0.1"), "{hosts}");
    assert!(!hosts.contains(PASSWORD) && !hosts.contains("vault:"), "{hosts}");
    // A command waits for the person, and "no" stops it.
    let (g, h) = (gate.clone(), w.host.clone());
    let job =
        tokio::spawn(
            async move { g.call("run_command", serde_json::json!({"host": h, "command": "id"})).await },
        );
    until("asked", || !w.core.approvals.pending().is_empty()).await;
    let p = w.core.approvals.pending().remove(0);
    assert!(w.core.approvals.answer(p.id, false));
    assert!(job.await.unwrap().is_err());
    // Other rules leave the kill switch, and since when it has been on, as they are.
    let since = gate.permissions().enabled_at;
    gate.kill();
    let same = w.core.grants();
    w.core.set_grants(same).unwrap();
    assert!(gate.permissions().kill_switch);
    assert_eq!(gate.permissions().enabled_at, since);
    w.core.set_ai(true).unwrap();
    assert!(gate.call("list_hosts", serde_json::json!({})).await.is_ok());
    // A locked app shares nothing.
    w.core.secrets.lock();
    assert!(!w.core.secrets.is_locked() || gate.call("list_hosts", serde_json::json!({})).await.is_err());
    w.core.stop_ai().unwrap();
    assert!(gate.call("list_hosts", serde_json::json!({})).await.is_err());
    assert!(gate.audit().verify().unwrap() > 0);
    // Read through the record: the file is locked to its one writer.
    let audit = format!("{:?}", gate.audit().query(&Default::default()).unwrap());
    assert!(!audit.contains(PASSWORD));
}

#[tokio::test(flavor = "multi_thread")]
async fn saved_things_hold_no_secret_and_removal_can_be_undone() {
    let w = world().await;
    let text = shellglow_core::export::to_json(&w.core.bundle().unwrap()).unwrap();
    assert!(!text.contains(PASSWORD));
    w.core.remove_hosts(std::slice::from_ref(&w.host)).unwrap();
    assert!(w.core.hosts().is_empty());
    w.core.undo(w.core.store.newest_change().unwrap()).unwrap();
    assert_eq!(w.core.hosts().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_jump_host_that_loops_is_refused() {
    let w = world().await;
    let mut h = w.core.host(&w.host).unwrap();
    h.options.jump = Some(vec![w.host.clone()]);
    w.core.save_host(h.clone()).unwrap();
    let e = w.core.target(&h, 0).await.unwrap_err();
    assert!(e.to_string().contains("circle"));
    assert_eq!(h.protocol, Protocol::Ssh);
}

#[tokio::test(flavor = "multi_thread")]
async fn logs_are_kept_before_they_are_deleted_and_deleted_before_they_stop() {
    let w = world().await;
    use shellglow_policy::Value;
    w.core.change_setting("logs.retention_days", Value::Int(30)).unwrap();
    assert!(w.core.change_setting("logs.min_keep_days", Value::Int(31)).is_err());
    w.core.change_setting("logs.min_keep_days", Value::Int(7)).unwrap();
    assert!(w.core.change_setting("logs.retention_days", Value::Int(6)).is_err());
    // Two logs over the space: the old one goes, the young one stays.
    let folder = w.root.join("logs-space");
    std::fs::create_dir_all(&folder).unwrap();
    let now = w.core.now();
    for (id, age) in [("old", 20), ("young", 1)] {
        let path = folder.join(format!("{id}.log"));
        std::fs::write(&path, vec![b'x'; 700 * 1024]).unwrap();
        w.core
            .store
            .put_log(&shellglow_core::logs::LogEntry {
                id: id.into(),
                started: now - age * 86_400,
                path: path.to_string_lossy().into_owned(),
                ..Default::default()
            })
            .unwrap();
    }
    w.core.change_setting("logs.space_mb", Value::Int(1)).unwrap();
    assert!(w.core.make_room_for_logs());
    let left: Vec<String> = w.core.store.logs().unwrap().into_iter().map(|l| l.id).collect();
    assert_eq!(left, ["young"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_proxy_command_never_runs_where_it_is_forbidden() {
    let w = world().await;
    let mut h = Host { label: "p".into(), address: "example".into(), ..Host::default() };
    h.options.proxy = Some(shellglow_core::model::Proxy::Command { command: "no-such-program".into() });
    assert!(w.core.target(&h, 0).await.is_ok());
    w.core.settings.set("ssh_config.local_commands", shellglow_policy::Value::Str("off".into())).unwrap();
    let e = w.core.target(&h, 0).await.err().unwrap();
    assert!(e.to_string().contains("proxy command"), "{e}");
}

#[tokio::test(flavor = "multi_thread")]
async fn x11_is_trusted_unless_the_host_or_the_setting_says_otherwise() {
    use shellglow_policy::Value;
    let w = world().await;
    let mut h = w.core.host(&w.host).unwrap();
    assert!(!w.core.target(&h, 0).await.unwrap().x11_untrusted);
    h.options.x11_untrusted = Some(true);
    assert!(w.core.target(&h, 0).await.unwrap().x11_untrusted);
    w.core.settings.set("ssh.x11_untrusted", Value::Bool(true)).unwrap();
    h.options.x11_untrusted = None;
    assert!(w.core.target(&h, 0).await.unwrap().x11_untrusted);
    h.options.x11_untrusted = Some(false);
    assert!(!w.core.target(&h, 0).await.unwrap().x11_untrusted);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_x11_mode_shown_and_saved_is_the_one_the_connection_uses() {
    use shellglow_core::model::Group;
    use shellglow_policy::Value;
    let w = world().await;
    w.core.settings.set("ssh.x11_untrusted", Value::Bool(true)).unwrap();
    // A folder that says trusted, under a setting that says untrusted.
    let g = w
        .core
        .save_group(Group {
            name: "lab".into(),
            options: Options { x11_untrusted: Some(false), ..Options::default() },
            ..Group::default()
        })
        .unwrap();
    let mut h = w.core.host(&w.host).unwrap();
    h.group = Some(g.clone());
    assert!(!w.core.x11_untrusted(&h), "the folder decides what is shown");
    assert!(!w.core.target(&h, 0).await.unwrap().x11_untrusted);
    // Untouched, nothing is written down; asked for, it is, even where it matches the setting.
    assert_eq!(w.core.x11_untrusted_to_save(&h, false), None);
    assert_eq!(w.core.x11_untrusted_to_save(&h, true), Some(true));
    h.options.x11_untrusted = Some(true);
    assert_eq!(w.core.x11_untrusted_to_save(&h, true), Some(true));
    assert_eq!(w.core.x11_untrusted_to_save(&h, false), Some(false));
}

#[tokio::test(flavor = "multi_thread")]
async fn x11_forwarding_a_folder_turns_on_is_shown_and_saved_as_the_folder_s() {
    use shellglow_core::model::Group;
    let w = world().await;
    // The setting says no; the host's folder says yes, and the host itself says nothing.
    let g = w
        .core
        .save_group(Group {
            name: "lab".into(),
            options: Options { x11_forwarding: Some(true), ..Options::default() },
            ..Group::default()
        })
        .unwrap();
    let mut h = w.core.host(&w.host).unwrap();
    h.group = Some(g.clone());
    assert!(w.core.target(&h, 0).await.unwrap().x11);
    // The form shows what the connection does, so the choice of untrusted forwarding is offered with it.
    assert!(w.core.x11_forwarding(&h), "the folder decides what is shown");
    // Untouched, nothing is written down: the folder still decides. Changed, the host's own choice is.
    assert_eq!(w.core.x11_forwarding_to_save(&h, true), None);
    assert_eq!(w.core.x11_forwarding_to_save(&h, false), Some(false));
    h.options.x11_forwarding = Some(false);
    assert!(!w.core.x11_forwarding(&h));
    assert_eq!(w.core.x11_forwarding_to_save(&h, false), Some(false));
    assert_eq!(w.core.x11_forwarding_to_save(&h, true), Some(true));
}

/// Policy that lets files be uploaded but not changed holds for an AI program too: it may add a file, and leaves
/// every one that is there as it is.
#[tokio::test(flavor = "multi_thread")]
async fn an_ai_program_changes_no_file_where_policy_allows_only_uploads() {
    use serde_json::json;
    use shellglow_policy::Value;
    let w = world().await;
    trusting(&w.core);
    w.core.settings.set("ai_access.max_mode", Value::Str("allow".into())).unwrap();
    // A new profile asks about every change (ADR 0021 R12); this is about what policy still holds when it doesn't.
    w.core.settings.set("ai_access.autonomy", Value::Str("full".into())).unwrap();
    w.core
        .set_grants(vec![Grant {
            scope: Scope::All,
            tools: [Tool::WriteFile].into(),
            mode: Mode::Allow,
            ..Grant::default()
        }])
        .unwrap();
    w.core.set_ai(true).unwrap();
    let gate = w.core.gate().unwrap();
    let write = async |path: &str, content: &str| {
        gate.call("write_file", json!({"host": w.host, "path": path, "content": content})).await
    };
    write("/hello.txt", "changed").await.unwrap();
    w.core.settings.set("transfer.allow_remote_modify", Value::Bool(false)).unwrap();
    w.core.transfer_settings_changed();
    assert!(write("/hello.txt", "again").await.is_err());
    write("/new.txt", "new").await.unwrap();
    assert!(write("/new.txt", "again").await.is_err());
    let read = |name: &str| std::fs::read_to_string(w.root.join("srv").join(name)).unwrap();
    assert_eq!((read("hello.txt").as_str(), read("new.txt").as_str()), ("changed", "new"));
    assert_eq!(std::fs::read_dir(w.root.join("srv")).unwrap().count(), 2, "nothing half-written stays");
}

#[tokio::test(flavor = "multi_thread")]
async fn release_recordings_in_one_second_remain_distinct() {
    let w = world_with_clock(Arc::new(shellglow_core::access::ManualClock::new(1_800_000_000))).await;
    trusting(&w.core);
    let s = open(&w).await;
    for _ in 0..2 {
        w.core.record(&s.id, true).unwrap();
        w.core.record(&s.id, false).unwrap();
    }
    s.flush_recording();
    let logs = w.core.store.logs().unwrap();
    assert_eq!(logs.len(), 2);
    assert_ne!(logs[0].path, logs[1].path);
    let mut first = logs[0].clone();
    first.bookmarked = true;
    w.core.store.put_log(&first).unwrap();
    let after = w.core.store.logs().unwrap();
    assert!(after.contains(&first));
    assert!(after.contains(&logs[1]));
}

#[tokio::test(flavor = "multi_thread")]
async fn release_unreadable_reservations_survive_edits() {
    let w = world().await;
    let key = "dhcp.reservations";
    w.core.store.set_setting(key, &"unreadable").unwrap();
    let mac = "02:00:00:00:00:01";
    assert!(w.core.reserve(mac, "192.0.2.1").is_err());
    assert!(w.core.unreserve(mac).is_err());
    assert_eq!(w.core.store.setting::<String>(key).unwrap().as_deref(), Some("unreadable"));
    w.core.store.set_setting(key, &Vec::<servers::Reservation>::new()).unwrap();
    assert_eq!(w.core.reserve(mac, "192.0.2.1").unwrap().len(), 1);
    assert!(w.core.unreserve(mac).unwrap().is_empty());
}

/// Core's own servers follow its settings, and what happens by itself is told to the window.
#[tokio::test(flavor = "multi_thread")]
async fn the_servers_of_this_computer_follow_the_settings_and_tell_when_they_stop() {
    let w = world().await;
    let config = || ServerConfig {
        auto_stop_secs: Some(1),
        ..ServerConfig::new(ServerKind::Http, w.root.join("srv"))
    };
    // Servers are off until the person turns them on.
    let refused = w.core.servers.start(config()).unwrap().await.err();
    assert!(
        matches!(refused, Some(servers::NotStarted::Server(shellglow_core::Error::Denied(_)))),
        "{refused:?}"
    );
    w.core.settings.set("servers.enabled", shellglow_policy::Value::Bool(true)).unwrap();
    let key = servers::setup::KINDS.iter().find(|(k, _)| *k == ServerKind::Http).unwrap().1;
    w.core.settings.set(key, shellglow_policy::Value::Bool(true)).unwrap();
    w.core.servers.start(config()).unwrap().await.unwrap();
    assert!(w.core.servers.any_running());
    let stopped = Event::Servers(servers::Change::Stopped(ServerKind::Http));
    until("told", || w.events.lock().unwrap().contains(&stopped)).await;
    assert!(w.core.servers.get(ServerKind::Http).is_none());
}
