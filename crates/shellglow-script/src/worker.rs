// SPDX-License-Identifier: GPL-3.0-only
//! Running the VM in a process of its own. The worker holds no capability: it gets the script and its limits,
//! and asks the app for everything else over its standard input and output. The app checks each request exactly
//! as it does for a script in its own process, so even a worker whose Lua was broken open gets nothing more
//! from Shellglow than the script was granted.
//!
//! What this adds over a thread: a crash, a runaway pattern match or a hang inside Lua's C code ends with the
//! process, which the app can always kill. And the system shuts the process in ([`crate::contain`], ADR 0056):
//! one whose Lua was broken open can't open a file, connect, start a program or reach another process.
//!
//! Frames are a 4-byte little-endian length and that many bytes of JSON.

use crate::broker::HostBroker;
use crate::contain;
use crate::error::{ScriptError, code};
use crate::protocol::{Request, VmEvent, VmOutcome, VmUsage};
use crate::vm::{LocalBoxFuture, VmBroker, VmControl, VmJob};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc, oneshot};

/// No message is larger than this. One longer ends the worker: it isn't ours any more.
const MAX_FRAME: usize = 64 << 20;
/// Requests a worker may have waiting at once.
const MAX_WAITING: usize = 1024;
/// Bytes of messages from one worker held at once: those not looked at yet, and the requests being carried out.
/// At least one of the largest fits.
const MAX_HELD: usize = 2 * MAX_FRAME;
/// How long a stopped worker has to finish before it is killed.
const GRACE: Duration = Duration::from_secs(2);

/// How to start a worker: the `shellglow-script-worker` program, or any program that calls [`serve`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerCommand {
    pub program: PathBuf,
    pub args: Vec<OsString>,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
enum ToWorker {
    Start { job: Box<VmJob> },
    Reply { id: u64, result: Result<Value, ScriptError> },
    Stop { why: ScriptError },
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
enum FromWorker {
    Call {
        id: u64,
        request: Request,
    },
    /// Nobody waits for that call any more: what hasn't been done of it isn't to be.
    Drop {
        id: u64,
    },
    Event {
        event: VmEvent,
    },
    Done {
        outcome: VmOutcome,
        usage: VmUsage,
    },
}

fn frame<T: Serialize>(m: &T) -> std::io::Result<Vec<u8>> {
    let body = serde_json::to_vec(m)?;
    let len = u32::try_from(body.len()).ok().filter(|n| *n as usize <= MAX_FRAME);
    let len = len.ok_or_else(|| std::io::Error::other("the message is too large"))?;
    let mut out = Vec::with_capacity(body.len() + 4);
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&body);
    Ok(out)
}

fn size(head: [u8; 4]) -> std::io::Result<usize> {
    let n = u32::from_le_bytes(head) as usize;
    if n > MAX_FRAME { Err(std::io::Error::other("the message is too large")) } else { Ok(n) }
}

// ---- the app's side ----

/// A message, and its share of [`MAX_HELD`] until it is dealt with.
type Held = (FromWorker, OwnedSemaphorePermit);

async fn read_async(r: &mut (impl AsyncReadExt + Unpin), room: &Arc<Semaphore>) -> std::io::Result<Held> {
    let mut head = [0u8; 4];
    r.read_exact(&mut head).await?;
    let n = size(head)?;
    // No room: the worker waits until something it asked for is done.
    let share = u32::try_from(n).map_err(std::io::Error::other)?;
    let share = room.clone().acquire_many_owned(share).await.map_err(std::io::Error::other)?;
    // Read as it arrives, so a length that promises a lot doesn't reserve it.
    let mut body = Vec::new();
    r.take(n as u64).read_to_end(&mut body).await?;
    Ok((serde_json::from_slice(&body)?, share))
}

