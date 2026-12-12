// SPDX-License-Identifier: GPL-3.0-only
//! Who copies next (ADR 0051): a slot for each file being copied, given out by priority, then to the job that has
//! the fewest running, then by place in the queue, within limits for everything, for each server and for each
//! protocol. A job with many files never takes every slot from one that has a single small file.

use super::JobId;
use std::collections::HashMap;
use std::sync::atomic::{AtomicI32, AtomicI64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tokio::sync::oneshot;

/// Where a job stands: its priority (higher first) and its place in the queue (lower first). Shared with the
/// job, so changing it reorders what waits.
#[derive(Debug, Default)]
pub struct Order {
    pub priority: AtomicI32,
    pub position: AtomicI64,
}

/// How many may copy at once; 0 is no limit of that kind.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Concurrency {
    pub total: usize,
    pub per_host: usize,
    /// By protocol name (`sftp`, `ftp`, `s3`, `local`…).
    pub per_protocol: HashMap<String, usize>,
}

/// What one slot is for.
#[derive(Clone, Debug)]
pub struct Ticket {
    pub job: JobId,
    pub order: Arc<Order>,
    /// The servers involved, by identity; this computer is not one.
    pub hosts: Vec<String>,
    pub protocols: Vec<String>,
}

struct Waiter {
    seq: u64,
    ticket: Ticket,
    tx: oneshot::Sender<Slot>,
}

#[derive(Default)]
struct State {
    limits: Concurrency,
    total: usize,
    hosts: HashMap<String, usize>,
    protocols: HashMap<String, usize>,
    jobs: HashMap<JobId, usize>,
    waiters: Vec<Waiter>,
    seq: u64,
}

impl State {
    /// No slot is free, whoever asks.
    fn full(&self) -> bool {
        self.limits.total != 0 && self.total >= self.limits.total
    }

    fn fits(&self, t: &Ticket) -> bool {
        let l = &self.limits;
        let under = |limit: usize, now: usize| limit == 0 || now < limit;
        under(l.total, self.total)
            && t.hosts.iter().all(|h| under(l.per_host, self.hosts.get(h).copied().unwrap_or(0)))
            && t.protocols.iter().all(|p| {
                under(
                    l.per_protocol.get(p).copied().unwrap_or(0),
                    self.protocols.get(p).copied().unwrap_or(0),
                )
            })
    }

    fn count(&mut self, t: &Ticket, up: bool) {
        let change = |n: &mut usize| *n = if up { n.saturating_add(1) } else { n.saturating_sub(1) };
        change(&mut self.total);
        for h in &t.hosts {
            change(self.hosts.entry(h.clone()).or_default());
        }
        for p in &t.protocols {
            change(self.protocols.entry(p.clone()).or_default());
        }
        change(self.jobs.entry(t.job).or_default());
        self.hosts.retain(|_, n| *n > 0);
        self.protocols.retain(|_, n| *n > 0);
        self.jobs.retain(|_, n| *n > 0);
    }
}

/// Gives out slots.
#[derive(Default)]
pub struct Slots {
    state: Mutex<State>,
}

/// The right to copy one file. Given back when dropped.
pub struct Slot {
    slots: Arc<Slots>,
    ticket: Option<Ticket>,
}

impl Drop for Slot {
    fn drop(&mut self) {
        if let Some(ticket) = self.ticket.take() {
            self.slots.lock().count(&ticket, false);
            self.slots.dispatch();
        }
    }
}

/// Takes the waiter off the list if it stops waiting before it gets a slot.
struct Waiting<'a> {
    slots: &'a Slots,
    seq: u64,
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.slots.lock().waiters.retain(|w| w.seq != self.seq);
    }
}

