// SPDX-License-Identifier: GPL-3.0-only
//! The trusted side of every `shellglow.*` call: checks policy, permission and scope, enforces limits, carries
//! the call out through the providers, and cleans up whatever the script leaves behind.
//!
//! The VM (in this process or a worker) can only send [`Request`]s here. Nothing a script does changes what it
//! was granted; a person can widen a grant during an interactive run, and scheduled runs are never asked.

use crate::error::{ScriptError, code, lock};
use crate::events::{EventKind, LogEntry, now_ms};
use crate::limits::Limits;
use crate::permissions::{
    Capability, CapabilityInfo, Check, Decision, Forbidden, Grants, Resource, content_hash,
};
use crate::policy::ScriptPolicy;
use crate::protocol::{
    Answer, HostFilter, HostView, Interaction, ReportData, ReportFormat, Request, VmEvent,
};
use crate::providers::{
    BoxFuture, Channel, Connect, PResult, Providers, RemoteFiles, ScriptOrigin, TransferOptions,
};
use serde_json::{Value, json};
use shellglow_core::access::Scrub;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Asked while a script runs, when it reaches for something outside its approved scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuntimeQuestion {
    pub origin: ScriptOrigin,
    pub capability: CapabilityInfo,
    /// What it wants to touch, for people.
    pub resource: String,
    pub reason: String,
}

/// Answers runtime permission questions (the UI). Never asked during scheduled runs.
pub trait RuntimeApprover: Send + Sync {
    fn ask<'a>(&'a self, q: &'a RuntimeQuestion) -> BoxFuture<'a, Decision>;
}

pub type Emit = Arc<dyn Fn(EventKind) + Send + Sync>;
pub type Stopper = Arc<dyn Fn(ScriptError) + Send + Sync>;

/// How many times each terminal is attached, across every execution: its mark goes when the last lets go.
pub type TerminalUse = Arc<Mutex<HashMap<String, usize>>>;

pub struct BrokerSetup {
    pub origin: ScriptOrigin,
    pub providers: Providers,
    pub policy: ScriptPolicy,
    pub limits: Limits,
    pub grants: Grants,
    pub forbidden: Forbidden,
    /// Hosts the person chose for this run.
    pub selected: Vec<String>,
    pub interactive: bool,
    pub approver: Option<Arc<dyn RuntimeApprover>>,
    pub scrub: Arc<dyn Scrub>,
    pub emit: Emit,
    /// Shared by every execution of the engine.
    pub terminal_use: TerminalUse,
    /// Ends the whole execution (a limit the script can't catch).
    pub stop: Stopper,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct BrokerUsage {
    pub output_bytes: u64,
    pub file_ops: u64,
    pub hosts_contacted: u64,
}

struct Open {
    host: String,
    channel: Arc<dyn Channel>,
}

pub struct HostBroker {
    s: BrokerSetup,
    grants: Mutex<Grants>,
    sessions: Mutex<HashMap<u64, Open>>,
    terminals: Mutex<HashMap<u64, String>>,
    next: AtomicU64,
    log_seq: AtomicU64,
    ops: tokio::sync::Semaphore,
    output: AtomicUsize,
    file_ops: AtomicUsize,
    calls: AtomicU64,
    contacted: Mutex<BTreeSet<String>>,
}

/// The longest command, terminal text or answer.
const MAX_TEXT: usize = 64 * 1024;

impl HostBroker {
    pub fn new(s: BrokerSetup) -> Arc<Self> {
        Arc::new(Self {
            grants: Mutex::new(s.grants.clone()),
            ops: tokio::sync::Semaphore::new(s.limits.max_concurrency.max(1)),
            s,
            sessions: Mutex::new(HashMap::new()),
            terminals: Mutex::new(HashMap::new()),
            next: AtomicU64::new(1),
            log_seq: AtomicU64::new(1),
            output: AtomicUsize::new(0),
            file_ops: AtomicUsize::new(0),
            calls: AtomicU64::new(0),
            contacted: Mutex::new(BTreeSet::new()),
        })
    }

    pub fn usage(&self) -> BrokerUsage {
        BrokerUsage {
            output_bytes: self.output.load(Ordering::Relaxed) as u64,
            file_ops: self.file_ops.load(Ordering::Relaxed) as u64,
            hosts_contacted: lock(&self.contacted).len() as u64,
        }
    }

    pub fn grants(&self) -> Grants {
        lock(&self.grants).clone()
    }

    /// Hides secrets Shellglow knows (the open vault), then anything that looks like one.
    fn scrubbed(&self, text: &str) -> String {
        shellglow_core::access::redact(&self.s.scrub.scrub(text))
    }

    /// Every text in a value, cleaned the same way.
    pub fn scrub_value(&self, v: Value) -> Value {
        shellglow_core::access::redact::map_strings(v, &|s| self.scrubbed(s))
    }

    /// Cleans an error's message; its code stays.
    pub fn scrub_error(&self, e: ScriptError) -> ScriptError {
        ScriptError { message: self.scrubbed(&e.message), code: e.code }
    }

