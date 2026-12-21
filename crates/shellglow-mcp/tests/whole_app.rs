// SPDX-License-Identifier: GPL-3.0-only
//! The whole way an AI program takes: a real client, the app's local endpoint, the real gate and core, and an SSH
//! server of this computer (ADR 0021 R12 to R15). Nothing here is a real host, a real sign-in or a real vault.
// A test that can't set its world up must fail.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use rmcp::model::{CallToolRequestParams, CallToolResult};
use rmcp::service::{RoleClient, RunningService};
use rmcp::{ClientHandler, ServiceExt};
use serde_json::{Value as Json, json};
use shellglow_core::access::{Autonomy, Event as Audited, Grant, Mode, Scope, SystemClock, Tool};
use shellglow_core::engine::{Core, Event, Parts};
use shellglow_core::live::{HeldAs, Live, State};
use shellglow_core::model::{Host, Options};
use shellglow_core::secret::Secret;
use shellglow_core::secrets::{MemoryKeychain, NoRunner, VaultPlace};
use shellglow_core::servers::{
    self, ServerConfig, ServerGuard, ServerHandle, ServerKind, Shell, ShellIo, ShellRequest,
};
use shellglow_core::session::{Answer, Question, net::Tcp};
use shellglow_core::store::Store;
use shellglow_mcp::{BridgeError, Endpoint, bridge};
use shellglow_policy::{Policy, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};

const PASSWORD: &str = "correct horse";
const VAULT: &str = "correct horse battery";

/// The server's shell: a command is counted and printed back; without one, what is typed is sent back.
struct Counting(Arc<AtomicUsize>);

impl Shell for Counting {
    fn open(&self, request: ShellRequest) -> shellglow_core::Result<ShellIo> {
        let (input, mut typed) = mpsc::channel::<Vec<u8>>(16);
        let (printed, output) = mpsc::channel(16);
        let (done, exit) = oneshot::channel();
        let runs = self.0.clone();
        tokio::spawn(async move {
            match request.command.as_deref() {
                Some(command) => {
                    // Count only the commands this test runs, not Shellglow's background SSH probes (OS/meters).
                    if matches!(command, "uptime" | "df") {
                        runs.fetch_add(1, Ordering::SeqCst);
                    }
                    let _ = printed.send(command.as_bytes().to_vec()).await;
                }
                None => {
                    while let Some(data) = typed.recv().await {
                        if data.contains(&4) || printed.send(data).await.is_err() {
                            break;
                        }
                    }
                }
            }
            let _ = done.send(0);
        });
        Ok(ShellIo { input, output, resize: Box::new(|_, _| {}), exit, keep: Box::new(()) })
    }
}

