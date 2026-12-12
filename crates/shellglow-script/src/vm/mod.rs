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
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::task::Poll;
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
    /// What the engine knows about the coroutines it started, by address.
    places: RefCell<HashMap<usize, Place>>,
    /// Modules being loaded.
    pub loading: RefCell<HashMap<String, api::Loading>>,
}

type Answer = Result<Value, ScriptError>;
/// A call to the broker that hasn't been answered, until it is or nobody waits for it any more.
type OpenCall = RefCell<Option<LocalBoxFuture<'static, Answer>>>;

/// The calls made on behalf of a coroutine and of those it started. Lua keeps what an abandoned coroutine was
/// doing until its garbage is collected, and a call kept that long could take a turn another one waits for, or
/// be carried out after all. So they are ended here, at once.
#[derive(Default)]
pub(crate) struct Scope {
    open: RefCell<Vec<Weak<OpenCall>>>,
    inner: RefCell<Vec<Weak<Scope>>>,
}

impl Scope {
    pub fn child(&self) -> Rc<Self> {
        let new = Rc::new(Self::default());
        let mut inner = self.inner.borrow_mut();
        inner.retain(|s| s.strong_count() > 0);
        inner.push(Rc::downgrade(&new));
        new
    }

    /// Waits for an answer, unless the scope ends first: then the call is over, and nobody is here to be told.
    pub async fn wait(&self, call: LocalBoxFuture<'static, Answer>) -> Answer {
        let call: Rc<OpenCall> = Rc::new(RefCell::new(Some(call)));
        {
            let mut open = self.open.borrow_mut();
            open.retain(|c| c.strong_count() > 0);
            open.push(Rc::downgrade(&call));
        }
        std::future::poll_fn(|cx| {
            let mut c = call.borrow_mut();
            let answer = match c.as_mut() {
                Some(f) => f.as_mut().poll(cx),
                None => Poll::Pending,
            };
            if answer.is_ready() {
                *c = None;
            }
            answer
        })
        .await
    }

    fn end(&self) {
        for c in self.open.take().iter().filter_map(Weak::upgrade) {
            let call = c.try_borrow_mut().ok().and_then(|mut c| c.take());
            drop(call);
        }
        for s in self.inner.take().iter().filter_map(Weak::upgrade) {
            s.end();
        }
    }
}

/// Where in the script a coroutine belongs.
#[derive(Clone, Default)]
pub(crate) struct Place {
    /// How many `shellglow.parallel` it is inside of.
    pub depth: usize,
    /// The module whose loading it is part of.
    pub module: Option<String>,
    pub scope: Rc<Scope>,
}

impl Place {
    /// The running coroutine's. `None` for one the script made itself.
    pub fn now(lua: &mlua::Lua) -> mlua::Result<Option<Self>> {
        let key = lua.current_thread().to_pointer() as usize;
        Ok(api::ctx(lua)?.places.borrow().get(&key).cloned())
    }
}

/// Remembers a coroutine's place for as long as it runs. It is forgotten however the coroutine ends, dropped
/// halfway too: the next one may be at the same address. What it still waited for ends with it.
pub(crate) struct Placed {
    lua: mlua::Lua,
    key: usize,
    scope: Rc<Scope>,
}

impl Placed {
    pub fn new(lua: &mlua::Lua, th: &mlua::Thread, place: Place) -> mlua::Result<Self> {
        let key = th.to_pointer() as usize;
        let scope = place.scope.clone();
        api::ctx(lua)?.places.borrow_mut().insert(key, place);
        Ok(Self { lua: lua.clone(), key, scope })
    }
}

impl Drop for Placed {
    fn drop(&mut self) {
        self.scope.end();
        if let Ok(c) = api::ctx(&self.lua) {
            c.places.borrow_mut().remove(&self.key);
        }
    }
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
        Err(e) => return VmOutcome::Failed { error: setup_error(&e) },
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
        places: RefCell::default(),
        loading: RefCell::default(),
    });
    if let Err(e) = api::install(&lua) {
        return VmOutcome::Failed { error: setup_error(&e) };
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
    let begun = lua.create_thread(main).and_then(|th| {
        let placed = Placed::new(&lua, &th, Place::default())?;
        Ok((placed, th.into_async::<mlua::Value>(())?))
    });
    let (_placed, work) = match begun {
        Ok(b) => b,
        Err(e) => return VmOutcome::Failed { error: setup_error(&e) },
    };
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
        (None, Some(Ok(v))) => {
            let result = convert::to_json(&v);
            // A large result takes time too, and it may have been stopped meanwhile.
            if tokio::time::Instant::now() >= deadline {
                control.stop(ScriptError::new(code::TIMED_OUT, "the script ran longer than allowed"));
            }
            match (control.reason(), result) {
                (Some(r), _) => outcome_of(r),
                (None, Ok(result)) => VmOutcome::Completed { result },
                (None, Err(e)) => VmOutcome::Failed {
                    error: ScriptError::new(code::RUNTIME, format!("the script's result: {e}")),
                },
            }
        }
        (None, Some(Err(e))) if is_memory(&e) => VmOutcome::Failed {
            error: ScriptError::new(code::LIMIT_MEMORY, "the script used more memory than allowed"),
        },
        (None, Some(Err(e))) => VmOutcome::Failed { error: script_error_of(&e) },
        (None, None) => VmOutcome::Cancelled,
    };
    control.peak_memory.fetch_max(lua.used_memory() as u64, Ordering::Relaxed);
    outcome
}

/// Why a script couldn't begin: too little memory allowed for it, or a fault of ours.
fn setup_error(e: &mlua::Error) -> ScriptError {
    if is_memory(e) {
        ScriptError::new(code::LIMIT_MEMORY, "a script needs more memory than is allowed to begin at all")
    } else {
        ScriptError::new(code::INTERNAL, e.to_string())
    }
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