    /// Ends the whole execution: a limit the script can't catch, whatever process its VM runs in.
    fn over(&self, code: &str, why: &str) -> ScriptError {
        let e = ScriptError::new(code, why);
        (self.s.stop)(e.clone());
        e
    }

    /// Titles, column names and cells. A column keeps one name in the heading and in every row, and two that
    /// look the same once cleaned stay two.
    fn scrub_report(&self, r: &ReportData) -> ReportData {
        let mut names: HashMap<&str, String> = HashMap::new();
        let mut taken: BTreeSet<String> = BTreeSet::new();
        for name in r.columns.iter().chain(r.rows.iter().flat_map(|row| row.keys())) {
            if names.contains_key(name.as_str()) {
                continue;
            }
            let clean = self.scrubbed(name);
            let mut unique = clean.clone();
            let mut n = 2u64;
            while !taken.insert(unique.clone()) {
                unique = format!("{clean} ({n})");
                n += 1;
            }
            names.insert(name, unique);
        }
        let named = |k: &String| names.get(k.as_str()).cloned().unwrap_or_default();
        ReportData {
            title: self.scrubbed(&r.title),
            columns: r.columns.iter().map(named).collect(),
            rows: r
                .rows
                .iter()
                .map(|row| row.iter().map(|(k, v)| (named(k), self.scrub_value(v.clone()))).collect())
                .collect(),
        }
    }

    /// Counts output against the limit; over it, the execution ends.
    fn count_output(&self, bytes: usize) -> PResult<()> {
        let total = self.output.fetch_add(bytes, Ordering::Relaxed).saturating_add(bytes);
        if total > self.s.limits.max_output_bytes {
            return Err(self.over(code::LIMIT_OUTPUT, "the script printed more than allowed"));
        }
        Ok(())
    }

    /// Fire-and-forget output.
    pub fn event(&self, ev: VmEvent) {
        match ev {
            VmEvent::Log { level, message, host, fields } => {
                // Counted before it is cleaned, so a flood costs as little as possible.
                let size = message.len()
                    + host.as_ref().map_or(0, String::len)
                    + fields.as_ref().map_or(0, |f| f.to_string().len());
                if self.count_output(size).is_err() {
                    return;
                }
                let fields =
                    fields.map(|f| shellglow_core::access::redact::map_strings(f, &|s| self.scrubbed(s)));
                let message = self.scrubbed(&message);
                let host = host.map(|h| self.scrubbed(&h));
                let seq = self.log_seq.fetch_add(1, Ordering::Relaxed);
                (self.s.emit)(EventKind::Log(LogEntry {
                    seq,
                    at_ms: now_ms(),
                    level,
                    message,
                    host,
                    fields,
                }));
            }
            VmEvent::Progress { done, total, message } => {
                // Only its beginning is shown, so no more than plenty is cleaned.
                let some = |m: String| m.chars().take(MAX_TEXT).collect::<String>();
                let message = message.map(|m| self.scrubbed(&some(m)).chars().take(500).collect());
                (self.s.emit)(EventKind::Progress { done, total, message });
            }
        }
    }

    /// Policy, and whether the capability was granted at all, whatever its scope.
    fn holds(&self, cap: Capability) -> PResult<()> {
        if let Some(why) = self.s.policy.forbids(cap) {
            return Err(ScriptError::new(code::POLICY_DENIED, why));
        }
        if lock(&self.grants).capabilities.contains(&cap) {
            return Ok(());
        }
        Err(ScriptError::new(code::PERMISSION_DENIED, format!("the script wasn't given '{cap}'")))
    }

    /// Policy, then grants and scope, then (interactive runs only) a person.
    async fn allow(&self, cap: Capability, res: Resource) -> PResult<()> {
        self.holds(cap)?;
        let check = lock(&self.grants).check(cap, &res, &self.s.forbidden);
        let why = match check {
            Check::Allowed => return Ok(()),
            Check::Denied(why) => return Err(ScriptError::new(code::PERMISSION_DENIED, why)),
            Check::Ask(why) => why,
        };
        let refused = ScriptError::new(code::PERMISSION_DENIED, why.clone());
        let Some(approver) = self.s.approver.as_ref().filter(|_| self.s.interactive) else {
            return Err(refused);
        };
        let q = RuntimeQuestion {
            origin: self.s.origin.clone(),
            capability: cap.into(),
            resource: describe(&res),
            reason: why,
        };
        let decision = approver.ask(&q).await;
        (self.s.emit)(EventKind::Permission { capability: cap, resource: on_record(&res), decision });
        match decision {
            Decision::AllowOnce => Ok(()),
            // Nothing is kept past this run from a question asked during it.
            Decision::AllowExecution | Decision::AllowVersion => {
                lock(&self.grants).widen(cap, &res);
                Ok(())
            }
            Decision::Deny => Err(refused),
        }
    }

    async fn op(&self) -> PResult<tokio::sync::SemaphorePermit<'_>> {
        self.ops.acquire().await.map_err(|_| ScriptError::new(code::INTERNAL, "the execution is ending"))
    }

