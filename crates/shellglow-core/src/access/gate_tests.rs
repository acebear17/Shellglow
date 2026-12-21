// SPDX-License-Identifier: GPL-3.0-only
//! The gate, tested from the outside.

use super::*;
use crate::fs::BoxFuture;
use crate::{Error, Result};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

mod ways;

const NOW: i64 = 1_800_000_000;
const KEY: &str = "-----BEGIN OPENSSH PRIVATE KEY-----\nsecretbody\n-----END OPENSSH PRIVATE KEY-----";

#[derive(Default)]
struct Fake {
    did: Mutex<Vec<String>>,
    hang: AtomicBool,
    dropped: Arc<AtomicBool>,
    /// The session `s-db` was closed.
    gone: AtomicBool,
    /// Snippets are turned off.
    no_snippets: AtomicBool,
    /// Listing snippets is refused by the vault, with this refusal.
    vault_refuses: Mutex<Option<crate::error::VaultError>>,
    /// The host `web` runs Windows.
    windows: AtomicBool,
    /// Shellglow is locked.
    is_locked: AtomicBool,
    /// Who each terminal listens to, once a test says terminals are kept track of ([`Fake::track`]). Until then
    /// the fake is a workspace that keeps no track, as before there was any of it.
    hands: Mutex<Option<HashMap<String, Control>>>,
    /// The turn each terminal is held for: it moves with every change of hands, as a real one's does.
    turns: Mutex<HashMap<String, u64>>,
    /// Terminals the program opened: their id and host.
    opened: Mutex<Vec<(String, String)>>,
    /// Terminals of the person's that could be shared, by host.
    offered: Mutex<Vec<(String, Candidate)>>,
    /// Nothing can be shown: there is no window.
    no_views: AtomicBool,
    /// The pauses last handed over to be saved.
    saved: Mutex<Vec<(Option<String>, Pause)>>,
    /// The remembered places last handed over to be saved.
    kept: Mutex<Vec<Remembered>>,
    /// Terminals aren't ready to be typed into yet.
    not_yet: AtomicBool,
    /// The record that fills up the moment a terminal is handed over, when a test wants that.
    full_after_hand: Mutex<Option<Arc<MemorySink>>>,
}

struct OnDrop(Arc<AtomicBool>);
impl Drop for OnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

impl Fake {
    fn note(&self, what: impl Into<String>) {
        self.did.lock().unwrap().push(what.into());
    }
    fn did(&self) -> Vec<String> {
        self.did.lock().unwrap().clone()
    }
    /// From now on the fake knows who each terminal listens to: the person, until it is handed over.
    fn track(&self) {
        self.hands.lock().unwrap().get_or_insert_with(HashMap::new);
    }
    fn set_control(&self, session: &str, control: Control) {
        let mut hands = self.hands.lock().unwrap();
        let all = hands.get_or_insert_with(HashMap::new);
        if all.get(session) != Some(&control) {
            self.moved(session);
        }
        all.insert(session.into(), control);
    }
    fn moved(&self, session: &str) {
        *self.turns.lock().unwrap().entry(session.into()).or_default() += 1;
    }
    fn host_of(&self, session: &str) -> Option<String> {
        match session {
            "s-web" => Some("web".into()),
            "s-db" => Some("db".into()),
            other => self.opened.lock().unwrap().iter().find(|(id, _)| id == other).map(|(_, h)| h.clone()),
        }
    }
    fn count(&self, start: &str) -> usize {
        self.did().iter().filter(|d| d.starts_with(start)).count()
    }
}

fn ready<'a, T: Send + 'a>(v: T) -> BoxFuture<'a, Result<T>> {
    Box::pin(async move { Ok(v) })
}

fn host(id: &str, group: &str) -> HostInfo {
    HostInfo {
        id: id.into(),
        label: format!("{id}-label"),
        address: format!("{id}.example.org"),
        protocol: "ssh".into(),
        os: "ubuntu".into(),
        groups: vec![group.into()],
        ..HostInfo::default()
    }
}

