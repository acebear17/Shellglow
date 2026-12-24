// SPDX-License-Identifier: GPL-3.0-only
//! Executions from request to result. [`ScriptEngine`] is what the app talks to:
//!
//! ```text
//! create ─ Created ─ validate ─ Validating ─┬─ AwaitingPermission ─ decide ─ Pending ─ start ─ Running ─┬─ Completed
//!                                           ├─ Pending (nothing to ask, or already approved)             ├─ Failed
//!                                           ├─ PolicyDenied                                              ├─ TimedOut
//!                                           └─ Failed                                                    └─ Cancelling ─ Cancelled
//! ```
//!
//! What runs is the exact text that was validated and approved: a script saved in between changes nothing for
//! this execution, and needs its own approval for the next. Policy is read again when the script starts.
//!
//! Cancelling stops the script and what it was waiting for. It can't undo what a server already did.

use crate::audit::{AuditEvent, AuditRecord, ScriptAudit};
use crate::broker::{BrokerSetup, HostBroker, LocalBroker, RuntimeApprover, TerminalUse};
use crate::error::{Error, Result, ScriptError, code, lock};
use crate::events::{EventKind, ExecutionEvent, LogEntry, LogFilter, now_ms};
use crate::history::{History, HistoryEntry, HistoryQuery};
use crate::limits::Limits;
use crate::metadata::{Diagnostic, ScriptMeta, Severity};
use crate::modules::{self, Module};
use crate::parameters::ParamKind;
use crate::permissions::{
    ApprovalKey, ApprovalRecord, ApprovalStore, Capability, Decision, Forbidden, Grants, HostRef,
    PermissionRequest, content_hash, resolve_local,
};
use crate::policy::{PolicySource, ScriptPolicy};
use crate::protocol::{Level, ReportData, VmOutcome};
use crate::providers::{Providers, ScriptOrigin};
use crate::registry::{Origin, ScriptLibrary, Values};
use crate::vm::{VmControl, VmJob};
use crate::worker::WorkerCommand;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use shellglow_core::access::Scrub;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{Semaphore, broadcast, watch};

/// Finished executions kept in memory with their output.
const KEEP_FINISHED: usize = 200;
/// How long a stopped in-process VM has to end before it is left behind.
const GRACE: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Created,
    Validating,
    AwaitingPermission,
    Pending,
    Running,
    Cancelling,
    Cancelled,
    Completed,
    Failed,
    TimedOut,
    PolicyDenied,
}

impl Status {
    pub fn is_final(self) -> bool {
        matches!(self, Self::Cancelled | Self::Completed | Self::Failed | Self::TimedOut | Self::PolicyDenied)
    }
}