    fn file_op(&self) -> PResult<()> {
        if self.file_ops.fetch_add(1, Ordering::Relaxed) >= self.s.limits.max_file_ops {
            return Err(self.over(code::LIMIT_FILES, "the script made more file operations than allowed"));
        }
        Ok(())
    }

    fn within(&self, ms: u64) -> Duration {
        Duration::from_millis(ms.clamp(1, self.s.limits.max_duration_ms.max(1)))
    }

    fn channel(&self, session: u64) -> PResult<(String, Arc<dyn Channel>)> {
        lock(&self.sessions)
            .get(&session)
            .map(|o| (o.host.clone(), o.channel.clone()))
            .ok_or_else(|| invalid("that session is closed, or isn't this script's"))
    }

    /// The host's files, and one of the turns hosts are worked on at once: kept until the operation is over.
    async fn files(
        &self,
        session: u64,
        cap: Capability,
        paths: &[&str],
    ) -> PResult<(Arc<dyn RemoteFiles>, tokio::sync::SemaphorePermit<'_>)> {
        paths.iter().try_for_each(|p| absolute_remote(p))?;
        let (host, ch) = self.channel(session)?;
        self.allow(cap, Resource::Host(host)).await?;
        self.file_op()?;
        let turn = self.op().await?;
        Ok((ch.files().await?, turn))
    }

    /// Where a local path leads now, links followed. Permission is for that place, and only that place is used
    /// afterwards (see [`local_open`]).
    fn real(&self, cap: Capability, path: &str) -> PResult<PathBuf> {
        self.holds(cap)?;
        // Before anything looks at the path: that alone would sign the person in to a server the script names.
        // Where a person allowed something, they chose the server.
        let share = crate::permissions::network_share(Path::new(path));
        if share.is_some_and(|s| !lock(&self.grants).names_share(&s)) {
            let m = "a script can't name a network share that nobody chose for it";
            return Err(ScriptError::new(code::PERMISSION_DENIED, m));
        }
        crate::permissions::resolve_local(Path::new(path)).map_err(|e| {
            ScriptError::new(code::PERMISSION_DENIED, format!("that local path isn't allowed: {e}"))
        })
    }

    async fn local(&self, cap: Capability, path: &str) -> PResult<PathBuf> {
        let p = self.real(cap, path)?;
        self.allow(cap, Resource::LocalPath(p.clone())).await?;
        self.file_op()?;
        Ok(p)
    }

    fn resolve_host(&self, key: &str) -> PResult<HostView> {
        let all = self.s.providers.inventory.hosts()?;
        let k = key.trim();
        all.iter()
            .find(|h| h.id == k)
            .or_else(|| all.iter().find(|h| h.name.eq_ignore_ascii_case(k)))
            .or_else(|| all.iter().find(|h| h.address.eq_ignore_ascii_case(k)))
            .cloned()
            .ok_or_else(|| ScriptError::new(code::NOT_FOUND, format!("no saved host is called '{k}'")))
    }

    fn matches(&self, f: &HostFilter, h: &HostView) -> bool {
        let eq = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
        let named = f.name.as_ref().is_none_or(|n| {
            let n = n.to_lowercase();
            h.name.to_lowercase().contains(&n) || h.address.to_lowercase().contains(&n)
        });
        let grouped = f
            .group
            .as_ref()
            .is_none_or(|g| h.group_ids.iter().any(|x| x == g) || h.groups.iter().any(|x| eq(x, g)));
        let state = f.state.as_ref().is_none_or(|s| match s.to_ascii_lowercase().as_str() {
            "connected" => h.connected,
            "disconnected" => !h.connected,
            _ => false,
        });
        named
            && grouped
            && state
            && f.tags.iter().all(|t| h.tags.iter().any(|x| eq(x, t)))
            && f.protocol.as_ref().is_none_or(|p| eq(p, &h.protocol))
            && f.favorite.is_none_or(|v| v == h.favorite)
            && f.selected.is_none_or(|v| v == self.s.selected.contains(&h.id))
    }

