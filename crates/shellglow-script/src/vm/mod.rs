// SPDX-License-Identifier: GPL-3.0-only
//! One Lua 5.4 VM running one script. A VM is made for one execution and thrown away after it: no globals,
//! modules or state outlive it, and nothing is shared between executions.
//!
//! The VM reaches nothing by itself. Every call that leaves it is a [`Request`](crate::protocol::Request) to a
//! [`VmBroker`], which in the app is the trusted broker (in-process) or a pipe to it (worker process).

mod api;
pub mod convert;
mod parallel;
mod sandbox;
mod util;

use crate::error::{ScriptError, code, lock};
use crate::limits::Limits;
use crate::protocol::{Request, VmEvent, VmOutcome, VmUsage};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub type LocalBoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + 'a>>;

/// Everything a VM needs to run one script. Serialisable, so it can be handed to a worker process.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VmJob {
    pub execution_id: String,
    pub script_id: String,
    pub script_name: String,
    pub script_version: String,
    /// Shown in error messages and tracebacks.
    pub chunk_name: String,
    pub source: String,
    /// Module name → source, already checked and hashed by the engine. `require` serves only these.
    pub modules: BTreeMap<String, String>,
    pub params: serde_json::Map<String, Value>,
    pub limits: Limits,
    /// Whether a person is there to answer questions.
    pub interactive: bool,
}

/// The VM's side of the broker.
pub trait VmBroker {
    fn call(&self, req: Request) -> LocalBoxFuture<'static, Result<Value, ScriptError>>;
    fn event(&self, ev: VmEvent);
}

/// Shared between the VM and whoever runs it: the stop switch and the counters. Every field is set by Rust code
/// only; the script can't reach any of it.
pub struct VmControl {
    reason: Mutex<Option<ScriptError>>,
    stopped: AtomicBool,
    wake: tokio::sync::watch::Sender<bool>,
    pub instructions: AtomicU64,
    pub peak_memory: AtomicU64,
    pub calls: AtomicU64,
}

impl VmControl {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            reason: Mutex::new(None),
            stopped: AtomicBool::new(false),
            wake: tokio::sync::watch::Sender::new(false),
            instructions: AtomicU64::new(0),
            peak_memory: AtomicU64::new(0),
            calls: AtomicU64::new(0),
        })
    }
    /// Stops the VM for this reason. The first reason wins. Returns whether this call set it.
    pub fn stop(&self, why: ScriptError) -> bool {
        let mut r = lock(&self.reason);
        if r.is_some() {
            return false;
        }
        *r = Some(why);
        self.stopped.store(true, Ordering::SeqCst);
        self.wake.send_replace(true);
        true
    }
    pub fn cancel(&self) -> bool {
        self.stop(ScriptError::new(code::CANCELLED, "the execution was cancelled"))
    }
    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }
    pub fn reason(&self) -> Option<ScriptError> {
        lock(&self.reason).clone()
    }
    /// Resolves once the VM must stop.
    pub async fn stopped(&self) {
        let mut rx = self.wake.subscribe();
        let _ = rx.wait_for(|s| *s).await;
    }
    pub fn usage(&self) -> VmUsage {
        VmUsage {
            instructions: self.instructions.load(Ordering::Relaxed),
            peak_memory_bytes: self.peak_memory.load(Ordering::Relaxed),
            calls: self.calls.load(Ordering::Relaxed),
        }
    }
}

/// What the API functions find in the Lua state's app data.
pub(crate) struct Ctx {
    pub broker: Rc<dyn VmBroker>,
    pub control: Arc<VmControl>,
    pub job: VmJob,
    pub started: Instant,
    /// Nesting depth of `shellglow.parallel` per coroutine.
    pub depth: RefCell<HashMap<usize, usize>>,
    /// Modules being loaded (to refuse circular `require`) and loaded.
    pub loading: RefCell<Vec<String>>,
}

impl Ctx {
    pub fn limits(&self) -> &Limits {
        &self.job.limits
    }
}

/// The error a script is stopped with, found inside whatever Lua wrapped around it.
pub(crate) fn script_error_of(e: &mlua::Error) -> ScriptError {
    match e {
        mlua::Error::ExternalError(x) => match x.downcast_ref::<ScriptError>() {
            Some(s) => s.clone(),
            None => ScriptError::new(code::RUNTIME, x.to_string()),
        },
        mlua::Error::CallbackError { cause, .. } => script_error_of(cause),
        mlua::Error::WithContext { cause, .. } => script_error_of(cause),
        mlua::Error::MemoryError(_) => {
            ScriptError::new(code::LIMIT_MEMORY, "the script used more memory than allowed")
        }
        mlua::Error::SyntaxError { message, .. } => ScriptError::new(code::SYNTAX, message.clone()),
        mlua::Error::RuntimeError(m) => ScriptError::new(code::RUNTIME, m.clone()),
        mlua::Error::StackError => ScriptError::new(code::RUNTIME, "stack overflow"),
        mlua::Error::CallbackDestructed => ScriptError::new(code::RUNTIME, "the execution is ending"),
        other => ScriptError::new(code::RUNTIME, other.to_string()),
    }
}