/// Runs a job in a new worker process. Always ends: a worker that doesn't stop when told is killed.
pub async fn run(
    cmd: &WorkerCommand,
    job: VmJob,
    broker: Arc<HostBroker>,
    control: Arc<VmControl>,
) -> VmOutcome {
    let limit = Duration::from_millis(job.limits.max_duration_ms);
    let begun = tokio::time::Instant::now();
    let failed = |m: String| VmOutcome::Failed { error: ScriptError::new(code::INTERNAL, m) };
    let (process, mut stdin, mut stdout) = match contain::start(cmd, job.limits.memory_bytes).await {
        Ok(p) => p,
        Err(e) => return failed(format!("the script's process couldn't start: {e}")),
    };

    let (to_worker, mut outgoing) = mpsc::channel::<ToWorker>(MAX_WAITING);
    let writer = tokio::spawn(async move {
        while let Some(m) = outgoing.recv().await {
            let bytes = match frame(&m) {
                Ok(b) => b,
                Err(_) => {
                    let ToWorker::Reply { id, .. } = m else { break };
                    let e = ScriptError::new(code::LIMIT_SIZE, "the answer is too large");
                    match frame(&ToWorker::Reply { id, result: Err(e) }) {
                        Ok(b) => b,
                        Err(_) => break,
                    }
                }
            };
            if stdin.write_all(&bytes).await.is_err() || stdin.flush().await.is_err() {
                break;
            }
        }
    });
    // Bounded: a worker that talks faster than it is listened to waits.
    let (tx, mut incoming) = mpsc::channel::<Held>(256);
    let room = Arc::new(Semaphore::new(MAX_HELD));
    let reader = tokio::spawn(async move {
        while let Ok(m) = read_async(&mut stdout, &room).await {
            if tx.send(m).await.is_err() {
                break;
            }
        }
    });
    let _ = to_worker.send(ToWorker::Start { job: Box::new(job) }).await;

    let mut calls: tokio::task::JoinSet<u64> = tokio::task::JoinSet::new();
    let mut open: HashMap<u64, tokio::task::AbortHandle> = HashMap::new();
    let mut last_id = 0;
    let deadline = tokio::time::sleep(limit);
    tokio::pin!(deadline);
    let mut kill_at: Option<tokio::time::Instant> = None;
    let mut look = tokio::time::interval(Duration::from_millis(500));
    let done = loop {
        let give_up = async {
            match kill_at {
                Some(at) => tokio::time::sleep_until(at).await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            m = incoming.recv() => match m {
                // Stopped, it begins nothing more, whatever the worker still asks for.
                Some((FromWorker::Call { .. }, _)) if control.is_stopped() => {}
                Some((FromWorker::Call { id, request }, share)) => {
                    // Our worker counts up. An id used before could be taken for the call that had it.
                    if calls.len() >= MAX_WAITING || id <= last_id {
                        break None;
                    }
                    last_id = id;
                    let (b, reply, c) = (broker.clone(), to_worker.clone(), control.clone());
                    let task = calls.spawn(async move {
                        let _share = share;
                        let result = match c.reason() {
                            Some(why) => Err(why),
                            None => b.handle(request).await,
                        };
                        let _ = reply.send(ToWorker::Reply { id, result }).await;
                        id
                    });
                    open.insert(id, task);
                }
                Some((FromWorker::Drop { id }, _)) => {
                    if let Some(task) = open.remove(&id) {
                        task.abort();
                    }
                }
                Some((FromWorker::Event { event }, _)) => broker.event(event),
                Some((FromWorker::Done { outcome, usage }, _)) => {
                    control.instructions.store(usage.instructions, Ordering::Relaxed);
                    control.peak_memory.store(usage.peak_memory_bytes, Ordering::Relaxed);
                    control.calls.store(usage.calls, Ordering::Relaxed);
                    break Some(outcome);
                }
                None => break None,
            },
            Some(ended) = calls.join_next() => {
                if let Ok(id) = ended {
                    open.remove(&id);
                }
            }
            () = control.stopped(), if kill_at.is_none() => {
                // Work in hand stops now; the worker gets a moment to say how it ended.
                calls.abort_all();
                if let Some(why) = control.reason() {
                    let _ = to_worker.try_send(ToWorker::Stop { why });
                }
                kill_at = Some(tokio::time::Instant::now() + GRACE);
            }
            () = &mut deadline, if kill_at.is_none() => {
                control.stop(ScriptError::new(code::TIMED_OUT, "the script ran longer than allowed"));
            }
            // Its end usually closes the pipe, unless another program happened to inherit that too.
            _ = look.tick(), if kill_at.is_none() => {
                if process.ended() {
                    kill_at = Some(tokio::time::Instant::now() + GRACE);
                }
            }
            () = give_up => break None,
        }
    };
    // First of all: told to die, it does nothing more, whatever is still being waited for here. A busy system
    // may take seconds to clear it away: nobody waits for that.
    process.stop();
    writer.abort();
    reader.abort();
    let _ = tokio::time::timeout(GRACE, calls.shutdown()).await;
    // Why it was stopped is the app's to say, never the worker's.
    match (control.reason(), done) {
        (Some(r), _) => crate::vm::outcome_of(r),
        // The worker keeps the time too, and may notice first that it is up.
        (None, Some(VmOutcome::TimedOut)) if begun.elapsed() >= limit => VmOutcome::TimedOut,
        (None, Some(o @ (VmOutcome::Completed { .. } | VmOutcome::Failed { .. }))) => o,
        // It wasn't told to stop, or it isn't there any more.
        (None, _) => failed("the script's process ended unexpectedly".into()),
    }
}

// ---- the worker's side ----

fn read_blocking<T: DeserializeOwned>(r: &mut impl Read) -> std::io::Result<T> {
    let mut head = [0u8; 4];
    r.read_exact(&mut head)?;
    let mut body = vec![0u8; size(head)?];
    r.read_exact(&mut body)?;
    Ok(serde_json::from_slice(&body)?)
}

fn say(m: &FromWorker) -> std::io::Result<()> {
    let bytes = frame(m)?;
    let mut out = std::io::stdout().lock();
    out.write_all(&bytes)?;
    out.flush()
}

type Waiting = Rc<RefCell<HashMap<u64, oneshot::Sender<Result<Value, ScriptError>>>>>;

struct PipeBroker {
    next: Cell<u64>,
    waiting: Waiting,
}

/// One call that waits for its answer. Given up before that, the app is told.
struct Call {
    id: u64,
    waiting: Waiting,
    answer: oneshot::Receiver<Result<Value, ScriptError>>,
}

impl Drop for Call {
    fn drop(&mut self) {
        if self.waiting.borrow_mut().remove(&self.id).is_some() {
            let _ = say(&FromWorker::Drop { id: self.id });
        }
    }
}

impl VmBroker for PipeBroker {
    fn call(&self, request: Request) -> LocalBoxFuture<'static, Result<Value, ScriptError>> {
        let id = self.next.get();
        self.next.set(id + 1);
        if let Err(e) = say(&FromWorker::Call { id, request }) {
            let e = ScriptError::new(code::LIMIT_SIZE, e.to_string());
            return Box::pin(std::future::ready(Err(e)));
        }
        let (tx, answer) = oneshot::channel();
        self.waiting.borrow_mut().insert(id, tx);
        let mut call = Call { id, waiting: self.waiting.clone(), answer };
        Box::pin(async move {
            let r = (&mut call.answer).await;
            r.unwrap_or_else(|_| Err(ScriptError::new(code::INTERNAL, "the execution is ending")))
        })
    }
    fn event(&self, event: VmEvent) {
        let _ = say(&FromWorker::Event { event });
    }
}