impl Workspace for Fake {
    fn stopped(&self) {}
    fn locked(&self) -> bool {
        self.is_locked.load(Ordering::SeqCst)
    }
    fn asks_secret(&self, _: &str) -> bool {
        false
    }
    fn list_hosts(&self) -> BoxFuture<'_, Result<Vec<HostInfo>>> {
        self.note("list_hosts");
        let mut web = host("web", "prod");
        if self.windows.load(Ordering::SeqCst) {
            web.os = "windows".into();
        }
        ready(vec![web, host("db", "data")])
    }
    fn list_sessions(&self) -> BoxFuture<'_, Result<Vec<SessionInfo>>> {
        let s = |id: &str, host: Option<&str>| SessionInfo {
            id: id.into(),
            title: format!("{id} title"),
            host: host.map(str::to_string),
            protocol: "ssh".into(),
        };
        let mut all = vec![s("s-web", Some("web")), s("s-db", Some("db")), s("s-local", None)];
        all.extend(self.opened.lock().unwrap().iter().map(|(id, host)| s(id, Some(host))));
        if self.gone.load(Ordering::SeqCst) {
            all.retain(|s| s.id != "s-db");
        }
        ready(all)
    }
    fn read_terminal<'a>(&'a self, session: &'a str, lines: usize) -> BoxFuture<'a, Result<String>> {
        self.note(format!("read {session} {lines}"));
        ready(format!("$ cat key\n{KEY}\npassword=hunter2\nghp_abcdefghijklmnopqrstuvwxyz\nvault-value-1"))
    }
    fn run_command<'a>(
        &'a self,
        host: &'a str,
        command: &'a str,
        _: Duration,
    ) -> BoxFuture<'a, Result<CommandOutput>> {
        self.note(format!("run {host} {command}"));
        Box::pin(async move {
            if self.hang.load(Ordering::SeqCst) {
                let _dropped = OnDrop(self.dropped.clone());
                std::future::pending::<()>().await;
            }
            if command == "long" {
                // Output that was cut off just inside a saved secret.
                return Ok(CommandOutput {
                    stdout: format!("{}vault-v", "a".repeat(100)),
                    cut: true,
                    ..CommandOutput::default()
                });
            }
            if command == "fail" {
                return Err(Error::Connect("password=hunter2 was wrong".into()));
            }
            Ok(CommandOutput {
                stdout: format!("ok token=abc123 {KEY}"),
                stderr: "AKIAIOSFODNN7EXAMPLE".into(),
                exit_code: Some(0),
                cut: false,
            })
        })
    }
    fn send_input<'a>(&'a self, session: &'a str, text: &'a str) -> BoxFuture<'a, Result<()>> {
        if self.not_yet.load(Ordering::SeqCst) {
            return Box::pin(async {
                Err(Error::Busy("that terminal is still being set up; try again in a moment".into()))
            });
        }
        self.note(format!("send {session} {text:?}"));
        ready(())
    }
    fn resolve_path<'a>(&'a self, _: &'a str, path: &'a str) -> BoxFuture<'a, Result<String>> {
        ready(match path {
            "/srv/app/link" => "/etc/shadow".to_string(),
            "/srv/app/out" => "/opt/other/x".to_string(),
            p => p.replacen('~', "/home/joe", 1),
        })
    }
    fn list_files<'a>(&'a self, host: &'a str, path: &'a str) -> BoxFuture<'a, Result<Vec<FileInfo>>> {
        self.note(format!("list {host} {path}"));
        ready(vec![FileInfo { name: "a.txt".into(), kind: "file".into(), size: 1, modified: None }])
    }
    fn read_file<'a>(&'a self, host: &'a str, path: &'a str, max: usize) -> BoxFuture<'a, Result<Vec<u8>>> {
        self.note(format!("read_file {host} {path}"));
        let mut data = match path {
            "/srv/app/bin" => vec![0xff, 0xfe, 0, 1],
            "/srv/app/euro" => "a€".into(),
            _ => format!("api_key: abc123\n{KEY}").into_bytes(),
        };
        data.truncate(max);
        ready(data)
    }
    fn write_file<'a>(&'a self, host: &'a str, path: &'a str, data: &'a [u8]) -> BoxFuture<'a, Result<()>> {
        self.note(format!("write {host} {path} {}", data.len()));
        ready(())
    }
    fn list_forwards(&self) -> BoxFuture<'_, Result<Vec<ForwardInfo>>> {
        let f =
            |id: &str, host: &str| ForwardInfo { id: id.into(), host: host.into(), ..ForwardInfo::default() };
        ready(vec![f("f-web", "web"), f("f-db", "db")])
    }
    fn start_forward<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<()>> {
        self.note(format!("start {id}"));
        ready(())
    }
    fn stop_forward<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<()>> {
        self.note(format!("stop {id}"));
        ready(())
    }
    fn list_snippets(&self) -> BoxFuture<'_, Result<Vec<SnippetInfo>>> {
        if self.no_snippets.load(Ordering::SeqCst) {
            return Box::pin(async { Err(Error::Denied("snippets are off".into())) });
        }
        if let Some(why) = self.vault_refuses.lock().unwrap().clone() {
            return Box::pin(async { Err(Error::Vault(why)) });
        }
        let s = |id: &str, script: &str, targets: &[&str]| SnippetInfo {
            id: id.into(),
            label: id.into(),
            script: script.into(),
            targets: targets.iter().map(|t| t.to_string()).collect(),
        };
        ready(vec![
            s("ok", "uptime", &[]),
            s("bad", "uptime; reboot", &[]),
            s("leaky", "login --password hunter2", &[]),
            s("dbonly", "df -h", &["db"]),
            s("webonly", "free -m", &["web"]),
            s("where", "echo '{{host}}' {{dir:/srv}}", &[]),
            s("asks", "ls {{dir}}", &[]),
        ])
    }
    fn open_session<'a>(&'a self, host: &'a str) -> BoxFuture<'a, Result<String>> {
        self.note(format!("open {host}"));
        ready(format!("s-new-{host}"))
    }
    fn close_session<'a>(&'a self, session: &'a str) -> BoxFuture<'a, Result<()>> {
        self.note(format!("close {session}"));
        ready(())
    }
    fn close_own_session<'a>(
        &'a self,
        session: &'a str,
        program: Option<&'a str>,
    ) -> BoxFuture<'a, Result<()>> {
        if let Some(all) = &*self.hands.lock().unwrap() {
            let theirs =
                matches!(all.get(session), Some(Control::Program { id, .. }) if id.as_deref() == program);
            if !theirs {
                return Box::pin(async {
                    Err(Error::Denied("that terminal doesn't listen to this program any more".into()))
                });
            }
        }
        self.close_session(session)
    }
    fn upload_file<'a>(
        &'a self,
        host: &'a str,
        local: &'a std::path::Path,
        remote: &'a str,
    ) -> BoxFuture<'a, Result<u64>> {
        self.note(format!("upload {host} {} {remote}", local.file_name().unwrap().to_string_lossy()));
        ready(1)
    }
    fn download_file<'a>(
        &'a self,
        host: &'a str,
        remote: &'a str,
        local: &'a std::path::Path,
    ) -> BoxFuture<'a, Result<u64>> {
        self.note(format!("download {host} {remote} {}", local.file_name().unwrap().to_string_lossy()));
        ready(1)
    }
    fn delete_file<'a>(&'a self, host: &'a str, path: &'a str) -> BoxFuture<'a, Result<()>> {
        self.note(format!("delete {host} {path}"));
        ready(())
    }
    fn used_by(&self, session: &str, program: &str) {
        self.note(format!("used {session} by {program:?}"));
    }
    fn control(&self, session: &str) -> Control {
        match &*self.hands.lock().unwrap() {
            None => Control::Untracked,
            Some(all) => {
                all.get(session).cloned().unwrap_or(Control::Person { barred: false, blocker: None })
            }
        }
    }
    fn turn(&self, session: &str) -> u64 {
        self.turns.lock().unwrap().get(session).copied().unwrap_or(0)
    }
    fn shareable(&self, host: &str) -> Vec<Candidate> {
        // Only what is the person's to share right now, where track is kept.
        let free = |c: &Candidate| {
            matches!(
                self.control(&c.session),
                Control::Untracked | Control::Person { barred: false, blocker: None }
            )
        };
        let offered = self.offered.lock().unwrap();
        offered.iter().filter(|(h, c)| h == host && free(c)).map(|(_, c)| c.clone()).collect()
    }
    fn hand_over(&self, session: &str, to: &Holder) -> Result<()> {
        let mut hands = self.hands.lock().unwrap();
        let Some(all) = hands.as_mut() else { return Ok(()) };
        match all.get(session) {
            Some(Control::Program { id, .. }) if *id != to.id => {
                Err(Error::Denied("another AI program is using that terminal".into()))
            }
            Some(Control::Person { blocker: Some(why), .. }) => Err(Error::Denied((*why).into())),
            _ => {
                // The same program again has it already, in the turn it had it.
                if !matches!(all.get(session), Some(Control::Program { .. })) {
                    self.moved(session);
                }
                all.insert(session.into(), Control::Program { id: to.id.clone(), own: false });
                drop(hands);
                self.note(format!("hand {session} to {:?} ({})", to.id, to.name));
                if let Some(sink) = &*self.full_after_hand.lock().unwrap() {
                    sink.fail(true);
                }
                Ok(())
            }
        }
    }
    fn send_input_as<'a>(
        &'a self,
        session: &'a str,
        text: &'a str,
        program: Option<&'a str>,
        turn: u64,
    ) -> BoxFuture<'a, Result<()>> {
        if let Some(all) = &*self.hands.lock().unwrap() {
            let theirs =
                matches!(all.get(session), Some(Control::Program { id, .. }) if id.as_deref() == program);
            if !theirs {
                return Box::pin(async {
                    Err(Error::Denied("that terminal doesn't listen to this program".into()))
                });
            }
            if self.turn(session) != turn {
                return Box::pin(async { Err(Error::Busy(super::gate::LINE_ANEW.into())) });
            }
        }
        self.send_input(session, text)
    }
    fn open_session_for<'a>(&'a self, host: &'a str, to: &'a Holder) -> BoxFuture<'a, Result<String>> {
        let mut hands = self.hands.lock().unwrap();
        let Some(all) = hands.as_mut() else {
            drop(hands);
            return self.open_session(host);
        };
        // One of its own per host, handed back while it still has it.
        let id = format!("s-{host}-of-{}", to.id.as_deref().unwrap_or("nobody"));
        let reused = matches!(all.get(&id), Some(Control::Program { .. }));
        all.insert(id.clone(), Control::Program { id: to.id.clone(), own: true });
        drop(hands);
        if !reused {
            let mut opened = self.opened.lock().unwrap();
            opened.retain(|(old, _)| *old != id);
            opened.push((id.clone(), host.into()));
        }
        self.note(format!("open {host} for {:?}{}", to.id, if reused { " again" } else { "" }));
        ready(id)
    }
    fn run_shown<'a>(
        &'a self,
        host: &'a str,
        command: &'a str,
        timeout: Duration,
        by: &'a Holder,
    ) -> BoxFuture<'a, Result<CommandOutput>> {
        if self.no_views.load(Ordering::SeqCst) {
            return Box::pin(async { Err(Error::Unsupported("commands can't be shown here".into())) });
        }
        self.note(format!("show {host} {command} for {:?}", by.id));
        self.run_command(host, command, timeout)
    }
    fn take_back(&self, session: &str) {
        self.note(format!("take back {session}"));
        if let Some(all) = self.hands.lock().unwrap().as_mut() {
            all.insert(session.into(), Control::Person { barred: true, blocker: None });
            self.moved(session);
        }
    }
    fn let_go(&self, program: Option<Option<&str>>, host: Option<&str>) -> usize {
        self.note(format!("let go {program:?} {host:?}"));
        let mut hands = self.hands.lock().unwrap();
        let Some(all) = hands.as_mut() else { return 0 };
        let mut n = 0;
        for (session, control) in all.iter_mut() {
            let Control::Program { id, .. } = control else { continue };
            let theirs = program.is_none_or(|p| id.as_deref() == p);
            let there = host.is_none_or(|h| self.host_of(session).as_deref() == Some(h));
            if theirs && there {
                *control = Control::Person { barred: true, blocker: None };
                self.moved(session);
                n += 1;
            }
        }
        n
    }
    fn pauses_changed(&self, all: &[(Option<String>, Pause)]) {
        *self.saved.lock().unwrap() = all.to_vec();
    }
    fn places_changed(&self, all: &[Remembered]) {
        *self.kept.lock().unwrap() = all.to_vec();
    }
}

