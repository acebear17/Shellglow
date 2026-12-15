// SPDX-License-Identifier: GPL-3.0-only
//! A snippet run on several hosts: what is about to run and where, how each host is doing, and stopping it.
//!
//! What a person reviews is what runs: the script, their answers and the hosts are fixed when the run is planned,
//! and a host that was removed or points somewhere else by the time its turn comes is left out.

use super::Core;
use crate::hosts::{self, GroupTree};
use crate::live::lock;
use crate::model::{Host, Id, Options, Protocol};
use crate::session::ssh::{Ended, Ran};
use crate::targets::{self, Chosen};
use crate::terminal::paste::{self, Care, Checks};
use crate::tools::{Cancel, in_parallel};
use crate::{Error, Result, logs, snippets};
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The most hosts a run works on at once; the others wait their turn.
pub const AT_ONCE: usize = 10;
/// How long a script may run on one host.
pub const TIME_LIMIT: Duration = Duration::from_secs(120);
/// How long a server is waited for to say that a stopped script ended.
const STOP_GRACE: Duration = Duration::from_secs(3);
/// The most output kept for one host, and for all the hosts of a run together.
const OUTPUT_EACH: usize = 1 << 20;
const OUTPUT_ALL: usize = 64 << 20;

/// Where a host led when the run was planned: a change to any of it means it is no longer what was reviewed.
#[derive(Clone, Debug, PartialEq)]
struct Reached {
    protocol: Protocol,
    address: String,
    options: Options,
}

impl Reached {
    fn of(h: &Host, groups: &GroupTree) -> Self {
        let o = hosts::effective(h, groups);
        let options = Options {
            port: o.port,
            username: o.username,
            identity: o.identity,
            password: o.password,
            key: o.key,
            jump: o.jump,
            proxy: o.proxy,
            ..Options::default()
        };
        Self { protocol: h.protocol, address: h.address.clone(), options }
    }
}

/// A host a run is to go to.
#[derive(Clone, Debug)]
pub struct Planned {
    pub id: Id,
    pub label: String,
    pub address: String,
    pub group: String,
    reached: Reached,
}

/// What a run is about to do, for the person to look at before it starts.
#[derive(Debug)]
pub struct Plan {
    /// The snippet's name.
    pub name: String,
    pub script: String,
    /// The person's answers for the script's variables.
    pub values: BTreeMap<String, String>,
    pub hosts: Vec<Planned>,
    /// Chosen hosts the script would be refused on, by name, and why.
    pub refused: Vec<(String, Error)>,
    /// How many chosen hosts aren't there any more.
    pub gone: usize,
    /// How much care the script asks for, by the same words the paste check points out.
    pub care: Option<Care>,
    /// How many of `hosts` the script already reached in the run this one repeats: it may run there twice.
    pub again: usize,
}

/// Why a planned host was left out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skip {
    /// It was removed.
    Removed,
    /// Where it leads, or who signs in, changed since the run was reviewed.
    Changed,
}

/// What is known about a stopped host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cancelled {
    /// The script never got there.
    NotStarted,
    /// The server said the script ended.
    Ended,
    /// The server didn't say: it may still be running there.
    MaybeRunning,
}

/// Where a host is in a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Queued,
    Connecting,
    Running,
    /// A stop was asked and hasn't come about yet.
    Cancelling,
    Completed,
    Failed,
    TimedOut,
    /// The connection ended without the server saying how the script did.
    Unknown,
    Cancelled(Cancelled),
    Skipped(Skip),
}

impl Stage {
    /// Nothing more will happen.
    pub fn is_over(self) -> bool {
        !matches!(self, Self::Queued | Self::Connecting | Self::Running | Self::Cancelling)
    }
    /// It didn't succeed, and wasn't stopped or left out: worth a second try.
    pub fn failed(self) -> bool {
        matches!(self, Self::Failed | Self::TimedOut | Self::Unknown)
    }
}

/// One host of a run.
#[derive(Clone, Debug)]
pub struct HostRun {
    pub id: Id,
    pub label: String,
    pub address: String,
    pub group: String,
    pub stage: Stage,
    /// The script was sent to the server.
    pub sent: bool,
    /// The exit status, when the server gave one.
    pub code: Option<u32>,
    /// What it printed, without terminal codes.
    pub output: Arc<str>,
    /// Its first line that says something.
    pub preview: String,
    /// There was more output than is kept.
    pub truncated: bool,
    /// Why it couldn't run.
    pub problem: Option<Arc<Error>>,
}