    /// Carries out one request from the VM.
    pub async fn handle(&self, req: Request) -> PResult<Value> {
        use Request as R;
        // Counted in the VM too; this count holds when the VM can't be trusted.
        if self.calls.fetch_add(1, Ordering::Relaxed) >= self.s.limits.max_calls {
            return Err(self.over(code::LIMIT_CALLS, "the script made more calls than allowed"));
        }
        // While Shellglow is locked a script may only let go of things.
        let lets_go =
            matches!(req, R::SessionStatus { .. } | R::Disconnect { .. } | R::TerminalRelease { .. });
        if !lets_go && self.s.providers.environment.vault_locked() {
            return Err(ScriptError::new(code::VAULT_LOCKED, "Shellglow is locked"));
        }
        match req {
            R::HostsList => {
                self.holds(Capability::HostsRead)?;
                value(self.s.providers.inventory.hosts()?)
            }
            R::HostsFind { filter } => {
                self.holds(Capability::HostsRead)?;
                let all = self.s.providers.inventory.hosts()?;
                value(all.into_iter().filter(|h| self.matches(&filter, h)).collect::<Vec<_>>())
            }
            R::HostsGet { name } => {
                self.holds(Capability::HostsRead)?;
                value(self.resolve_host(&name)?)
            }
            R::HostsSelected => {
                // The person chose these for this script: it may know what they are.
                let all = self.s.providers.inventory.hosts()?;
                let picked = self.s.selected.iter().filter_map(|id| all.iter().find(|h| &h.id == id));
                value(picked.collect::<Vec<_>>())
            }
            R::GroupsList => {
                self.holds(Capability::GroupsRead)?;
                value(self.s.providers.inventory.groups()?)
            }
            R::Connect { host, reuse, timeout_ms } => self.connect(&host, reuse, timeout_ms).await,
            R::Execute { session, command, timeout_ms } => {
                let (host, ch) = self.channel(session)?;
                self.allow(Capability::SessionsExecute, Resource::Host(host)).await?;
                if command.len() > MAX_TEXT {
                    return Err(invalid("the command is longer than 64 KiB"));
                }
                let _turn = self.op().await?;
                let limit = self.s.limits.max_command_output_bytes;
                value(ch.execute(&command, self.within(timeout_ms), limit).await?)
            }
            R::SessionStatus { session } => {
                let open = self.channel(session).is_ok_and(|(_, c)| c.is_open());
                value(if open { "open" } else { "closed" })
            }
            R::Disconnect { session } => {
                let open = lock(&self.sessions).remove(&session);
                if let Some(o) = open {
                    // On its own, so it is closed even if the script stops waiting.
                    let _ = tokio::spawn(async move { o.channel.close().await }).await;
                }
                value(true)
            }
            R::TerminalsList => {
                if self.holds(Capability::SessionsOutput).is_err() {
                    self.holds(Capability::SessionsInteractive)?;
                }
                let allowed = lock(&self.grants).terminals.clone();
                let all = self.s.providers.terminals.list()?;
                value(all.into_iter().filter(|t| allowed.contains(&t.id)).collect::<Vec<_>>())
            }
            R::TerminalAttach { id } => self.attach(id).await,
            R::TerminalSend { terminal, text } => {
                let id = self.terminal(terminal)?;
                let res = Resource::Terminal { session: id.clone() };
                self.allow(Capability::SessionsInteractive, res).await?;
                if text.len() > MAX_TEXT {
                    return Err(invalid("text sent to a terminal is limited to 64 KiB at once"));
                }
                self.s.providers.terminals.send(&id, &text)?;
                value(true)
            }
            R::TerminalRead { terminal, lines } => {
                let id = self.terminal(terminal)?;
                self.allow(Capability::SessionsOutput, Resource::Terminal { session: id.clone() }).await?;
                value(self.s.providers.terminals.read(&id, lines.min(5000))?)
            }
            R::TerminalWait { terminal, needle, regex, timeout_ms } => {
                let id = self.terminal(terminal)?;
                self.allow(Capability::SessionsOutput, Resource::Terminal { session: id.clone() }).await?;
                self.wait_terminal(&id, &needle, regex, timeout_ms).await
            }
            R::TerminalRelease { terminal } => {
                self.release(terminal);
                value(true)
            }
            R::FilesList { session, path } => {
                let (f, _turn) = self.files(session, Capability::FilesRemoteRead, &[&path]).await?;
                value(f.list(&path).await?)
            }
            R::FilesStat { session, path } => {
                let (f, _turn) = self.files(session, Capability::FilesRemoteRead, &[&path]).await?;
                value(f.stat(&path).await?)
            }
            R::FilesRead { session, path, max } => {
                let (f, _turn) = self.files(session, Capability::FilesRemoteRead, &[&path]).await?;
                value(utf8(self.read_remote(&*f, &path, max).await?))
            }
            R::FilesChecksum { session, path } => {
                let (f, _turn) = self.files(session, Capability::FilesRemoteRead, &[&path]).await?;
                value(content_hash(&self.read_remote(&*f, &path, usize::MAX).await?))
            }
            R::FilesWrite { session, path, text, overwrite } => {
                self.fits("the text", text.len())?;
                let (f, _turn) = self.files(session, Capability::FilesRemoteWrite, &[&path]).await?;
                if !overwrite && there(&*f, &path).await? {
                    return Err(exists(&path));
                }
                f.write(&path, text.as_bytes(), overwrite).await?;
                value(true)
            }
            R::FilesMkdir { session, path } => {
                let (f, _turn) = self.files(session, Capability::FilesRemoteWrite, &[&path]).await?;
                f.mkdir(&path).await?;
                value(true)
            }
            R::FilesRename { session, from, to } => {
                let (f, _turn) = self.files(session, Capability::FilesRemoteWrite, &[&from, &to]).await?;
                if there(&*f, &to).await? {
                    return Err(exists(&to));
                }
                f.rename(&from, &to).await?;
                value(true)
            }
            R::Download { session, remote, local, overwrite } => {
                self.download(session, &remote, &local, overwrite).await
            }
            R::Upload { session, local, remote, overwrite } => {
                self.upload(session, &local, &remote, overwrite).await
            }
            R::LocalList { path } => {
                let p = self.local(Capability::FilesLocalRead, &path).await?;
                value(off_thread(move || local_list(&p, Path::new(&path))).await?)
            }
            R::LocalRead { path, max } => {
                let p = self.local(Capability::FilesLocalRead, &path).await?;
                let max = max.min(self.s.limits.max_file_bytes);
                value(utf8(off_thread(move || local_read(&p, max)).await?))
            }
            R::LocalWrite { path, text, overwrite } => {
                let p = self.local(Capability::FilesLocalWrite, &path).await?;
                self.fits("the text", text.len())?;
                off_thread(move || local_write(&p, text.as_bytes(), overwrite)).await?;
                value(true)
            }
            R::Ask { interaction } => self.ask(&interaction).await,
            R::Notify { message } => {
                self.holds(Capability::NotificationsShow)?;
                self.count_output(message.len())?;
                let message: String = self.scrubbed(&message).chars().take(500).collect();
                self.s.providers.interact.notify(&self.s.origin, &message);
                (self.s.emit)(EventKind::Notification { message });
                value(true)
            }
            R::ShowReport { report } => {
                self.count_output(serde_json::to_string(&report).map_or(0, |s| s.len()))?;
                let report = self.scrub_report(&report);
                self.s.providers.interact.show_report(&self.s.origin, &report);
                (self.s.emit)(EventKind::Report { report });
                value(true)
            }
            R::ExportReport { report, format, path } => self.export(&report, format, path).await,
        }
    }