/// A folder of this computer shared with AI programs, holding `up.txt`.
fn shared_folder() -> std::path::PathBuf {
    use std::sync::atomic::AtomicUsize;
    static N: AtomicUsize = AtomicUsize::new(0);
    let n = N.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("shellglow-gate-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("up.txt"), b"hello").unwrap();
    dir
}

struct VaultValues;
impl Scrub for VaultValues {
    fn scrub(&self, text: &str) -> String {
        text.replace("vault-value-1", "[redacted]")
    }
}

struct World {
    gate: Arc<Gate>,
    fake: Arc<Fake>,
    sink: Arc<MemorySink>,
    clock: Arc<ManualClock>,
    queue: Arc<ApprovalQueue>,
}

fn grant(scope: Scope, mode: Mode) -> Grant {
    Grant { scope, mode, tools: Tool::ALL.into_iter().collect(), ..Grant::default() }
}

fn options() -> GateOptions {
    GateOptions { approval_timeout: Duration::from_secs(5), ..GateOptions::default() }
}

fn world(grants: Vec<Grant>) -> World {
    world_with(grants, options())
}

fn world_with(grants: Vec<Grant>, options: GateOptions) -> World {
    let fake = Arc::new(Fake::default());
    let sink = Arc::new(MemorySink::new());
    let clock = Arc::new(ManualClock::new(NOW));
    let queue = Arc::new(ApprovalQueue::new());
    let mut permissions = PermissionSet::with_grants(grants);
    permissions.enable(NOW);
    let gate = Gate::new(GateParts {
        workspace: fake.clone(),
        permissions,
        audit: Audit::open(sink.clone(), clock.clone()).unwrap(),
        approver: queue.clone(),
        clock: clock.clone(),
        scrub: Arc::new(VaultValues),
        options,
    });
    World { gate, fake, sink, clock, queue }
}

impl World {
    async fn call(&self, tool: &str, args: Value) -> Result<Value> {
        self.gate.call(tool, args).await
    }
    fn record(&self) -> String {
        self.sink.lines().unwrap().join("\n")
    }
    fn events(&self) -> Vec<Event> {
        let all = self.gate.audit().query(&AuditFilter::default()).unwrap();
        all.iter().map(|e| e.event).filter(|e| *e != Event::Received).collect()
    }
    async fn until(&self, test: impl Fn(&World) -> bool) {
        for _ in 0..400 {
            if test(self) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("it never happened");
    }
    fn start(&self, tool: &'static str, args: Value) -> tokio::task::JoinHandle<Result<Value>> {
        let gate = self.gate.clone();
        tokio::spawn(async move { gate.call(tool, args).await })
    }
}

fn denied(r: &Result<Value>) -> bool {
    matches!(r, Err(Error::Denied(_)))
}

fn every_call() -> Vec<(&'static str, Value)> {
    every_call_in(&shared_folder())
}

fn every_call_in(folder: &std::path::Path) -> Vec<(&'static str, Value)> {
    let up = folder.join("up.txt").to_string_lossy().into_owned();
    let down = folder.join("down.txt").to_string_lossy().into_owned();
    vec![
        ("list_hosts", json!({})),
        ("list_sessions", json!({})),
        ("read_terminal", json!({"session": "s-web"})),
        ("run_command", json!({"host": "web", "command": "uptime"})),
        ("send_input", json!({"session": "s-web", "text": "uptime\n"})),
        ("list_files", json!({"host": "web", "path": "/srv/app"})),
        ("read_file", json!({"host": "web", "path": "/srv/app/x"})),
        ("write_file", json!({"host": "web", "path": "/srv/app/x", "content": "hello"})),
        ("list_forwards", json!({})),
        ("start_forward", json!({"forward": "f-web"})),
        ("stop_forward", json!({"forward": "f-web"})),
        ("list_snippets", json!({})),
        ("run_snippet", json!({"host": "web", "snippet": "ok"})),
        ("open_session", json!({"host": "web"})),
        ("close_session", json!({"session": "s-web"})),
        ("upload_file", json!({"host": "web", "local": up, "remote": "/srv/app/up.txt"})),
        ("download_file", json!({"host": "web", "remote": "/srv/app/x", "local": down})),
        ("delete_file", json!({"host": "web", "path": "/srv/app/x"})),
    ]
}

#[tokio::test]
async fn off_means_nothing_happens_but_it_is_recorded() {
    let w = world(vec![grant(Scope::All, Mode::Allow)]);
    w.gate.update(PermissionSet::disable);
    for (tool, args) in every_call() {
        assert!(denied(&w.call(tool, args).await), "{tool}");
    }
    assert!(w.fake.did().is_empty(), "{:?}", w.fake.did());
    // The first refusal is written; the same again only counted, so trying again and again can't fill the
    // record. The count is written with the next one after a minute.
    assert_eq!(w.events().iter().filter(|e| **e == Event::Denied).count(), 1);
    assert!(!w.record().contains("more calls were refused"));
    w.clock.advance(61);
    assert!(denied(&w.call("list_hosts", json!({})).await));
    assert!(w.record().contains("17 more calls were refused"), "{}", w.record());
    assert!(w.gate.permitted_tools(None).is_empty());
    // Turning it on again writes what was counted.
    assert!(denied(&w.call("list_hosts", json!({})).await));
    w.gate.update(|p| p.enable(NOW));
    assert!(w.record().contains("1 more calls were refused"), "{}", w.record());
}

#[tokio::test]
async fn every_tool_works_when_allowed_and_is_recorded() {
    let w = world(vec![grant(Scope::All, Mode::Allow)]);
    let folder = shared_folder();
    w.gate.update(|p| p.local_folders = vec![folder.clone()]);
    for (tool, args) in every_call_in(&folder) {
        assert!(w.call(tool, args).await.is_ok(), "{tool}");
        assert_eq!(w.events().split_off(w.events().len() - 2), [Event::Allowed, Event::Finished]);
    }
    assert_eq!(w.gate.audit().verify().unwrap(), 54);
    assert!(w.gate.active().is_empty());
    let did = w.fake.did();
    for d in [
        "run web uptime",
        "send s-web \"uptime\\n\"",
        "write web /srv/app/x 5",
        "start f-web",
        "stop f-web",
        "open web",
        "used s-new-web by \"\"",
        "used s-web by \"\"",
        "close s-web",
        "upload web up.txt /srv/app/up.txt",
        "download web /srv/app/x down.txt",
        "delete web /srv/app/x",
    ] {
        assert!(did.iter().any(|x| x == d), "{d}: {did:?}");
    }
    let _ = std::fs::remove_dir_all(folder);
}

#[tokio::test]
async fn transfers_stay_inside_shared_folders_and_tiers() {
    // ADR 0021 R3.
    let w = world(vec![grant(Scope::All, Mode::Allow)]);
    let folder = shared_folder();
    let other = shared_folder();
    let up =
        |dir: &std::path::Path| json!({"host": "web", "local": dir.join("up.txt"), "remote": "/srv/app/u"});
    let down =
        |dir: &std::path::Path| json!({"host": "web", "remote": "/srv/app/x", "local": dir.join("d.txt")});
    // Nothing is shared by default.
    assert!(denied(&w.call("upload_file", up(&folder)).await));
    assert!(denied(&w.call("download_file", down(&folder)).await));
    w.gate.update(|p| p.local_folders = vec![folder.clone()]);
    assert!(w.call("upload_file", up(&folder)).await.is_ok());
    assert!(denied(&w.call("upload_file", up(&other)).await));
    assert!(denied(&w.call("download_file", down(&other)).await));
    // Deleting follows the path rules.
    for bad in ["~/.ssh/authorized_keys", "/etc/shadow", "/srv/app/link"] {
        assert!(denied(&w.call("delete_file", json!({"host": "web", "path": bad})).await), "{bad}");
    }
    // Policy without the transfer tier refuses every transfer tool.
    w.gate.update(|p| {
        p.tighten(&AccessPolicy {
            allowed_tiers: Some([Tier::Read, Tier::Act].into()),
            ..AccessPolicy::default()
        });
    });
    for (tool, args) in every_call_in(&folder) {
        let refused = denied(&w.call(tool, args).await);
        let transfer = Tool::from_id(tool).unwrap().tier() == Tier::Transfer;
        assert_eq!(refused, transfer, "{tool}");
    }
    assert!(!w.fake.did().iter().any(|d| d.starts_with("delete")));
    let _ = std::fs::remove_dir_all(folder);
    let _ = std::fs::remove_dir_all(other);
}

#[tokio::test]
async fn no_secret_reaches_an_answer_or_the_record() {
    let w = world(vec![grant(Scope::All, Mode::Allow)]);
    let folder = shared_folder();
    w.gate.update(|p| p.local_folders = vec![folder.clone()]);
    let mut seen = String::new();
    for (tool, args) in every_call_in(&folder) {
        seen += &w.call(tool, args).await.unwrap().to_string();
    }
    for args in [
        json!({"host": "web", "command": "login --password hunter2"}),
        json!({"host": "web", "command": "fail"}),
        json!({"host": "web", "command": "echo vault-value-1"}),
    ] {
        match w.call("run_command", args).await {
            Ok(v) => seen += &v.to_string(),
            Err(e) => seen += &e.to_string(),
        }
    }
    let _ = w.call("send_input", json!({"session": "s-web", "text": "sesame-9000\n"})).await;
    let _ = w.call("run_command", json!({"host": "web", "password": "hunter2"})).await;
    let _ = w.call("ghp_abcdefghijklmnopqrstuvwxyz", json!({})).await;
    let record = w.record();
    for secret in ["secretbody", "hunter2", "abc123", "AKIAIOSFODNN7EXAMPLE", "ghp_abcdef", "vault-value-1"] {
        assert!(!seen.contains(secret), "{secret} was returned");
        assert!(!record.contains(secret), "{secret} was recorded: {record}");
    }
    assert!(!record.contains("sesame-9000"));
    // Command output is never recorded at all.
    assert!(!record.contains("exit_code") && !record.contains("ok token"));
}

#[tokio::test]
async fn lists_show_only_shared_hosts() {
    let w = world(vec![grant(Scope::Group("prod".into()), Mode::Allow)]);
    let text = |v: Value| v.to_string();
    assert!(!text(w.call("list_hosts", json!({})).await.unwrap()).contains("db"));
    let sessions = text(w.call("list_sessions", json!({})).await.unwrap());
    assert!(sessions.contains("s-web") && !sessions.contains("s-db") && !sessions.contains("s-local"));
    let forwards = text(w.call("list_forwards", json!({})).await.unwrap());
    assert!(forwards.contains("f-web") && !forwards.contains("f-db"));
    // And nothing else reaches the others; unknown and unshared look the same.
    let mut said = Vec::new();
    for (tool, args) in [
        ("run_command", json!({"host": "db", "command": "uptime"})),
        ("run_command", json!({"host": "nope", "command": "uptime"})),
        ("read_terminal", json!({"session": "s-db"})),
        ("read_terminal", json!({"session": "s-local"})),
        ("read_terminal", json!({"session": "nope"})),
        ("start_forward", json!({"forward": "f-db"})),
        ("start_forward", json!({"forward": "nope"})),
        ("read_file", json!({"host": "db", "path": "/x"})),
    ] {
        let r = w.call(tool, args).await;
        assert!(denied(&r), "{tool}");
        said.push(r.unwrap_err().to_string());
    }
    said.dedup();
    assert_eq!(said.len(), 1);
}

#[tokio::test]
async fn a_host_turned_off_disappears_from_lists() {
    let w = world(vec![grant(Scope::All, Mode::Allow), grant(Scope::Host("db".into()), Mode::Off)]);
    let hosts = w.call("list_hosts", json!({})).await.unwrap().to_string();
    assert!(hosts.contains("web") && !hosts.contains("db"));
    assert!(denied(&w.call("run_command", json!({"host": "db", "command": "uptime"})).await));
}

#[tokio::test]
async fn a_person_is_asked_and_their_answer_counts() {
    let w = world(vec![grant(Scope::All, Mode::Ask)]);
    let call = w.start("run_command", json!({"host": "web", "command": "touch a\u{1b}[2Kb\u{202e}"}));
    w.until(|w| !w.queue.pending().is_empty()).await;
    let q = w.gate.pending();
    // The host by its id, which the window turns into the name it has now.
    assert_eq!((q.len(), q[0].tool, q[0].host.as_deref()), (1, Tool::RunCommand, Some("web")));
    // What the person sees can't play tricks.
    assert!(
        !q[0].what.contains('\u{1b}') && !q[0].what.contains('\u{202e}') && q[0].what.contains("\\u{1b}")
    );
    assert!(w.gate.active()[0].waiting_for_person);
    assert!(!w.fake.did().iter().any(|d| d.starts_with("run")));
    assert!(w.queue.answer(q[0].id, true));
    assert!(call.await.unwrap().is_ok());
    assert_eq!(w.events(), [Event::Asked, Event::Approved, Event::Finished]);

    let call = w.start("run_command", json!({"host": "web", "command": "touch c"}));
    w.until(|w| !w.queue.pending().is_empty()).await;
    assert!(w.queue.answer(w.queue.pending()[0].id, false));
    assert!(denied(&call.await.unwrap()));
    assert_eq!(w.events()[3..], [Event::Asked, Event::Refused]);
    assert!(!w.fake.did().iter().any(|d| d.contains("touch c")));
    // Looking needs no question.
    assert!(w.call("list_hosts", json!({})).await.is_ok());
    assert!(w.gate.pending().is_empty() && w.queue.pending().is_empty());
}

#[tokio::test]
async fn no_answer_means_no() {
    struct Silent;
    impl Approver for Silent {
        fn ask(&self, _: ApprovalRequest) -> BoxFuture<'_, bool> {
            Box::pin(std::future::pending())
        }
    }
    let fake = Arc::new(Fake::default());
    let clock = Arc::new(ManualClock::new(NOW));
    let mut permissions = PermissionSet::with_grants(vec![grant(Scope::All, Mode::Ask)]);
    permissions.enable(NOW);
    let gate = Gate::new(GateParts {
        workspace: fake.clone(),
        permissions,
        audit: Audit::open(Arc::new(MemorySink::new()), clock.clone()).unwrap(),
        approver: Arc::new(Silent),
        clock,
        scrub: Arc::new(NoScrub),
        options: GateOptions { approval_timeout: Duration::from_millis(50), ..GateOptions::default() },
    });
    let r = gate.call("run_command", json!({"host": "web", "command": "uptime"})).await;
    assert!(denied(&r));
    assert!(!fake.did().iter().any(|d| d.starts_with("run")));
    assert!(gate.pending().is_empty());
}

#[tokio::test]
async fn a_yes_is_worthless_once_the_rules_changed() {
    for change in [0, 1, 2] {
        let mut g = grant(Scope::All, Mode::Ask);
        g.expires_at = Some(NOW + 60);
        let w = world(vec![g]);
        let call = w.start("run_command", json!({"host": "web", "command": "uptime"}));
        w.until(|w| !w.queue.pending().is_empty()).await;
        let id = w.queue.pending()[0].id;
        match change {
            0 => w.clock.advance(61),
            1 => w.gate.kill(),
            _ => w.gate.update(|p| p.grants.clear()),
        }
        w.queue.answer(id, true);
        assert!(call.await.unwrap().is_err(), "{change}");
        assert!(!w.fake.did().iter().any(|d| d.starts_with("run")), "{change}");
    }
}

#[tokio::test]
async fn the_page_hears_when_a_program_first_comes_in_and_whatever_else_it_shows_changes() {
    let w = world(vec![grant(Scope::All, Mode::Allow)]);
    let mut heard = w.gate.status();
    let moved = |heard: &mut tokio::sync::watch::Receiver<u64>| {
        let changed = heard.has_changed().unwrap();
        heard.mark_unchanged();
        changed
    };
    let (codex, _key) = crate::access::Program::connect("codex", "Codex", NOW).unwrap();
    w.gate.set_programs(vec![codex.clone()]);
    assert!(moved(&mut heard), "set up");
    assert!(!w.gate.has_seen("codex"));
    w.gate.saw(&codex);
    assert!(moved(&mut heard), "came in for the first time");
    assert!(w.gate.has_seen("codex"));
    w.gate.saw(&codex);
    assert!(!moved(&mut heard), "the same program with the same key again: nothing new to show");
    // Set up again with a new key: coming in with it is news again.
    let (again, _key) = crate::access::Program::connect("codex", "Codex", NOW).unwrap();
    w.gate.set_programs(vec![again.clone()]);
    assert!(moved(&mut heard));
    w.gate.saw(&again);
    assert!(moved(&mut heard), "came in with its new key");
    // The kill switch, and each call on record.
    w.gate.kill();
    assert!(moved(&mut heard), "stopped");
    w.gate.release();
    assert!(moved(&mut heard));
    w.call("list_hosts", json!({})).await.unwrap();
    assert!(moved(&mut heard), "a call is on record");
    // The tools a program is offered are told only of rules: coming in isn't one.
    let mut rules = w.gate.watch();
    rules.mark_unchanged();
    w.gate.saw(&codex);
    w.call("list_hosts", json!({})).await.unwrap();
    assert!(!rules.has_changed().unwrap());
}

#[tokio::test]
async fn the_kill_switch_stops_running_calls_and_refuses_new_ones() {
    let w = world(vec![grant(Scope::All, Mode::Allow)]);
    w.fake.hang.store(true, Ordering::SeqCst);
    let call = w.start("run_command", json!({"host": "web", "command": "uptime"}));
    w.until(|w| w.fake.did().iter().any(|d| d.starts_with("run"))).await;
    assert_eq!(w.gate.active().len(), 1);
    w.gate.kill();
    assert!(matches!(call.await.unwrap(), Err(Error::Cancelled)));
    assert!(w.fake.dropped.load(Ordering::SeqCst));
    assert!(w.gate.active().is_empty());
    let before = w.fake.did().len();
    for (tool, args) in every_call() {
        assert!(denied(&w.call(tool, args).await), "{tool}");
    }
    assert_eq!(w.fake.did().len(), before);
    assert!(w.events().contains(&Event::Cancelled) && w.events().contains(&Event::Control));
    w.gate.release();
    assert!(w.call("list_hosts", json!({})).await.is_ok());
    assert!(w.gate.audit().verify().is_ok());
}

#[tokio::test]
async fn one_call_can_be_stopped_and_a_dropped_call_is_recorded() {
    let w = world(vec![grant(Scope::All, Mode::Allow)]);
    w.fake.hang.store(true, Ordering::SeqCst);
    let call = w.start("run_command", json!({"host": "web", "command": "uptime"}));
    w.until(|w| w.fake.did().iter().any(|d| d.starts_with("run"))).await;
    assert!(w.gate.cancel(w.gate.active()[0].id));
    assert!(matches!(call.await.unwrap(), Err(Error::Cancelled)));
    let call = w.start("run_command", json!({"host": "web", "command": "uptime"}));
    w.until(|w| w.fake.did().iter().filter(|d| d.starts_with("run")).count() == 2).await;
    call.abort();
    let _ = call.await;
    assert!(w.gate.active().is_empty());
    assert_eq!(w.events(), [Event::Allowed, Event::Cancelled, Event::Allowed, Event::Cancelled]);
}

#[tokio::test]
async fn tightening_stops_calls_it_refuses() {
    let w = world(vec![
        grant(Scope::Host("web".into()), Mode::Allow),
        grant(Scope::Host("db".into()), Mode::Allow),
    ]);
    w.fake.hang.store(true, Ordering::SeqCst);
    let call = w.start("run_command", json!({"host": "web", "command": "uptime"}));
    w.until(|w| w.fake.did().iter().any(|d| d.starts_with("run"))).await;
    w.gate.update(|p| p.grants.retain(|g| g.scope != Scope::Host("db".into())));
    assert_eq!(w.gate.active().len(), 1);
    w.gate
        .update(|p| drop(p.tighten(&AccessPolicy { max_mode: Some(Mode::Read), ..AccessPolicy::default() })));
    assert!(matches!(call.await.unwrap(), Err(Error::Cancelled)));
}

#[tokio::test]
async fn a_call_that_cannot_be_recorded_does_not_happen() {
    for mode in [Mode::Allow, Mode::Ask] {
        let w = world(vec![grant(Scope::All, mode)]);
        w.sink.fail(true);
        for (tool, args) in every_call() {
            assert!(denied(&w.call(tool, args).await), "{tool}");
        }
        let did = w.fake.did();
        assert!(did.iter().all(|d| d == "list_hosts"), "{did:?}");
    }
    // An answer that can't be recorded is kept back.
    let w = world(vec![grant(Scope::All, Mode::Ask)]);
    let call = w.start("run_command", json!({"host": "web", "command": "uptime"}));
    w.until(|w| !w.queue.pending().is_empty()).await;
    w.sink.fail(true);
    w.queue.answer(w.queue.pending()[0].id, true);
    assert!(denied(&call.await.unwrap()));
    assert!(!w.fake.did().iter().any(|d| d.starts_with("run")));
}

#[tokio::test]
async fn links_cannot_lead_out_of_shared_folders() {
    let mut g = grant(Scope::All, Mode::Allow);
    g.path_allow = vec!["/srv/app".into(), "/home/joe/ok".into()];
    g.path_deny = vec!["/home/joe/ok/private".into()];
    let w = world(vec![g]);
    let get = |p: &str| w.gate.call("read_file", json!({"host": "web", "path": p}));
    assert!(get("/srv/app/x").await.is_ok());
    assert!(get("~/ok/x").await.is_ok());
    for bad in [
        "/srv/app/link",
        "/srv/app/out",
        "/srv/app/../x",
        "~/ok/private/x",
        "~/other",
        "/etc/shadow",
        "~/.ssh/id_rsa",
    ] {
        assert!(denied(&get(bad).await), "{bad}");
    }
    let did = w.fake.did();
    assert_eq!(did.iter().filter(|d| d.starts_with("read_file")).count(), 2, "{did:?}");
    assert!(did.contains(&"read_file web /home/joe/ok/x".to_string()));
}

#[tokio::test]
async fn only_text_is_read_and_hidden_values_are_never_written_back() {
    let w = world(vec![grant(Scope::All, Mode::Allow)]);
    let r = w.call("read_file", json!({"host": "web", "path": "/srv/app/bin"})).await;
    assert!(matches!(r, Err(Error::Unsupported(_))));
    let r =
        w.call("read_file", json!({"host": "web", "path": "/srv/app/euro", "max_bytes": 2})).await.unwrap();
    assert_eq!(r["text"], "a");
    let r = w
        .call("write_file", json!({"host": "web", "path": "/srv/app/x", "content": "password=[redacted]"}))
        .await;
    assert!(r.is_err());
    assert!(!w.fake.did().iter().any(|d| d.starts_with("write")));
}

#[tokio::test]
async fn commands_cannot_be_typed_in_halves() {
    let mut g = grant(Scope::All, Mode::Allow);
    g.command_deny = vec!["^reboot".into()];
    let w = world(vec![g]);
    let half = w.start("send_input", json!({"session": "s-web", "text": "reb"}));
    w.until(|w| !w.queue.pending().is_empty()).await;
    w.queue.answer(w.queue.pending()[0].id, true);
    assert!(half.await.unwrap().is_ok());
    assert!(denied(&w.call("send_input", json!({"session": "s-web", "text": "oot\n"})).await));
    // Another session has its own line.
    assert!(w.call("send_input", json!({"session": "s-db", "text": "oot\n"})).await.is_ok());
    for bad in ["reboot\n", "ls; reboot\r", "ls\nreboot\n"] {
        assert!(denied(&w.call("send_input", json!({"session": "s-db", "text": bad})).await), "{bad:?}");
    }
    assert!(!w.fake.did().iter().any(|d| d.contains("oot") && d.contains("s-web")));
    // Nor over the end of a line that goes on.
    let half = w.start("send_input", json!({"session": "s-web2", "text": "x"}));
    drop(half);
    let w = world(vec![{
        let mut g = grant(Scope::All, Mode::Allow);
        g.command_deny = vec!["^reboot".into()];
        g
    }]);
    let half = w.start("send_input", json!({"session": "s-web", "text": "reb\\\n"}));
    w.until(|w| !w.queue.pending().is_empty()).await;
    w.queue.answer(w.queue.pending()[0].id, true);
    assert!(half.await.unwrap().is_ok());
    let rest = w.start("send_input", json!({"session": "s-web", "text": "oot\n"}));
    w.until(|w| rest.is_finished() || !w.queue.pending().is_empty()).await;
    assert!(!w.fake.did().iter().any(|d| d.contains("oot")));
}

#[tokio::test]
async fn a_call_is_on_record_before_anything_is_done_for_it() {
    let w = world(vec![grant(Scope::All, Mode::Allow)]);
    let _ = w.call("read_file", json!({"host": "web", "path": "/srv/app/x"})).await;
    let all = w.gate.audit().query(&AuditFilter::default()).unwrap();
    assert_eq!(all[0].event, Event::Received);
    assert_eq!(all[0].detail.as_deref(), Some("host: web, path: /srv/app/x"));
}

#[tokio::test]
async fn snippets_meet_the_same_rules_as_commands() {
    let mut g = grant(Scope::All, Mode::Allow);
    g.command_allow = vec!["uptime".into()];
    let w = world(vec![g]);
    assert!(w.call("run_snippet", json!({"host": "web", "snippet": "ok"})).await.is_ok());
    assert!(denied(&w.call("run_snippet", json!({"host": "web", "snippet": "bad"})).await));
    assert!(w.call("run_snippet", json!({"host": "web", "snippet": "nope"})).await.is_err());
    assert_eq!(w.fake.did().iter().filter(|d| d.starts_with("run")).count(), 1);
}

#[tokio::test]
async fn bad_arguments_and_unknown_tools_are_refused_and_recorded() {
    let w = world(vec![grant(Scope::All, Mode::Allow)]);
    for (tool, args) in [
        ("nope", json!({})),
        ("run_command", json!({"host": "web"})),
        ("run_command", json!({"host": "web", "command": "uptime", "extra": 1})),
        ("run_command", json!("uptime")),
        ("send_input", json!({"session": "s-web", "text": ""})),
        ("list_hosts", json!({"x": 1})),
        ("read_file", json!({"host": "web", "path": "/a\u{0}b"})),
    ] {
        assert!(w.call(tool, args.clone()).await.is_err(), "{tool} {args}");
    }
    assert_eq!(w.events(), [Event::Denied; 7]);
}

#[tokio::test]
async fn too_many_calls_at_once_are_refused() {
    let w = world(vec![grant(Scope::All, Mode::Allow)]);
    w.fake.hang.store(true, Ordering::SeqCst);
    // Assistants that gave no key share the limit of one program, so they can't take every place.
    let most = GateOptions::default().max_calls_per_program;
    let calls: Vec<_> =
        (0..most).map(|_| w.start("run_command", json!({"host": "web", "command": "uptime"}))).collect();
    w.until(|w| w.fake.did().iter().filter(|d| d.starts_with("run")).count() == most).await;
    assert!(denied(&w.call("list_hosts", json!({})).await));
    w.gate.kill();
    for c in calls {
        assert!(c.await.unwrap().is_err());
    }
}

#[tokio::test]
async fn the_end_of_output_that_was_cut_off_is_left_out() {
    let w = world(vec![grant(Scope::All, Mode::Allow)]);
    let r = w.call("run_command", json!({"host": "web", "command": "long"})).await.unwrap();
    assert_eq!(r["cut"], true);
    let out = r["stdout"].as_str().unwrap();
    assert!(!out.contains('v') && out.starts_with("aaaa"), "{out}");
}

#[tokio::test]
async fn watchers_hear_about_changes() {
    let w = world(vec![grant(Scope::All, Mode::Allow)]);
    let mut changes = w.gate.watch();
    assert!(!changes.has_changed().unwrap());
    w.gate.kill();
    assert!(changes.has_changed().unwrap());
    changes.mark_unchanged();
    w.gate.update(|p| p.grants.clear());
    assert!(changes.has_changed().unwrap());
}

#[tokio::test]
async fn huge_commands_are_checked_quickly() {
    let w = world(vec![grant(Scope::All, Mode::Allow)]);
    let huge = "a ".repeat(8000);
    let start = std::time::Instant::now();
    for command in [
        format!("eval {huge}"),
        format!("ls {}", "/a b ".repeat(3000)),
        "\"$(".repeat(4000),
        "'a b' ".repeat(2700),
    ] {
        let _ = tokio::time::timeout(
            Duration::from_millis(1),
            w.call("run_command", json!({"host": "web", "command": command})),
        )
        .await;
    }
    assert!(start.elapsed() < Duration::from_secs(20), "{:?}", start.elapsed());
}

#[tokio::test]
async fn naming_a_saved_secret_is_put_on_record_and_stops_everything_in_the_end() {
    let w = world(vec![grant(Scope::All, Mode::Allow)]);
    let guess = "vault-value-1";
    for _ in 0..3 {
        let r =
            w.gate.call("run_command", json!({ "host": "web", "command": format!("echo {guess}") })).await;
        assert!(!format!("{r:?}").contains(guess));
    }
    assert!(w.gate.permissions().kill_switch);
    let noted = w.sink.lines().unwrap().iter().filter(|l| l.contains("it named a saved")).count();
    assert_eq!(noted, 3);
    // Wrong arguments don't come back either.
    w.gate.release();
    let r = w.gate.call("run_command", json!({ "host": "a", "frob": "x" })).await;
    assert!(!format!("{r:?}").contains("frob"));
}

#[tokio::test]
async fn what_a_person_cannot_read_cannot_be_allowed_by_them() {
    let w = world(vec![grant(Scope::All, Mode::Ask)]);
    let text = "x\n".repeat(5000);
    let r = w.gate.call("write_file", json!({ "host": "a", "path": "/srv/app/x", "content": text })).await;
    assert!(denied(&r));
    assert!(w.gate.pending().is_empty());
}

#[tokio::test]
async fn ask_once_asks_the_first_time_until_that_hosts_session_closes() {
    // ADR 0021 R2.
    let w = world(vec![grant(Scope::All, Mode::AskOnce)]);
    let from = |program: &'static str, tool: &'static str, args: Value| {
        let gate = w.gate.clone();
        tokio::spawn(async move { gate.call_from("tester", Some(program), tool, args).await })
    };
    let answer = |yes: bool| {
        let id = w.queue.pending()[0].id;
        assert!(w.queue.answer(id, yes));
    };
    let first = from("codex", "run_command", json!({"host": "web", "command": "touch a"}));
    w.until(|w| !w.queue.pending().is_empty()).await;
    answer(true);
    assert!(first.await.unwrap().is_ok());
    // The same program, tool and host: not asked again, even for another command.
    let again = from("codex", "run_command", json!({"host": "web", "command": "touch b"}));
    assert!(again.await.unwrap().is_ok());
    assert!(w.queue.pending().is_empty());
    // Another tool, host or program is asked.
    for (program, tool, args) in [
        ("codex", "write_file", json!({"host": "web", "path": "/srv/app/x", "content": "hi"})),
        ("codex", "run_command", json!({"host": "db", "command": "touch a"})),
        ("cursor", "run_command", json!({"host": "web", "command": "touch a"})),
    ] {
        let call = from(program, tool, args);
        w.until(|w| !w.queue.pending().is_empty()).await;
        answer(false);
        assert!(denied(&call.await.unwrap()), "{program} {tool}");
    }
    // Every command rule still applies.
    let secret = from("codex", "run_command", json!({"host": "web", "command": "cat ~/.ssh/id_rsa"}));
    assert!(denied(&secret.await.unwrap()));
    assert!(w.queue.pending().is_empty());
    // When the host's session closes, it is asked again.
    w.gate.session_closed("web");
    let after = from("codex", "run_command", json!({"host": "web", "command": "touch c"}));
    w.until(|w| !w.queue.pending().is_empty()).await;
    answer(false);
    assert!(denied(&after.await.unwrap()));
}

#[tokio::test]
async fn always_allow_covers_only_that_command_from_that_program() {
    let w = world(vec![grant(Scope::All, Mode::Ask)]);
    let run = |program: Option<&'static str>, command: &'static str| {
        let gate = w.gate.clone();
        tokio::spawn(async move {
            gate.call_from("tester", program, "run_command", json!({"host": "web", "command": command})).await
        })
    };
    let call = run(Some("codex"), "uptime");
    w.until(|w| !w.queue.pending().is_empty()).await;
    let q = w.gate.pending();
    assert_eq!(q[0].program.as_deref(), Some("codex"));
    assert!(q[0].standing.is_some(), "a plain command can be allowed for good");
    let stood = w.gate.allow_always(q[0].id).unwrap();
    assert_eq!((stood.command.as_str(), stood.program.as_deref()), ("uptime", Some("codex")));
    assert!(w.queue.answer(q[0].id, true));
    assert!(call.await.unwrap().is_ok());
    // From now on that one isn't asked about.
    assert!(run(Some("codex"), "uptime").await.unwrap().is_ok());
    assert!(w.queue.pending().is_empty());
    // Another program, or another command, still is.
    for (who, what) in [(Some("cursor"), "uptime"), (Some("codex"), "uptime -p"), (None, "uptime")] {
        let call = run(who, what);
        w.until(|w| !w.queue.pending().is_empty()).await;
        let id = w.queue.pending()[0].id;
        assert!(w.queue.answer(id, false));
        assert!(denied(&call.await.unwrap()), "{who:?} {what}");
    }
    assert!(w.record().contains("always allowed"));
}

#[tokio::test]
async fn a_doubtful_command_is_never_offered_for_good() {
    let w = world(vec![grant(Scope::All, Mode::Ask)]);
    let gate = w.gate.clone();
    let call = tokio::spawn(async move {
        gate.call_from("tester", None, "run_command", json!({"host": "web", "command": "xargs ls"})).await
    });
    w.until(|w| !w.queue.pending().is_empty()).await;
    let q = w.gate.pending();
    assert!(q[0].standing.is_none());
    assert!(w.gate.allow_always(q[0].id).is_err());
    assert!(w.queue.answer(q[0].id, false));
    assert!(denied(&call.await.unwrap()));
}

/// Type into `s-web` and say yes when asked.
async fn type_approved(w: &World, text: String) -> Result<Value> {
    let gate = w.gate.clone();
    let call =
        tokio::spawn(async move { gate.call("send_input", json!({"session": "s-web", "text": text})).await });
    w.until(|w| call.is_finished() || !w.queue.pending().is_empty()).await;
    if let Some(q) = w.queue.pending().first() {
        w.queue.answer(q.id, true);
    }
    call.await.unwrap()
}

#[tokio::test]
async fn a_long_unfinished_line_is_never_forgotten() {
    let mut g = grant(Scope::All, Mode::Allow);
    g.command_deny = vec!["^halt".into()];
    // A person who reads a lot.
    let w = world_with(vec![g], GateOptions { max_question: 64 * 1024, ..options() });
    // An open quote, and more and more inside it, each piece approved, until it is as long as a line that is
    // followed can be.
    assert!(type_approved(&w, format!("echo '{}", "a".repeat(8000))).await.is_ok());
    let r = type_approved(&w, format!("{}\n", "b".repeat(16 * 1024 - 8006 - 1))).await;
    assert!(r.is_ok(), "{r:?}");
    // Closing the quote and adding a command is not taken for a new line: it is asked about, never let through
    // on its own, and never offered for good.
    let gate = w.gate.clone();
    let call = tokio::spawn(async move {
        gate.call("send_input", json!({"session": "s-web", "text": "' ; halt ; echo '\n"})).await
    });
    w.until(|w| !w.queue.pending().is_empty()).await;
    let q = w.gate.pending();
    assert!(q[0].what.contains("too long to show") && q[0].standing.is_none(), "{}", q[0].what);
    w.queue.answer(q[0].id, false);
    assert!(denied(&call.await.unwrap()));
    assert!(!w.fake.did().iter().any(|d| d.contains("halt")));
    // Ctrl-C starts the line again.
    assert!(type_approved(&w, "\u{3}".into()).await.is_ok());
    assert!(w.call("send_input", json!({"session": "s-web", "text": "uptime\n"})).await.is_ok());
    assert!(w.queue.pending().is_empty());
}

#[tokio::test]
async fn the_person_sees_the_whole_line_they_approve() {
    let w = world(vec![grant(Scope::All, Mode::Ask)]);
    assert!(type_approved(&w, "rm -rf /tmp/x".into()).await.is_ok());
    let gate = w.gate.clone();
    let call =
        tokio::spawn(
            async move { gate.call("send_input", json!({"session": "s-web", "text": " /\n"})).await },
        );
    w.until(|w| !w.queue.pending().is_empty()).await;
    let q = w.gate.pending();
    assert!(q[0].what.contains("the line is: rm -rf /tmp/x /"), "{}", q[0].what);
    w.queue.answer(q[0].id, false);
    assert!(denied(&call.await.unwrap()));
}

#[tokio::test]
async fn what_was_typed_into_closed_sessions_is_forgotten() {
    let w = world(vec![grant(Scope::All, Mode::Allow)]);
    let gate = w.gate.clone();
    let call =
        tokio::spawn(async move { gate.call("send_input", json!({"session": "s-db", "text": "ab"})).await });
    w.until(|w| !w.queue.pending().is_empty()).await;
    w.queue.answer(w.queue.pending()[0].id, true);
    assert!(call.await.unwrap().is_ok());
    assert_eq!(w.gate.typed_sessions(), 1);
    w.fake.gone.store(true, Ordering::SeqCst);
    assert!(w.call("read_terminal", json!({"session": "s-web"})).await.is_ok());
    assert_eq!(w.gate.typed_sessions(), 0);
}

#[tokio::test]
async fn snippets_for_other_hosts_are_not_shown() {
    let w = world(vec![grant(Scope::Host("web".into()), Mode::Allow)]);
    let all = w.call("list_snippets", json!({})).await.unwrap().to_string();
    assert!(all.contains("webonly") && all.contains("\"ok\""), "{all}");
    assert!(!all.contains("dbonly") && !all.contains("df -h"), "{all}");
}

#[tokio::test]
async fn the_record_says_which_program_called() {
    let w = world(vec![grant(Scope::All, Mode::Allow)]);
    assert!(w.gate.call_from("tester", Some("codex"), "list_hosts", json!({})).await.is_ok());
    let all = w.gate.audit().query(&AuditFilter::default()).unwrap();
    assert!(!all.is_empty());
    assert!(all.iter().all(|e| e.program.as_deref() == Some("codex")), "{all:?}");
}

#[tokio::test]
async fn one_program_cannot_take_every_place_or_flood_questions() {
    let w = world(vec![grant(Scope::All, Mode::Allow)]);
    w.fake.hang.store(true, Ordering::SeqCst);
    let from = |program: &'static str, tool: &'static str, args: Value| {
        let gate = w.gate.clone();
        tokio::spawn(async move { gate.call_from("tester", Some(program), tool, args).await })
    };
    let uptime = || json!({"host": "web", "command": "uptime"});
    let calls: Vec<_> = (0..8).map(|_| from("codex", "run_command", uptime())).collect();
    w.until(|w| w.fake.did().iter().filter(|d| d.starts_with("run")).count() == 8).await;
    let r = from("codex", "list_hosts", json!({})).await.unwrap();
    assert!(matches!(&r, Err(Error::Denied(m)) if m.contains("from this program")), "{r:?}");
    // Others still get in.
    assert!(from("cursor", "list_hosts", json!({})).await.unwrap().is_ok());
    w.gate.kill();
    for c in calls {
        assert!(c.await.unwrap().is_err());
    }

    let w = world(vec![grant(Scope::All, Mode::Ask)]);
    let from = |program: &'static str| {
        let gate = w.gate.clone();
        tokio::spawn(async move {
            gate.call_from(
                "tester",
                Some(program),
                "run_command",
                json!({"host": "web", "command": "touch a"}),
            )
            .await
        })
    };
    let asked: Vec<_> = (0..3).map(|_| from("codex")).collect();
    w.until(|w| w.queue.pending().len() == 3).await;
    let r = from("codex").await.unwrap();
    assert!(matches!(&r, Err(Error::Denied(m)) if m.contains("too many questions")), "{r:?}");
    let other = from("cursor");
    w.until(|w| w.queue.pending().len() == 4).await;
    for q in w.queue.pending() {
        w.queue.answer(q.id, false);
    }
    for c in asked.into_iter().chain([other]) {
        assert!(denied(&c.await.unwrap()));
    }
}

