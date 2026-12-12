// SPDX-License-Identifier: GPL-3.0-only
//! A deterministic world for tests and fixtures: hosts, canned command output, files, terminals and answers.
//! Nothing here touches the network or the disk. It records what scripts did, so tests can check it.

use super::{
    BoxFuture, Channel, Connect, Environment, Interact, Inventory, PResult, RemoteFiles, ScriptOrigin,
    Sessions, Terminals, secret_asked,
};
use crate::error::{ScriptError, code, lock};
use crate::protocol::{
    Answer, CommandResult, FileEntry, GroupView, HostView, Interaction, ReportData, TerminalView,
};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// A canned reply to a command.
#[derive(Clone, Debug, Default)]
pub struct Reply {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: i64,
    /// It printed more than was kept.
    pub truncated: bool,
    /// How long the command "runs".
    pub delay: Duration,
}

impl Reply {
    pub fn ok(stdout: &str) -> Self {
        Self { stdout: stdout.into(), ..Self::default() }
    }
}

#[derive(Default)]
struct State {
    hosts: Vec<HostView>,
    groups: Vec<GroupView>,
    /// (host id, command) → reply; host id "*" answers on every host.
    replies: HashMap<(String, String), Reply>,
    unreachable: BTreeSet<String>,
    connect_delay: HashMap<String, Duration>,
    files: BTreeMap<(String, String), Vec<u8>>,
    folders: BTreeSet<(String, String)>,
    terminals: Vec<TerminalView>,
    screens: HashMap<String, String>,
    /// Text that, once sent to a terminal, makes it show more.
    echoes: Vec<(String, String, String)>,
    secret_prompt: BTreeSet<String>,
    answers: VecDeque<Answer>,
    log: Vec<String>,
    notifications: Vec<String>,
    reports: Vec<ReportData>,
    controlled: Vec<(String, bool)>,
}

/// The mock app. Cheap to clone.
#[derive(Clone, Default)]
pub struct MockWorld {
    state: Arc<Mutex<State>>,
    locked: Arc<AtomicBool>,
    open_channels: Arc<AtomicUsize>,
    interactive: Arc<AtomicBool>,
}

impl MockWorld {
    pub fn new() -> Self {
        let w = Self::default();
        w.interactive.store(true, Ordering::SeqCst);
        w
    }

    /// A standard fleet used by the example-script fixtures.
    pub fn fleet() -> Self {
        let w = Self::new();
        w.add_group("g-prod", "Production", None);
        w.add_group("g-dev", "Development", None);
        w.add_host("web01", "web01", "10.0.0.11", "ssh", Some(("g-prod", "Production")), &["Linux", "web"]);
        w.add_host("web02", "web02", "10.0.0.12", "ssh", Some(("g-prod", "Production")), &["Linux", "web"]);
        w.add_host("db01", "db01", "10.0.0.21", "ssh", Some(("g-prod", "Production")), &["Linux", "db"]);
        w.add_host("dev01", "dev01", "10.0.1.5", "ssh", Some(("g-dev", "Development")), &["Linux"]);
        w.add_host("sw01", "sw01", "10.0.9.1", "ssh", None, &["network", "switch"]);
        w
    }

    pub fn add_group(&self, id: &str, name: &str, parent: Option<&str>) {
        lock(&self.state).groups.push(GroupView {
            id: id.into(),
            name: name.into(),
            path: name.into(),
            parent: parent.map(str::to_string),
        });
    }

    pub fn add_host(
        &self,
        id: &str,
        name: &str,
        address: &str,
        protocol: &str,
        group: Option<(&str, &str)>,
        tags: &[&str],
    ) {
        lock(&self.state).hosts.push(HostView {
            id: id.into(),
            name: name.into(),
            address: address.into(),
            protocol: protocol.into(),
            groups: group.map(|g| vec![g.1.to_string()]).unwrap_or_default(),
            group_ids: group.map(|g| vec![g.0.to_string()]).unwrap_or_default(),
            tags: tags.iter().map(|t| t.to_string()).collect(),
            os: "linux".into(),
            favorite: id.ends_with("01"),
            connected: false,
        });
    }