/// How many hosts of a run are where.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub total: usize,
    pub queued: usize,
    /// Connecting, running or being stopped.
    pub active: usize,
    pub completed: usize,
    /// Failed, timed out or with an unknown result.
    pub failed: usize,
    pub cancelled: usize,
    pub skipped: usize,
}

impl Counts {
    pub fn done(&self) -> usize {
        self.completed + self.failed + self.cancelled + self.skipped
    }
}

/// A run: its script, its hosts and how each is doing.
pub struct Batch {
    pub name: String,
    pub script: String,
    pub values: BTreeMap<String, String>,
    planned: Vec<Planned>,
    rows: Mutex<Vec<HostRun>>,
    stops: Vec<Cancel>,
    stop_asked: AtomicBool,
    started: Instant,
    ended: Mutex<Option<Instant>>,
}

impl Batch {
    /// Every host waiting its turn. Nothing happens until [`Core::run_batch`].
    pub fn new(plan: Plan) -> Arc<Self> {
        let rows = plan
            .hosts
            .iter()
            .map(|p| HostRun {
                id: p.id.clone(),
                label: p.label.clone(),
                address: p.address.clone(),
                group: p.group.clone(),
                stage: Stage::Queued,
                sent: false,
                code: None,
                output: "".into(),
                preview: String::new(),
                truncated: false,
                problem: None,
            })
            .collect();
        Arc::new(Self {
            name: plan.name,
            script: plan.script,
            values: plan.values,
            stops: plan.hosts.iter().map(|_| Cancel::new()).collect(),
            planned: plan.hosts,
            stop_asked: AtomicBool::new(false),
            rows: Mutex::new(rows),
            started: Instant::now(),
            ended: Mutex::new(None),
        })
    }

    /// How many hosts the run goes to.
    pub fn len(&self) -> usize {
        self.planned.len()
    }
    pub fn is_empty(&self) -> bool {
        self.planned.is_empty()
    }
    pub fn rows(&self) -> Vec<HostRun> {
        lock(&self.rows).clone()
    }
    pub fn row(&self, i: usize) -> Option<HostRun> {
        lock(&self.rows).get(i).cloned()
    }
    /// Every host's row in turn, without copying them. `f` must not call back into the run.
    pub fn each(&self, mut f: impl FnMut(usize, &HostRun)) {
        lock(&self.rows).iter().enumerate().for_each(|(i, r)| f(i, r));
    }

    pub fn counts(&self) -> Counts {
        let rows = lock(&self.rows);
        let mut c = Counts { total: rows.len(), ..Counts::default() };
        for r in rows.iter() {
            match r.stage {
                Stage::Queued => c.queued += 1,
                Stage::Connecting | Stage::Running | Stage::Cancelling => c.active += 1,
                Stage::Completed => c.completed += 1,
                Stage::Failed | Stage::TimedOut | Stage::Unknown => c.failed += 1,
                Stage::Cancelled(_) => c.cancelled += 1,
                Stage::Skipped(_) => c.skipped += 1,
            }
        }
        c
    }

    /// Every host has said how it ended.
    pub fn is_over(&self) -> bool {
        lock(&self.rows).iter().all(|r| r.stage.is_over())
    }
    /// How long it has run, or ran.
    pub fn elapsed(&self) -> Duration {
        lock(&self.ended).unwrap_or_else(Instant::now).saturating_duration_since(self.started)
    }

    /// Stop the whole run: hosts still waiting never start, and the others are told to end. Asked again, it
    /// changes nothing. What already happened on a server isn't undone.
    pub fn stop(&self) {
        self.stop_asked.store(true, Ordering::SeqCst);
        for i in 0..self.len() {
            self.stop_host(i);
        }
    }

    /// Whether the whole run was told to stop.
    pub fn stop_asked(&self) -> bool {
        self.stop_asked.load(Ordering::SeqCst)
    }

    /// Stop one host of the run.
    pub fn stop_host(&self, i: usize) {
        let Some(stop) = self.stops.get(i) else { return };
        // Before the rows are locked: a worker that is about to move on sees it either way.
        stop.cancel();
        if let Some(r) = lock(&self.rows).get_mut(i) {
            match r.stage {
                Stage::Queued => r.stage = Stage::Cancelled(Cancelled::NotStarted),
                Stage::Connecting | Stage::Running => r.stage = Stage::Cancelling,
                _ => {}
            }
        }
        self.note_end();
    }