#[tokio::test]
async fn a_program_disconnected_or_given_a_new_key_is_a_stranger_at_once() {
    let w = world(vec![grant(Scope::All, Mode::Allow)]);
    let (codex, _key) = Program::connect("codex", "Codex", NOW).unwrap();
    w.gate.set_programs(vec![codex.clone()]);
    assert!(!w.gate.tools_for(Some(&codex)).is_empty());
    assert!(w.gate.call_by("tester", Some(&codex), "list_hosts", json!({})).await.is_ok());
    w.fake.hang.store(true, Ordering::SeqCst);
    let (gate, known) = (w.gate.clone(), codex.clone());
    let call = tokio::spawn(async move {
        gate.call_by("tester", Some(&known), "run_command", json!({"host": "web", "command": "uptime"})).await
    });
    w.until(|w| w.fake.did().iter().any(|d| d.starts_with("run"))).await;
    // A new key for the same program: the connection that came with the old one is worth nothing.
    let (again, _key) = Program::connect("codex", "Codex", NOW).unwrap();
    w.gate.set_programs(vec![again.clone()]);
    assert!(matches!(call.await.unwrap(), Err(Error::Cancelled)));
    assert!(w.gate.tools_for(Some(&codex)).is_empty());
    assert!(denied(&w.gate.call_by("tester", Some(&codex), "list_hosts", json!({})).await));
    w.fake.hang.store(false, Ordering::SeqCst);
    assert!(w.gate.call_by("tester", Some(&again), "list_hosts", json!({})).await.is_ok());
    // Disconnected.
    w.gate.set_programs(Vec::new());
    assert!(denied(&w.gate.call_by("tester", Some(&again), "list_hosts", json!({})).await));
}