    /// `host` "*" replies on every host.
    pub fn reply(&self, host: &str, command: &str, r: Reply) {
        lock(&self.state).replies.insert((host.into(), command.into()), r);
    }
    pub fn unreachable(&self, host: &str) {
        lock(&self.state).unreachable.insert(host.into());
    }
    pub fn slow_connect(&self, host: &str, d: Duration) {
        lock(&self.state).connect_delay.insert(host.into(), d);
    }
    pub fn put_file(&self, host: &str, path: &str, data: &[u8]) {
        lock(&self.state).files.insert((host.into(), path.into()), data.to_vec());
    }
    pub fn file(&self, host: &str, path: &str) -> Option<Vec<u8>> {
        lock(&self.state).files.get(&(host.to_string(), path.to_string())).cloned()
    }
    pub fn add_terminal(&self, id: &str, host: Option<&str>, screen: &str) {
        let mut s = lock(&self.state);
        s.terminals.push(TerminalView {
            id: id.into(),
            title: format!("terminal {id}"),
            host: host.map(str::to_string),
            protocol: "ssh".into(),
        });
        s.screens.insert(id.into(), screen.into());
    }
    /// When `trigger` is sent to `terminal`, `output` appears on it.
    pub fn echo(&self, terminal: &str, trigger: &str, output: &str) {
        lock(&self.state).echoes.push((terminal.into(), trigger.into(), output.into()));
    }
    pub fn asks_password(&self, terminal: &str, yes: bool) {
        let mut s = lock(&self.state);
        if yes {
            s.secret_prompt.insert(terminal.into());
        } else {
            s.secret_prompt.remove(terminal);
        }
    }
    pub fn screen(&self, terminal: &str) -> String {
        lock(&self.state).screens.get(terminal).cloned().unwrap_or_default()
    }
    pub fn answer(&self, a: Answer) {
        lock(&self.state).answers.push_back(a);
    }
    pub fn set_interactive(&self, yes: bool) {
        self.interactive.store(yes, Ordering::SeqCst);
    }
    pub fn lock_vault(&self, yes: bool) {
        self.locked.store(yes, Ordering::SeqCst);
    }
    /// What scripts did, in order: `connect web01`, `exec web01 uptime`, `close web01`, `send t1 ...`.
    pub fn log(&self) -> Vec<String> {
        lock(&self.state).log.clone()
    }
    pub fn notifications(&self) -> Vec<String> {
        lock(&self.state).notifications.clone()
    }
    pub fn reports(&self) -> Vec<ReportData> {
        lock(&self.state).reports.clone()
    }
    pub fn controlled(&self) -> Vec<(String, bool)> {
        lock(&self.state).controlled.clone()
    }
    /// Channels opened and not closed yet.
    pub fn open_channels(&self) -> usize {
        self.open_channels.load(Ordering::SeqCst)
    }

    /// The providers, all from this world.
    pub fn providers(&self) -> super::Providers {
        let me = Arc::new(self.clone());
        super::Providers {
            inventory: me.clone(),
            sessions: me.clone(),
            terminals: me.clone(),
            transfers: None,
            interact: me.clone(),
            environment: me,
        }
    }

    fn note(&self, s: String) {
        lock(&self.state).log.push(s);
    }
}

impl Inventory for MockWorld {
    fn hosts(&self) -> PResult<Vec<HostView>> {
        Ok(lock(&self.state).hosts.clone())
    }
    fn groups(&self) -> PResult<Vec<GroupView>> {
        Ok(lock(&self.state).groups.clone())
    }
}

struct MockChannel {
    world: MockWorld,
    host: String,
    open: AtomicBool,
}

impl Sessions for MockWorld {
    fn connect<'a>(&'a self, host: &'a str, how: Connect) -> BoxFuture<'a, PResult<Arc<dyn Channel>>> {
        Box::pin(async move {
            let Connect { reuse, timeout, .. } = how;
            let (bad, delay) = {
                let s = lock(&self.state);
                (s.unreachable.contains(host), s.connect_delay.get(host).copied())
            };
            if let Some(d) = delay {
                if d > timeout {
                    tokio::time::sleep(timeout).await;
                    return Err(ScriptError::new(code::TIMEOUT, format!("{host} took too long to answer")));
                }
                tokio::time::sleep(d).await;
            }
            if bad {
                return Err(ScriptError::new(code::CONNECTION_FAILED, format!("{host} didn't answer")));
            }
            self.note(format!("connect {host}{}", if reuse { " (reuse)" } else { "" }));
            self.open_channels.fetch_add(1, Ordering::SeqCst);
            Ok(Arc::new(MockChannel { world: self.clone(), host: host.into(), open: AtomicBool::new(true) })
                as Arc<dyn Channel>)
        })
    }
}