/// What started an execution.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Trigger {
    #[default]
    Manual,
    /// Nobody is asked anything: what isn't already approved doesn't run.
    Scheduled { schedule: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScriptSource {
    /// A script of the library, by id.
    Library(String),
    /// Text that isn't saved, as the editor has it. `id` names the script being edited, if it has one.
    Text { id: Option<String>, name: String, source: String },
}

/// What to run, with what, and on what. The hosts, terminals and folders are the ones the person picked for
/// this run: they become the scope that is approved.
#[derive(Clone, Debug, PartialEq)]
pub struct ExecutionRequest {
    pub source: ScriptSource,
    pub params: Values,
    /// Host ids.
    pub hosts: Vec<String>,
    /// Ids of open terminals the script may control.
    pub terminals: Vec<String>,
    pub local_read: Vec<PathBuf>,
    pub local_write: Vec<PathBuf>,
    /// Lower limits than the engine's. Higher ones are ignored.
    pub max_duration: Option<Duration>,
    pub trigger: Trigger,
    /// Whether a person is there to answer questions. Scheduled runs never ask, whatever this says.
    pub interactive: bool,
    /// Only run the script when its text still has this hash: the version a schedule was made for.
    pub expected_hash: Option<String>,
}

impl ExecutionRequest {
    pub fn new(source: ScriptSource) -> Self {
        Self {
            source,
            params: Values::new(),
            hosts: Vec::new(),
            terminals: Vec::new(),
            local_read: Vec::new(),
            local_write: Vec::new(),
            max_duration: None,
            trigger: Trigger::Manual,
            interactive: true,
            expected_hash: None,
        }
    }
    pub fn script(id: &str) -> Self {
        Self::new(ScriptSource::Library(id.into()))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ResourceUsage {
    pub instructions: u64,
    pub peak_memory_bytes: u64,
    pub calls: u64,
    pub output_bytes: u64,
    pub file_ops: u64,
    pub hosts_contacted: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    pub done: u64,
    pub total: Option<u64>,
    pub message: Option<String>,
}

/// One execution as it is now.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExecutionRecord {
    pub id: String,
    pub script_id: String,
    pub script_name: String,
    pub script_version: String,
    pub content_hash: String,
    /// Milliseconds since 1970, as the other times.
    pub created_at: i64,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
    pub elapsed_ms: u64,
    pub status: Status,
    pub trigger: Trigger,
    pub targets: Vec<HostRef>,
    pub granted: Vec<Capability>,
    pub usage: ResourceUsage,
    pub progress: Option<Progress>,
    /// What the script returned.
    pub result: Option<Value>,
    pub error: Option<ScriptError>,
    /// Ran in a worker process of its own.
    pub isolated: bool,
    /// Output lines no longer kept, because there were too many.
    pub dropped_lines: u64,
}

/// What validating found.
#[derive(Clone, Debug, PartialEq)]
pub struct Validation {
    pub status: Status,
    pub diagnostics: Vec<Diagnostic>,
    /// Set when a person must decide (`AwaitingPermission`).
    pub request: Option<PermissionRequest>,
}

/// Everything the engine is made of.
pub struct EngineParts {
    pub library: Arc<ScriptLibrary>,
    pub providers: Providers,
    pub policy: Arc<dyn PolicySource>,
    pub approvals: ApprovalStore,
    pub history: History,
    pub audit: ScriptAudit,
    /// Hides secrets Shellglow knows in everything a script shows.
    pub scrub: Arc<dyn Scrub>,
    /// Folders no script may reach, whatever is approved: Shellglow's own data. The library is added by itself.
    pub forbidden: Forbidden,
    pub limits: Limits,
    /// `None`: scripts run on a thread of their own inside the app.
    pub worker: Option<WorkerCommand>,
    pub approver: Option<Arc<dyn RuntimeApprover>>,
    /// Checked against a script's `@shellglow`.
    pub app_version: String,
    pub runtime: tokio::runtime::Handle,
    /// Executions running at once; more wait as `Pending`.
    pub max_running: usize,
}

/// A script ready to run: its text, modules and scope are fixed from here on.
struct Prepared {
    source: String,
    modules: BTreeMap<String, Module>,
    hashes: BTreeMap<String, String>,
    params: Map<String, Value>,
    selected: Vec<String>,
    /// The scope, with every capability asked for and allowed by policy.
    scope: Grants,
    optional: Vec<Capability>,
    signed_by: Option<String>,
    policy: ScriptPolicy,
    limits: Limits,
}

struct State {
    record: ExecutionRecord,
    prepared: Option<Arc<Prepared>>,
    grants: Option<Grants>,
    logs: Vec<LogEntry>,
    reports: Vec<ReportData>,
}

struct Run {
    request: ExecutionRequest,
    control: Arc<VmControl>,
    state: Mutex<State>,
    status: watch::Sender<Status>,
}

struct Shared {
    parts: EngineParts,
    forbidden: Forbidden,
    runs: Mutex<HashMap<String, Arc<Run>>>,
    events: broadcast::Sender<ExecutionEvent>,
    slots: Semaphore,
    closing: AtomicBool,
    terminal_use: TerminalUse,
}

/// An execution held on to: its end can be waited for even when the engine has forgotten it since.
pub(crate) struct Handle(Arc<Run>);

impl Handle {
    pub(crate) fn record(&self) -> ExecutionRecord {
        snapshot(&self.0)
    }
    pub(crate) async fn ended(&self) -> ExecutionRecord {
        ended(&self.0).await
    }
}

async fn ended(run: &Run) -> ExecutionRecord {
    let mut rx = run.status.subscribe();
    let _ = rx.wait_for(|s| s.is_final()).await;
    snapshot(run)
}

/// Why an execution never got to run.
struct Refusal {
    status: Status,
    error: ScriptError,
    diagnostics: Vec<Diagnostic>,
}

impl Refusal {
    fn failed(c: &str, m: impl Into<String>) -> Self {
        Self { status: Status::Failed, error: ScriptError::new(c, m), diagnostics: Vec::new() }
    }
    fn policy(m: impl Into<String>) -> Self {
        Self {
            status: Status::PolicyDenied,
            error: ScriptError::new(code::POLICY_DENIED, m),
            diagnostics: Vec::new(),
        }
    }
}

/// The automation engine. Cheap to clone; every clone is the same engine.
#[derive(Clone)]
pub struct ScriptEngine(Arc<Shared>);

impl ScriptEngine {
    pub fn new(parts: EngineParts) -> Self {
        let mut forbidden = parts.forbidden.clone();
        forbidden.0.push(parts.library.root().to_path_buf());
        // Compared with paths whose links were followed, so follow theirs too.
        for f in &mut forbidden.0 {
            if let Ok(real) = resolve_local(f) {
                *f = real;
            }
        }
        Self(Arc::new(Shared {
            slots: Semaphore::new(parts.max_running.max(1)),
            forbidden,
            runs: Mutex::new(HashMap::new()),
            events: broadcast::Sender::new(4096),
            closing: AtomicBool::new(false),
            terminal_use: TerminalUse::default(),
            parts,
        }))
    }

    pub fn library(&self) -> &Arc<ScriptLibrary> {
        &self.0.parts.library
    }
    pub fn policy(&self) -> ScriptPolicy {
        self.0.parts.policy.current()
    }
    pub fn audit(&self) -> &ScriptAudit {
        &self.0.parts.audit
    }
    pub(crate) fn runtime(&self) -> &tokio::runtime::Handle {
        &self.0.parts.runtime
    }
    pub(crate) fn vault_locked(&self) -> bool {
        self.0.parts.providers.environment.vault_locked()
    }

    /// Every event of every execution. A listener that falls behind misses the oldest; the record and
    /// [`logs`](Self::logs) still have them.
    pub fn subscribe(&self) -> broadcast::Receiver<ExecutionEvent> {
        self.0.events.subscribe()
    }

    /// Checks a script the way [`validate`](Self::validate) does, without making an execution: for an editor.
    /// Nothing of it runs.
    pub fn check(&self, source: &str) -> Vec<Diagnostic> {
        check_source(&self.0.parts.library, &self.0.parts.app_version, source)
    }

    /// Registers an execution. Nothing is checked, asked or run yet.
    pub fn create(&self, request: ExecutionRequest) -> Result<String> {
        if self.0.closing.load(Ordering::SeqCst) {
            return Err(Error::State("Shellglow is closing".into()));
        }
        let id = crate::registry::random_id()?;
        let (script_id, script_name) = match &request.source {
            ScriptSource::Library(id) => (id.clone(), id.clone()),
            ScriptSource::Text { id, name, .. } => (id.clone().unwrap_or_default(), name.clone()),
        };
        let record = ExecutionRecord {
            id: id.clone(),
            script_id,
            script_name,
            script_version: String::new(),
            content_hash: String::new(),
            created_at: now_ms(),
            started_at: None,
            finished_at: None,
            elapsed_ms: 0,
            status: Status::Created,
            trigger: request.trigger.clone(),
            targets: Vec::new(),
            granted: Vec::new(),
            usage: ResourceUsage::default(),
            progress: None,
            result: None,
            error: None,
            isolated: self.0.parts.worker.is_some(),
            dropped_lines: 0,
        };
        let run = Arc::new(Run {
            request,
            control: VmControl::new(),
            state: Mutex::new(State {
                record,
                prepared: None,
                grants: None,
                logs: Vec::new(),
                reports: Vec::new(),
            }),
            status: watch::Sender::new(Status::Created),
        });
        let mut runs = lock(&self.0.runs);
        runs.insert(id.clone(), run);
        forget_old(&mut runs);
        Ok(id)
    }

    fn run(&self, id: &str) -> Result<Arc<Run>> {
        lock(&self.0.runs).get(id).cloned().ok_or_else(|| Error::NotFound(format!("execution {id}")))
    }

    /// Checks everything that can be checked before running: policy, syntax, metadata, modules, signatures,
    /// parameters, targets and permissions.
    pub fn validate(&self, id: &str) -> Result<Validation> {
        let run = self.run(id)?;
        self.0.step(&run, &[Status::Created], Status::Validating)?;
        let mut diagnostics = Vec::new();
        let prepared = match self.0.prepare(&run, &mut diagnostics) {
            Ok(p) => Arc::new(p),
            Err(r) => {
                diagnostics.extend(r.diagnostics);
                if r.status == Status::PolicyDenied {
                    self.0.note(&run, AuditEvent::PolicyDenied { reason: r.error.message.clone() });
                }
                self.0.finish(&run, r.status, None, Some(r.error));
                return Ok(Validation { status: r.status, diagnostics, request: None });
            }
        };
        let record = lock(&run.state).record.clone();
        let kept = prepared.policy.allow_persistent_approvals.then(|| {
            let hosts = &prepared.scope.hosts;
            self.0.parts.approvals.find(&ApprovalKey {
                script_id: &record.script_id,
                content_hash: &record.content_hash,
                dependencies: &prepared.hashes,
                capabilities: &prepared.scope.capabilities,
                hosts,
                local_read: &prepared.scope.local_read,
                local_write: &prepared.scope.local_write,
                policy: &prepared.policy.fingerprint(),
            })
        });
        let granted = if prepared.scope.capabilities.is_empty() {
            Some(BTreeSet::new())
        } else {
            kept.flatten().map(|a| a.granted)
        };
        if let Some(granted) = granted {
            let capabilities: Vec<Capability> = granted.iter().copied().collect();
            if !capabilities.is_empty() {
                let e = AuditEvent::Permission { decision: Decision::AllowVersion, capabilities, kept: true };
                self.0.note(&run, e);
            }
            self.0.grant(&run, &prepared, granted);
            self.0.step(&run, &[Status::Validating], Status::Pending)?;
            return Ok(Validation { status: Status::Pending, diagnostics, request: None });
        }
        if run.request.trigger != Trigger::Manual {
            let e = ScriptError::new(
                code::APPROVAL_REQUIRED,
                "this version of the script isn't approved for a schedule; run it once and allow this version",
            );
            self.0.finish(&run, Status::Failed, None, Some(e));
            return Ok(Validation { status: Status::Failed, diagnostics, request: None });
        }
        let request = self.0.question(&record, &prepared);
        lock(&run.state).prepared = Some(prepared);
        self.0.step(&run, &[Status::Validating], Status::AwaitingPermission)?;
        self.0.emit(&run, EventKind::PermissionRequired { request: Box::new(request.clone()) });
        Ok(Validation { status: Status::AwaitingPermission, diagnostics, request: Some(request) })
    }

    /// A person's answer to the permission request. `optional` are the optional capabilities they allowed too.
    /// Only the app calls this; nothing a script can reach does.
    pub fn decide(&self, id: &str, decision: Decision, optional: &[Capability]) -> Result<Status> {
        let run = self.run(id)?;
        let (prepared, record) = {
            let s = lock(&run.state);
            let p = s.prepared.clone().filter(|_| s.record.status == Status::AwaitingPermission);
            (p.ok_or_else(|| Error::State("nothing waits for a decision".into()))?, s.record.clone())
        };
        let mut granted = prepared.scope.capabilities.clone();
        granted.retain(|c| !prepared.optional.contains(c) || optional.contains(c));
        let capabilities = granted.iter().copied().collect();
        if decision == Decision::Deny {
            self.0.note(&run, AuditEvent::Permission { decision, capabilities, kept: false });
            let e = ScriptError::new(
                code::PERMISSION_DENIED,
                "the permissions the script asked for were refused",
            );
            self.0.finish(&run, Status::Cancelled, None, Some(e));
            return Ok(Status::Cancelled);
        }
        if decision == Decision::AllowVersion {
            if !prepared.policy.allow_persistent_approvals || record.script_id.is_empty() {
                return Err(Error::Policy(
                    "this approval can't be kept; allow this execution instead".into(),
                ));
            }
            self.0.parts.approvals.keep(ApprovalRecord {
                script_id: record.script_id.clone(),
                script_version: record.script_version.clone(),
                content_hash: record.content_hash.clone(),
                dependencies: prepared.hashes.clone(),
                capabilities: prepared.scope.capabilities.clone(),
                hosts: prepared.scope.hosts.clone(),
                local_read: prepared.scope.local_read.clone(),
                local_write: prepared.scope.local_write.clone(),
                granted: granted.clone(),
                policy: prepared.policy.fingerprint(),
                approved_at: now_ms() / 1000,
            })?;
        }
        self.0.note(&run, AuditEvent::Permission { decision, capabilities, kept: false });
        self.0.grant(&run, &prepared, granted);
        self.0.step(&run, &[Status::AwaitingPermission], Status::Pending)?;
        Ok(Status::Pending)
    }

    /// Starts an approved execution. It stays `Pending` until there is room for it.
    pub fn start(&self, id: &str) -> Result<()> {
        let run = self.run(id)?;
        if self.0.closing.load(Ordering::SeqCst) {
            return Err(Error::State("Shellglow is closing".into()));
        }
        if self.vault_locked() {
            return Err(ScriptError::new(code::VAULT_LOCKED, "Shellglow is locked; unlock it first").into());
        }
        let (prepared, grants, record) = {
            let mut s = lock(&run.state);
            if s.record.status != Status::Pending {
                return Err(Error::State("the execution isn't approved, or started already".into()));
            }
            let Some(p) = s.prepared.clone() else {
                return Err(Error::State("the execution started already".into()));
            };
            if self.policy() != p.policy {
                return Err(Error::Policy(
                    "policy changed since this was approved; run the script again".into(),
                ));
            }
            // Taken, so a second start finds nothing.
            s.prepared = None;
            (p, s.grants.clone().unwrap_or_default(), s.record.clone())
        };
        if matches!(run.request.source, ScriptSource::Library(_)) {
            let _ = self.0.parts.library.used(&record.script_id);
        }
        let shared = self.0.clone();
        self.0.parts.runtime.spawn(async move {
            let (s, r) = (shared.clone(), run.clone());
            let work = tokio::spawn(async move { s.execute(r, prepared, grants, record).await });
            if work.await.is_err() {
                let e =
                    ScriptError::new(code::INTERNAL, "the scripting engine failed while running the script");
                shared.finish(&run, Status::Failed, None, Some(e));
            }
        });
        Ok(())
    }

    /// Creates and validates, and starts at once when there is nothing to ask. When it can't start, the
    /// execution is over: nobody was told its id.
    pub fn launch(&self, request: ExecutionRequest) -> Result<(String, Validation)> {
        let (h, v) = self.launch_held(request)?;
        Ok((h.record().id, v))
    }

    pub(crate) fn launch_held(&self, request: ExecutionRequest) -> Result<(Handle, Validation)> {
        let id = self.create(request)?;
        let run = self.run(&id)?;
        let v = self.validate(&id)?;
        if v.status == Status::Pending
            && let Err(e) = self.start(&id)
        {
            let e = ScriptError::from(e);
            let status = if e.code == code::POLICY_DENIED { Status::PolicyDenied } else { Status::Failed };
            self.0.finish(&run, status, None, Some(e.clone()));
            return Err(e.into());
        }
        Ok((Handle(run), v))
    }

    /// Stops an execution. What a server already did stays done; sessions a person opened stay open.
    pub fn cancel(&self, id: &str) -> Result<Status> {
        let run = self.run(id)?;
        let was = {
            // Decided in one go: what is running ends itself, once, when all of it has been tidied up.
            let mut s = lock(&run.state);
            let was = s.record.status;
            if !was.is_final() {
                run.control.cancel();
            }
            if was == Status::Running {
                s.record.status = Status::Cancelling;
                run.status.send_replace(Status::Cancelling);
            }
            was
        };
        match was {
            Status::Running => {
                self.0.emit(&run, EventKind::Status { status: Status::Cancelling });
                self.0.note(&run, AuditEvent::CancelRequested);
                Ok(Status::Cancelling)
            }
            Status::Cancelling => Ok(was),
            _ if was.is_final() => Ok(was),
            _ => {
                let e = ScriptError::new(code::CANCELLED, "the execution was cancelled before it ran");
                self.0.finish(&run, Status::Cancelled, None, Some(e));
                Ok(Status::Cancelled)
            }
        }
    }

    /// The emergency stop: every execution, now. Returns how many were told to stop.
    pub fn cancel_all(&self) -> usize {
        let open: Vec<String> = {
            let runs = lock(&self.0.runs);
            runs.iter().filter(|(_, r)| !r.status.borrow().is_final()).map(|(id, _)| id.clone()).collect()
        };
        open.iter().filter(|id| self.cancel(id).is_ok()).count()
    }

    /// Stops everything and waits for it to end. No execution can be created afterwards.
    pub async fn shutdown(&self, within: Duration) {
        self.0.closing.store(true, Ordering::SeqCst);
        self.cancel_all();
        let ids: Vec<String> = lock(&self.0.runs).keys().cloned().collect();
        let all = async {
            for id in ids {
                let _ = self.wait(&id).await;
            }
        };
        let _ = tokio::time::timeout(within, all).await;
    }

    /// Waits for the end of an execution.
    pub async fn wait(&self, id: &str) -> Result<ExecutionRecord> {
        Ok(ended(&*self.run(id)?).await)
    }

    pub fn get(&self, id: &str) -> Result<ExecutionRecord> {
        Ok(snapshot(&*self.run(id)?))
    }

    /// Executions in memory, newest first: every one that hasn't ended, and the last that have.
    pub fn list(&self) -> Vec<ExecutionRecord> {
        let runs: Vec<Arc<Run>> = lock(&self.0.runs).values().cloned().collect();
        let mut all: Vec<ExecutionRecord> = runs.iter().map(|r| snapshot(r)).collect();
        all.sort_by_key(|r| std::cmp::Reverse(r.created_at));
        all
    }

    pub fn logs(&self, id: &str, filter: &LogFilter) -> Result<Vec<LogEntry>> {
        let run = self.run(id)?;
        let s = lock(&run.state);
        Ok(s.logs.iter().filter(|l| filter.matches(l)).cloned().collect())
    }

    pub fn reports(&self, id: &str) -> Result<Vec<ReportData>> {
        Ok(lock(&self.run(id)?.state).reports.clone())
    }

    pub fn history(&self, q: &HistoryQuery) -> Vec<HistoryEntry> {
        self.0.parts.history.query(q)
    }

    /// Applies the retention period now; the app calls it once, as soon as it has made the engine.
    pub fn prune_history(&self) -> Result<()> {
        self.0.parts.history.prune(self.policy().history_days, now_ms())
    }
    pub fn clear_history(&self) -> Result<()> {
        self.0.parts.history.clear()
    }

    /// Approvals that are kept.
    pub fn approvals(&self) -> Vec<ApprovalRecord> {
        self.0.parts.approvals.list()
    }
    /// Forgets every approval of a script: it asks again next time.
    pub fn revoke(&self, script_id: &str) -> Result<usize> {
        self.0.parts.approvals.revoke(script_id)
    }

    /// Deletes a script and its approvals.
    pub fn delete_script(&self, script_id: &str) -> Result<()> {
        self.0.parts.library.delete(script_id)?;
        self.revoke(script_id).map(|_| ())
    }
}

/// Checks a script's text against a library, without an engine: its header, its syntax, the modules it asks for
/// and what it uses without declaring. Nothing of it runs. An editor calls this before any engine is made.
pub fn check_source(library: &ScriptLibrary, app_version: &str, source: &str) -> Vec<Diagnostic> {
    let (meta, mut d) = crate::metadata::parse(source);
    if let Err((line, m)) = crate::vm::check_syntax(source, "script") {
        d.push(Diagnostic::error(line, code::SYNTAX, m));
    }
    match modules::resolve(source, &|n| library.module(n).ok()) {
        Ok(found) => d.extend(module_problems(&meta, &found)),
        Err(e) => d.push(Diagnostic::error(0, "module", e)),
    }
    d.extend(crate::documentation::undeclared(source, &meta));
    if let Some(e) = too_old(app_version, &meta) {
        d.push(Diagnostic::error(0, "metadata", e));
    }
    d.sort_by_key(|x| (x.severity, x.line));
    d
}

fn snapshot(run: &Run) -> ExecutionRecord {
    let mut r = lock(&run.state).record.clone();
    if let (Some(start), None) = (r.started_at, r.finished_at) {
        r.elapsed_ms = u64::try_from(now_ms() - start).unwrap_or(0);
        let u = run.control.usage();
        r.usage.instructions = u.instructions;
        r.usage.peak_memory_bytes = u.peak_memory_bytes;
    }
    r
}

/// Drops the oldest finished executions once there are too many.
fn forget_old(runs: &mut HashMap<String, Arc<Run>>) {
    let mut done: Vec<(i64, String)> = runs
        .iter()
        .filter(|(_, r)| r.status.borrow().is_final())
        .map(|(id, r)| (lock(&r.state).record.created_at, id.clone()))
        .collect();
    done.sort();
    let extra = done.len().saturating_sub(KEEP_FINISHED);
    for (_, id) in done.into_iter().take(extra) {
        runs.remove(&id);
    }
}

impl Shared {
    /// Moves to the next status, if the execution is in one of these.
    fn step(&self, run: &Arc<Run>, from: &[Status], to: Status) -> Result<()> {
        {
            let mut s = lock(&run.state);
            if !from.contains(&s.record.status) {
                return Err(Error::State(format!("the execution is {:?}", s.record.status)));
            }
            s.record.status = to;
            run.status.send_replace(to);
        }
        self.emit(run, EventKind::Status { status: to });
        Ok(())
    }

    fn emit(&self, run: &Arc<Run>, kind: EventKind) {
        let id = {
            let mut s = lock(&run.state);
            match &kind {
                EventKind::Log(l) => {
                    if s.logs.len() < self.parts.limits.max_events {
                        s.logs.push(l.clone());
                    } else {
                        s.record.dropped_lines += 1;
                    }
                }
                EventKind::Progress { done, total, message } => {
                    s.record.progress =
                        Some(Progress { done: *done, total: *total, message: message.clone() });
                }
                EventKind::Report { report } => s.reports.push(report.clone()),
                _ => {}
            }
            s.record.id.clone()
        };
        // Nobody listening is fine.
        let _ = self.events.send(ExecutionEvent { execution_id: id, at_ms: now_ms(), kind });
    }

    fn audit(&self, run: &Run, event: AuditEvent) -> Result<()> {
        let r = lock(&run.state).record.clone();
        self.parts.audit.write(&AuditRecord {
            at_ms: now_ms(),
            execution_id: r.id,
            script_id: r.script_id,
            script_version: r.script_version,
            content_hash: r.content_hash,
            targets: r.targets.into_iter().map(|t| t.id).collect(),
            event,
        })
    }

    /// Records something that already happened, and says so when it can't.
    fn note(&self, run: &Arc<Run>, event: AuditEvent) {
        if let Err(e) = self.audit(run, event) {
            self.warn(run, format!("this couldn't be added to the audit record: {e}"));
        }
    }

    fn warn(&self, run: &Arc<Run>, message: String) {
        let l = LogEntry { seq: 0, at_ms: now_ms(), level: Level::Warn, message, host: None, fields: None };
        self.emit(run, EventKind::Log(l));
    }

    fn grant(&self, run: &Run, prepared: &Arc<Prepared>, granted: BTreeSet<Capability>) {
        let mut s = lock(&run.state);
        s.record.granted = granted.iter().copied().collect();
        let mut grants = prepared.scope.clone();
        grants.capabilities = granted;
        s.grants = Some(grants);
        s.prepared = Some(prepared.clone());
    }

    /// Ends an execution, once.
    fn finish(
        &self,
        run: &Arc<Run>,
        mut status: Status,
        mut result: Option<Value>,
        mut error: Option<ScriptError>,
    ) {
        let entry = {
            let mut s = lock(&run.state);
            if s.record.status.is_final() {
                return;
            }
            if s.record.status == Status::Cancelling && status == Status::Completed {
                // The person was told it is being cancelled, while the last of it was tidied up.
                (status, result, error) = (Status::Cancelled, None, Some(cancelled()));
            }
            let now = now_ms();
            let r = &mut s.record;
            r.status = status;
            r.finished_at = Some(now);
            r.elapsed_ms = r.started_at.map_or(0, |t| u64::try_from(now - t).unwrap_or(0));
            r.result = result;
            r.error = error;
            let r = r.clone();
            s.prepared = None;
            s.grants = None;
            HistoryEntry {
                execution_id: r.id,
                script_id: r.script_id,
                script_name: r.script_name,
                script_version: r.script_version,
                content_hash: r.content_hash,
                status,
                trigger: r.trigger,
                started_at: r.started_at,
                finished_at: now,
                elapsed_ms: r.elapsed_ms,
                targets: r.targets.into_iter().map(|t| t.id).collect(),
                capabilities: r.granted,
                usage: r.usage,
                error: r.error.map(without_output),
            }
        };
        let finished = AuditEvent::Finished {
            status,
            duration_ms: entry.elapsed_ms,
            error: entry.error.as_ref().map(|e| e.code.clone()),
        };
        self.note(run, finished);
        if let Err(e) = self.parts.history.add(entry, self.parts.policy.current().history_days) {
            self.warn(run, format!("this couldn't be added to the history: {e}"));
        }
        // Last, so whoever waits for the end finds everything written.
        run.status.send_replace(status);
        self.emit(run, EventKind::Status { status });
    }

    fn question(&self, r: &ExecutionRecord, p: &Prepared) -> PermissionRequest {
        let (mut required, mut optional) = (Vec::new(), Vec::new());
        for c in &p.scope.capabilities {
            if p.optional.contains(c) { optional.push((*c).into()) } else { required.push((*c).into()) }
        }
        let mut notes = Vec::new();
        let before: Vec<ApprovalRecord> =
            self.parts.approvals.list().into_iter().filter(|a| a.script_id == r.script_id).collect();
        if !before.is_empty() {
            notes.push(if before.iter().any(|a| a.content_hash == r.content_hash) {
                "You approved this version before, for another scope, with other modules or under another policy.".into()
            } else {
                "You approved an earlier version of this script. It has changed since.".to_string()
            });
        }
        if p.scope.capabilities.contains(&Capability::SessionsExecute) {
            notes
                .push("Commands run with your account on each server and can change anything it can.".into());
        }
        if !p.modules.is_empty() {
            notes.push(format!(
                "It uses modules: {}.",
                p.modules.keys().cloned().collect::<Vec<_>>().join(", ")
            ));
        }
        PermissionRequest {
            execution_id: r.id.clone(),
            script_id: r.script_id.clone(),
            script_name: r.script_name.clone(),
            script_version: r.script_version.clone(),
            content_hash: r.content_hash.clone(),
            dependencies: p.hashes.clone(),
            required,
            optional,
            hosts: r.targets.clone(),
            terminals: p.scope.terminals.iter().cloned().collect(),
            local_read: p.scope.local_read.clone(),
            local_write: p.scope.local_write.clone(),
            signed_by: p.signed_by.clone(),
            can_persist: p.policy.allow_persistent_approvals && !r.script_id.is_empty(),
            notes,
        }
    }

    fn prepare(
        &self,
        run: &Arc<Run>,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> std::result::Result<Prepared, Refusal> {
        let policy = self.parts.policy.current();
        if !policy.enabled {
            return Err(Refusal::policy("your organisation turned scripting off"));
        }
        let scheduled = run.request.trigger != Trigger::Manual;
        if scheduled && !policy.allow_scheduled {
            return Err(Refusal::policy("your organisation doesn't allow scheduled scripts"));
        }
        if policy.require_process_isolation && self.parts.worker.is_none() {
            return Err(Refusal::policy(
                "scripts must run in a process of their own, and this Shellglow has none",
            ));
        }

        // The text.
        let (source, file_name, signature, origin) = match &run.request.source {
            ScriptSource::Library(id) => {
                let s = self
                    .parts
                    .library
                    .get(id)
                    .map_err(|e| Refusal::failed(code::NOT_FOUND, e.to_string()))?;
                (s.source, s.info.file_name, s.signature, s.info.origin)
            }
            ScriptSource::Text { id, name, source } => {
                let may = if id.is_some() { policy.allow_edit } else { policy.allow_create };
                if !may || scheduled {
                    return Err(Refusal::policy("only scripts saved in the library may run here"));
                }
                // Unsaved changes to someone else's script don't make it the person's own.
                let origin = match id {
                    Some(id) => self.parts.library.get(id).map_or(Origin::Found, |s| s.info.origin),
                    None => Origin::Created,
                };
                (source.clone(), name.clone(), None, origin)
            }
        };
        let hash = content_hash(source.as_bytes());
        if run.request.expected_hash.as_ref().is_some_and(|h| *h != hash) {
            return Err(Refusal::failed(
                code::APPROVAL_REQUIRED,
                "the script changed since it was scheduled; confirm the schedule to use the new version",
            ));
        }
        if source.len() > crate::registry::MAX_SOURCE {
            return Err(Refusal::failed(code::INVALID_SCRIPT, "a script may be at most 1 MiB"));
        }
        let (meta, found) = crate::metadata::parse(&source);
        diagnostics.extend(found);
        {
            let mut s = lock(&run.state);
            s.record.content_hash = hash;
            s.record.script_version = meta.version.clone();
            s.record.script_name = if meta.name.is_empty() { file_name.clone() } else { meta.name.clone() };
        }
        if let Err((line, m)) = crate::vm::check_syntax(&source, &file_name) {
            diagnostics.push(Diagnostic::error(line, code::SYNTAX, m.clone()));
            return Err(Refusal::failed(code::SYNTAX, m));
        }
        if let Some(e) = too_old(&self.parts.app_version, &meta) {
            return Err(Refusal::failed(code::UNSUPPORTED, e));
        }

        // Its modules.
        let library = &self.parts.library;
        let modules = modules::resolve(&source, &|n| library.module(n).ok())
            .map_err(|e| Refusal::failed(code::INVALID_SCRIPT, e))?;
        diagnostics.extend(module_problems(&meta, &modules));
        if let Some(d) = diagnostics.iter().find(|d| d.severity == Severity::Error) {
            let at = if d.line > 0 { format!("line {}: ", d.line) } else { String::new() };
            return Err(Refusal::failed(code::INVALID_SCRIPT, format!("{at}{}", d.message)));
        }

        // Who vouches for it. The scripts that come with Shellglow are part of its own signed program.
        if policy.require_signed {
            let check = |what: &str, text: &str, sig: Option<&String>| {
                let sig = sig.ok_or_else(|| Refusal::policy(format!("{what} isn't signed")))?;
                crate::signing::verify(text.as_bytes(), sig, &policy.trusted_signers)
                    .map_err(|e| Refusal::policy(format!("{what} can't be used: {e}")))
            };
            if origin != Origin::Builtin {
                check("the script", &source, signature.as_ref())?;
            }
            for (name, m) in &modules {
                check(&format!("module '{name}'"), &m.source, m.signature.as_ref())?;
            }
        }

        if !origin.is_own() && self.parts.worker.is_none() {
            return Err(Refusal::failed(
                code::UNSUPPORTED,
                "a script that wasn't written here runs only in a process of its own, and this Shellglow has none",
            ));
        }

        let signed_by = signature
            .as_ref()
            .and_then(|s| crate::signing::verify(source.as_bytes(), s, &policy.trusted_signers).ok());

        // What it asks for.
        for c in &meta.permissions {
            if let Some(why) = policy.forbids(*c) {
                return Err(Refusal::policy(why));
            }
        }
        let mut capabilities: BTreeSet<Capability> = meta.permissions.iter().copied().collect();
        let mut optional = Vec::new();
        for c in meta.optional_permissions.iter().filter(|c| !meta.permissions.contains(c)) {
            if let Some(why) = policy.forbids(*c) {
                diagnostics.push(Diagnostic::warning(
                    0,
                    code::POLICY_DENIED,
                    format!("'{c}' isn't available: {why}"),
                ));
            } else if capabilities.insert(*c) {
                optional.push(*c);
            }
        }

        // With what.
        let params = crate::parameters::resolve(&meta.parameters, &run.request.params)
            .map_err(|e| Refusal::failed(code::INVALID_ARGUMENT, e.join("; ")))?;
        let mut limits = self.parts.limits.within(&policy);
        if let Some(d) = run.request.max_duration {
            limits.max_duration_ms =
                limits.max_duration_ms.min(u64::try_from(d.as_millis()).unwrap_or(u64::MAX)).max(1);
        }

        let mut scope = Grants::default();
        scope.capabilities = capabilities;
        let selected = self.targets(run, &meta, &params, &policy, &limits, &mut scope)?;
        self.folders(run, &meta, &params, &mut scope)?;
        if scheduled && !run.request.terminals.is_empty() {
            return Err(Refusal::failed(
                code::INVALID_ARGUMENT,
                "a scheduled script can't control terminals",
            ));
        }
        if scope
            .capabilities
            .iter()
            .any(|c| matches!(c, Capability::SessionsInteractive | Capability::SessionsOutput))
        {
            scope.terminals = run.request.terminals.iter().cloned().collect();
        }
        let hashes = modules::hashes(&modules);
        Ok(Prepared { source, modules, hashes, params, selected, scope, optional, signed_by, policy, limits })
    }

    /// The hosts this run is about: the ones picked, and the ones its parameters name.
    fn targets(
        &self,
        run: &Arc<Run>,
        meta: &ScriptMeta,
        params: &Map<String, Value>,
        policy: &ScriptPolicy,
        limits: &Limits,
        scope: &mut Grants,
    ) -> std::result::Result<Vec<String>, Refusal> {
        let named = |k: ParamKind| {
            let names = meta.parameters.iter().filter(move |p| p.kind == k);
            names.filter_map(|p| params.get(&p.name).and_then(Value::as_str)).collect::<Vec<&str>>()
        };
        let (host_params, group_params) = (named(ParamKind::Host), named(ParamKind::Group));
        if run.request.hosts.is_empty() && host_params.is_empty() && group_params.is_empty() {
            return Ok(Vec::new());
        }
        let hosts =
            self.parts.providers.inventory.hosts().map_err(|e| Refusal::failed(&e.code, e.message))?;
        let mut picked = Vec::new();
        for id in &run.request.hosts {
            let h = hosts.iter().find(|h| &h.id == id);
            picked.push(
                h.ok_or_else(|| Refusal::failed(code::NOT_FOUND, "a selected host isn't saved any more"))?,
            );
        }
        for n in host_params {
            let h = hosts
                .iter()
                .find(|h| h.id == n)
                .or_else(|| hosts.iter().find(|h| h.name.eq_ignore_ascii_case(n)));
            picked.push(
                h.ok_or_else(|| Refusal::failed(code::NOT_FOUND, format!("no saved host is called '{n}'")))?,
            );
        }
        for g in group_params {
            let before = picked.len();
            picked.extend(hosts.iter().filter(|h| {
                h.group_ids.iter().any(|x| x == g) || h.groups.iter().any(|x| x.eq_ignore_ascii_case(g))
            }));
            if picked.len() == before {
                return Err(Refusal::failed(code::NOT_FOUND, format!("group '{g}' has no hosts")));
            }
        }
        let mut seen = BTreeSet::new();
        picked.retain(|h| seen.insert(h.id.clone()));
        if let Some(h) = picked.iter().find(|h| {
            !meta.protocols.is_empty() && !meta.protocols.iter().any(|p| p.eq_ignore_ascii_case(&h.protocol))
        }) {
            let want = meta.protocols.join(", ");
            return Err(Refusal::failed(
                code::UNSUPPORTED,
                format!("'{}' uses {}; the script is for {want}", h.name, h.protocol),
            ));
        }
        if picked.len() > policy.max_targets {
            return Err(Refusal::policy(format!("at most {} hosts are allowed at once", policy.max_targets)));
        }
        if picked.len() > limits.max_targets {
            let m =
                format!("{} hosts is more than the {} one run may reach", picked.len(), limits.max_targets);
            return Err(Refusal::failed(code::LIMIT_TARGETS, m));
        }
        lock(&run.state).record.targets =
            picked.iter().map(|h| HostRef { id: h.id.clone(), label: h.name.clone() }).collect();
        scope.hosts = seen;
        Ok(picked.iter().map(|h| h.id.clone()).collect())
    }

    /// The folders and files this run may touch, as far as it asked to touch any.
    fn folders(
        &self,
        run: &Run,
        meta: &ScriptMeta,
        params: &Map<String, Value>,
        scope: &mut Grants,
    ) -> std::result::Result<(), Refusal> {
        use Capability as C;
        let asked = |list: &[C]| list.iter().any(|c| scope.capabilities.contains(c));
        let reads = asked(&[C::FilesLocalRead, C::TransfersUpload]);
        let writes = asked(&[C::FilesLocalWrite, C::TransfersDownload, C::ReportsExport]);
        let given = meta
            .parameters
            .iter()
            .filter(|p| matches!(p.kind, ParamKind::File | ParamKind::Directory))
            .filter_map(|p| params.get(&p.name).and_then(Value::as_str))
            .map(PathBuf::from);
        let given: Vec<PathBuf> = given.collect();
        let resolve = |paths: &[PathBuf]| -> std::result::Result<Vec<PathBuf>, Refusal> {
            let mut out: Vec<PathBuf> = Vec::new();
            for p in paths.iter().chain(&given) {
                let real = resolve_local(p)
                    .map_err(|e| Refusal::failed(code::INVALID_ARGUMENT, format!("{}: {e}", p.display())))?;
                if !out.contains(&real) {
                    out.push(real);
                }
            }
            out.sort();
            Ok(out)
        };
        if reads {
            scope.local_read = resolve(&run.request.local_read)?;
        }
        if writes {
            scope.local_write = resolve(&run.request.local_write)?;
        }
        Ok(())
    }

    /// Runs an approved script to its end.
    async fn execute(
        self: Arc<Self>,
        run: Arc<Run>,
        p: Arc<Prepared>,
        grants: Grants,
        record: ExecutionRecord,
    ) {
        let _slot = tokio::select! {
            s = self.slots.acquire() => s,
            // `cancel` ends it.
            () = run.control.stopped() => return,
        };
        // It may have waited long for its turn. One that runs already keeps the policy it started with.
        let refused = if self.closing.load(Ordering::SeqCst) {
            Some((Status::Cancelled, ScriptError::new(code::CANCELLED, "Shellglow is closing")))
        } else if self.parts.policy.current() != p.policy {
            let m = "policy changed while this waited for its turn; run the script again";
            Some((Status::PolicyDenied, ScriptError::new(code::POLICY_DENIED, m)))
        } else if self.parts.providers.environment.vault_locked() {
            let m = "Shellglow was locked while this waited for its turn";
            Some((Status::Failed, ScriptError::new(code::VAULT_LOCKED, m)))
        } else {
            None
        };
        if let Some((status, e)) = refused {
            if status == Status::PolicyDenied {
                self.note(&run, AuditEvent::PolicyDenied { reason: e.message.clone() });
            }
            return self.finish(&run, status, None, Some(e));
        }
        let scheduled = run.request.trigger != Trigger::Manual;
        let isolated = self.parts.worker.is_some();
        let started = AuditEvent::Started { capabilities: record.granted.clone(), scheduled, isolated };
        if let Err(e) = self.audit(&run, started) {
            let e = ScriptError::new(code::INTERNAL, format!("it can't be recorded, so it didn't run: {e}"));
            return self.finish(&run, Status::Failed, None, Some(e));
        }
        {
            let mut s = lock(&run.state);
            // `cancel` stops the control under this lock, and ends what it finds not running yet.
            if s.record.status != Status::Pending || run.control.is_stopped() {
                return;
            }
            s.record.started_at = Some(now_ms());
            s.record.status = Status::Running;
            run.status.send_replace(Status::Running);
        }
        self.emit(&run, EventKind::Status { status: Status::Running });
        let interactive = run.request.interactive && !scheduled;
        let (me, r) = (Arc::downgrade(&self), run.clone());
        let emit = move |kind: EventKind| {
            let Some(me) = me.upgrade() else { return };
            if let EventKind::Permission { capability, resource, decision } = &kind {
                let (capability, resource, decision) = (*capability, resource.clone(), *decision);
                me.note(&r, AuditEvent::RuntimePermission { decision, capability, resource });
            }
            me.emit(&r, kind);
        };
        let control = run.control.clone();
        let broker = HostBroker::new(BrokerSetup {
            origin: ScriptOrigin {
                execution_id: record.id.clone(),
                script_id: record.script_id.clone(),
                script_name: record.script_name.clone(),
            },
            providers: self.parts.providers.clone(),
            policy: p.policy.clone(),
            limits: p.limits.clone(),
            grants,
            forbidden: self.forbidden.clone(),
            selected: p.selected.clone(),
            interactive,
            approver: self.parts.approver.clone(),
            scrub: self.parts.scrub.clone(),
            emit: Arc::new(emit),
            terminal_use: self.terminal_use.clone(),
            stop: Arc::new(move |why| {
                control.stop(why);
            }),
        });
        let job = VmJob {
            execution_id: record.id,
            script_id: record.script_id,
            script_name: record.script_name.clone(),
            script_version: record.script_version,
            chunk_name: record.script_name,
            source: p.source.clone(),
            modules: p.modules.iter().map(|(n, m)| (n.clone(), m.source.clone())).collect(),
            params: p.params.clone(),
            limits: p.limits.clone(),
            interactive,
        };
        let outcome = match &self.parts.worker {
            Some(w) => crate::worker::run(w, job, broker.clone(), run.control.clone()).await,
            None => on_thread(job, broker.clone(), run.control.clone()).await,
        };
        broker.cleanup().await;
        let (vm, host) = (run.control.usage(), broker.usage());
        lock(&run.state).record.usage = ResourceUsage {
            instructions: vm.instructions,
            peak_memory_bytes: vm.peak_memory_bytes,
            calls: vm.calls,
            output_bytes: host.output_bytes,
            file_ops: host.file_ops,
            hosts_contacted: host.hosts_contacted,
        };
        let (status, result, error) = match outcome {
            VmOutcome::Completed { result } if result.to_string().len() > p.limits.max_output_bytes => {
                let e =
                    ScriptError::new(code::LIMIT_OUTPUT, "what the script returned is larger than allowed");
                (Status::Failed, None, Some(e))
            }
            VmOutcome::Completed { result } => (Status::Completed, Some(broker.scrub_value(result)), None),
            VmOutcome::Failed { error } => (Status::Failed, None, Some(broker.scrub_error(error))),
            VmOutcome::Cancelled => (Status::Cancelled, None, Some(cancelled())),
            VmOutcome::TimedOut => {
                let m = format!(
                    "stopped after {} seconds, the most it may take",
                    p.limits.max_duration_ms.div_ceil(1000)
                );
                (Status::TimedOut, None, Some(ScriptError::new(code::TIMED_OUT, m)))
            }
        };
        self.finish(&run, status, result, error);
    }
}

fn cancelled() -> ScriptError {
    ScriptError::new(code::CANCELLED, "cancelled; what servers had already done stays done")
}

/// Runs the VM on a thread of its own inside this process.
///
/// A VM that doesn't stop when told is inside one of Lua's C functions, where nothing can interrupt it (a
/// pattern match, at worst). It is left behind: it holds no capability and can do nothing more, but its thread
/// and memory stay until that function returns. A worker process doesn't have this limit.
async fn on_thread(job: VmJob, broker: Arc<HostBroker>, control: Arc<VmControl>) -> VmOutcome {
    let limit = Duration::from_millis(job.limits.max_duration_ms);
    let (tx, mut rx) = tokio::sync::oneshot::channel();
    let (handle, c) = (tokio::runtime::Handle::current(), control.clone());
    let failed = |m: &str| VmOutcome::Failed { error: ScriptError::new(code::INTERNAL, m) };
    let spawned = std::thread::Builder::new().name("shellglow-script".into()).spawn(move || {
        let _ = tx.send(handle.block_on(crate::vm::run(job, Rc::new(LocalBroker(broker)), c)));
    });
    if let Err(e) = spawned {
        return failed(&format!("the script's thread couldn't start: {e}"));
    }
    let stopped = async {
        tokio::select! {
            () = control.stopped() => {}
            () = tokio::time::sleep(limit) => {
                control.stop(ScriptError::new(code::TIMED_OUT, "the script ran longer than allowed"));
            }
        }
        tokio::time::sleep(GRACE).await;
    };
    tokio::select! {
        r = &mut rx => r.unwrap_or_else(|_| failed("the scripting engine failed while running the script")),
        () = stopped => control.reason().map_or(VmOutcome::Cancelled, crate::vm::outcome_of),
    }
}

/// A module that needs a permission the script doesn't ask for would only fail halfway; say so before.
fn module_problems(meta: &ScriptMeta, found: &BTreeMap<String, Module>) -> Vec<Diagnostic> {
    let asked = meta.requested();
    let mut out = Vec::new();
    for (name, m) in found {
        if let Err((line, e)) = crate::vm::check_syntax(&m.source, &format!("module {name}")) {
            out.push(Diagnostic::error(0, code::SYNTAX, format!("module '{name}', line {line}: {e}")));
        }
        let (needs, _) = crate::metadata::parse(&m.source);
        for c in needs.permissions.iter().filter(|c| !asked.contains(c)) {
            let m = format!("module '{name}' needs '{c}'; add '-- @permission {c}' to the script");
            out.push(Diagnostic::error(0, "module", m));
        }
    }
    out
}

/// Why this Shellglow can't run the script, when it is older than the script wants.
fn too_old(app: &str, meta: &ScriptMeta) -> Option<String> {
    let want = meta.min_shellglow.as_ref()?;
    let parts = crate::metadata::version_parts;
    // A version nobody can read isn't known to be old enough or new enough: it doesn't run.
    let enough = parts(app).zip(parts(want)).is_some_and(|(have, need)| have >= need);
    (!enough).then(|| format!("the script needs Shellglow {want} or newer; this is {app}"))
}

/// An error as history keeps it: the code, and words of our own for it. A script chooses its errors' codes as
/// well as their messages, so no code makes a message safe to keep, and a code we don't know isn't kept either.
pub(crate) fn without_output(e: ScriptError) -> ScriptError {
    let m = match e.code.as_str() {
        code::POLICY_DENIED => "policy doesn't allow it",
        code::APPROVAL_REQUIRED => "this version of the script isn't approved for this",
        code::PERMISSION_DENIED => "a permission it needs was refused",
        code::VAULT_LOCKED => "Shellglow was locked",
        code::CANCELLED => "cancelled",
        code::TIMED_OUT => "it ran longer than allowed",
        code::INVALID_SCRIPT | code::SYNTAX | code::UNSUPPORTED => "the script can't run here",
        c if c.starts_with("limit.") && code::ALL.contains(&c) => "it went over a limit",
        c if code::ALL.contains(&c) => "the script failed; its output isn't kept in the history",
        _ => {
            let m = "the script failed with an error of its own; its output isn't kept in the history";
            return ScriptError::new(code::RUNTIME, m);
        }
    };
    ScriptError::new(&e.code, m)
}