    /// Take a waiting host's turn. False when it isn't waiting any more.
    fn begin(&self, i: usize) -> bool {
        let mut rows = lock(&self.rows);
        let Some(r) = rows.get_mut(i) else { return false };
        if r.stage != Stage::Queued || self.stops.get(i).is_none_or(Cancel::is_cancelled) {
            return false;
        }
        r.stage = Stage::Connecting;
        true
    }

    /// The script is on its way to the server.
    fn sending(&self, i: usize) {
        if let Some(r) = lock(&self.rows).get_mut(i) {
            r.sent = true;
            if r.stage == Stage::Connecting {
                r.stage = Stage::Running;
            }
        }
    }

    fn finish(&self, i: usize, change: impl FnOnce(&mut HostRun)) {
        if let Some(r) = lock(&self.rows).get_mut(i) {
            change(r);
        }
        self.note_end();
    }

    fn note_end(&self) {
        if self.is_over() {
            lock(&self.ended).get_or_insert_with(Instant::now);
        }
    }

    /// What a host's script came back with.
    fn record(&self, i: usize, ran: Result<Ran>) {
        let stopping = self.stops.get(i).is_some_and(Cancel::is_cancelled);
        self.finish(i, |r| match ran {
            Ok(ran) => {
                let all = [ran.output.stdout, ran.output.stderr].concat();
                let text = logs::plain(&all);
                let text = text.trim_end();
                let first = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
                r.preview = first.chars().take(200).collect();
                r.output = text.into();
                r.truncated = ran.output.truncated;
                r.code = ran.output.code;
                r.stage = match ran.ended {
                    // It finished, whatever was asked meanwhile.
                    Ended::Exited(0) => Stage::Completed,
                    Ended::Exited(_) | Ended::Signalled if ran.stopped => Stage::Cancelled(Cancelled::Ended),
                    Ended::Exited(_) | Ended::Signalled => Stage::Failed,
                    Ended::TimedOut | Ended::Unsaid if ran.stopped => {
                        Stage::Cancelled(Cancelled::MaybeRunning)
                    }
                    Ended::TimedOut => Stage::TimedOut,
                    Ended::Unsaid => Stage::Unknown,
                };
            }
            // Stopped before the script was sent.
            Err(Error::Cancelled) if stopping && !r.sent => r.stage = Stage::Cancelled(Cancelled::NotStarted),
            Err(e) => {
                // Sent and then broken off: what it did there isn't known.
                r.stage = if r.sent { Stage::Unknown } else { Stage::Failed };
                r.problem = Some(Arc::new(e));
            }
        });
    }
}

/// The script with the person's answers in, read for what it may do. The built-in variables don't change that.
fn care(script: &str, values: &BTreeMap<String, String>) -> Option<Care> {
    let mut all = values.clone();
    for name in snippets::BUILT_INS {
        all.entry(name.into()).or_insert_with(|| "x".into());
    }
    let filled = snippets::fill(script, &all, snippets::Quote::None).unwrap_or_else(|_| script.into());
    let checks = Checks { many_lines: false, dangerous: true, bracketed: false };
    if !paste::inspect(&filled, checks).is_empty() {
        return Some(Care::Destructive);
    }
    paste::marks(&filled).into_iter().map(|m| m.care).max()
}

impl Core {
    /// Whether snippets may be run over SSH at all.
    fn snippets_may_run(&self) -> Result<()> {
        if !self.settings.bool("snippets.enabled") {
            return Err(Error::Denied("your organisation turned snippets off".into()));
        }
        self.allowed(Protocol::Ssh)
    }

    /// What running `script` on the chosen hosts would do, as things are now. Nothing is connected to.
    pub fn plan_run(
        &self,
        name: &str,
        script: &str,
        values: &BTreeMap<String, String>,
        chosen: &Chosen,
    ) -> Result<Plan> {
        self.snippets_may_run()?;
        let all = self.hosts();
        let groups = GroupTree::new(self.groups());
        let by_id: HashMap<&str, &Host> = all.iter().map(|h| (h.id.as_str(), h)).collect();
        let listed: Vec<_> =
            targets::list(&all, &groups).into_iter().filter(|t| chosen.contains(&t.id)).collect();
        let mut plan = Plan {
            name: name.into(),
            script: script.into(),
            values: values.clone(),
            hosts: Vec::new(),
            refused: Vec::new(),
            gone: chosen.len().saturating_sub(listed.len()),
            care: care(script, values),
            again: 0,
        };
        for t in listed {
            let Some(h) = by_id.get(t.id.as_str()) else { continue };
            let reached = Reached::of(h, &groups);
            // What the run would refuse on this host for certain is said now.
            let here = snippets::Here {
                name: h.label.clone(),
                address: h.address.clone(),
                user: reached.options.username.clone(),
                not_posix: snippets::not_posix(&h.os),
            };
            match snippets::fill_here(script, values, snippets::Quote::None, &here) {
                Ok(_) => plan.hosts.push(Planned {
                    id: t.id,
                    label: t.label,
                    address: t.address,
                    group: t.group,
                    reached,
                }),
                Err(e) => plan.refused.push((t.label, e)),
            }
        }
        Ok(plan)
    }