impl Channel for MockChannel {
    fn execute<'a>(
        &'a self,
        command: &'a str,
        timeout: Duration,
        limit: usize,
    ) -> BoxFuture<'a, PResult<CommandResult>> {
        Box::pin(async move {
            if !self.open.load(Ordering::SeqCst) {
                return Err(ScriptError::new(code::CONNECTION_FAILED, "the session is closed"));
            }
            self.world.note(format!("exec {} {command}", self.host));
            let reply = {
                let s = lock(&self.world.state);
                s.replies
                    .get(&(self.host.clone(), command.to_string()))
                    .or_else(|| s.replies.get(&("*".to_string(), command.to_string())))
                    .cloned()
            };
            let r = reply.unwrap_or(Reply {
                stderr: format!(
                    "sh: {}: command not found\n",
                    command.split_whitespace().next().unwrap_or("")
                ),
                exit_code: 127,
                ..Reply::default()
            });
            if r.delay > timeout {
                tokio::time::sleep(timeout).await;
                return Err(ScriptError::new(code::TIMEOUT, "the command took too long"));
            }
            if !r.delay.is_zero() {
                tokio::time::sleep(r.delay).await;
            }
            let cut = |s: &str| -> (String, bool) {
                if s.len() <= limit {
                    return (s.to_string(), false);
                }
                let mut end = limit;
                while !s.is_char_boundary(end) {
                    end -= 1;
                }
                (s.get(..end).unwrap_or("").to_string(), true)
            };
            let (stdout, t1) = cut(&r.stdout);
            let (stderr, t2) = cut(&r.stderr);
            Ok(CommandResult {
                stdout,
                stderr,
                exit_code: Some(r.exit_code),
                duration_ms: u64::try_from(r.delay.as_millis()).unwrap_or(u64::MAX),
                truncated: r.truncated || t1 || t2,
            })
        })
    }
    fn is_open(&self) -> bool {
        self.open.load(Ordering::SeqCst)
    }
    fn files(&self) -> BoxFuture<'_, PResult<Arc<dyn RemoteFiles>>> {
        Box::pin(async move {
            Ok(Arc::new(MockFiles { world: self.world.clone(), host: self.host.clone() })
                as Arc<dyn RemoteFiles>)
        })
    }
    fn close(&self) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            if self.open.swap(false, Ordering::SeqCst) {
                self.world.open_channels.fetch_sub(1, Ordering::SeqCst);
                self.world.note(format!("close {}", self.host));
            }
        })
    }
}

struct MockFiles {
    world: MockWorld,
    host: String,
}

fn entry(path: &str, kind: &str, size: u64) -> FileEntry {
    FileEntry {
        name: path.rsplit('/').next().unwrap_or(path).to_string(),
        path: path.to_string(),
        kind: kind.to_string(),
        size,
        modified: Some(1_700_000_000),
        mode: Some(0o644),
    }
}

impl RemoteFiles for MockFiles {
    fn list<'a>(&'a self, path: &'a str) -> BoxFuture<'a, PResult<Vec<FileEntry>>> {
        Box::pin(async move {
            let s = lock(&self.world.state);
            let prefix = format!("{}/", path.trim_end_matches('/'));
            let mut out: Vec<FileEntry> = Vec::new();
            for ((h, p), data) in &s.files {
                if h == &self.host && p.starts_with(&prefix) {
                    let rest = p.get(prefix.len()..).unwrap_or("");
                    match rest.split_once('/') {
                        None => out.push(entry(p, "file", data.len() as u64)),
                        Some((dir, _)) => {
                            let d = format!("{prefix}{dir}");
                            if !out.iter().any(|e| e.path == d) {
                                out.push(entry(&d, "folder", 0));
                            }
                        }
                    }
                }
            }
            for (h, d) in &s.folders {
                if h == &self.host
                    && d.starts_with(&prefix)
                    && !d.get(prefix.len()..).unwrap_or("/").contains('/')
                    && !out.iter().any(|e| &e.path == d)
                {
                    out.push(entry(d, "folder", 0));
                }
            }
            if out.is_empty() && !s.folders.contains(&(self.host.clone(), path.to_string())) {
                return Err(ScriptError::new(code::NOT_FOUND, format!("{path} doesn't exist")));
            }
            out.sort_by(|a, b| a.name.cmp(&b.name));
            Ok(out)
        })
    }
    fn stat<'a>(&'a self, path: &'a str) -> BoxFuture<'a, PResult<FileEntry>> {
        Box::pin(async move {
            let s = lock(&self.world.state);
            if let Some(d) = s.files.get(&(self.host.clone(), path.to_string())) {
                return Ok(entry(path, "file", d.len() as u64));
            }
            if s.folders.contains(&(self.host.clone(), path.to_string())) {
                return Ok(entry(path, "folder", 0));
            }
            Err(ScriptError::new(code::NOT_FOUND, format!("{path} doesn't exist")))
        })
    }
    fn read<'a>(&'a self, path: &'a str, max: usize) -> BoxFuture<'a, PResult<Vec<u8>>> {
        Box::pin(async move {
            let d = self
                .world
                .file(&self.host, path)
                .ok_or_else(|| ScriptError::new(code::NOT_FOUND, format!("{path} doesn't exist")))?;
            Ok(d.into_iter().take(max).collect())
        })
    }
    fn write<'a>(&'a self, path: &'a str, data: &'a [u8], overwrite: bool) -> BoxFuture<'a, PResult<()>> {
        Box::pin(async move {
            if !overwrite && self.world.file(&self.host, path).is_some() {
                return Err(ScriptError::new(code::FILE_EXISTS, format!("{path} exists already")));
            }
            self.world.note(format!("write {} {path}", self.host));
            self.world.put_file(&self.host, path, data);
            Ok(())
        })
    }
    fn mkdir<'a>(&'a self, path: &'a str) -> BoxFuture<'a, PResult<()>> {
        Box::pin(async move {
            self.world.note(format!("mkdir {} {path}", self.host));
            lock(&self.world.state).folders.insert((self.host.clone(), path.to_string()));
            Ok(())
        })
    }
    fn rename<'a>(&'a self, from: &'a str, to: &'a str) -> BoxFuture<'a, PResult<()>> {
        Box::pin(async move {
            let mut s = lock(&self.world.state);
            let data = s
                .files
                .remove(&(self.host.clone(), from.to_string()))
                .ok_or_else(|| ScriptError::new(code::NOT_FOUND, format!("{from} doesn't exist")))?;
            s.files.insert((self.host.clone(), to.to_string()), data);
            s.log.push(format!("rename {} {from} {to}", self.host));
            Ok(())
        })
    }
}