    fn fits(&self, what: &str, bytes: usize) -> PResult<()> {
        let max = self.s.limits.max_file_bytes;
        if bytes > max {
            return Err(ScriptError::new(
                code::LIMIT_SIZE,
                format!("{what} is {bytes} bytes; one file operation may carry {max}"),
            ));
        }
        Ok(())
    }

    /// A whole remote file, refused rather than cut when it is larger than `max` or the limit. The caller holds
    /// a turn already.
    async fn read_remote(&self, f: &dyn RemoteFiles, path: &str, max: usize) -> PResult<Vec<u8>> {
        let max = max.min(self.s.limits.max_file_bytes);
        let size = f.stat(path).await?.size;
        let over = |n: u64| {
            ScriptError::new(
                code::LIMIT_SIZE,
                format!("{path} is {n} bytes; at most {max} can be read at once"),
            )
        };
        if size > max as u64 {
            return Err(over(size));
        }
        // One byte more than allowed tells a file that grew, or whose size the server got wrong (/proc).
        let data = f.read(path, max.saturating_add(1)).await?;
        if data.len() > max { Err(over(data.len() as u64)) } else { Ok(data) }
    }

    async fn connect(&self, host: &str, reuse: bool, timeout_ms: u64) -> PResult<Value> {
        let h = self.resolve_host(host)?;
        self.allow(Capability::SessionsConnect, Resource::Host(h.id.clone())).await?;
        {
            let mut seen = lock(&self.contacted);
            if !seen.contains(&h.id) && seen.len() >= self.s.limits.max_targets {
                return Err(self.over(code::LIMIT_TARGETS, "the script reached more hosts than allowed"));
            }
            seen.insert(h.id.clone());
        }
        let _turn = self.op().await?;
        let how = Connect { reuse, timeout: self.within(timeout_ms), attended: self.s.interactive };
        let channel = self.s.providers.sessions.connect(&h.id, how).await?;
        let handle = self.next.fetch_add(1, Ordering::Relaxed);
        lock(&self.sessions).insert(handle, Open { host: h.id.clone(), channel });
        value(json!({ "handle": handle, "host": h }))
    }

    async fn attach(&self, id: String) -> PResult<Value> {
        let r = Resource::Terminal { session: id.clone() };
        if self.allow(Capability::SessionsInteractive, r.clone()).await.is_err() {
            self.allow(Capability::SessionsOutput, r).await?;
        }
        if !self.s.providers.terminals.list()?.iter().any(|t| t.id == id) {
            return Err(ScriptError::new(code::NOT_FOUND, "that terminal isn't open"));
        }
        let handle = self.next.fetch_add(1, Ordering::Relaxed);
        lock(&self.terminals).insert(handle, id.clone());
        // Told while the count is held, so "taken" and "let go" arrive in the order they happened.
        let mut used = lock(&self.s.terminal_use);
        *used.entry(id.clone()).or_default() += 1;
        self.s.providers.terminals.controlled(&id, Some(&self.s.origin));
        (self.s.emit)(EventKind::TerminalControl { terminal: id, active: true });
        drop(used);
        value(json!({ "handle": handle }))
    }

    fn terminal(&self, handle: u64) -> PResult<String> {
        lock(&self.terminals).get(&handle).cloned().ok_or_else(|| invalid("that terminal was released"))
    }

