// SPDX-License-Identifier: GPL-3.0-only
//! AI access with profiles, places to work and terminals of its own (ADR 0021 R12 to R15), through the whole
//! core and against an SSH server of this computer. Nothing here is a real host, a real sign-in or a real vault.
// A test that can't set its world up must fail.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use serde_json::{Value as Json, json};
use shellglow_core::Error;
use shellglow_core::access::{
    ApprovalRequest, AuditEntry, Autonomy, Clock, Decision, Event as Audited, Grant, Handling, HostScope,
    Limits, ManualClock, Mode, PermissionSet, Place, Program, Request, Scope, Source, SystemClock, Tool, Why,
};
use shellglow_core::assist::provider::{CLAUDE_CODE, Fake, Providers};
use shellglow_core::engine::{Core, Event, Parts};
use shellglow_core::live::{Held, HeldAs, Live, Notice, State};
use shellglow_core::model::{Group, Host, Options, Snippet};
use shellglow_core::secret::Secret;
use shellglow_core::secrets::{MemoryKeychain, NoRunner, VaultPlace};
use shellglow_core::servers::{
    self, ServerConfig, ServerGuard, ServerHandle, ServerKind, Shell, ShellIo, ShellRequest,
};
use shellglow_core::session::{Answer, Question, net::Tcp};
use shellglow_core::store::Store;
use shellglow_policy::{Layer, Policy, RawValue, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;

const PASSWORD: &str = "correct horse";
const VAULT: &str = "correct horse battery";
const AUTONOMY: &str = "ai_access.autonomy";
const HANDLING: &str = "ai_terminals.handling";

/// The server's shell. A command is counted, and ends the way it asks to: `exit 3` with that code and nothing
/// printed, `slow` in two pieces, `hang` never; anything else is printed back. Without a command, what is typed
/// is sent back.
struct Counting(Arc<AtomicUsize>);

impl Shell for Counting {
    fn open(&self, request: ShellRequest) -> shellglow_core::Result<ShellIo> {
        let (input, mut typed) = mpsc::channel::<Vec<u8>>(16);
        let (printed, output) = mpsc::channel(16);
        let (done, exit) = oneshot::channel();
        let runs = self.0.clone();
        tokio::spawn(async move {
            let mut code = 0;
            match request.command.as_deref() {
                Some(command) => {
                    runs.fetch_add(1, Ordering::SeqCst);
                    if let Some(asked) = command.strip_prefix("exit ") {
                        code = asked.trim().parse().unwrap_or(1);
                    } else if command == "hang" {
                        let _ = printed.send(b"started\n".to_vec()).await;
                        std::future::pending::<()>().await;
                    } else if command == "slow" {
                        let _ = printed.send(b"one\n".to_vec()).await;
                        tokio::time::sleep(Duration::from_millis(150)).await;
                        let _ = printed.send(b"two\n".to_vec()).await;
                    } else {
                        let _ = printed.send(command.as_bytes().to_vec()).await;
                    }
                }
                None => {
                    while let Some(data) = typed.recv().await {
                        if data.contains(&4) || printed.send(data).await.is_err() {
                            break;
                        }
                    }
                }
            }
            let _ = done.send(code);
        });
        Ok(ShellIo { input, output, resize: Box::new(|_, _| {}), exit, keep: Box::new(()) })
    }
}

/// What an organisation set, as managed or as recommended policy.
struct Org(Layer, Vec<(&'static str, RawValue)>);

impl shellglow_policy::Source for Org {
    fn read(&self, layer: Layer) -> BTreeMap<String, RawValue> {
        if layer != self.0 {
            return BTreeMap::new();
        }
        self.1.iter().map(|(k, v)| ((*k).to_string(), v.clone())).collect()
    }
}

struct World {
    core: Arc<Core>,
    events: Arc<Mutex<Vec<Event>>>,
    _server: ServerHandle,
    root: PathBuf,
    host: String,
    /// How many commands the server was asked to run.
    runs: Arc<AtomicUsize>,
    _tidy: Tidy,
}

/// Takes the test's folder away when the test is over.
struct Tidy(PathBuf);

impl Drop for Tidy {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A core over the profile in this folder. Made again over the same folder, it is the app started again.
fn core_over(root: &Path, policy: Policy, events: &Arc<Mutex<Vec<Event>>>) -> Arc<Core> {
    core_at(root, policy, events, Arc::new(SystemClock::new()))
}

/// The same, with the time it is.
fn core_at(root: &Path, policy: Policy, events: &Arc<Mutex<Vec<Event>>>, clock: Arc<dyn Clock>) -> Arc<Core> {
    let seen = events.clone();
    Core::new(Parts {
        store: Store::open(&root.join("profile.db")).unwrap(),
        policy,
        keychain: Arc::new(MemoryKeychain::new()),
        vault: VaultPlace::pretend(root.join("vault")),
        runner: Arc::new(NoRunner),
        dialer: Arc::new(Tcp::default()),
        clock,
        profile: root.join("profile"),
        claims: None,
        tell: Arc::new(move |e| seen.lock().unwrap().push(e)),
        runtime: tokio::runtime::Handle::current(),
        web: None,
        passbolt: None,
        keepassxc: None,
        knock: None,
    })
    .unwrap()
}

async fn world() -> World {
    world_with(Policy::default(), |_| {}).await
}

/// A world under this policy, whose profile holds what `before` wrote before Shellglow first started on it.
async fn world_with(policy: Policy, before: impl FnOnce(&Store)) -> World {
    let root = std::env::temp_dir().join(format!("sy-autonomy-{}", shellglow_core::model::new_id()));
    std::fs::create_dir_all(root.join("srv")).unwrap();
    let runs: Arc<AtomicUsize> = Arc::default();
    let mut cfg = ServerConfig::new(ServerKind::Ssh, root.join("srv"));
    cfg.user = Some("ana".into());
    cfg.password = Some(Secret::new(PASSWORD));
    cfg.read_only = false;
    cfg.shell = Some(Arc::new(Counting(runs.clone())));
    let server = servers::start(cfg, ServerGuard::loopback_only()).await.unwrap();
    before(&Store::open(&root.join("profile.db")).unwrap());
    let events: Arc<Mutex<Vec<Event>>> = Arc::default();
    let core = core_over(&root, policy, &events);
    core.create_vault(&Secret::new(VAULT)).unwrap();
    let password = core.keep_secret("ana", Secret::new(PASSWORD)).await.unwrap();
    // Its system is known and it isn't monitored: the app itself runs nothing there that would be counted.
    let host = core
        .save_host(Host {
            label: "test".into(),
            address: "127.0.0.1".into(),
            os: "debian".into(),
            options: Options {
                port: Some(server.addr().port()),
                username: Some("ana".into()),
                password: Some(password),
                agent_auth: Some(false),
                monitoring: Some(false),
                ..Options::default()
            },
            ..Host::default()
        })
        .unwrap();
    trusting(&core);
    World { core, events, _server: server, _tidy: Tidy(root.clone()), root, host, runs }
}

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

fn text(s: &Live) -> String {
    s.with(|t| t.tail_text(200))
}

fn refused(r: &Result<Json, Error>) -> String {
    match r {
        Err(Error::Denied(why)) => why.clone(),
        other => panic!("expected a refusal, got {other:?}"),
    }
}

fn session_of(answer: &Json) -> String {
    answer
        .get("session")
        .and_then(Json::as_str)
        .unwrap_or_else(|| panic!("no session in {answer}"))
        .to_string()
}

impl World {
    fn set(&self, key: &str, value: Value) {
        self.core.change_setting(key, value).unwrap();
    }
    fn word(&self, key: &str, value: &str) {
        self.set(key, Value::Str(value.into()));
    }
    /// Turn AI access on with one rule for everything, in this mode.
    fn share_all(&self, mode: Mode) {
        self.word("ai_access.max_mode", "allow");
        self.core
            .set_grants(vec![Grant {
                scope: Scope::All,
                tools: Tool::ALL.into_iter().collect(),
                mode,
                ..Grant::default()
            }])
            .unwrap();
        self.core.set_ai(true).unwrap();
    }
    /// A program the person connected, as the gate knows it once it came in with its key.
    fn program(&self, id: &str, name: &str) -> Program {
        self.core.connect_program_with(id, name, |_| Ok(())).unwrap();
        self.core.gate().unwrap().program(id).unwrap()
    }
    async fn call(&self, by: &Program, tool: &str, args: Json) -> Result<Json, Error> {
        self.core.gate().unwrap().call_by("its own name", Some(by), tool, args).await
    }
    fn start(&self, by: &Program, tool: &'static str, args: Json) -> JoinHandle<Result<Json, Error>> {
        let (gate, by) = (self.core.gate().unwrap(), by.clone());
        tokio::spawn(async move { gate.call_by("its own name", Some(&by), tool, args).await })
    }
    async fn run(&self, by: &Program, command: &str) -> Result<Json, Error> {
        self.call(by, "run_command", json!({"host": self.host, "command": command})).await
    }
    fn start_run(&self, by: &Program, command: &str) -> JoinHandle<Result<Json, Error>> {
        self.start(by, "run_command", json!({"host": self.host, "command": command}))
    }
    /// The question that waits for the person.
    async fn question(&self) -> ApprovalRequest {
        until("a question for the person", || !self.core.approvals.pending().is_empty()).await;
        self.core.approvals.pending().remove(0)
    }
    fn views(&self) -> Vec<Arc<Live>> {
        self.core.sessions().into_iter().filter(|s| s.is_view()).collect()
    }
    /// A terminal the person opened themselves, connected.
    async fn terminal(&self) -> Arc<Live> {
        let s = self.core.open_host(&self.host, (80, 24)).unwrap();
        until("the person's terminal is ready", || s.state() == State::Ready).await;
        s
    }
    fn noticed(&self, session: &str, notice: &Notice) -> usize {
        let events = self.events.lock().unwrap();
        events.iter().filter(|e| matches!(e, Event::Session(id, n) if id == session && n == notice)).count()
    }
    fn opened(&self, session: &str) -> usize {
        let events = self.events.lock().unwrap();
        events.iter().filter(|e| matches!(e, Event::Opened(id) if id == session)).count()
    }
    fn closed(&self, session: &str) -> usize {
        let events = self.events.lock().unwrap();
        events.iter().filter(|e| matches!(e, Event::Closed(id) if id == session)).count()
    }
    fn record(&self) -> Vec<AuditEntry> {
        self.core.gate().unwrap().audit().query(&Default::default()).unwrap()
    }
    fn level(&self, program: Option<&str>) -> Option<Autonomy> {
        self.core.ai_preview(Some(&self.host), program).unwrap().effective.level
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_profile_starts_careful_and_with_ai_access_off() {
    let w = world().await;
    assert!(!w.core.ai_as_before() && !w.core.ai_profile_unchosen());
    let gate = w.core.gate().unwrap();
    let p = gate.permissions();
    assert_eq!(p.autonomy, Some(Autonomy::Assisted));
    assert_eq!(p.handling(), Some(Handling::Dedicated));
    assert_eq!(
        p.limits,
        Limits {
            window: Some(Duration::from_secs(15 * 60)),
            per_window: Some(50),
            per_minute: Some(20),
            failures: Some(3),
            hosts: Some(1),
        }
    );
    // Nothing is shared until the person turns it on and says what.
    assert!(!w.core.settings.bool("ai_access.enabled"));
    assert!(gate.call("list_hosts", json!({})).await.is_err());
    // Saving a rule and turning it on doesn't make this a profile that "used AI access before".
    w.share_all(Mode::Allow);
    assert!(!w.core.ai_as_before());
    assert_eq!(gate.permissions().autonomy, Some(Autonomy::Assisted));
    // Under Assisted even a rule that allows is asked about, every time.
    let claude = w.program("claude", "Claude");
    for _ in 0..2 {
        let job = w.start_run(&claude, "uptime");
        let q = w.question().await;
        assert_eq!(q.profile, Some(Autonomy::Assisted));
        assert!(w.core.approvals.answer(q.id, true));
        job.await.unwrap().unwrap();
    }
    assert_eq!(w.runs.load(Ordering::SeqCst), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_profile_that_used_ai_access_before_keeps_its_rules_until_the_person_chooses() {
    // As an earlier version left it: a rule, and AI access turned on.
    let w = world_with(Policy::default(), |store| {
        let rule = json!([{"id": "g1", "scope": {"kind": "all"}, "tools": ["run_command", "list_hosts"],
            "mode": "allow"}]);
        store.set_setting("ai.grants", &rule).unwrap();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        store.set_setting("ai.turned_on", &i64::try_from(now).unwrap()).unwrap();
        store.set_setting("ai_access.enabled", &true).unwrap();
        store.set_setting("ai_access.max_mode", &"allow").unwrap();
    })
    .await;
    assert!(w.core.ai_as_before() && w.core.ai_profile_unchosen());
    let p = w.core.gate().unwrap().permissions();
    assert_eq!((p.autonomy, p.limits), (None, Limits::NONE));
    // Commands stay out of sight, and that is shown as what was chosen.
    assert_eq!(w.core.settings.text(HANDLING), "background");
    assert!(w.core.settings.own(HANDLING).is_some());
    let effective = w.core.ai_preview(Some(&w.host), None).unwrap().effective;
    assert_eq!((effective.level, effective.source), (None, Source::AsBefore));
    // The rule allows as it did: nobody is asked, nothing is shown, nothing is counted.
    let claude = w.program("claude", "Claude");
    for _ in 0..8 {
        w.run(&claude, "uptime").await.unwrap();
    }
    assert!(w.core.approvals.pending().is_empty() && w.views().is_empty());
    assert_eq!(w.core.gate().unwrap().reading(Some("claude")).used, 0);
    // A limit the person sets themselves counts from then on, and only that one.
    w.set("ai_access.max_failures", Value::Int(2));
    let p = w.core.gate().unwrap().permissions();
    assert_eq!((p.autonomy, p.limits), (None, Limits { failures: Some(2), ..Limits::NONE }));
    w.core.reset_setting("ai_access.max_failures").unwrap();
    // Choosing a profile is what ends it: from then on this profile is like any other, limits and all.
    w.word(AUTONOMY, "assisted");
    assert!(!w.core.ai_as_before() && !w.core.ai_profile_unchosen());
    let p = w.core.gate().unwrap().permissions();
    assert_eq!(p.autonomy, Some(Autonomy::Assisted));
    assert_eq!(
        p.limits,
        Limits {
            window: Some(Duration::from_secs(15 * 60)),
            per_window: Some(50),
            per_minute: Some(20),
            failures: Some(3),
            hosts: Some(1),
        }
    );
    let job = w.start_run(&claude, "uptime");
    let q = w.question().await;
    assert!(w.core.approvals.answer(q.id, false));
    assert!(job.await.unwrap().is_err());
    // For good: taking the choice back gives the careful start everyone has, not the earlier state.
    w.core.reset_setting(AUTONOMY).unwrap();
    assert!(!w.core.ai_as_before() && !w.core.ai_profile_unchosen());
    let p = w.core.gate().unwrap().permissions();
    assert_eq!((p.autonomy, p.limits.per_window), (Some(Autonomy::Assisted), Some(50)));
    let job = w.start_run(&claude, "uptime");
    let q = w.question().await;
    assert!(w.core.approvals.answer(q.id, false));
    assert!(job.await.unwrap().is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn what_the_organisation_limits_counts_for_a_profile_that_used_ai_access_before_too() {
    // Written down at what the defaults are, to make them binding: no stricter than a new profile has anyway.
    let org = Org(
        Layer::MachineManaged,
        vec![
            ("ai_access.max_hosts", RawValue::Dword(1)),
            ("ai_access.max_changes_per_window", RawValue::Dword(50)),
            // Where programs work is the organisation's to say here: nothing is written down for the person.
            (HANDLING, RawValue::Str("dedicated".into())),
        ],
    );
    let w = world_with(Policy::load(&org), |store| {
        let rule = json!([{"id": "g1", "scope": {"kind": "all"}, "tools": ["run_command"], "mode": "allow"}]);
        store.set_setting("ai.grants", &rule).unwrap();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        store.set_setting("ai.turned_on", &i64::try_from(now).unwrap()).unwrap();
        store.set_setting("ai_access.enabled", &true).unwrap();
        store.set_setting("ai_access.max_mode", &"allow").unwrap();
    })
    .await;
    assert!(w.core.ai_as_before() && w.core.ai_profile_unchosen());
    let p = w.core.gate().unwrap().permissions();
    // Nothing of the person's own yet, and still held to what the organisation says.
    assert_eq!((p.autonomy, p.limits), (None, Limits::NONE));
    assert_eq!(w.core.settings.text(HANDLING), "dedicated");
    assert!(w.core.settings.own(HANDLING).is_none());
    let counted = Limits { per_window: Some(50), hosts: Some(1), ..Limits::NONE };
    assert_eq!(p.limits(), counted);
    assert_eq!(w.core.ai_preview(Some(&w.host), None).unwrap().limits, counted);
    // A limit of the person's own that is no stricter changes nothing about it.
    w.set("ai_access.max_changes_per_window", Value::Int(50));
    assert_eq!(w.core.gate().unwrap().permissions().limits().per_window, Some(50));
    // And it is counted: the program's changes use the window up.
    let claude = w.program("claude", "Claude");
    w.run(&claude, "uptime").await.unwrap();
    assert_eq!(w.core.gate().unwrap().reading(Some("claude")).used, 1);
}

/// Nobody types in a view of a program's commands, so none of its rows is kept free for a remark (ADR 0032 §5). A
/// terminal keeps its size when a program is handed it.
#[tokio::test(flavor = "multi_thread")]
async fn a_view_of_commands_has_all_its_rows_while_remarks_are_on() {
    let w = world().await;
    w.share_all(Mode::Allow);
    w.word(AUTONOMY, "full");
    w.word(HANDLING, "dedicated");
    let claude = w.program("claude", "Claude");
    w.core.set_assist_providers(Providers::default().with(Fake::new(CLAUDE_CODE)));
    w.word("ai_assist.provider", CLAUDE_CODE);
    w.core.set_assist_host(&w.host, true).unwrap();
    w.core.assist_turn_on(true).unwrap();
    let mine = w.terminal().await;
    w.run(&claude, "uptime").await.unwrap();
    let view = w.views().remove(0);
    let rows = || [&mine, &view].map(|s| s.with(|t| t.size().rows));
    assert_eq!(rows(), [23, 30]);
    let to = Held { program: Some("claude".into()), name: "Claude".into(), kind: HeldAs::Shared };
    mine.hand_to(to, true).unwrap();
    for (remarks, now) in [(true, [23, 30]), (false, [24, 30]), (true, [23, 30])] {
        w.set("ai_assist.remarks", Value::Bool(remarks));
        assert_eq!(rows(), now, "remarks: {remarks}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_command_is_shown_in_the_programs_own_tab_and_runs_once_with_the_same_answer() {
    let w = world().await;
    w.share_all(Mode::Allow);
    w.word(AUTONOMY, "full");
    let claude = w.program("claude", "Claude");
    // Out of sight first, to compare with.
    w.word(HANDLING, "background");
    let hidden = w.run(&claude, "uptime").await.unwrap();
    assert_eq!(w.runs.load(Ordering::SeqCst), 1);
    assert!(w.views().is_empty());
    w.word(HANDLING, "dedicated");
    let shown = w.run(&claude, "uptime").await.unwrap();
    assert_eq!(shown, hidden, "what the program gets is the same either way");
    assert_eq!(shown.get("exit_code"), Some(&json!(0)));
    assert_eq!(w.runs.load(Ordering::SeqCst), 2, "run once, not once more for showing it");
    let views = w.views();
    assert_eq!(views.len(), 1);
    let view = views[0].clone();
    assert_eq!(view.title(), "test \u{b7} Claude");
    assert_eq!(view.held().map(|h| (h.program, h.kind)), Some((Some("claude".into()), HeldAs::View)));
    assert_eq!(w.opened(&view.id), 1, "the window is told to show it");
    let seen = text(&view);
    assert!(seen.contains("Claude runs this on test"), "{seen}");
    assert!(seen.contains("not in a shell") && seen.contains("uptime"), "{seen}");
    assert!(seen.contains("Ended with exit code 0"), "{seen}");
    // It only shows: nobody types there, and it is no terminal a program could ask for.
    assert!(!view.send(b"ls\r".to_vec()));
    assert_eq!(view.send_as(Some("claude"), b"ls\r".to_vec()), Some(false));
    let listed = w.call(&claude, "list_sessions", json!({})).await.unwrap().to_string();
    assert!(!listed.contains(view.id.as_str()), "{listed}");
    let typed = w.call(&claude, "send_input", json!({"session": view.id, "text": "ls\n"})).await;
    assert!(typed.is_err());
    assert_eq!(w.runs.load(Ordering::SeqCst), 2);
    // The exit code and what arrives in pieces are shown as they are, in the same tab.
    let failed = w.run(&claude, "exit 3").await.unwrap();
    assert_eq!(failed.get("exit_code"), Some(&json!(3)));
    let slow = w.run(&claude, "slow").await.unwrap();
    assert_eq!(slow.get("stdout"), Some(&json!("one\ntwo\n")));
    assert_eq!(w.views().len(), 1, "the same tab again");
    let seen = text(&view);
    assert!(
        seen.contains("Ended with exit code 3") && seen.contains("one") && seen.contains("two"),
        "{seen}"
    );
    // Another program gets a tab of its own; a closed one is opened anew.
    let codex = w.program("codex", "Codex");
    w.run(&codex, "uptime").await.unwrap();
    assert_eq!(w.views().len(), 2);
    w.core.close_session(&view.id);
    w.run(&claude, "uptime").await.unwrap();
    let of_claude = |v: &Arc<Live>| v.held().is_some_and(|h| h.program.as_deref() == Some("claude"));
    let mine: Vec<_> = w.views().into_iter().filter(of_claude).collect();
    assert_eq!(mine.len(), 1);
    assert_ne!(mine[0].id, view.id);
    // The record says where it was shown, and holds nothing of what was printed.
    let record = w.record();
    let said =
        |e: &AuditEntry| e.reason.as_deref().is_some_and(|r| r.contains("shown in the program's own tab"));
    assert!(record.iter().any(said), "{record:?}");
    assert!(!format!("{record:?}").contains("one\\ntwo"));
}

#[tokio::test(flavor = "multi_thread")]
async fn asked_where_to_work_the_answer_is_used_and_kept_only_when_the_person_says_so() {
    let w = world().await;
    w.share_all(Mode::Allow);
    w.word(AUTONOMY, "full");
    w.word(HANDLING, "ask");
    let claude = w.program("claude", "Claude");
    // A place the question didn't offer is no answer.
    let job = w.start_run(&claude, "uptime");
    let q = w.question().await;
    let offered = q.place.clone().unwrap();
    assert!(
        offered.choices.contains(&Handling::Dedicated) && offered.choices.contains(&Handling::Background)
    );
    assert!(offered.can_remember);
    assert!(!w.core.ai_answer_at(q.id, Place::Shared("no such terminal".into()), false).unwrap());
    assert!(w.core.ai_answer_at(q.id, Place::Background, false).unwrap());
    job.await.unwrap().unwrap();
    assert!(w.views().is_empty() && w.core.ai_places().is_empty());
    // Not kept: asked again. Kept this time.
    let job = w.start_run(&claude, "uptime");
    let q = w.question().await;
    assert!(w.core.ai_answer_at(q.id, Place::Dedicated, true).unwrap());
    job.await.unwrap().unwrap();
    assert_eq!(w.views().len(), 1);
    let kept = w.core.ai_places();
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].program.as_deref(), Some("claude"));
    assert_eq!((kept[0].host.as_str(), kept[0].place), (w.host.as_str(), Handling::Dedicated));
    // From now on it isn't asked, for that program on that host.
    w.run(&claude, "uptime").await.unwrap();
    assert!(w.core.approvals.pending().is_empty());
    // Forgotten, it is asked again. A plain yes says nothing about where, so nothing runs.
    w.core.ai_forget_place(Some("claude"), &w.host).unwrap();
    assert!(w.core.ai_places().is_empty());
    let before = w.runs.load(Ordering::SeqCst);
    let job = w.start_run(&claude, "uptime");
    let q = w.question().await;
    assert!(w.core.approvals.answer(q.id, true));
    assert!(refused(&job.await.unwrap()).contains("where"));
    assert_eq!(w.runs.load(Ordering::SeqCst), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_program_gets_a_terminal_of_its_own_and_the_person_can_take_it_over() {
    let w = world().await;
    w.share_all(Mode::Allow);
    w.word(AUTONOMY, "full");
    let claude = w.program("claude", "Claude");
    let mine = w.terminal().await;
    let id = session_of(&w.call(&claude, "open_session", json!({"host": w.host})).await.unwrap());
    assert_ne!(id, mine.id, "never the terminal the person is in");
    assert!(mine.held().is_none());
    let own = w.core.session(&id).unwrap();
    assert_eq!(own.held().map(|h| (h.program, h.kind)), Some((Some("claude".into()), HeldAs::Own)));
    assert_eq!(own.title(), "test \u{b7} Claude");
    assert_eq!(w.opened(&id), 1);
    until("its terminal is ready", || own.state() == State::Ready).await;
    // Asked again, it gets the one it has.
    let again = w.call(&claude, "open_session", json!({"host": w.host})).await.unwrap();
    assert_eq!(session_of(&again), id);
    // It types there; the person doesn't, and is told so. Nothing of theirs is kept to be sent later.
    w.call(&claude, "send_input", json!({"session": id, "text": "echo from-claude\n"})).await.unwrap();
    until("what it typed came back", || text(&own).contains("from-claude")).await;
    assert!(!own.send(b"from-the-person\r".to_vec()));
    assert_eq!(w.noticed(&id, &Notice::Kept), 1);
    let shown = w.core.ai_terminal(&id).unwrap();
    assert_eq!(shown.effective.level, Some(Autonomy::Full));
    assert!(shown.paused.is_none());
    // Another program can't have it, nor type into it.
    let codex = w.program("codex", "Codex");
    let other = w.call(&codex, "send_input", json!({"session": id, "text": "id\n"})).await;
    assert!(refused(&other).contains("another AI program"));
    // The person takes it: at once it is theirs alone.
    w.core.ai_take_over(&id).unwrap();
    assert!(own.held().is_none() && own.hands().taken);
    assert!(w.core.ai_terminal(&id).is_none());
    assert!(own.send(b"typed-after\r".to_vec()));
    until("what the person typed came back", || text(&own).contains("typed-after")).await;
    let late = w.call(&claude, "send_input", json!({"session": id, "text": "echo late\n"})).await;
    assert!(refused(&late).contains("that terminal is the person's again"));
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!text(&own).contains("late"), "nothing arrives after the person took it");
    assert!(!text(&own).contains("from-the-person"), "and what was kept from them is never sent later");
    // Nor does it close it without the person: that is asked about now, like any terminal of theirs.
    let job = w.start(&claude, "close_session", json!({"session": id}));
    let q = w.question().await;
    assert_eq!(q.why, "it is a terminal the person opened");
    assert!(w.core.approvals.answer(q.id, false));
    assert!(job.await.unwrap().is_err());
    assert!(w.core.session(&id).is_some());
    // The program gets a new one of its own, never the one that was taken. Asked for twice at the same moment,
    // it is still one; and its own it closes itself.
    let (one, two) = (
        w.start(&claude, "open_session", json!({"host": w.host})),
        w.start(&claude, "open_session", json!({"host": w.host})),
    );
    let next = one.await.unwrap().unwrap();
    assert_eq!(session_of(&two.await.unwrap().unwrap()), session_of(&next));
    assert_ne!(session_of(&next), id);
    let own_now = |core: &Core| {
        let its = |s: &Arc<Live>| s.held().is_some_and(|h| h.kind == HeldAs::Own);
        core.sessions().iter().filter(|s| its(s)).count()
    };
    assert_eq!(own_now(&w.core), 1);
    w.call(&claude, "close_session", json!({"session": session_of(&next)})).await.unwrap();
    assert!(w.core.session(&session_of(&next)).is_none());
    assert_eq!(own_now(&w.core), 0);
    let record = w.record();
    assert!(record.iter().any(|e| e.event == Audited::Control && e.client == "person"), "{record:?}");
    assert!(!format!("{record:?}").contains("typed-after"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_terminal_of_the_persons_is_shared_only_by_them_and_only_when_it_is_fit() {
    let w = world().await;
    w.share_all(Mode::Allow);
    w.word(AUTONOMY, "full");
    let claude = w.program("claude", "Claude");
    let mine = w.terminal().await;
    // A rule that allows typing is no yes to this terminal: the person is asked, under every profile.
    let job = w.start(&claude, "send_input", json!({"session": mine.id, "text": "uptime\n"}));
    let q = w.question().await;
    assert_eq!(q.share.as_deref(), Some(mine.id.as_str()));
    assert!(q.what.starts_with("share this terminal with the program"), "{}", q.what);
    assert!(q.standing.is_none(), "never to be allowed for good");
    assert!(w.core.approvals.answer(q.id, false));
    assert!(job.await.unwrap().is_err());
    assert!(mine.held().is_none());
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!text(&mine).contains("uptime"));
    // From the terminal itself: what stands in the way is said, and nothing is typed, cleared or sent.
    assert_eq!(w.core.ai_share_problem(&mine.id, Some("claude")), None);
    assert!(mine.send(b"rm -rf /tmp/x".to_vec()));
    let why = w.core.ai_share_problem(&mine.id, Some("claude")).unwrap();
    assert!(why.contains("hasn't been sent"), "{why}");
    assert!(w.core.ai_share(&mine.id, Some("claude")).is_err());
    let typed = w.call(&claude, "send_input", json!({"session": mine.id, "text": "\n"})).await;
    assert!(refused(&typed).contains("hasn't been sent"), "nor by asking the person");
    assert!(w.core.approvals.pending().is_empty());
    until("the unsent line is on the screen", || text(&mine).contains("rm -rf /tmp/x")).await;
    assert!(mine.send(vec![0x03]));
    assert_eq!(w.core.ai_share_problem(&mine.id, Some("claude")), None);
    w.core.assist_broadcasting(true);
    assert!(w.core.ai_share_problem(&mine.id, Some("claude")).unwrap().contains("several terminals"));
    w.core.assist_broadcasting(false);
    mine.feed(b"\r\n[sudo] password for ana: ");
    assert!(w.core.ai_share_problem(&mine.id, Some("claude")).unwrap().contains("password"));
    mine.feed(b"\r\nana@test:~$ ");
    assert!(w.core.ai_share_problem(&mine.id, Some("nobody")).is_some(), "only to a connected program");
    // Shared: the program types there as far as the rules let it, the person not at all.
    w.core.ai_share(&mine.id, Some("claude")).unwrap();
    assert_eq!(mine.held().map(|h| (h.program, h.kind)), Some((Some("claude".into()), HeldAs::Shared)));
    assert!(w.core.ai_share_problem(&mine.id, Some("codex")).unwrap().contains("has it already"));
    w.call(&claude, "send_input", json!({"session": mine.id, "text": "echo shared\n"})).await.unwrap();
    until("what it typed came back", || text(&mine).contains("shared")).await;
    assert!(w.core.approvals.pending().is_empty());
    assert!(!mine.send(b"x".to_vec()));
    // Closing a terminal of the person's is theirs to say, too.
    w.core.ai_take_over(&mine.id).unwrap();
    let job = w.start(&claude, "close_session", json!({"session": mine.id}));
    let q = w.question().await;
    assert!(w.core.approvals.answer(q.id, false));
    assert!(job.await.unwrap().is_err());
    assert!(!mine.is_closed());
    // Sharing turned off: what is shared goes back, and nothing can be shared.
    w.core.ai_share(&mine.id, Some("claude")).unwrap();
    w.set("ai_access.share_terminals", Value::Bool(false));
    assert!(mine.held().is_none());
    let why = w.core.ai_share_problem(&mine.id, Some("claude")).unwrap();
    assert_eq!(why, "sharing terminals with AI programs is turned off");
    // The person chose that, so nobody says their organisation did.
    let p = w.core.gate().unwrap().permissions();
    assert!(!p.may_share() && !p.sharing_forbidden());
    let typed = w.call(&claude, "send_input", json!({"session": mine.id, "text": "id\n"})).await;
    assert!(typed.is_err() && w.core.approvals.pending().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_terminal_is_not_shared_with_a_program_the_rules_only_let_look() {
    let w = world().await;
    // The rule names typing among its tools, but only lets the program look.
    w.share_all(Mode::Read);
    w.word(AUTONOMY, "full");
    w.program("claude", "Claude");
    let mine = w.terminal().await;
    let why = w.core.ai_share_problem(&mine.id, Some("claude")).unwrap();
    assert_eq!(why, "your rules don't let this program type on this host");
    assert!(w.core.ai_share(&mine.id, Some("claude")).is_err());
    assert!(mine.held().is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_view_that_is_open_already_closes_by_itself_once_views_are_no_longer_kept() {
    let w = world().await;
    w.share_all(Mode::Allow);
    w.word(AUTONOMY, "full");
    w.word(HANDLING, "dedicated");
    let claude = w.program("claude", "Claude");
    w.run(&claude, "uptime").await.unwrap();
    let view = w.views().remove(0);
    assert!(!view.closes_when_resting(), "kept, as the person has it");
    // Not only the views a command ends in from now on: this one rests already.
    w.set("ai_terminals.keep_open", Value::Bool(false));
    assert!(view.closes_when_resting());
    assert!(!view.is_closed(), "after its while, not at once");
    // A terminal is never closed for anyone.
    let mine = w.terminal().await;
    assert!(!mine.closes_when_resting());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_raised_profile_ends_when_the_rules_give_its_program_nothing_to_change_there_any_more() {
    let w = world().await;
    w.share_all(Mode::Allow);
    w.word(AUTONOMY, "assisted");
    w.program("claude", "Claude");
    let gate = w.core.gate().unwrap();
    let rule =
        |mode| Grant { scope: Scope::All, tools: Tool::ALL.into_iter().collect(), mode, ..Grant::default() };
    w.core.ai_raise(Some("claude"), &w.host, Autonomy::Full, 15).unwrap();
    assert_eq!(w.level(Some("claude")), Some(Autonomy::Full));
    // A rule that still lets it change things there keeps the raise.
    w.core.set_grants(vec![rule(Mode::Ask)]).unwrap();
    assert_eq!(gate.elevations().len(), 1);
    // Only looking is left: there is nothing to raise, and the raise is over.
    w.core.set_grants(vec![rule(Mode::Read)]).unwrap();
    assert!(gate.elevations().is_empty());
    let ended = "the raised profile ended: nothing is shared there any more";
    let record = w.record();
    assert!(
        record.iter().any(|e| e.client == "shellglow"
            && e.program.as_deref() == Some("claude")
            && e.reason.as_deref() == Some(ended)),
        "{record:?}"
    );
    // The rule comes back: no raise waited for it.
    w.core.set_grants(vec![rule(Mode::Allow)]).unwrap();
    assert_eq!(w.level(Some("claude")), Some(Autonomy::Assisted));
    // A raise on a host that is deleted ends with the next look at the clock.
    w.core.ai_raise(Some("claude"), &w.host, Autonomy::Full, 15).unwrap();
    w.core.remove_hosts(std::slice::from_ref(&w.host)).unwrap();
    w.core.tick();
    assert!(gate.elevations().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn when_who_was_paused_can_not_be_read_every_program_is_paused() {
    let (claude, _) = Program::connect("claude", "Claude", 0).unwrap();
    let w = world_with(Policy::default(), |store| {
        store.set_setting("ai.programs", &vec![claude]).unwrap();
        store.set_setting("ai.paused", &"not a list of pauses").unwrap();
    })
    .await;
    w.share_all(Mode::Allow);
    let gate = w.core.gate().unwrap();
    assert!(gate.paused(Some("claude")).is_some(), "the program that was known");
    assert!(gate.paused(None).is_some(), "and those without a key");
    let said = "paused every program: who was paused couldn't be read";
    assert!(w.record().iter().any(|e| e.client == "shellglow" && e.reason.as_deref() == Some(said)));
    // A person lets go on whoever should.
    w.core.ai_resume(Some("claude")).unwrap();
    assert!(gate.paused(Some("claude")).is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_terminal_shared_from_the_windows_own_thread_waits_for_the_program_to_come_in() {
    let w = world().await;
    w.share_all(Mode::Allow);
    w.program("claude", "Claude");
    let mine = w.terminal().await;
    // The window's thread runs no async work of its own, and the program has no connection open right now.
    let (core, id) = (w.core.clone(), mine.id.clone());
    std::thread::spawn(move || core.ai_share(&id, Some("claude"))).join().unwrap().unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(mine.held().map(|h| h.kind), Some(HeldAs::Shared), "not taken back the moment it was shared");
}

#[tokio::test(flavor = "multi_thread")]
async fn stop_ends_what_a_program_does_on_a_host_and_the_kill_switch_ends_everything() {
    let w = world().await;
    w.share_all(Mode::Allow);
    w.word(AUTONOMY, "full");
    let claude = w.program("claude", "Claude");
    let opened = w.call(&claude, "open_session", json!({"host": w.host})).await.unwrap();
    let own = w.core.session(&session_of(&opened)).unwrap();
    let job = w.start_run(&claude, "hang");
    until("the command is shown running", || w.views().first().is_some_and(|v| text(v).contains("started")))
        .await;
    let view = w.views().remove(0);
    let shown = w.core.ai_terminal(&view.id).unwrap();
    assert!(shown.busy && !shown.waiting);
    let gate = w.core.gate().unwrap();
    let active = gate.active();
    assert_eq!(active.len(), 1);
    assert_eq!(w.core.ai_tab_of(&active[0]).as_deref(), Some(view.id.as_str()));
    // Stop, from the tab: the call is cancelled, its terminal there is the person's again, and it is paused.
    assert_eq!(w.core.ai_stop(&view.id).unwrap(), 1);
    assert!(matches!(job.await.unwrap(), Err(Error::Cancelled)));
    until("the view says it stopped", || text(&view).contains("Stopped here")).await;
    assert!(own.held().is_none());
    assert_eq!(gate.paused(Some("claude")).map(|p| p.why), Some(Why::Person));
    assert!(refused(&w.run(&claude, "uptime").await).contains("paused"));
    // Reading is not a change: a paused program still sees what it may see.
    assert!(w.call(&claude, "list_hosts", json!({})).await.is_ok());
    // Another program is not touched by it.
    let codex = w.program("codex", "Codex");
    w.run(&codex, "uptime").await.unwrap();
    // Only the person lets it go on.
    assert!(w.core.ai_resume(Some("claude")).unwrap());
    w.run(&claude, "uptime").await.unwrap();
    // Pause, by itself, cancels nothing that runs.
    let before = w.runs.load(Ordering::SeqCst);
    let job = w.start_run(&claude, "hang");
    until("a command runs again", || w.runs.load(Ordering::SeqCst) > before).await;
    assert!(w.core.ai_pause(Some("claude")).unwrap());
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(!job.is_finished());
    // A lower profile does: what ran alone under the higher one would be asked about now.
    w.word(AUTONOMY, "assisted");
    assert!(job.await.unwrap().is_err());
    // The kill switch: every call ends, every terminal goes back, a raised profile ends, and it stays off.
    w.core.ai_raise(Some("codex"), &w.host, Autonomy::Full, 15).unwrap();
    let before = w.runs.load(Ordering::SeqCst);
    let job = w.start_run(&codex, "hang");
    until("a command runs under the raised profile", || w.runs.load(Ordering::SeqCst) > before).await;
    let theirs = w.call(&codex, "open_session", json!({"host": w.host})).await.unwrap();
    let theirs = w.core.session(&session_of(&theirs)).unwrap();
    assert!(theirs.held().is_some());
    w.core.stop_ai().unwrap();
    assert!(job.await.unwrap().is_err());
    assert!(w.core.ai_raised().is_empty());
    assert!(theirs.held().is_none() && theirs.hands().taken);
    assert!(!w.core.settings.bool("ai_access.enabled"));
    assert!(w.call(&codex, "list_hosts", json!({})).await.is_err());
    // Turned on again by the person, nothing of before comes back by itself.
    w.core.set_ai(true).unwrap();
    assert!(w.core.ai_raised().is_empty() && theirs.held().is_none());
    assert_eq!(w.level(Some("codex")), Some(Autonomy::Assisted));
    assert!(gate.audit().verify().unwrap() > 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_program_that_works_without_a_tab_is_stopped_by_who_it_is_and_where() {
    let w = world().await;
    w.share_all(Mode::Allow);
    w.word(AUTONOMY, "full");
    w.word(HANDLING, "background");
    let claude = w.program("claude", "Claude");
    let codex = w.program("codex", "Codex");
    let before = w.runs.load(Ordering::SeqCst);
    let job = w.start_run(&claude, "hang");
    let gate = w.core.gate().unwrap();
    until("the command runs", || w.runs.load(Ordering::SeqCst) > before).await;
    let active = gate.active();
    assert_eq!(w.core.ai_tab_of(&active[0]), None, "nothing shows it");
    assert!(w.views().is_empty());
    // Another program's stop leaves it alone.
    assert_eq!(w.core.ai_stop_program(Some("codex"), Some(&w.host)).unwrap(), 0);
    assert!(!job.is_finished());
    assert_eq!(w.core.ai_stop_program(Some("claude"), Some(&w.host)).unwrap(), 1);
    assert!(matches!(job.await.unwrap(), Err(Error::Cancelled)));
    assert_eq!(gate.paused(Some("claude")).map(|p| p.why), Some(Why::Person));
    assert!(refused(&w.run(&claude, "uptime").await).contains("paused"));
    let said: Vec<String> = w.record().into_iter().filter_map(|e| e.reason).collect();
    assert!(
        said.iter().any(|r| r == "stopped the program here: 1 calls cancelled, 0 terminals taken back"),
        "{said:?}"
    );
    // Without a host it is stopped wherever it is.
    assert!(w.core.ai_resume(Some("codex")).unwrap());
    let before = w.runs.load(Ordering::SeqCst);
    let job = w.start_run(&codex, "hang");
    until("the other one's command runs", || w.runs.load(Ordering::SeqCst) > before).await;
    assert_eq!(w.core.ai_stop_program(Some("codex"), None).unwrap(), 1);
    assert!(job.await.unwrap().is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn what_a_profile_would_come_to_is_said_for_where_each_rule_reaches() {
    let w = world().await;
    w.share_all(Mode::Ask);
    w.program("claude", "Claude");
    let group = w.core.save_group(Group { name: "Staging".into(), ..Group::default() }).unwrap();
    let all = || Tool::ALL.into_iter().collect();
    w.core
        .set_grants(vec![
            Grant { scope: Scope::All, tools: all(), mode: Mode::Ask, ..Grant::default() },
            Grant {
                scope: Scope::Host(w.host.clone()),
                tools: all(),
                mode: Mode::Allow,
                programs: vec!["claude".into()],
                ..Grant::default()
            },
            Grant {
                scope: Scope::Group(group.clone()),
                tools: all(),
                mode: Mode::AskOnce,
                ..Grant::default()
            },
        ])
        .unwrap();
    let at = |profile, scope: &Scope, program| w.core.ai_preview_at(profile, scope, program).unwrap();
    let run = Tool::RunCommand;
    // Everywhere it would ask; on the one host this one program would go ahead; in the group once a session.
    let everywhere = at(Autonomy::Full, &Scope::All, None).unwrap();
    assert!(everywhere.asks.contains(&run) && !everywhere.alone.contains(&run));
    let there = at(Autonomy::Full, &Scope::Host(w.host.clone()), Some("claude")).unwrap();
    assert!(there.alone.contains(&run));
    assert_eq!(there.effective.level, Some(Autonomy::Full));
    let others = at(Autonomy::Full, &Scope::Host(w.host.clone()), Some("codex")).unwrap();
    assert!(others.asks.contains(&run), "the rule is that one program's");
    let grouped = at(Autonomy::Full, &Scope::Group(group.clone()), None).unwrap();
    assert!(grouped.asks_once.contains(&run));
    // A raise needs something to raise: where the rules share nothing, there is none, also not to look at.
    let bare = w.core.save_host(Host { address: "127.0.0.1:9".into(), ..Host::default() }).unwrap();
    w.core
        .set_grants(vec![Grant {
            scope: Scope::Host(w.host.clone()),
            tools: all(),
            mode: Mode::Ask,
            ..Grant::default()
        }])
        .unwrap();
    w.word(AUTONOMY, "assisted");
    let no = w.core.ai_raise(Some("claude"), &bare, Autonomy::Semi, 5);
    assert!(refused(&no.map(|_| Json::Null)).contains("nothing to change on this host"));
    assert!(w.core.ai_preview_raised(Autonomy::Semi, &bare, Some("claude"), 5).is_err());
    assert!(w.core.ai_raised().is_empty());
    // Where they share something it is raised, and ended as ever.
    let up = w.core.ai_raise(Some("claude"), &w.host, Autonomy::Semi, 5).unwrap();
    assert!(w.core.ai_lower(&up.id).unwrap());
    // The same call under a careful profile: the answer is the rules' own, with only the profile changed.
    let careful = at(Autonomy::Assisted, &Scope::Host(w.host.clone()), Some("claude")).unwrap();
    assert!(!careful.alone.contains(&run));
    assert_eq!(careful.effective.level, Some(Autonomy::Assisted));
    // Nothing of it is kept: asking chose no profile.
    assert_eq!(w.core.gate().unwrap().permissions().autonomy, Some(Autonomy::Assisted));
    // A host or group that isn't saved any more has nothing to say.
    assert!(at(Autonomy::Full, &Scope::Host("0000000000000000".into()), None).is_none());
    assert!(at(Autonomy::Full, &Scope::Group("0000000000000000".into()), None).is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_raised_profile_ends_with_the_lock_and_a_restart_keeps_pauses_but_no_terminal_and_no_raise() {
    let w = world().await;
    w.share_all(Mode::Allow);
    let claude = w.program("claude", "Claude");
    // Raised for this program on this host, and only there.
    let raised = w.core.ai_raise(Some("claude"), &w.host, Autonomy::Full, 15).unwrap();
    assert_eq!(raised.until - raised.made_at, 15 * 60);
    let effective = w.core.ai_preview(Some(&w.host), Some("claude")).unwrap().effective;
    assert_eq!((effective.level, effective.chosen), (Some(Autonomy::Full), Some(Autonomy::Assisted)));
    assert_eq!(effective.source, Source::Raised(raised.id.clone()));
    assert_eq!(w.level(Some("codex")), Some(Autonomy::Assisted));
    w.run(&claude, "uptime").await.unwrap();
    assert!(w.core.approvals.pending().is_empty(), "raised: not asked");
    // Locked: it is over, and stays over once unlocked.
    w.core.lock();
    assert!(w.core.ai_raised().is_empty());
    assert!(w.run(&claude, "uptime").await.is_err());
    w.core.unlock(&Secret::new(VAULT)).unwrap();
    assert!(w.core.ai_raised().is_empty());
    assert_eq!(w.level(Some("claude")), Some(Autonomy::Assisted));
    // What a restart keeps: that a program is paused, and where it should work. Not a raise, not a terminal.
    // Longer than the person set as the most is refused; they can set more, up to an hour.
    assert!(w.core.ai_raise(Some("claude"), &w.host, Autonomy::Semi, 30).is_err());
    w.set("ai_access.elevation_minutes", Value::Int(60));
    assert!(w.core.ai_raise(Some("claude"), &w.host, Autonomy::Semi, 61).is_err());
    w.core.ai_raise(Some("claude"), &w.host, Autonomy::Semi, 30).unwrap();
    assert!(w.core.ai_pause(Some("claude")).unwrap());
    w.word(HANDLING, "ask");
    let codex = w.program("codex", "Codex");
    w.core.ai_raise(Some("codex"), &w.host, Autonomy::Full, 5).unwrap();
    let job = w.start_run(&codex, "uptime");
    let q = w.question().await;
    assert!(w.core.ai_answer_at(q.id, Place::Background, true).unwrap());
    job.await.unwrap().unwrap();
    let own = session_of(&w.call(&codex, "open_session", json!({"host": w.host})).await.unwrap());
    assert!(w.core.session(&own).is_some_and(|s| s.held().is_some()));
    let saved = Store::open(&w.root.join("profile.db")).unwrap();
    let about_ai: Vec<(String, Json)> =
        saved.settings().unwrap().into_iter().filter(|(k, _)| k.starts_with("ai.")).collect();
    let said = format!("{about_ai:?}");
    assert!(!said.contains(&raised.id) && !said.contains(&own) && !said.contains(PASSWORD), "{said}");
    drop(saved);
    // Closed, and started again over the same profile.
    let World { core, events, root, host, _server, _tidy, .. } = w;
    for s in core.sessions() {
        core.close_session(&s.id);
    }
    let gone = Arc::downgrade(&core);
    drop(core);
    until("the app has closed", || gone.upgrade().is_none()).await;
    let again = core_over(&root, Policy::default(), &events);
    let gate = again.gate().unwrap();
    assert_eq!(gate.paused(Some("claude")).map(|p| p.why), Some(Why::Person));
    assert!(gate.paused(Some("codex")).is_none());
    assert!(again.ai_raised().is_empty() && gate.elevations().is_empty());
    let kept = again.ai_places();
    assert_eq!(kept.len(), 1);
    assert_eq!((kept[0].program.as_deref(), kept[0].place), (Some("codex"), Handling::Background));
    assert_eq!(gate.permissions().places, kept);
    assert!(again.sessions().is_empty(), "no terminal is anyone's after a restart");
    let level = again.ai_preview(Some(&host), Some("codex")).unwrap().effective.level;
    assert_eq!(level, Some(Autonomy::Assisted));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_organisation_has_the_last_word_on_profiles_places_limits_and_raising() {
    let policy = Policy::load(&Org(
        Layer::MachineManaged,
        vec![
            (AUTONOMY, RawValue::Str("semi".into())),
            ("ai_access.max_changes_per_window", RawValue::Dword(5)),
            ("ai_access.elevation_minutes", RawValue::Dword(10)),
            ("ai_access.session_handling_allowed", RawValue::List(vec!["dedicated".into()])),
            ("ai_access.share_terminals", RawValue::Dword(0)),
        ],
    ));
    let w = world_with(policy, |_| {}).await;
    w.share_all(Mode::Allow);
    // Lower is always the person's to choose; higher than allowed isn't.
    w.word(AUTONOMY, "assisted");
    assert_eq!(w.level(None), Some(Autonomy::Assisted));
    w.word(AUTONOMY, "full");
    let effective = w.core.ai_preview(Some(&w.host), None).unwrap().effective;
    assert_eq!((effective.level, effective.source), (Some(Autonomy::Semi), Source::Organisation));
    assert_eq!(effective.chosen, Some(Autonomy::Full), "and it is said why it is less than chosen");
    // Raising for a while doesn't get past it either, nor does it last longer than allowed.
    assert!(w.core.ai_raise(None, &w.host, Autonomy::Full, 10).is_err());
    assert!(w.core.ai_raise(None, &w.host, Autonomy::Semi, 30).is_err());
    assert!(w.core.ai_raised().is_empty());
    // Limits: the stricter of the two.
    w.set("ai_access.max_changes_per_window", Value::Int(500));
    assert_eq!(w.core.gate().unwrap().limits().per_window, Some(5));
    w.set("ai_access.max_changes_per_window", Value::Int(2));
    assert_eq!(w.core.gate().unwrap().limits().per_window, Some(2));
    // Where programs work: a way that isn't allowed is not used, whatever was chosen.
    w.word(HANDLING, "background");
    w.word(AUTONOMY, "assisted");
    let claude = w.program("claude", "Claude");
    let job = w.start_run(&claude, "uptime");
    let q = w.question().await;
    assert!(q.place.is_none(), "one way is left, so there is nothing to ask about where");
    assert!(w.core.approvals.answer(q.id, true));
    job.await.unwrap().unwrap();
    assert_eq!(w.views().len(), 1, "shown, as the organisation wants");
    // Sharing terminals is off for everyone, and it is said that the organisation decided so.
    let mine = w.terminal().await;
    assert!(w.core.gate().unwrap().permissions().sharing_forbidden());
    assert!(w.core.ai_share(&mine.id, Some("claude")).is_err());
    // What can't be a value of a setting is refused, and what was chosen before stays.
    assert!(w.core.change_setting(AUTONOMY, Value::Str("unlimited".into())).is_err());
    assert!(w.core.change_setting(HANDLING, Value::Str("everywhere".into())).is_err());
    assert!(w.core.change_setting("ai_access.max_hosts", Value::Int(0)).is_err());
    assert_eq!(w.level(None), Some(Autonomy::Assisted));
}

#[tokio::test(flavor = "multi_thread")]
async fn what_the_organisation_only_recommends_is_where_a_person_starts_and_never_more_than_the_default() {
    let recommended = Policy::load(&Org(
        Layer::MachineRecommended,
        vec![
            (AUTONOMY, RawValue::Str("full".into())),
            (HANDLING, RawValue::Str("background".into())),
            ("ai_access.max_changes_per_window", RawValue::Dword(10)),
            ("ai_access.max_hosts", RawValue::Dword(8)),
        ],
    ));
    // A higher profile can't be recommended: everyone starts with Assisted, and the organisation is told that
    // its value was left out.
    assert!(recommended.problems().iter().any(|p| p.key == AUTONOMY), "{:?}", recommended.problems());
    let w = world_with(recommended, |_| {}).await;
    let p = w.core.gate().unwrap().permissions();
    assert_eq!((p.autonomy, p.handling()), (Some(Autonomy::Assisted), Some(Handling::Background)));
    // A recommended limit makes the start stricter, never looser.
    assert_eq!((p.limits.per_window, p.limits.hosts), (Some(10), Some(1)));
    // It is the person's to change, both ways.
    w.word(AUTONOMY, "full");
    w.word(HANDLING, "dedicated");
    w.set("ai_access.max_changes_per_window", Value::Int(40));
    let p = w.core.gate().unwrap().permissions();
    assert_eq!((p.autonomy, p.handling()), (Some(Autonomy::Full), Some(Handling::Dedicated)));
    assert_eq!(p.limits.per_window, Some(40));
    // Given up, it is where it started; and a person who chose nothing is not "as before".
    w.core.reset_setting(AUTONOMY).unwrap();
    w.core.reset_setting("ai_access.max_changes_per_window").unwrap();
    let p = w.core.gate().unwrap().permissions();
    assert_eq!((p.autonomy, p.limits.per_window), (Some(Autonomy::Assisted), Some(10)));
    assert!(!w.core.ai_as_before());
}

// A profile written by v0.3.1, the last version before there were profiles to choose from (see the fixture).

/// Ten minutes after that profile turned AI access on.
const THEN: i64 = 1_765_000_600;
const OLD_AI_ACCESS: &str = include_str!("../../../tests/fixtures/profile-v0.3.1-ai-access.sql");

struct Old {
    core: Arc<Core>,
    root: PathBuf,
    _tidy: Tidy,
}

/// A profile as an earlier version left it, with `more` on top, and Shellglow started on it at [`THEN`].
fn old_profile(more: &str) -> Old {
    let root = std::env::temp_dir().join(format!("sy-autonomy-{}", shellglow_core::model::new_id()));
    std::fs::create_dir_all(&root).unwrap();
    let db = rusqlite::Connection::open(root.join("profile.db")).unwrap();
    db.execute_batch(include_str!("../../../tests/fixtures/profile-v0.2.0.sql")).unwrap();
    db.execute_batch(more).unwrap();
    drop(db);
    let core = core_at(&root, Policy::default(), &Arc::default(), Arc::new(ManualClock::new(THEN)));
    Old { core, _tidy: Tidy(root.clone()), root }
}

impl Old {
    /// A setting as it is written in the profile.
    fn row(&self, key: &str) -> Option<String> {
        let db = rusqlite::Connection::open(self.root.join("profile.db")).unwrap();
        db.query_row("SELECT json FROM setting WHERE key = ?1", [key], |r| r.get(0)).ok()
    }
    fn rules(&self) -> PermissionSet {
        self.core.gate().unwrap().permissions()
    }
}

/// What the fixture wrote for a setting.
fn written(key: &str) -> String {
    let db = rusqlite::Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE TABLE setting (key TEXT PRIMARY KEY, json TEXT NOT NULL)").unwrap();
    db.execute_batch(OLD_AI_ACCESS).unwrap();
    db.query_row("SELECT json FROM setting WHERE key = ?1", [key], |r| r.get(0)).unwrap()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Said {
    Allow,
    Ask,
    Deny,
}

#[derive(Clone, Copy, Debug)]
enum On {
    Nowhere,
    One,
    Two,
}

/// What the rules say to one call.
fn said(p: &PermissionSet, program: Option<&str>, tool: Tool, on: On, about: &str) -> Said {
    let host = |id: &str, groups: &[&str]| HostScope {
        id: id.into(),
        address: format!("{id}.invalid"),
        groups: groups.iter().map(|g| (*g).to_string()).collect(),
    };
    let host = match on {
        On::Nowhere => None,
        On::One => Some(host("one", &["child", "parent"])),
        On::Two => Some(host("two", &[])),
    };
    let mut r = Request::new(tool, host, THEN);
    r.program = program.map(str::to_string);
    match tool {
        Tool::RunCommand | Tool::SendInput => r.command = Some(about.into()),
        Tool::ListFiles | Tool::ReadFile | Tool::WriteFile | Tool::DeleteFile => r.path = Some(about.into()),
        _ => {}
    }
    match p.decide(&r) {
        Decision::Allow => Said::Allow,
        Decision::Ask(_) => Said::Ask,
        Decision::Deny(_) => Said::Deny,
    }
}

/// Calls, and what that version's rules said to each: whether the program has a rule at all, what the rule
/// lets through, a command allowed for good, a rule that ran out.
const BEFORE: &[(Option<&str>, Tool, On, &str, Said)] = &[
    (Some("claude"), Tool::ListHosts, On::Nowhere, "", Said::Allow),
    (None, Tool::ReadFile, On::Two, "/etc/hostname", Said::Allow),
    (Some("claude"), Tool::RunCommand, On::One, "uptime", Said::Allow),
    (Some("claude"), Tool::RunCommand, On::One, "df -h", Said::Allow),
    (Some("claude"), Tool::RunCommand, On::One, "rm -rf /srv", Said::Deny),
    (Some("codex"), Tool::RunCommand, On::One, "uptime", Said::Deny),
    (None, Tool::RunCommand, On::One, "uptime", Said::Deny),
    (Some("codex"), Tool::SendInput, On::One, "ls\n", Said::Ask),
    (Some("codex"), Tool::SendInput, On::One, "shutdown -h now\n", Said::Deny),
    (Some("claude"), Tool::SendInput, On::One, "sudo systemctl restart app\n", Said::Allow),
    (Some("codex"), Tool::SendInput, On::One, "sudo systemctl restart app\n", Said::Ask),
    (Some("codex"), Tool::WriteFile, On::One, "/tmp/x", Said::Ask),
    (Some("codex"), Tool::WriteFile, On::Two, "/srv/app/config.yml", Said::Ask),
    (Some("codex"), Tool::WriteFile, On::Two, "/srv/app/secrets/key", Said::Deny),
    (Some("codex"), Tool::WriteFile, On::Two, "/etc/passwd", Said::Deny),
    (Some("codex"), Tool::DeleteFile, On::Two, "/srv/app/old.log", Said::Ask),
    (Some("claude"), Tool::RunCommand, On::Two, "uptime", Said::Deny),
    (Some("claude"), Tool::OpenSession, On::One, "", Said::Deny),
];

#[tokio::test(flavor = "multi_thread")]
async fn a_profile_of_the_version_before_means_what_it_meant() {
    let old = old_profile(OLD_AI_ACCESS);
    assert!(old.core.ai_as_before() && old.core.ai_profile_unchosen());
    let p = old.rules();
    // No profile, no limit, commands out of sight: nothing that wasn't there before.
    assert_eq!((p.autonomy, p.limits, p.handling()), (None, Limits::NONE, Some(Handling::Background)));
    for (program, tool, on, about, before) in BEFORE {
        assert_eq!(said(&p, *program, *tool, *on, about), *before, "{program:?} {tool:?} {on:?} {about:?}");
    }
    // It is on because it was on, and what was connected and allowed for good still is.
    assert!(old.core.settings.bool("ai_access.enabled"));
    let programs = old.core.programs();
    let known: Vec<_> = programs.iter().map(|p| (p.id.as_str(), p.name.as_str())).collect();
    assert_eq!(known, [("claude", "Claude Code"), ("codex", "Codex")]);
    assert!(written("ai.programs").contains(&programs[0].key_hash), "the key it has still opens");
    assert_eq!(old.core.standing().len(), 1);
    // What that version wrote is left as it wrote it, and saving the rules again writes the same.
    for key in ["ai.grants", "ai.programs", "ai.standing", "ai.turned_on", "ai_access.enabled"] {
        assert_eq!(old.row(key), Some(written(key)), "{key}");
    }
    let again: Json = serde_json::to_value(old.core.grants()).unwrap();
    assert_eq!(again, serde_json::from_str::<Json>(&written("ai.grants")).unwrap());
    // Only this is new: that it was used before, and that commands stay out of sight. No profile was chosen
    // for the person.
    assert_eq!(old.row("ai.as_before").as_deref(), Some("true"));
    assert_eq!(old.row(HANDLING).as_deref(), Some("\"background\""));
    assert_eq!(old.row(AUTONOMY), None);
    // Choosing a profile never gives more than those rules did; the highest gives exactly as much.
    for (profile, same) in [("assisted", false), ("semi", false), ("full", true)] {
        old.core.change_setting(AUTONOMY, Value::Str(profile.into())).unwrap();
        let p = old.rules();
        for (program, tool, on, about, before) in BEFORE {
            let now = said(&p, *program, *tool, *on, about);
            assert!(now >= *before, "{profile}: {program:?} {tool:?} {about:?} was {before:?}, is {now:?}");
            assert!(!same || now == *before, "{profile}: {program:?} {tool:?} {about:?}");
        }
    }
    // The choice ended the earlier state, and starting again changes nothing about that.
    assert_eq!(old.row("ai.as_before").as_deref(), Some("false"));
    let Old { core, root, _tidy } = old;
    let gone = Arc::downgrade(&core);
    drop(core);
    until("the app has closed", || gone.upgrade().is_none()).await;
    let again = core_at(&root, Policy::default(), &Arc::default(), Arc::new(ManualClock::new(THEN + 60)));
    assert!(!again.ai_as_before() && !again.ai_profile_unchosen());
    assert_eq!(again.gate().unwrap().permissions().autonomy, Some(Autonomy::Full));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_profile_that_had_ai_access_turned_off_stays_off() {
    let off = format!("{OLD_AI_ACCESS}\nUPDATE setting SET json = 'false' WHERE key = 'ai_access.enabled';");
    let old = old_profile(&off);
    assert!(old.core.ai_as_before());
    assert!(!old.core.settings.bool("ai_access.enabled"));
    let p = old.rules();
    for (program, tool, on, about, _) in BEFORE {
        assert_eq!(said(&p, *program, *tool, *on, about), Said::Deny, "{program:?} {tool:?} {about:?}");
    }
    assert_eq!(old.row("ai_access.enabled").as_deref(), Some("false"));
    // The rules are kept for when the person turns it on.
    assert_eq!(old.core.grants().len(), 5);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_profile_that_never_used_ai_access_starts_careful_and_off() {
    let old = old_profile("");
    assert!(!old.core.ai_as_before() && !old.core.ai_profile_unchosen());
    let p = old.rules();
    assert_eq!((p.autonomy, p.handling()), (Some(Autonomy::Assisted), Some(Handling::Dedicated)));
    assert_eq!((p.limits.per_window, p.limits.hosts), (Some(50), Some(1)));
    assert!(!old.core.settings.bool("ai_access.enabled"));
    assert_eq!(old.row("ai_access.enabled"), None, "nothing was turned on, or written as if chosen");
    assert_eq!((old.row(AUTONOMY), old.row(HANDLING)), (None, None));
    assert_eq!(old.row("ai.as_before").as_deref(), Some("false"));
    // What the profile held before is as it was.
    assert_eq!(old.core.settings.int("ssh.keepalive_secs"), 42);
    assert_eq!(old.core.hosts().len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_a_host_types_when_it_connects_is_typed_in_a_programs_terminal_too_and_first() {
    let w = world().await;
    w.share_all(Mode::Allow);
    w.word(AUTONOMY, "full");
    // The host's own start: typed for every connection, whoever the terminal listens to.
    let snippet =
        Snippet { label: "start".into(), script: "echo host-start-line".into(), ..Snippet::default() };
    let id = w.core.store.put(&snippet).unwrap();
    let mut h = w.core.host(&w.host).unwrap();
    h.options.startup_snippet = Some(id);
    w.core.save_host(h).unwrap();
    let claude = w.program("claude", "Claude");
    let own = session_of(&w.call(&claude, "open_session", json!({"host": w.host})).await.unwrap());
    let s = w.core.session(&own).unwrap();
    until("its terminal is ready", || s.state() == State::Ready).await;
    // Until that is typed, the program waits its turn and is told so.
    let early = w.call(&claude, "send_input", json!({"session": own, "text": "echo too-early\n"})).await;
    let waited = match &early {
        Err(why) => {
            assert!(why.to_string().contains("still being set up"), "{why}");
            true
        }
        // Only where this test itself was held up for longer than the host's start takes.
        Ok(_) => {
            assert!(!s.setting_up());
            false
        }
    };
    until("the host's start was typed", || text(&s).contains("host-start-line")).await;
    until("and is done", || !s.setting_up()).await;
    assert!(!waited || !text(&s).contains("too-early"));
    w.call(&claude, "send_input", json!({"session": own, "text": "echo in-turn\n"})).await.unwrap();
    until("the program typed after it", || text(&s).contains("in-turn")).await;
    let seen = text(&s);
    assert!(seen.find("host-start-line") < seen.find("in-turn"), "{seen}");
    // Run by hand, a snippet is the person's typing: kept back while the program holds the terminal.
    w.core.type_snippet(&own, "echo by-hand", &BTreeMap::new()).unwrap();
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(!text(&s).contains("by-hand"));
    assert_eq!(w.noticed(&own, &Notice::Kept), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_ninth_host_gets_a_view_by_closing_the_one_that_was_quiet_longest() {
    let w = world().await;
    w.share_all(Mode::Allow);
    w.word(AUTONOMY, "full");
    let claude = w.program("claude", "Claude");
    let mut hosts = vec![w.host.clone()];
    for n in 1..9 {
        let mut h = w.core.host(&w.host).unwrap();
        h.id = String::new();
        h.label = format!("test {n}");
        hosts.push(w.core.save_host(h).unwrap());
    }
    for host in &hosts[..8] {
        w.call(&claude, "run_command", json!({"host": host, "command": "uptime"})).await.unwrap();
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    assert_eq!(w.views().len(), 8);
    let first = w.views().into_iter().find(|v| v.host.as_deref() == Some(hosts[0].as_str())).unwrap();
    let ninth = w.call(&claude, "run_command", json!({"host": hosts[8], "command": "uptime"})).await.unwrap();
    assert_eq!(ninth.get("exit_code"), Some(&json!(0)));
    until("the view that was quiet longest is closed", || first.is_closed()).await;
    assert_eq!(w.views().iter().filter(|v| !v.is_closed()).count(), 8);
    assert!(w.views().iter().any(|v| v.host.as_deref() == Some(hosts[8].as_str())));
    assert!(w.core.gate().unwrap().paused(Some("claude")).is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn turning_ai_access_off_in_settings_gives_every_terminal_back_too() {
    let w = world().await;
    w.share_all(Mode::Allow);
    w.word(AUTONOMY, "full");
    let claude = w.program("claude", "Claude");
    let own = session_of(&w.call(&claude, "open_session", json!({"host": w.host})).await.unwrap());
    let s = w.core.session(&own).unwrap();
    assert!(s.held().is_some());
    // Not the switch on the AI access page: the setting itself, as giving up one's own choice does.
    w.core.reset_setting("ai_access.enabled").unwrap();
    assert!(!w.core.settings.bool("ai_access.enabled"));
    assert!(s.held().is_none(), "the terminal is the person's again");
    assert!(w.call(&claude, "list_hosts", json!({})).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn closing_a_view_ends_no_yes_given_for_the_session() {
    let w = world().await;
    w.share_all(Mode::AskOnce);
    w.word(AUTONOMY, "semi");
    let claude = w.program("claude", "Claude");
    let job = w.start_run(&claude, "uptime");
    let q = w.question().await;
    assert!(w.core.approvals.answer(q.id, true));
    job.await.unwrap().unwrap();
    // Closing the view that showed it changes nothing about that yes: a view is no session of the host's.
    let view = w.views().remove(0);
    w.core.close_session(&view.id);
    let job = w.start_run(&claude, "uptime");
    until("it ran, or a question waits", || job.is_finished() || !w.core.approvals.pending().is_empty())
        .await;
    assert!(w.core.approvals.pending().is_empty(), "asked again");
    job.await.unwrap().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_saved_in_a_run_never_passes_for_use_before_there_were_profiles() {
    let w = world().await;
    assert!(!w.core.ai_as_before());
    // As if it couldn't be written down when this run started.
    let row = || {
        let db = rusqlite::Connection::open(w.root.join("profile.db")).unwrap();
        db.query_row("SELECT json FROM setting WHERE key = 'ai.as_before'", [], |r| r.get::<_, String>(0))
            .ok()
    };
    {
        let db = rusqlite::Connection::open(w.root.join("profile.db")).unwrap();
        assert_eq!(db.execute("DELETE FROM setting WHERE key = 'ai.as_before'", []).unwrap(), 1);
    }
    assert_eq!(row(), None);
    // The first thing saved that an earlier version could have saved too writes it down first: as it was
    // found at the start, not as the profile looks once the rule is there.
    w.share_all(Mode::Allow);
    assert_eq!(row().as_deref(), Some("false"));
    assert!(!w.core.ai_as_before() && !w.core.ai_profile_unchosen());

    // So does every other way of saving such a thing: the switch by its setting, a program, turning it off.
    type Way = (&'static str, fn(&World));
    let ways: [Way; 3] = [
        ("turned on in the settings", |w| w.set("ai_access.enabled", Value::Bool(true))),
        ("a program connected", |w| drop(w.core.connect_program("codex", "Codex").unwrap())),
        ("turned off", |w| w.core.set_ai(false).unwrap()),
    ];
    for (what, save) in ways {
        let w = world().await;
        let db = rusqlite::Connection::open(w.root.join("profile.db")).unwrap();
        let row = || {
            db.query_row("SELECT json FROM setting WHERE key = 'ai.as_before'", [], |r| r.get::<_, String>(0))
                .ok()
        };
        assert_eq!(db.execute("DELETE FROM setting WHERE key = 'ai.as_before'", []).unwrap(), 1, "{what}");
        save(&w);
        assert_eq!(row().as_deref(), Some("false"), "{what}");
        assert!(!w.core.ai_as_before() && !w.core.ai_profile_unchosen(), "{what}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn what_the_rules_come_to_is_said_while_ai_access_is_off_and_where_the_organisation_names_hosts_or_programs()
 {
    let run = Tool::RunCommand;
    let w = world().await;
    w.share_all(Mode::Allow);
    w.word(AUTONOMY, "full");
    // On, with nothing named by an organisation: exactly what a call gets.
    let on = w.core.ai_outline(None).unwrap();
    assert_eq!((on.closed, on.hosts_named, on.programs_named), (None, false, false));
    assert_eq!(on.preview, w.core.ai_preview(None, None).unwrap());
    assert!(on.preview.alone.contains(&run));
    // Under another profile, only the profile differs. Nothing is chosen by asking.
    let careful = w.core.ai_outline(Some(Autonomy::Assisted)).unwrap();
    assert!(careful.preview.asks.contains(&run));
    assert_eq!(w.core.gate().unwrap().permissions().autonomy, Some(Autonomy::Full));
    // Off, a call gets nothing. The outline still says what the rules give, and that it is off.
    w.core.set_ai(false).unwrap();
    assert!(w.core.ai_preview(None, None).unwrap().refused.contains(&run));
    let off = w.core.ai_outline(None).unwrap();
    assert_eq!((off.closed, off.lifts), (Some("AI access is off"), true));
    assert_eq!(off.preview, on.preview);
    // Stopped with the kill switch: the same, in its own words.
    w.core.set_ai(true).unwrap();
    w.core.stop_ai().unwrap();
    let stopped = w.core.ai_outline(None).unwrap();
    assert_eq!((stopped.closed, stopped.lifts), (Some("AI access was stopped with the kill switch"), true));
    assert_eq!(stopped.preview, on.preview);

    // The organisation names the programs and the hosts. For every program on every host, the lines are the
    // rules' own, and it is said that they count for those programs and hosts only.
    let named = Policy::load(&Org(
        Layer::MachineManaged,
        vec![
            ("ai_access.allowed_programs", RawValue::List(vec!["claude".into()])),
            ("ai_access.allowed_hosts", RawValue::List(vec!["10.*".into()])),
        ],
    ));
    let w = world_with(named, |_| {}).await;
    // The same lists, when the person's own choice: said the same way.
    w.share_all(Mode::Allow);
    w.word(AUTONOMY, "full");
    w.program("claude", "Claude");
    let all = w.core.ai_outline(None).unwrap();
    assert_eq!((all.closed, all.hosts_named, all.programs_named), (None, true, true));
    assert!(all.preview.alone.contains(&run));
    assert!(
        w.core.ai_preview(None, None).unwrap().refused.contains(&run),
        "a program without a key isn't named"
    );
    // Where one host or one program is meant, the organisation's list is asked: this host isn't on it.
    let here = w.core.ai_preview_at(Autonomy::Full, &Scope::Host(w.host.clone()), Some("claude")).unwrap();
    assert!(here.unwrap().refused.contains(&run));
    let codex = w.core.ai_preview_at(Autonomy::Full, &Scope::All, Some("codex")).unwrap();
    assert!(codex.unwrap().refused.contains(&run), "a program the organisation doesn't name");
    let claude = w.core.ai_preview_at(Autonomy::Full, &Scope::All, Some("claude")).unwrap();
    assert!(claude.unwrap().alone.contains(&run));

    // Turned off by the organisation: turning it on changes nothing, and nothing is said to be allowed.
    let off = Policy::load(&Org(Layer::MachineManaged, vec![("ai_access.enabled", RawValue::Dword(0))]));
    let w = world_with(off, |_| {}).await;
    w.core
        .set_grants(vec![Grant {
            scope: Scope::All,
            tools: Tool::ALL.into_iter().collect(),
            mode: Mode::Allow,
            ..Grant::default()
        }])
        .unwrap();
    let never = w.core.ai_outline(None).unwrap();
    assert_eq!((never.closed, never.lifts), (Some("AI access is turned off by your organisation"), false));
    assert_eq!(never.preview.refused.len(), Tool::ALL.len());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_kept_answer_goes_with_the_program_or_the_host_it_was_about() {
    let w = world().await;
    w.share_all(Mode::Allow);
    w.word(AUTONOMY, "full");
    w.word(HANDLING, "ask");
    let w = &w;
    let keep = |claude: Program| async move {
        let job = w.start_run(&claude, "uptime");
        let q = w.question().await;
        assert!(q.place.is_some());
        assert!(w.core.ai_answer_at(q.id, Place::Background, true).unwrap());
        job.await.unwrap().unwrap();
        assert_eq!(w.core.ai_places().len(), 1);
    };
    keep(w.program("claude", "Claude")).await;
    // The program is disconnected. One connected under that name later is asked again.
    w.core.forget_program("claude").unwrap();
    assert!(w.core.ai_places().is_empty());
    keep(w.program("claude", "Claude")).await;
    // The host is deleted: nothing is kept about a host that isn't there.
    w.core.remove_hosts(std::slice::from_ref(&w.host)).unwrap();
    w.core.tick();
    assert!(w.core.ai_places().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_view_stays_under_a_command_and_closes_once_nothing_has_run_in_it_for_its_while() {
    let w = world().await;
    w.share_all(Mode::Allow);
    w.word(AUTONOMY, "full");
    w.word(HANDLING, "dedicated");
    w.set("ai_terminals.keep_open", Value::Bool(false));
    let rest = Duration::from_millis(300);
    w.core.ai_views_rest_for(rest);
    let claude = w.program("claude", "Claude");
    // A command that doesn't end is shown first. One that ends beside it, in the same view, starts the view's
    // watch: the view stays for as long as the first runs, however long that is.
    let job = w.start_run(&claude, "hang");
    until("the command runs", || w.runs.load(Ordering::SeqCst) == 1).await;
    w.run(&claude, "uptime").await.unwrap();
    assert_eq!(w.views().len(), 1);
    let view = w.views().remove(0);
    assert!(view.closes_when_resting());
    tokio::time::sleep(rest * 4).await;
    assert!(!view.is_closed(), "a command runs in it");
    assert_eq!(w.views().len(), 1);
    // Stopped: nothing runs in it any more, and after its while it closes by itself.
    let gate = w.core.gate().unwrap();
    for id in gate.active().iter().map(|a| a.id) {
        gate.cancel(id);
    }
    assert!(job.await.unwrap().is_err());
    // That is told last, once the view is closed and gone from the list.
    until("the view closed by itself", || w.closed(&view.id) == 1).await;
    assert!(view.is_closed() && w.views().is_empty());
}