impl Terminals for MockWorld {
    fn list(&self) -> PResult<Vec<TerminalView>> {
        Ok(lock(&self.state).terminals.clone())
    }
    fn read(&self, id: &str, lines: usize) -> PResult<String> {
        let s = lock(&self.state);
        if s.secret_prompt.contains(id) {
            return Err(secret_asked());
        }
        let screen =
            s.screens.get(id).ok_or_else(|| ScriptError::new(code::NOT_FOUND, "that terminal isn't open"))?;
        let all: Vec<&str> = screen.lines().collect();
        Ok(all.iter().skip(all.len().saturating_sub(lines)).copied().collect::<Vec<_>>().join("\n"))
    }
    fn send(&self, id: &str, text: &str) -> PResult<()> {
        let mut s = lock(&self.state);
        if !s.screens.contains_key(id) {
            return Err(ScriptError::new(code::NOT_FOUND, "that terminal isn't open"));
        }
        if s.secret_prompt.contains(id) {
            return Err(secret_asked());
        }
        s.log.push(format!("send {id} {}", text.escape_debug()));
        let extra: Vec<String> = s
            .echoes
            .iter()
            .filter(|(t, trig, _)| t == id && text.contains(trig.as_str()))
            .map(|e| e.2.clone())
            .collect();
        if let Some(screen) = s.screens.get_mut(id) {
            screen.push_str(text);
            for e in extra {
                screen.push_str(&e);
            }
        }
        Ok(())
    }

    fn controlled(&self, id: &str, by: Option<&ScriptOrigin>) {
        lock(&self.state).controlled.push((id.to_string(), by.is_some()));
    }
}

impl Interact for MockWorld {
    fn ask<'a>(&'a self, _from: &'a ScriptOrigin, q: &'a Interaction) -> BoxFuture<'a, PResult<Answer>> {
        Box::pin(async move {
            if !self.interactive.load(Ordering::SeqCst) {
                return Err(ScriptError::new(code::INTERACTION_UNAVAILABLE, "nobody is there to answer"));
            }
            self.note(format!("ask {}", serde_json::to_string(q).unwrap_or_default()));
            Ok(lock(&self.state).answers.pop_front().unwrap_or(Answer::Dismissed))
        })
    }
    fn notify(&self, _from: &ScriptOrigin, message: &str) {
        lock(&self.state).notifications.push(message.to_string());
    }
    fn show_report(&self, _from: &ScriptOrigin, report: &ReportData) {
        lock(&self.state).reports.push(report.clone());
    }
}

impl Environment for MockWorld {
    fn vault_locked(&self) -> bool {
        self.locked.load(Ordering::SeqCst)
    }
}