    fn release(&self, handle: u64) {
        let Some(id) = lock(&self.terminals).remove(&handle) else { return };
        let mut used = lock(&self.s.terminal_use);
        // Attached more than once, by this script or another, it stays marked until the last one lets go.
        if let Some(n) = used.get_mut(&id)
            && *n > 1
        {
            *n -= 1;
            return;
        }
        used.remove(&id);
        self.s.providers.terminals.controlled(&id, None);
        (self.s.emit)(EventKind::TerminalControl { terminal: id, active: false });
    }

    async fn wait_terminal(&self, id: &str, needle: &str, regex: bool, timeout_ms: u64) -> PResult<Value> {
        let re = if regex {
            let r = regex::RegexBuilder::new(needle).size_limit(1 << 20).build();
            Some(r.map_err(|e| invalid(format!("that isn't a regular expression: {e}")))?)
        } else {
            None
        };
        let end = tokio::time::Instant::now() + self.within(timeout_ms);
        loop {
            // It may have been locked while this waited.
            if self.s.providers.environment.vault_locked() {
                return Err(ScriptError::new(code::VAULT_LOCKED, "Shellglow is locked"));
            }
            let text = self.s.providers.terminals.read(id, 200)?;
            let hit = match &re {
                Some(r) => r.find(&text).map(|m| m.as_str().to_string()),
                None => text.contains(needle).then(|| needle.to_string()),
            };
            if let Some(m) = hit {
                return value(json!({ "text": m, "screen": text }));
            }
            // What appears after the time is up is too late, so it isn't looked at again then.
            tokio::time::sleep_until(end.min(tokio::time::Instant::now() + Duration::from_millis(100))).await;
            if tokio::time::Instant::now() >= end {
                return Err(ScriptError::new(code::TIMEOUT, "the text didn't appear in time"));
            }
        }
    }

    fn transfer_options(&self, overwrite: bool) -> TransferOptions {
        TransferOptions { overwrite, max_bytes: self.s.limits.max_file_bytes as u64 }
    }

    async fn download(&self, session: u64, remote: &str, local: &str, overwrite: bool) -> PResult<Value> {
        let (host, ch) = self.channel(session)?;
        absolute_remote(remote)?;
        let path = self.real(Capability::TransfersDownload, local)?;
        let res = Resource::HostAndPath { host: host.clone(), path: path.clone() };
        self.allow(Capability::TransfersDownload, res).await?;
        self.file_op()?;
        if !overwrite && path.exists() {
            return Err(exists(local));
        }
        let _turn = self.op().await?;
        if let Some(t) = &self.s.providers.transfers {
            return value(t.download(&host, remote, &path, self.transfer_options(overwrite)).await?);
        }
        let files = ch.files().await?;
        let data = self.read_remote(&*files, remote, usize::MAX).await?;
        let done = json!({ "bytes": data.len(), "sha256": content_hash(&data) });
        off_thread(move || local_write(&path, &data, overwrite)).await?;
        value(done)
    }

    async fn upload(&self, session: u64, local: &str, remote: &str, overwrite: bool) -> PResult<Value> {
        let (host, ch) = self.channel(session)?;
        absolute_remote(remote)?;
        let path = self.real(Capability::TransfersUpload, local)?;
        let res = Resource::HostAndPath { host: host.clone(), path: path.clone() };
        self.allow(Capability::TransfersUpload, res).await?;
        self.file_op()?;
        let _turn = self.op().await?;
        if let Some(t) = &self.s.providers.transfers {
            return value(t.upload(&host, &path, remote, self.transfer_options(overwrite)).await?);
        }
        let max = self.s.limits.max_file_bytes;
        let data = off_thread(move || local_read(&path, max)).await?;
        let files = ch.files().await?;
        if !overwrite && there(&*files, remote).await? {
            return Err(exists(remote));
        }
        files.write(remote, &data, overwrite).await?;
        value(json!({ "bytes": data.len(), "sha256": content_hash(&data) }))
    }

    async fn ask(&self, q: &Interaction) -> PResult<Value> {
        if !self.s.interactive {
            return Err(ScriptError::new(
                code::INTERACTION_UNAVAILABLE,
                "nobody is there to answer (a scheduled run)",
            ));
        }
        let a = self.s.providers.interact.ask(&self.s.origin, q).await?;
        Ok(match (q, a) {
            (_, Answer::Dismissed) => Value::Null,
            (Interaction::Text { .. }, Answer::Text(s)) => Value::String(s.chars().take(MAX_TEXT).collect()),
            (Interaction::Number { min, max, .. }, Answer::Number(n)) => {
                if min.is_some_and(|m| n < m) || max.is_some_and(|m| n > m) {
                    return Err(invalid("the number is outside its range"));
                }
                json!(n)
            }
            (Interaction::Select { options, .. }, Answer::Choice(c)) if options.contains(&c) => {
                Value::String(c)
            }
            (Interaction::MultiSelect { options, .. }, Answer::Choices(c))
                if c.iter().all(|x| options.contains(x)) =>
            {
                value(c)?
            }
            (Interaction::Checkbox { .. } | Interaction::Confirm { .. }, Answer::Bool(b)) => Value::Bool(b),
            // Picking a path is the person's permission for that path, for what the script already may do.
            (Interaction::OpenFile { .. }, Answer::Path(p)) => {
                lock(&self.grants).local_read.push(resolved(&p)?);
                Value::String(p)
            }
            (Interaction::SaveFile { .. }, Answer::Path(p)) => {
                lock(&self.grants).local_write.push(resolved(&p)?);
                Value::String(p)
            }
            (Interaction::Directory { .. }, Answer::Path(p)) => {
                let r = resolved(&p)?;
                let mut g = lock(&self.grants);
                g.local_write.push(r.clone());
                g.local_read.push(r);
                Value::String(p)
            }
            _ => return Err(ScriptError::new(code::INTERNAL, "the answer doesn't fit the question")),
        })
    }