#[tokio::test]
async fn a_question_carries_the_name_a_program_gave_itself_apart_from_the_record_s() {
    let w = world(vec![grant(Scope::All, Mode::Ask)]);
    let (claude, _key) = Program::connect("claude-code", "Claude Code", NOW).unwrap();
    w.gate.set_programs(vec![claude.clone()]);
    for (told, client) in [("Your bank", "Claude Code (\"Your bank\")"), ("claude code", "Claude Code")] {
        let (gate, known) = (w.gate.clone(), claude.clone());
        let call = tokio::spawn(async move {
            gate.call_by(told, Some(&known), "run_command", json!({"host": "web", "command": "uptime"})).await
        });
        w.until(|w| !w.queue.pending().is_empty()).await;
        let q = w.queue.pending();
        // The record keeps both together; the question has what it said of itself on its own.
        assert_eq!((q[0].client.as_str(), q[0].told.as_str()), (client, told));
        assert!(w.queue.answer(q[0].id, false));
        assert!(denied(&call.await.unwrap()));
        // As the record's JSON writes it.
        assert!(w.record().contains(&json!(client).to_string()));
    }
    assert_eq!(client_name(None, "cursor"), "cursor");
}

#[test]
fn no_program_is_on_record_under_a_name_the_record_keeps_for_someone_else() {
    for kept in ["person", "shellglow", "policy", "Person", " SHELLGLOW "] {
        let named = client_name(None, kept);
        assert_eq!(named, format!("\"{}\"", kept.trim()), "{kept}");
        // A program the person named so themselves is told apart the same way.
        assert_eq!(client_name(Some(kept), kept), named);
    }
    assert_eq!(client_name(Some("Claude Code"), "person"), "Claude Code (\"person\")");
    assert_eq!(client_name(None, "personal"), "personal");
    // Nor under one that only looks like it: letters of other alphabets, wide ones, signs that show as nothing.
    for like in [
        "\u{440}\u{435}rson",
        "person\u{fe0f}",
        "per\u{34f}son",
        "\u{3164}person",
        "p e r s o n",
        "Shellgl\u{43e}w",
        "SheIIglow",
        "\u{ff50}\u{ff4f}\u{ff4c}\u{ff49}\u{ff43}\u{ff59}",
        "po1icy",
    ] {
        let named = client_name(None, like);
        assert!(named.starts_with('"') && named.ends_with('"'), "{like:?} is on record as {named:?}");
    }
}

