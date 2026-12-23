// SPDX-License-Identifier: GPL-3.0-only
//! An engine over the mock world, in a folder of its own.
// Not every test file uses all of it, and test helpers may panic: a failure here is a failed test.
#![allow(dead_code, clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use shellglow_core::access::{MemorySink, NoScrub};
use shellglow_script::audit::ScriptAudit;
use shellglow_script::broker::RuntimeApprover;
use shellglow_script::execution::*;
use shellglow_script::history::History;
use shellglow_script::limits::Limits;
use shellglow_script::permissions::{ApprovalStore, Decision, Forbidden};
use shellglow_script::policy::ScriptPolicy;
use shellglow_script::providers::mock::MockWorld;
use shellglow_script::registry::ScriptLibrary;
use shellglow_script::worker::WorkerCommand;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

/// A new folder, removed at the end.
pub struct Folder(PathBuf);

impl Folder {
    pub fn new() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("shellglow-script-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(shellglow_script::permissions::resolve_local(&dir).unwrap())
    }
    pub fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub struct Options {
    pub world: MockWorld,
    pub limits: Limits,
    pub policy: ScriptPolicy,
    pub worker: Option<WorkerCommand>,
    pub approver: Option<Arc<dyn RuntimeApprover>>,
    pub max_running: usize,
    pub audit: ScriptAudit,
    /// Where scripts, approvals and history are kept across engines; a new folder and memory without it.
    pub data: Option<PathBuf>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            world: MockWorld::fleet(),
            limits: Limits::default(),
            policy: ScriptPolicy::default(),
            worker: None,
            approver: None,
            max_running: 8,
            audit: ScriptAudit::new(Arc::new(MemorySink::default())),
            data: None,
        }
    }
}

pub struct Bed {
    pub engine: ScriptEngine,
    pub world: MockWorld,
    pub policy: Arc<Mutex<ScriptPolicy>>,
    pub folder: Folder,
}

pub fn bed() -> Bed {
    with(Options::default())
}

pub fn with(o: Options) -> Bed {
    let providers = o.world.providers();
    over(o, providers)
}

/// An engine over other providers than the mock world.
pub fn over(o: Options, providers: shellglow_script::providers::Providers) -> Bed {
    let folder = Folder::new();
    let policy = Arc::new(Mutex::new(o.policy));
    let library = Arc::new(
        ScriptLibrary::open(o.data.clone().unwrap_or_else(|| folder.path("scripts")), policy.clone())
            .unwrap(),
    );
    let engine = ScriptEngine::new(EngineParts {
        library,
        providers,
        policy: policy.clone(),
        approvals: o
            .data
            .as_ref()
            .map_or_else(ApprovalStore::memory, |d| ApprovalStore::open(d.join("approvals.json")).unwrap()),
        history: o
            .data
            .as_ref()
            .map_or_else(History::memory, |d| History::open(d.join("history.jsonl")).unwrap()),
        audit: o.audit,
        scrub: Arc::new(NoScrub),
        forbidden: Forbidden(vec![folder.path("vault")]),
        limits: o.limits,
        worker: o.worker,
        approver: o.approver,
        app_version: "1.2.3".into(),
        runtime: tokio::runtime::Handle::current(),
        max_running: o.max_running,
    });
    Bed { engine, world: o.world, policy, folder }
}

pub fn text(source: &str) -> ExecutionRequest {
    ExecutionRequest::new(ScriptSource::Text { id: None, name: "test".into(), source: source.into() })
}

impl Bed {
    /// Runs to the end, allowing what is asked (optional permissions too).
    pub async fn run(&self, request: ExecutionRequest) -> ExecutionRecord {
        let (id, v) = self.engine.launch(request).unwrap();
        if let Some(q) = v.request {
            let optional: Vec<_> = q.optional.iter().map(|c| c.capability).collect();
            self.engine.decide(&id, Decision::AllowExecution, &optional).unwrap();
            self.engine.start(&id).unwrap();
        }
        self.engine.wait(&id).await.unwrap()
    }
    pub async fn lua(&self, source: &str) -> ExecutionRecord {
        self.run(text(source)).await
    }
    /// The script's result, which must be a success.
    pub async fn ok(&self, request: ExecutionRequest) -> serde_json::Value {
        let r = self.run(request).await;
        assert_eq!(r.status, Status::Completed, "{:?}", r.error);
        r.result.unwrap()
    }
    pub fn output(&self, id: &str) -> Vec<String> {
        self.engine.logs(id, &Default::default()).unwrap().into_iter().map(|l| l.message).collect()
    }
}

pub fn code(r: &ExecutionRecord) -> &str {
    r.error.as_ref().map_or("", |e| e.code.as_str())
}

pub fn on(mut r: ExecutionRequest, hosts: &[&str]) -> ExecutionRequest {
    r.hosts = hosts.iter().map(|h| h.to_string()).collect();
    r
}

/// Lets a contained worker run this program, as setup does for the one it installs. Only Windows needs it.
pub fn may_run_contained(program: &std::path::Path) {
    grant(program, "*S-1-15-2-2:(RX)");
}

/// Lets a contained worker on Windows use a file it names.
pub fn grant(path: &std::path::Path, who: &str) {
    if cfg!(windows) {
        let r = std::process::Command::new("icacls").arg(path).args(["/grant", who]).output().unwrap();
        assert!(r.status.success(), "{r:?}");
    }
}

/// The real worker.
pub fn worker() -> WorkerCommand {
    let program = PathBuf::from(env!("CARGO_BIN_EXE_shellglow-script-worker"));
    may_run_contained(&program);
    WorkerCommand { program, args: Vec::new() }
}