    /// The same script again on hosts of a run that failed, all of them or only the one at `only`. Never more
    /// than the run had.
    pub fn plan_again(&self, batch: &Batch, only: Option<usize>) -> Result<Plan> {
        let failed: Vec<HostRun> = batch
            .rows()
            .into_iter()
            .enumerate()
            .filter(|(i, r)| r.stage.failed() && only.is_none_or(|o| o == *i))
            .map(|(_, r)| r)
            .collect();
        let chosen: Chosen = failed.iter().map(|r| r.id.clone()).collect();
        let mut plan = self.plan_run(&batch.name, &batch.script, &batch.values, &chosen)?;
        plan.again = plan.hosts.iter().filter(|p| failed.iter().any(|r| r.sent && r.id == p.id)).count();
        Ok(plan)
    }

    /// Run the hosts of a batch, [`AT_ONCE`] at a time. `changed` is told whenever a host moves on; it is called
    /// from the runtime's threads.
    pub async fn run_batch(&self, batch: Arc<Batch>, changed: Arc<dyn Fn() + Send + Sync>) {
        let Ok(core) = self.arc() else { return };
        let job = |i: usize| {
            let (core, batch, changed) = (core.clone(), batch.clone(), changed.clone());
            async move { core.run_planned(&batch, i, &*changed).await }
        };
        // Stopping is each host's own: the run goes on until every one has said how it ended.
        let done = in_parallel(0..batch.len(), AT_ONCE, &Cancel::new(), job, |()| {}).await;
        if let Err(e) = done {
            // A worker stopped by itself: nothing is left looking busy.
            let why = e.to_string();
            for i in 0..batch.len() {
                batch.finish(i, |r| {
                    if !r.stage.is_over() {
                        r.stage = Stage::Unknown;
                        r.problem = Some(Arc::new(Error::Io(std::io::Error::other(why.clone()))));
                    }
                });
            }
        }
        changed();
    }

    async fn run_planned(&self, batch: &Batch, i: usize, changed: &(dyn Fn() + Send + Sync)) {
        if !batch.begin(i) {
            return changed();
        }
        changed();
        let (Some(p), Some(stop)) = (batch.planned.get(i), batch.stops.get(i)) else { return };
        let skip = match self.host(&p.id) {
            None => Some(Skip::Removed),
            Some(h) => {
                (Reached::of(&h, &GroupTree::new(self.groups())) != p.reached).then_some(Skip::Changed)
            }
        };
        if let Some(why) = skip {
            batch.finish(i, |r| r.stage = Stage::Skipped(why));
            return changed();
        }
        let limit = (OUTPUT_ALL / batch.len().max(1)).clamp(16 << 10, OUTPUT_EACH);
        let sending = || {
            batch.sending(i);
            changed();
        };
        let ran = self.run_on(&p.id, &batch.script, &batch.values, limit, stop, sending).await;
        batch.record(i, ran);
        changed();
    }

    /// Run a snippet's script on a host and collect what it printed. `values` are the person's answers; the
    /// built-in variables come from the connection. `stop` gives it up, `sending` is told when the host was
    /// reached and the script goes to it.
    pub(crate) async fn run_on(
        &self,
        host: &str,
        script: &str,
        values: &BTreeMap<String, String>,
        limit: usize,
        stop: &Cancel,
        sending: impl FnOnce() + Send,
    ) -> Result<Ran> {
        self.snippets_may_run()?;
        // A connection that is shared stays; only this script's channel is closed.
        let c = stop.guard(self.ssh(host)).await??;
        let saved = self.host(host);
        let here = snippets::Here {
            not_posix: saved.as_ref().is_some_and(|h| snippets::not_posix(&h.os)),
            name: saved.map(|h| h.label).unwrap_or_default(),
            address: c.target().host.clone(),
            user: Some(c.target().user.clone()).filter(|u| !u.is_empty()),
        };
        let text = snippets::fill_here(script, values, snippets::Quote::None, &here)?;
        stop.check()?;
        sending();
        c.exec_stoppable(&text, limit, TIME_LIMIT, STOP_GRACE, stop).await
    }
}