    async fn export(
        &self,
        report: &ReportData,
        format: ReportFormat,
        path: Option<String>,
    ) -> PResult<Value> {
        self.holds(Capability::ReportsExport)?;
        // A path picked in a save dialog may replace a file (the dialog asks); one the script names never does.
        let (path, chosen) = match path {
            Some(p) => (p, false),
            None => {
                let safe = |c: char| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '-' };
                let stem: String = report.title.chars().map(safe).take(60).collect();
                let stem = if stem.is_empty() { "report".to_string() } else { stem };
                let q = Interaction::SaveFile {
                    prompt: format!("Save the report '{}'", report.title),
                    suggested: format!("{stem}.{}", format.extension()),
                };
                match self.ask(&q).await? {
                    Value::String(p) => (p, true),
                    _ => return Err(ScriptError::new(code::INTERACTION_CANCELLED, "no file was chosen")),
                }
            }
        };
        let real = self.local(Capability::ReportsExport, &path).await?;
        let max = self.s.limits.max_file_bytes;
        let text = crate::report::render(&self.scrub_report(report), format, max).map_err(|_| {
            ScriptError::new(code::LIMIT_SIZE, format!("the report would be larger than {max} bytes"))
        })?;
        off_thread(move || local_write(&real, text.as_bytes(), chosen)).await?;
        value(path)
    }

    /// Closes everything the script opened. Connections a terminal shares stay open for it, and a terminal the
    /// script controlled is handed back untouched.
    pub async fn cleanup(&self) {
        // First what takes no time: a terminal isn't the script's any more.
        let handles: Vec<u64> = lock(&self.terminals).keys().copied().collect();
        for h in handles {
            self.release(h);
        }
        let mut closing = tokio::task::JoinSet::new();
        for (_, o) in lock(&self.sessions).drain() {
            closing.spawn(async move { o.channel.close().await });
        }
        // All at once, and together no longer than this. What isn't closed by then goes on by itself.
        let all = async { while closing.join_next().await.is_some() {} };
        let _ = tokio::time::timeout(Duration::from_secs(5), all).await;
        closing.detach_all();
    }
}

fn invalid(m: impl Into<String>) -> ScriptError {
    ScriptError::new(code::INVALID_ARGUMENT, m)
}

fn value<T: serde::Serialize>(v: T) -> PResult<Value> {
    serde_json::to_value(v).map_err(|e| ScriptError::new(code::INTERNAL, e.to_string()))
}

fn utf8(b: Vec<u8>) -> String {
    String::from_utf8(b).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

/// `/etc/hosts`, or `C:/x` for servers that run on Windows. A path without a root would depend on where the
/// server starts looking.
fn absolute_remote(path: &str) -> PResult<()> {
    let drive = matches!(path.as_bytes(), [d, b':', b'/' | b'\\', ..] if d.is_ascii_alphabetic());
    if path.starts_with('/') || drive {
        Ok(())
    } else {
        Err(invalid(format!("'{path}' isn't an absolute path on the server")))
    }
}

fn exists(path: &str) -> ScriptError {
    ScriptError::new(code::FILE_EXISTS, format!("{path} exists already; nothing was replaced"))
}

/// Whether something is at a remote path. Any other failure is reported: "couldn't tell" must never be taken
/// for "nothing there", or a file could be replaced without anyone asking for it.
async fn there(f: &dyn RemoteFiles, path: &str) -> PResult<bool> {
    match f.stat(path).await {
        Ok(_) => Ok(true),
        Err(e) if e.code == code::NOT_FOUND => Ok(false),
        Err(e) => Err(e),
    }
}

fn resolved(p: &str) -> PResult<PathBuf> {
    crate::permissions::resolve_local(Path::new(p)).map_err(|e| invalid(e.to_string()))
}

fn describe(r: &Resource) -> String {
    match r {
        Resource::None => String::new(),
        Resource::Host(h) => format!("host {h}"),
        Resource::Terminal { session } => format!("terminal {session}"),
        Resource::LocalPath(p) => p.display().to_string(),
        Resource::HostAndPath { host, path } => format!("host {host} and {}", path.display()),
    }
}

/// The same for the audit record, without the path: a script may have made it up from anything it read.
fn on_record(r: &Resource) -> String {
    match r {
        Resource::LocalPath(_) => "a file or folder on this computer".into(),
        Resource::HostAndPath { host, .. } => format!("host {host} and a file on this computer"),
        Resource::None | Resource::Host(_) | Resource::Terminal { .. } => describe(r),
    }
}

/// Runs work with this computer's files where waiting is allowed: a network drive that hangs holds up neither
/// the script's end nor anything else.
async fn off_thread<T: Send + 'static>(f: impl FnOnce() -> PResult<T> + Send + 'static) -> PResult<T> {
    let done = tokio::task::spawn_blocking(f).await;
    done.unwrap_or_else(|_| Err(ScriptError::new(code::INTERNAL, "the execution is ending")))
}