/// Whether the error is Lua running out of memory, however deep it sits.
fn is_memory(e: &mlua::Error) -> bool {
    match e {
        mlua::Error::MemoryError(_) => true,
        mlua::Error::CallbackError { cause, .. } | mlua::Error::WithContext { cause, .. } => is_memory(cause),
        mlua::Error::ExternalError(x) => {
            x.downcast_ref::<ScriptError>().is_some_and(|s| s.code == code::LIMIT_MEMORY)
        }
        _ => false,
    }
}

/// Runs the job to its end. Returns how it ended; usage is in `control`.
pub async fn run(job: VmJob, broker: Rc<dyn VmBroker>, control: Arc<VmControl>) -> VmOutcome {
    let deadline = tokio::time::Instant::now() + Duration::from_millis(job.limits.max_duration_ms);
    let lua = match sandbox::new_state(&job.limits, control.clone(), deadline.into_std()) {
        Ok(l) => l,
        Err(e) => return VmOutcome::Failed { error: ScriptError::new(code::INTERNAL, e.to_string()) },
    };
    if job.source.as_bytes().first() == Some(&0x1b) {
        return VmOutcome::Failed {
            error: ScriptError::new(code::INVALID_SCRIPT, "precompiled Lua isn't accepted"),
        };
    }
    let name = if job.chunk_name.is_empty() { job.script_name.clone() } else { job.chunk_name.clone() };
    let source = job.source.clone();
    lua.set_app_data(Ctx {
        broker,
        control: control.clone(),
        job,
        started: Instant::now(),
        depth: RefCell::new(HashMap::new()),
        loading: RefCell::new(Vec::new()),
    });
    if let Err(e) = api::install(&lua) {
        return VmOutcome::Failed { error: ScriptError::new(code::INTERNAL, e.to_string()) };
    }
    let main = match lua
        .load(source)
        .set_name(format!("={name}"))
        .set_mode(mlua::chunk::ChunkMode::Text)
        .into_function()
    {
        Ok(f) => f,
        Err(e) => return VmOutcome::Failed { error: script_error_of(&e) },
    };
    let work = main.call_async::<mlua::Value>(());
    let ended = tokio::select! {
        r = work => Some(r),
        () = control.stopped() => None,
        () = tokio::time::sleep_until(deadline) => {
            control.stop(ScriptError::new(code::TIMED_OUT, "the script ran longer than allowed"));
            None
        }
    };
    let outcome = match (control.reason(), ended) {
        (Some(r), _) => outcome_of(r),
        (None, Some(Ok(v))) => match convert::to_json(&v) {
            Ok(result) => VmOutcome::Completed { result },
            Err(e) => VmOutcome::Failed {
                error: ScriptError::new(code::RUNTIME, format!("the script's result: {e}")),
            },
        },
        (None, Some(Err(e))) if is_memory(&e) => VmOutcome::Failed {
            error: ScriptError::new(code::LIMIT_MEMORY, "the script used more memory than allowed"),
        },
        (None, Some(Err(e))) => VmOutcome::Failed { error: script_error_of(&e) },
        (None, None) => VmOutcome::Cancelled,
    };
    control.peak_memory.fetch_max(lua.used_memory() as u64, Ordering::Relaxed);
    outcome
}

/// How an execution that was stopped for `why` ended.
pub(crate) fn outcome_of(why: ScriptError) -> VmOutcome {
    match why.code.as_str() {
        code::CANCELLED => VmOutcome::Cancelled,
        code::TIMED_OUT => VmOutcome::TimedOut,
        _ => VmOutcome::Failed { error: why },
    }
}

/// Checks a script compiles, without running any of it. Syntax errors come back with their line.
pub fn check_syntax(source: &str, name: &str) -> Result<(), (u32, String)> {
    if source.as_bytes().first() == Some(&0x1b) {
        return Err((1, "precompiled Lua isn't accepted".into()));
    }
    let lua =
        mlua::Lua::new_with(mlua::StdLib::NONE, mlua::LuaOptions::new()).map_err(|e| (0, e.to_string()))?;
    let _ = lua.set_memory_limit(64 << 20);
    match lua.load(source).set_name(format!("={name}")).set_mode(mlua::chunk::ChunkMode::Text).into_function()
    {
        Ok(_) => Ok(()),
        Err(mlua::Error::SyntaxError { message, .. }) => Err((line_of(&message), message)),
        Err(e) => Err((0, e.to_string())),
    }
}

/// The line number in a Lua message such as `name:12: unexpected symbol`.
fn line_of(message: &str) -> u32 {
    message.split(':').nth(1).and_then(|n| n.trim().parse().ok()).unwrap_or(0)
}

/// What every API function checks first: once the VM must stop, nothing more happens.
pub(crate) fn halted(lua: &mlua::Lua) -> mlua::Result<()> {
    let Some(ctx) = lua.app_data_ref::<Ctx>() else {
        return Err(mlua::Error::runtime("the scripting engine isn't set up"));
    };
    match ctx.control.reason() {
        Some(r) => Err(mlua::Error::external(r)),
        None => Ok(()),
    }
}