impl Slots {
    pub fn new(limits: Concurrency) -> Arc<Self> {
        Arc::new(Self { state: Mutex::new(State { limits, ..State::default() }) })
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn limits(&self) -> Concurrency {
        self.lock().limits.clone()
    }

    pub fn set_limits(self: &Arc<Self>, limits: Concurrency) {
        self.lock().limits = limits;
        self.dispatch();
    }

    /// How many slots are in use.
    pub fn running(&self) -> usize {
        self.lock().total
    }

    /// Waits for a slot. Dropping the future while it waits gives up its turn.
    pub async fn acquire(self: &Arc<Self>, ticket: Ticket) -> Slot {
        let (tx, rx) = oneshot::channel();
        let seq = {
            let mut s = self.lock();
            s.seq += 1;
            let seq = s.seq;
            s.waiters.push(Waiter { seq, ticket, tx });
            seq
        };
        let _waiting = Waiting { slots: self, seq };
        self.dispatch();
        match rx.await {
            Ok(slot) => slot,
            // The sender is only dropped with a slot in it, or with the waiter by `Waiting`, which can't have
            // happened while this waits: never here, but never a slot out of thin air either.
            Err(_) => std::future::pending().await,
        }
    }

    /// Gives slots to those first in line, for as long as they fit.
    pub fn dispatch(self: &Arc<Self>) {
        // A slot nobody took any more goes back, but only once the lock is let go of.
        let mut unwanted = Vec::new();
        {
            let mut s = self.lock();
            // Nobody is put in line while no slot is free at all: with many waiting that would be most of the work.
            while !s.waiters.is_empty() && !s.full() {
                let jobs = &s.jobs;
                let key = |w: &Waiter| {
                    let o = &w.ticket.order;
                    (
                        -i64::from(o.priority.load(Ordering::Relaxed)),
                        jobs.get(&w.ticket.job).copied().unwrap_or(0),
                        o.position.load(Ordering::Relaxed),
                        w.seq,
                    )
                };
                let mut order: Vec<usize> = (0..s.waiters.len()).collect();
                order.sort_by_key(|i| s.waiters.get(*i).map(key));
                let Some(next) =
                    order.into_iter().find(|i| s.waiters.get(*i).is_some_and(|w| s.fits(&w.ticket)))
                else {
                    break;
                };
                let waiter = s.waiters.swap_remove(next);
                s.count(&waiter.ticket, true);
                let slot = Slot { slots: self.clone(), ticket: Some(waiter.ticket) };
                if let Err(slot) = waiter.tx.send(slot) {
                    unwanted.push(slot);
                }
            }
        }
        drop(unwanted);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn ticket(job: JobId, priority: i32, hosts: &[&str]) -> Ticket {
        let order = Arc::new(Order::default());
        order.priority.store(priority, Ordering::Relaxed);
        order.position.store(job as i64, Ordering::Relaxed);
        Ticket {
            job,
            order,
            hosts: hosts.iter().map(|h| h.to_string()).collect(),
            protocols: vec!["sftp".into()],
        }
    }

    async fn soon(slots: &Arc<Slots>, t: Ticket) -> Option<Slot> {
        tokio::time::timeout(Duration::from_millis(50), slots.acquire(t)).await.ok()
    }

    #[tokio::test]
    async fn limits_for_everything_each_server_and_each_protocol_hold() {
        let slots = Slots::new(Concurrency { total: 3, per_host: 2, per_protocol: HashMap::new() });
        let a = soon(&slots, ticket(1, 0, &["a"])).await.unwrap();
        let b = soon(&slots, ticket(1, 0, &["a"])).await.unwrap();
        assert!(soon(&slots, ticket(1, 0, &["a"])).await.is_none(), "two at a time on one server");
        let c = soon(&slots, ticket(2, 0, &["b"])).await.unwrap();
        assert!(soon(&slots, ticket(2, 0, &["b"])).await.is_none(), "three in all");
        drop(a);
        let d = soon(&slots, ticket(2, 0, &["b"])).await.unwrap();
        assert_eq!(slots.running(), 3);
        drop((b, c, d));
        assert_eq!(slots.running(), 0);
        let only_ftp =
            Concurrency { total: 0, per_host: 0, per_protocol: HashMap::from([("sftp".to_string(), 1)]) };
        slots.set_limits(only_ftp);
        let e = soon(&slots, ticket(3, 0, &[])).await.unwrap();
        assert!(soon(&slots, ticket(3, 0, &[])).await.is_none(), "one at a time over sftp");
        drop(e);
    }

    #[tokio::test]
    async fn priority_then_fairness_then_order_decide_who_is_next() {
        let slots = Slots::new(Concurrency { total: 2, ..Concurrency::default() });
        let held = slots.acquire(ticket(1, 0, &[])).await;
        let _running = slots.acquire(ticket(1, 0, &[])).await;
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut waiting = Vec::new();
        // Job 1 goes on running a file; job 2 has none; job 3 has a higher priority.
        for (job, priority) in [(1, 0), (2, 0), (3, 5)] {
            let (slots, tx) = (slots.clone(), tx.clone());
            waiting.push(tokio::spawn(async move {
                let slot = slots.acquire(ticket(job, priority, &[])).await;
                tx.send(job).unwrap();
                tokio::time::sleep(Duration::from_millis(5)).await;
                drop(slot);
            }));
            tokio::task::yield_now().await;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
        drop(held);
        let mut got = Vec::new();
        for _ in 0..3 {
            got.push(tokio::time::timeout(Duration::from_secs(5), rx.recv()).await.unwrap().unwrap());
        }
        assert_eq!(got, [3, 2, 1]);
        for w in waiting {
            w.await.unwrap();
        }
    }

    #[tokio::test]
    async fn giving_up_while_waiting_leaves_no_slot_taken() {
        let slots = Slots::new(Concurrency { total: 1, ..Concurrency::default() });
        let held = slots.acquire(ticket(1, 0, &[])).await;
        assert!(soon(&slots, ticket(2, 0, &[])).await.is_none());
        assert!(slots.lock().waiters.is_empty());
        drop(held);
        assert_eq!(slots.running(), 0);
        assert!(soon(&slots, ticket(3, 0, &[])).await.is_some());
    }
}