/// The folder of one test, removed when everything in it has been closed.
struct Tidy(PathBuf);
impl Drop for Tidy {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct World {
    core: Arc<Core>,
    events: Arc<Mutex<Vec<Event>>>,
    /// Where the app listens for AI programs; dropping it ends every conversation.
    endpoint: Endpoint,
    _server: ServerHandle,
    host: String,
    /// How many commands the server was asked to run.
    runs: Arc<AtomicUsize>,
    tidy: Tidy,
}

#[derive(Clone, Default)]
struct Client;
impl ClientHandler for Client {}
type Running = RunningService<RoleClient, Client>;

/// Wait until something is true, or fail.
async fn until(what: &str, mut f: impl FnMut() -> bool) {
    for _ in 0..600 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("never happened: {what}");
}

/// Answer host-key questions with trust, like a person would on first use. Stops with the core.
fn trusting(core: &Arc<Core>) {
    let core: Weak<Core> = Arc::downgrade(core);
    tokio::spawn(async move {
        loop {
            {
                let Some(c) = core.upgrade() else { return };
                for q in c.questions() {
                    if matches!(q.question, Question::HostKey { .. }) {
                        c.answer(q.id, Answer::Trust);
                    }
                }
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    });
}

/// The app on a profile of its own, with one host, AI access on and one rule that allows everything.
async fn world() -> World {
    let id = shellglow_core::model::new_id();
    let root = std::env::temp_dir().join(format!("sy-whole-{id}"));
    std::fs::create_dir_all(root.join("srv")).unwrap();
    let runs: Arc<AtomicUsize> = Arc::default();
    let mut cfg = ServerConfig::new(ServerKind::Ssh, root.join("srv"));
    cfg.user = Some("ana".into());
    cfg.password = Some(Secret::new(PASSWORD));
    cfg.read_only = false;
    cfg.shell = Some(Arc::new(Counting(runs.clone())));
    let server = servers::start(cfg, ServerGuard::loopback_only()).await.unwrap();
    let events: Arc<Mutex<Vec<Event>>> = Arc::default();
    let seen = events.clone();
    let core = Core::new(Parts {
        store: Store::open(&root.join("profile.db")).unwrap(),
        policy: Policy::default(),
        keychain: Arc::new(MemoryKeychain::new()),
        vault: VaultPlace::pretend(root.join("vault")),
        runner: Arc::new(NoRunner),
        dialer: Arc::new(Tcp::default()),
        clock: Arc::new(SystemClock::new()),
        profile: root.join("profile"),
        claims: None,
        tell: Arc::new(move |e| seen.lock().unwrap().push(e)),
        runtime: tokio::runtime::Handle::current(),
        web: None,
        passbolt: None,
        keepassxc: None,
        knock: None,
    })
    .unwrap();
    core.create_vault(&Secret::new(VAULT)).unwrap();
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
    trusting(&core);
    core.change_setting("ai_access.max_mode", Value::Str("allow".into())).unwrap();
    core.set_grants(vec![Grant {
        scope: Scope::All,
        tools: Tool::ALL.into_iter().collect(),
        mode: Mode::Allow,
        ..Grant::default()
    }])
    .unwrap();
    core.set_ai(true).unwrap();
    let address = if cfg!(windows) {
        format!(r"\\.\pipe\shellglow-whole-test-{id}")
    } else {
        root.join("s.sock").to_string_lossy().into_owned()
    };
    let endpoint = Endpoint::start_at(core.gate().unwrap(), core.profile(), &address).await.unwrap();
    World { core, events, endpoint, _server: server, host, runs, tidy: Tidy(root) }
}

impl World {
    /// The person connects a program; this is the key written into that program's own settings.
    fn connect(&self, id: &str, name: &str) -> String {
        let key = Mutex::new(String::new());
        self.core
            .connect_program_with(id, name, |k| {
                *key.lock().unwrap() = k.to_string();
                Ok(())
            })
            .unwrap();
        key.into_inner().unwrap()
    }
    /// The program starts and comes in the way its bridge does.
    async fn client(&self, key: &str) -> Running {
        let stream = bridge::connect(self.core.profile(), Some(key)).await.unwrap();
        Client.serve(stream).await.unwrap()
    }
    fn set(&self, key: &str, value: &str) {
        self.core.change_setting(key, Value::Str(value.into())).unwrap();
    }
    fn views(&self) -> Vec<Arc<Live>> {
        self.core.sessions().into_iter().filter(|s| s.is_view()).collect()
    }
    fn asked(&self) -> usize {
        self.core.approvals.pending().len()
    }
    fn opened(&self, session: &str) -> usize {
        let events = self.events.lock().unwrap();
        events.iter().filter(|e| matches!(e, Event::Opened(id) if id == session)).count()
    }
}

async fn call(c: &Running, tool: &'static str, args: Json) -> CallToolResult {
    let Json::Object(args) = args else { panic!("arguments are an object") };
    c.call_tool(CallToolRequestParams::new(tool).with_arguments(args)).await.unwrap()
}
fn said(r: &CallToolResult) -> String {
    r.content.iter().filter_map(|c| c.as_text()).map(|t| t.text.clone()).collect()
}
fn failed(r: &CallToolResult) -> bool {
    r.is_error == Some(true)
}
fn on_screen(s: &Live) -> String {
    s.with(|t| t.tail_text(200))
}

#[tokio::test(flavor = "multi_thread")]
async fn an_ai_program_works_the_way_the_person_set_it_up_and_gives_way_to_them() {
    let w = world().await;
    let key = w.connect("claude", "Claude");
    let c = w.client(&key).await;

    // The tools are the ones there were: profiles and terminals added none, and nothing to change them with.
    let mut tools: Vec<String> =
        c.list_all_tools().await.unwrap().into_iter().map(|t| t.name.into_owned()).collect();
    tools.sort();
    let mut before = vec![
        "list_hosts",
        "list_sessions",
        "read_terminal",
        "run_command",
        "send_input",
        "list_files",
        "read_file",
        "write_file",
        "list_forwards",
        "start_forward",
        "stop_forward",
        "list_snippets",
        "run_snippet",
        "open_session",
        "close_session",
        "upload_file",
        "download_file",
        "delete_file",
    ];
    before.sort_unstable();
    assert_eq!(tools, before);

    // A new profile is Assisted: the rule allows, and the person is still asked. Reading asks nobody.
    assert!(!failed(&call(&c, "list_hosts", json!({})).await));
    assert_eq!(w.asked(), 0);
    let peer = c.peer().clone();
    let host = w.host.clone();
    let job = tokio::spawn(async move {
        let args = json!({"host": host, "command": "uptime"}).as_object().cloned().unwrap();
        peer.call_tool(CallToolRequestParams::new("run_command").with_arguments(args)).await.unwrap()
    });
    until("the person is asked", || w.asked() == 1).await;
    assert_eq!(w.runs.load(Ordering::SeqCst), 0, "nothing runs while the question waits");
    let q = w.core.approvals.pending().remove(0);
    assert_eq!(q.profile, Some(Autonomy::Assisted));
    assert_eq!(q.program.as_deref(), Some("claude"));
    assert!(w.core.approvals.answer(q.id, true));
    let first = job.await.unwrap();
    assert!(!failed(&first) && said(&first).contains("uptime"), "{}", said(&first));
    assert_eq!(w.runs.load(Ordering::SeqCst), 1);

    // It was shown in a tab of the program's, which the window was told about once and nobody types into.
    let views = w.views();
    assert_eq!(views.len(), 1);
    let view = views[0].clone();
    assert_eq!(view.title(), "test \u{b7} Claude");
    assert_eq!(view.held().map(|h| (h.program, h.kind)), Some((Some("claude".into()), HeldAs::View)));
    assert_eq!(w.opened(&view.id), 1);
    assert!(on_screen(&view).contains("uptime"), "{}", on_screen(&view));
    assert!(!view.send(b"ls\r".to_vec()));

    // The person chooses Fully autonomous: the same rule now runs without a question, in the same tab.
    w.set("ai_access.autonomy", "full");
    let second = call(&c, "run_command", json!({"host": w.host, "command": "df"})).await;
    assert!(!failed(&second) && said(&second).contains("df"), "{}", said(&second));
    assert_eq!((w.asked(), w.runs.load(Ordering::SeqCst), w.views().len()), (0, 2, 1));
    until("the tab shows it", || on_screen(&view).contains("df")).await;

    // Out of sight when the person says so: the answer has the same shape, and no tab is added.
    w.set("ai_terminals.handling", "background");
    let third = call(&c, "run_command", json!({"host": w.host, "command": "df"})).await;
    assert_eq!(said(&third), said(&second));
    assert_eq!((w.runs.load(Ordering::SeqCst), w.views().len()), (3, 1));
    w.set("ai_terminals.handling", "dedicated");

    // A terminal of its own: it types there, the person doesn't until they take it, and then only they do.
    let opened = call(&c, "open_session", json!({"host": w.host})).await;
    assert!(!failed(&opened), "{}", said(&opened));
    let answer: Json = serde_json::from_str(&said(&opened)).unwrap();
    let id = answer.get("session").and_then(Json::as_str).unwrap().to_string();
    let own = w.core.session(&id).unwrap();
    until("its terminal is ready", || own.state() == State::Ready).await;
    assert_eq!(own.held().map(|h| (h.program, h.kind)), Some((Some("claude".into()), HeldAs::Own)));
    let typed = call(&c, "send_input", json!({"session": id, "text": "echo from-claude\n"})).await;
    assert!(!failed(&typed), "{}", said(&typed));
    until("what it typed came back", || on_screen(&own).contains("from-claude")).await;
    assert!(!own.send(b"from-the-person\r".to_vec()));
    w.core.ai_take_over(&id).unwrap();
    assert!(own.send(b"typed-after\r".to_vec()));
    until("what the person typed came back", || on_screen(&own).contains("typed-after")).await;
    let late = call(&c, "send_input", json!({"session": id, "text": "echo late\n"})).await;
    assert!(failed(&late) && said(&late).contains("that terminal is the person's again"), "{}", said(&late));
    tokio::time::sleep(Duration::from_millis(200)).await;
    let screen = on_screen(&own);
    assert!(!screen.contains("late") && !screen.contains("from-the-person"), "{screen}");

    // Paused by the person, it changes nothing and is told so plainly; reading still works.
    assert!(w.core.ai_pause(Some("claude")).unwrap());
    let paused = call(&c, "run_command", json!({"host": w.host, "command": "df"})).await;
    assert!(failed(&paused) && said(&paused).contains("a person paused this program"), "{}", said(&paused));
    assert!(!failed(&call(&c, "list_hosts", json!({})).await));
    assert_eq!(w.runs.load(Ordering::SeqCst), 3);
    assert!(w.core.ai_resume(Some("claude")).unwrap());
    assert!(!failed(&call(&c, "run_command", json!({"host": w.host, "command": "df"})).await));
    assert_eq!(w.runs.load(Ordering::SeqCst), 4);

    // The kill switch ends everything: nothing more runs, and nobody comes in.
    w.core.stop_ai().unwrap();
    let after = call(&c, "run_command", json!({"host": w.host, "command": "df"})).await;
    assert!(failed(&after), "{}", said(&after));
    assert_eq!(w.runs.load(Ordering::SeqCst), 4);
    match bridge::connect(w.core.profile(), Some(&key)).await {
        Err(BridgeError::Refused(why)) => assert!(why.contains("kill switch"), "{why}"),
        _ => panic!("nobody comes in while the kill switch is on"),
    }

    // The record holds who did what and who decided, and none of what was typed or kept secret.
    let record = w.core.gate().unwrap().audit().query(&Default::default()).unwrap();
    for event in [Audited::Asked, Audited::Approved, Audited::Allowed, Audited::Finished, Audited::Control] {
        assert!(record.iter().any(|e| e.event == event), "{event:?} in {record:?}");
    }
    assert!(record.iter().any(|e| e.event == Audited::Control && e.client == "person"));
    let all = format!("{record:?}");
    for private in [PASSWORD, key.as_str(), "typed-after", "from-the-person", "from-claude"] {
        assert!(!all.contains(private), "{private} is in the record");
    }

    // Everything is closed before the folder goes.
    let World { core, endpoint, tidy, .. } = w;
    let _ = c.cancel().await;
    drop(endpoint);
    for s in core.sessions() {
        core.close_session(&s.id);
    }
    let gone = Arc::downgrade(&core);
    drop(core);
    until("the app has closed", || gone.upgrade().is_none()).await;
    drop(tidy);
}