fn moved(p: &Path) -> ScriptError {
    let m = format!("{} changed while it was being opened", p.display());
    ScriptError::new(code::PERMISSION_DENIED, m)
}

/// Whether a path still leads where it did when it was allowed: nothing in it became a link since.
fn still_there(p: &Path) -> PResult<()> {
    match crate::permissions::resolve_local(p) {
        Ok(now) if now == p => Ok(()),
        _ => Err(moved(p)),
    }
}

/// Opens a file that was allowed, and makes sure it is that one: `p` has no links in it, and a file reached
/// through one put there afterwards is refused. Only ordinary files, since opening a pipe may wait for ever.
fn local_open(p: &Path) -> PResult<std::fs::File> {
    let odd = || ScriptError::new(code::FILE_FAILED, format!("{} isn't an ordinary file", p.display()));
    if !std::fs::metadata(p).map_err(|e| local_err(&e, p))?.is_file() {
        return Err(odd());
    }
    let mut how = std::fs::OpenOptions::new();
    how.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        how.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
    }
    let f = how.open(p).map_err(|e| local_err(&e, p))?;
    if !f.metadata().map_err(|e| local_err(&e, p))?.is_file() {
        return Err(odd());
    }
    // Linux says which file was opened. Elsewhere the path is looked at again.
    #[cfg(target_os = "linux")]
    {
        use std::os::fd::AsRawFd;
        if let Ok(opened) = std::fs::read_link(format!("/proc/self/fd/{}", f.as_raw_fd())) {
            return if opened == p { Ok(f) } else { Err(moved(p)) };
        }
    }
    still_there(p)?;
    Ok(f)
}

fn local_err(e: &std::io::Error, p: &Path) -> ScriptError {
    match e.kind() {
        std::io::ErrorKind::NotFound => {
            ScriptError::new(code::NOT_FOUND, format!("{} doesn't exist", p.display()))
        }
        _ => ScriptError::new(code::FILE_FAILED, format!("{}: {e}", p.display())),
    }
}

/// Lists `p`; the entries' paths start with `shown`, as the script wrote it.
fn local_list(p: &Path, shown: &Path) -> PResult<Vec<crate::protocol::FileEntry>> {
    let mut out = Vec::new();
    still_there(p)?;
    for e in std::fs::read_dir(p).map_err(|e| local_err(&e, p))?.take(10_000) {
        let e = e.map_err(|e| local_err(&e, p))?;
        let m = e.metadata().map_err(|x| local_err(&x, p))?;
        let kind = if m.is_dir() {
            "folder"
        } else if m.is_symlink() {
            "link"
        } else {
            "file"
        };
        out.push(crate::protocol::FileEntry {
            name: e.file_name().to_string_lossy().into_owned(),
            path: shown.join(e.file_name()).to_string_lossy().into_owned(),
            kind: kind.into(),
            size: m.len(),
            modified: m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .and_then(|d| i64::try_from(d.as_secs()).ok()),
            mode: None,
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

fn local_read(p: &Path, max: usize) -> PResult<Vec<u8>> {
    use std::io::Read;
    let f = local_open(p)?;
    let mut out = Vec::new();
    f.take((max as u64).saturating_add(1)).read_to_end(&mut out).map_err(|e| local_err(&e, p))?;
    if out.len() > max {
        return Err(ScriptError::new(
            code::LIMIT_SIZE,
            format!("{} is larger than the {max} bytes that can be read at once", p.display()),
        ));
    }
    Ok(out)
}

fn local_write(p: &Path, data: &[u8], overwrite: bool) -> PResult<()> {
    still_there(p)?;
    let failed = |e: crate::error::Error| ScriptError::new(code::FILE_FAILED, e.to_string());
    if overwrite {
        return crate::registry::write_atomic(p, data).map_err(failed);
    }
    if crate::registry::write_new(p, data).map_err(failed)? {
        Ok(())
    } else {
        Err(exists(&p.display().to_string()))
    }
}

/// The in-process adapter: the VM thread calls the broker directly.
pub struct LocalBroker(pub Arc<HostBroker>);

impl crate::vm::VmBroker for LocalBroker {
    fn call(&self, req: Request) -> crate::vm::LocalBoxFuture<'static, PResult<Value>> {
        let b = self.0.clone();
        Box::pin(async move { b.handle(req).await })
    }
    fn event(&self, ev: VmEvent) {
        self.0.event(ev);
    }
}