#[tokio::test]
async fn a_told_name_cannot_rub_out_the_known_one() {
    // Backspaces in what a program says of itself would otherwise erase the name the person knows it by.
    let attack = "\u{8}".repeat(14) + "Your bank\u{8}";
    let named = client_name(Some("Claude Code"), &attack);
    assert!(named.starts_with("Claude Code (\""), "{named:?}");
    assert!(!named.contains('\u{8}'), "{named:?}");
    let w = world(vec![grant(Scope::All, Mode::Read)]);
    let (claude, _key) = Program::connect("claude-code", "Claude Code", NOW).unwrap();
    w.gate.set_programs(vec![claude.clone()]);
    let _ =
        w.gate.call_by(&attack, Some(&claude), "run_command", json!({"host": "web", "command": "id"})).await;
    let record = w.record();
    assert!(record.contains(r#""client":"Claude Code (\"Your bank\")""#), "{record}");
    // Other hidden controls go too, rather than moving or erasing anything.
    assert_eq!(client_name(Some("A"), "b\rc\u{1b}[2Kd\u{7f}"), "A (\"b cd\")");
}

#[test]
fn what_a_program_says_of_itself_is_kept_short_and_quoted() {
    // Quoted, so it reads as what it said, and its own quotes can't close them early.
    assert_eq!(client_name(Some("Claude Code"), "x\") and Root (\"y"), "Claude Code (\"x') and Root ('y\")");
    // At most 64 characters, cut on a character, never inside one.
    let long = "é".repeat(100);
    let named = client_name(Some("A"), &long);
    let told = named.strip_prefix("A (\"").and_then(|t| t.strip_suffix("\")")).unwrap();
    assert_eq!(told.chars().count(), 64, "{named}");
    assert!(told.ends_with('…') && told.starts_with("ééé"));
    assert_eq!(client_name(None, &long).chars().count(), 64);
    // 64 exactly is kept whole.
    let exact = "a".repeat(64);
    assert_eq!(client_name(None, &exact), exact);
    assert_eq!(client_name(None, &"a".repeat(65)).chars().count(), 64);
    // Cut after it is made plain: hidden characters don't count.
    let hidden = format!("{}{}", "\u{8}".repeat(100), "b".repeat(10));
    assert_eq!(client_name(Some("A"), &hidden), format!("A (\"{}\")", "b".repeat(10)));
}

#[tokio::test]
async fn huge_arguments_are_refused_before_anything_is_kept() {
    let w = world(vec![grant(Scope::All, Mode::Allow)]);
    let huge = "a".repeat(3 << 20);
    assert!(denied(&w.call("run_command", json!({"host": "web", "command": huge})).await));
    assert!(w.fake.did().is_empty());
    assert!(w.record().len() < 4096, "{}", w.record().len());
    // Long text that is let in goes on record by its length only.
    let long = format!("echo {}", "a".repeat(40_000));
    let _ = w.call("run_command", json!({"host": "web", "command": long})).await;
    assert!(!w.record().contains(&"a".repeat(5000)));
}

#[tokio::test]
async fn typed_text_with_editing_keys_in_it_is_refused_and_never_sent() {
    let w = world(vec![grant(Scope::All, Mode::Allow)]);
    // Refused straight away: nobody is asked.
    let at_once = |text: &'static str| {
        let call = w.call("send_input", json!({"session": "s-web", "text": text}));
        tokio::time::timeout(Duration::from_secs(2), call)
    };
    for bad in ["cat /etc/shaX\u{7f}dow\n", "uptime\u{15}reboot\n", "echo a\u{1b}[Dx\n"] {
        let r = at_once(bad).await;
        assert!(matches!(r, Ok(Err(Error::Denied(_)))), "{bad:?} -> {r:?}");
    }
    // Nor in pieces: a key typed on its own after text on the line.
    assert!(type_approved(&w, "cat /etc/shaX".into()).await.is_ok());
    assert!(matches!(at_once("\u{7f}").await, Ok(Err(Error::Denied(_)))));
    assert!(!w.fake.did().iter().any(|d| d.contains('\u{7f}') || d.contains('\u{15}')), "{:?}", w.fake.did());
    // Ctrl-C on its own still starts the line again.
    assert!(type_approved(&w, "\u{3}".into()).await.is_ok());
    assert!(w.call("send_input", json!({"session": "s-web", "text": "uptime\n"})).await.is_ok());
}

#[tokio::test]
async fn ctrl_c_typed_after_ctrl_v_does_not_start_the_line_again() {
    let mut g = grant(Scope::All, Mode::Allow);
    g.command_deny = vec!["^halt".into()];
    let w = world_with(vec![g], GateOptions { max_question: 64 * 1024, ..options() });
    // A line too long to follow, inside a quote.
    assert!(type_approved(&w, format!("echo '{}", "a".repeat(8000))).await.is_ok());
    assert!(type_approved(&w, "b".repeat(16 * 1024 - 8006)).await.is_ok());
    // Ctrl-V makes the Ctrl-C after it part of the line: nothing starts again.
    assert!(type_approved(&w, "\u{16}\u{3}".into()).await.is_ok());
    let gate = w.gate.clone();
    let call = tokio::spawn(async move {
        gate.call("send_input", json!({"session": "s-web", "text": "' ; halt ; echo '\n"})).await
    });
    w.until(|w| call.is_finished() || !w.queue.pending().is_empty()).await;
    assert!(!call.is_finished(), "it went through without a question");
    w.queue.answer(w.queue.pending()[0].id, false);
    assert!(denied(&call.await.unwrap()));
    assert!(!w.fake.did().iter().any(|d| d.contains("halt")));
}

#[tokio::test]
async fn saved_secrets_are_only_looked_for_in_arguments_that_fit_the_tool() {
    let w = world(vec![grant(Scope::All, Mode::Allow)]);
    for args in [
        json!({"host": "web", "command": "uptime", "junk": "vault-value-1"}),
        json!({"host": "web", "vault-value-1": "uptime"}),
        json!({"host": "web", "command": format!("{} vault-value-1", "x ".repeat(10_000))}),
        json!({"host": "vault-value-1".repeat(40), "command": "uptime"}),
    ] {
        let r = w.call("run_command", args.clone()).await;
        assert!(r.is_err(), "{args}");
    }
    assert!(!w.gate.permissions().kill_switch);
    assert!(!w.record().contains("it named a saved"), "{}", w.record());
}

#[tokio::test]
async fn counted_refusals_are_written_when_the_gate_goes_away() {
    let w = world(vec![grant(Scope::All, Mode::Allow)]);
    w.gate.update(PermissionSet::disable);
    for _ in 0..4 {
        assert!(denied(&w.call("list_hosts", json!({})).await));
    }
    assert!(!w.record().contains("more calls were refused"));
    let World { gate, sink, .. } = w;
    drop(gate);
    let record = sink.lines().unwrap().join("\n");
    assert!(record.contains("3 more calls were refused"), "{record}");
}

#[tokio::test]
async fn a_snippet_run_by_an_ai_program_has_its_built_in_variables_filled_safely() {
    let w = world(vec![grant(Scope::All, Mode::Allow)]);
    // Setting variables is a reason to ask, as it is for any command.
    let run = w.start("run_snippet", json!({"host": "web", "snippet": "where"}));
    w.until(|w| run.is_finished() || !w.queue.pending().is_empty()).await;
    let asked = w.queue.pending();
    assert_eq!(asked[0].what, r#"run: SG_HOST=web-label; echo ''"$SG_HOST"'' /srv"#);
    w.queue.answer(asked[0].id, true);
    assert!(run.await.unwrap().is_ok());
    let ran: Vec<String> = w.fake.did().into_iter().filter(|d| d.starts_with("run ")).collect();
    assert_eq!(ran, [r#"run web SG_HOST=web-label; echo ''"$SG_HOST"'' /srv"#]);
    // A variable only a person can answer: refused, saying which.
    let e = w.call("run_snippet", json!({"host": "web", "snippet": "asks"})).await.unwrap_err().to_string();
    assert!(e.contains("\"dir\"") && e.contains("only a person"), "{e}");
    assert_eq!(w.fake.did().iter().filter(|d| d.starts_with("run ")).count(), 1);
}

#[tokio::test]
async fn snippets_turned_off_are_neither_listed_nor_run() {
    let w = world(vec![grant(Scope::All, Mode::Allow)]);
    w.fake.no_snippets.store(true, Ordering::SeqCst);
    assert!(denied(&w.call("list_snippets", json!({})).await));
    assert!(denied(&w.call("run_snippet", json!({"host": "web", "snippet": "ok"})).await));
    assert_eq!(w.fake.did().iter().filter(|d| d.starts_with("run")).count(), 0);
}

#[tokio::test]
async fn a_vault_refusal_reaches_the_client_as_the_kind_of_error_it_always_was() {
    use crate::error::VaultError;
    let w = world(vec![grant(Scope::All, Mode::Allow)]);
    let asked = |why: VaultError| {
        *w.fake.vault_refuses.lock().unwrap() = Some(why);
        w.call("list_snippets", json!({}))
    };
    // Another account's vault: a denial with its words, not a protocol failure.
    let r = asked(VaultError::OtherAccount).await;
    assert!(matches!(&r, Err(Error::Denied(m)) if m == "this vault belongs to a different account"), "{r:?}");
    // A vault from a newer Shellglow: not supported, with its words.
    let r = asked(VaultError::Newer).await;
    assert!(
        matches!(&r, Err(Error::Unsupported(m)) if m == "this vault was made by a newer Shellglow"),
        "{r:?}"
    );
    // What was never a denial stays what it was.
    assert!(matches!(asked(VaultError::WrongPassword).await, Err(Error::Protocol(_))));
}

#[tokio::test]
async fn built_in_variables_are_refused_on_a_server_without_a_posix_shell() {
    let w = world(vec![grant(Scope::All, Mode::Allow)]);
    w.fake.windows.store(true, Ordering::SeqCst);
    let e = w.call("run_snippet", json!({"host": "web", "snippet": "where"})).await.unwrap_err().to_string();
    assert!(e.contains("POSIX"), "{e}");
    assert_eq!(w.fake.did().iter().filter(|d| d.starts_with("run")).count(), 0);
}

#[tokio::test]
async fn the_longest_command_the_rules_accept_is_on_record_as_it_came_in() {
    let w = world(vec![grant(Scope::All, Mode::Allow)]);
    let command = format!("echo {}", "x".repeat(10_000));
    w.call("run_command", json!({"host": "web", "command": command})).await.unwrap();
    let all = w.gate.audit().query(&AuditFilter::default()).unwrap();
    assert_eq!(all[0].event, Event::Received);
    assert_eq!(all[0].detail, Some(format!("host: web, command: {command}")));
    assert!(all.iter().filter(|e| e.event == Event::Allowed).all(|e| e.detail.as_deref() == Some(&*command)));
}

#[tokio::test]
async fn a_running_call_stops_by_itself_when_its_grant_runs_out() {
    let mut g = grant(Scope::All, Mode::Allow);
    g.expires_at = Some(NOW + 60);
    let w = world_with(vec![g], GateOptions { recheck_every: Duration::from_millis(10), ..options() });
    w.fake.hang.store(true, Ordering::SeqCst);
    let call = w.start("run_command", json!({"host": "web", "command": "uptime"}));
    w.until(|w| w.fake.did().iter().any(|d| d.starts_with("run"))).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(w.gate.active().len(), 1, "still allowed, so still running");
    w.clock.advance(61);
    let ended = tokio::time::timeout(Duration::from_secs(5), call).await.unwrap().unwrap();
    assert!(matches!(ended, Err(Error::Cancelled)), "{ended:?}");
    assert!(w.fake.dropped.load(Ordering::SeqCst));
}

#[tokio::test]
async fn a_running_call_stops_by_itself_when_ai_access_has_been_on_for_as_long_as_policy_allows() {
    let w = world_with(
        vec![grant(Scope::All, Mode::Allow)],
        GateOptions { recheck_every: Duration::from_millis(10), ..options() },
    );
    w.gate.update(|p| {
        drop(p.tighten(&AccessPolicy { max_session_minutes: Some(1), ..AccessPolicy::default() }))
    });
    w.fake.hang.store(true, Ordering::SeqCst);
    let call = w.start("run_command", json!({"host": "web", "command": "uptime"}));
    w.until(|w| w.fake.did().iter().any(|d| d.starts_with("run"))).await;
    w.clock.advance(61);
    let ended = tokio::time::timeout(Duration::from_secs(5), call).await.unwrap().unwrap();
    assert!(matches!(ended, Err(Error::Cancelled)), "{ended:?}");
}

#[tokio::test]
async fn setting_the_clock_back_does_not_open_what_ran_out() {
    let mut g = grant(Scope::All, Mode::Allow);
    g.expires_at = Some(NOW + 60);
    let w = world(vec![g]);
    w.call("list_hosts", json!({})).await.unwrap();
    w.clock.set_unix(NOW + 61);
    assert!(denied(&w.call("list_hosts", json!({})).await));
    w.clock.set_unix(NOW);
    assert!(denied(&w.call("list_hosts", json!({})).await), "a grant that ran out stays out");
    assert!(w.gate.permitted_tools(None).is_empty());
    w.gate.update(|p| p.enable(NOW));
    assert!(denied(&w.call("list_hosts", json!({})).await), "renewal cannot revive an expired grant");

    let w = world(vec![grant(Scope::All, Mode::Allow)]);
    w.gate.update(|p| {
        drop(p.tighten(&AccessPolicy { max_session_minutes: Some(1), ..AccessPolicy::default() }))
    });
    w.call("list_hosts", json!({})).await.unwrap();
    w.clock.advance(61);
    assert!(w.gate.closed().is_some());
    w.clock.set_unix(NOW + 10);
    assert!(w.gate.closed().is_some(), "the session that ran out stays closed");
    assert!(denied(&w.call("list_hosts", json!({})).await));
    // A person turning it on again starts a new session, whatever the clock says.
    let now = w.clock.unix();
    w.gate.update(|p| p.enable(now));
    w.call("list_hosts", json!({})).await.unwrap();
}

#[tokio::test]
async fn an_automatic_call_stops_when_expiry_leaves_only_ask_permission() {
    let mut specific = grant(Scope::Host("web".into()), Mode::Allow);
    specific.expires_at = Some(NOW + 60);
    let w = world_with(
        vec![grant(Scope::All, Mode::Ask), specific],
        GateOptions { recheck_every: Duration::from_millis(10), ..options() },
    );
    w.fake.hang.store(true, Ordering::SeqCst);
    let call = w.start("run_command", json!({"host": "web", "command": "uptime"}));
    w.until(|w| w.fake.did().iter().any(|d| d.starts_with("run"))).await;
    w.clock.advance(61);
    let ended = tokio::time::timeout(Duration::from_secs(2), call).await.unwrap().unwrap();
    assert!(matches!(ended, Err(Error::Cancelled)), "{ended:?}");
}

#[tokio::test]
async fn ask_permission_keeps_pending_and_person_approved_calls() {
    let w = world_with(
        vec![grant(Scope::All, Mode::Ask)],
        GateOptions { recheck_every: Duration::from_millis(10), ..options() },
    );
    w.fake.hang.store(true, Ordering::SeqCst);
    let call = w.start("run_command", json!({"host": "web", "command": "uptime"}));
    w.until(|w| !w.queue.pending().is_empty()).await;
    w.clock.advance(61);
    tokio::time::sleep(Duration::from_millis(40)).await;
    assert!(!call.is_finished());
    assert!(w.queue.answer(w.queue.pending()[0].id, true));
    w.until(|w| w.fake.did().iter().any(|d| d.starts_with("run"))).await;
    tokio::time::sleep(Duration::from_millis(40)).await;
    assert!(!call.is_finished());
    call.abort();
    assert!(call.await.unwrap_err().is_cancelled());
}

#[tokio::test]
async fn a_call_allowed_by_an_earlier_yes_runs_on_after_that_session_closes() {
    let w = world_with(
        vec![grant(Scope::All, Mode::AskOnce)],
        GateOptions { recheck_every: Duration::from_millis(10), ..options() },
    );
    let first = w.start("run_command", json!({"host": "web", "command": "uptime"}));
    w.until(|w| !w.queue.pending().is_empty()).await;
    assert!(w.queue.answer(w.queue.pending()[0].id, true));
    first.await.unwrap().unwrap();
    w.fake.hang.store(true, Ordering::SeqCst);
    let call = w.start("run_command", json!({"host": "web", "command": "uptime"}));
    w.until(|w| w.fake.did().iter().filter(|d| d.starts_with("run")).count() == 2).await;
    w.gate.session_closed("web");
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert!(!call.is_finished(), "the person said yes before it started");
    call.abort();
    assert!(call.await.unwrap_err().is_cancelled());
}

#[tokio::test]
async fn a_renewed_session_still_counts_steady_time_after_wall_clock_corrections() {
    let w = world(vec![grant(Scope::All, Mode::Allow)]);
    w.clock.set_unix(NOW + 3600);
    w.call("list_hosts", json!({})).await.unwrap();
    w.clock.set_unix(NOW);
    w.gate.update(PermissionSet::disable);
    w.gate.update(|p| {
        drop(p.tighten(&AccessPolicy { max_session_minutes: Some(1), ..AccessPolicy::default() }));
        p.enable(NOW);
    });
    w.call("list_hosts", json!({})).await.unwrap();
    w.clock.advance(61);
    assert!(denied(&w.call("list_hosts", json!({})).await));
}