/// Gives up what a worker doesn't need: files, the network, other programs and processes. For good, and for every
/// thread. On Windows the app did it when it started this process. [`serve`] begins with it.
///
/// # Errors
/// When the system can't do it. The process must not run a script then.
pub fn shut_in() -> Result<(), String> {
    contain::shut_in()
}

/// Runs one script for the app at the other end of standard input, then ends the process.
pub fn serve() -> ! {
    if let Err(e) = shut_in() {
        let error = ScriptError::new(code::UNSUPPORTED, format!("this system can't contain a script: {e}"));
        let _ = say(&FromWorker::Done { outcome: VmOutcome::Failed { error }, usage: VmUsage::default() });
        std::process::exit(5);
    }
    let mut stdin = std::io::stdin();
    let Ok(ToWorker::Start { job }) = read_blocking(&mut stdin) else { std::process::exit(2) };
    let control = VmControl::new();
    let (tx, mut replies) = mpsc::unbounded_channel();
    let c = control.clone();
    std::thread::spawn(move || {
        loop {
            match read_blocking(&mut stdin) {
                Ok(ToWorker::Reply { id, result }) => {
                    let _ = tx.send((id, result));
                }
                Ok(ToWorker::Stop { why }) => {
                    c.stop(why);
                }
                // The app is gone or talks nonsense: end now, even in the middle of a pattern match.
                _ => std::process::exit(3),
            }
        }
    });
    let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_time().build() else {
        std::process::exit(4)
    };
    let waiting: Waiting = Rc::default();
    let broker = Rc::new(PipeBroker { next: Cell::new(1), waiting: waiting.clone() });
    let outcome = rt.block_on(async {
        let hand_out = async {
            while let Some((id, result)) = replies.recv().await {
                let to = waiting.borrow_mut().remove(&id);
                if let Some(to) = to {
                    let _ = to.send(result);
                }
            }
            std::future::pending::<()>().await;
        };
        tokio::select! {
            o = crate::vm::run(*job, broker, control.clone()) => o,
            () = hand_out => VmOutcome::Cancelled,
        }
    });
    let sent = say(&FromWorker::Done { outcome, usage: control.usage() });
    std::process::exit(i32::from(sent.is_err()))
}
