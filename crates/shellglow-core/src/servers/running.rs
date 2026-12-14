// SPDX-License-Identifier: GPL-3.0-only
//! The servers running on this computer, at most one of each kind, and who ends them.
//!
//! **Whoever takes a server off the list stops it, and gives its lease on the firewall back once it has stopped.**
//! There are four ways off it: [`Servers::stop`], [`Servers::turn_others_away`], [`Servers::shut_down`], and the
//! server stopping by itself. A start that may not listen by the time it ends never gets on the list, and cleans
//! up after itself. A new way to stop a server has to go through one of these (ADR 0024, "Ownership").

use super::firewall::{Keeper, Trouble};
use super::{
    NotStarted, ServerConfig, ServerGuard, ServerHandle, ServerKind, may_still_listen, start_for_others,
    stop_then_close, stop_then_close_all,
};
use crate::{Error, Result};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Something about the servers that nobody asked for just then.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// This one stopped by itself, and is off the list.
    Stopped(ServerKind),
    /// What the firewall let in for a server that no longer listens couldn't be closed. It stays written down, and
    /// is tried again with the next close or the next start.
    LeftOpen,
}

type Guard = Box<dyn Fn() -> ServerGuard + Send + Sync>;
type Tell = Box<dyn Fn(Change) + Send + Sync>;

/// The running servers. Nothing here waits, except the futures it gives back: those have to be run to their end,
/// off the window's thread, since the firewall may ask for an administrator's yes.
pub struct Servers {
    keeper: Arc<Keeper>,
    /// What policy and settings allow now.
    guard: Guard,
    tell: Tell,
    list: Mutex<List>,
}

#[derive(Default)]
struct List {
    running: BTreeMap<ServerKind, Arc<ServerHandle>>,
    /// On their way up: the firewall's question may wait long for its answer.
    starting: BTreeSet<ServerKind>,
    /// Shellglow is quitting: nothing gets on the list any more.
    quitting: bool,
}

/// A start's place among those on their way up, given up however the start ends.
struct Starting {
    servers: Arc<Servers>,
    kind: ServerKind,
}

impl Drop for Starting {
    fn drop(&mut self) {
        self.servers.list().starting.remove(&self.kind);
    }
}

impl Servers {
    /// `guard` says what is allowed each time it is asked. `tell` hears what happens by itself, on any thread.
    pub fn new(
        keeper: Arc<Keeper>,
        guard: impl Fn() -> ServerGuard + Send + Sync + 'static,
        tell: impl Fn(Change) + Send + Sync + 'static,
    ) -> Arc<Self> {
        Arc::new(Self { keeper, guard: Box::new(guard), tell: Box::new(tell), list: Mutex::default() })
    }

    fn list(&self) -> MutexGuard<'_, List> {
        self.list.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The running server of this kind.
    pub fn get(&self, kind: ServerKind) -> Option<Arc<ServerHandle>> {
        self.list().running.get(&kind).cloned()
    }

    /// Whether one of this kind is on its way up.
    pub fn is_starting(&self, kind: ServerKind) -> bool {
        self.list().starting.contains(&kind)
    }

    pub fn any_running(&self) -> bool {
        self.list().running.values().any(|s| s.is_running())
    }

    /// Start a server; `None` when one of its kind runs or is on its way up already, or Shellglow is quitting.
    ///
    /// The start is asked for at the call, not when the future first runs: once other computers are turned away it
    /// stays turned away, also when they may connect again meanwhile (ADR 0024).
    #[must_use = "the server starts only as the future runs"]
    pub fn start(
        self: &Arc<Self>,
        config: ServerConfig,
    ) -> Option<impl Future<Output = std::result::Result<Arc<ServerHandle>, NotStarted>> + Send + use<>> {
        let kind = config.kind;
        let starting = {
            let mut list = self.list();
            if list.quitting || list.running.contains_key(&kind) || !list.starting.insert(kind) {
                return None;
            }
            Starting { servers: self.clone(), kind }
        };
        let me = self.clone();
        let started = start_for_others(config, move || (me.guard)(), self.keeper.clone());
        Some(async move {
            let server = started.await?;
            starting.servers.admit(kind, server).await.map_err(NotStarted::Server)
        })
    }

    /// Puts a server that listens on the list, if it still may. Other computers may have been turned away, or its
    /// kind turned off, since the start last looked, when it wasn't on the list to be stopped with the others.
    pub(super) async fn admit(
        self: &Arc<Self>,
        kind: ServerKind,
        server: ServerHandle,
    ) -> Result<Arc<ServerHandle>> {
        let server = Arc::new(server);
        // Asked with the list held: whoever changes what is allowed looks at the list after that, so either this
        // sees the change, or they see the server.
        let may = {
            let mut list = self.list();
            let may = if list.quitting {
                Err(Error::Cancelled)
            } else {
                may_still_listen(&server, kind, &(self.guard)(), &self.keeper)
            };
            if may.is_ok() {
                list.running.insert(kind, server.clone());
            }
            may
        };
        if let Err(e) = may {
            if end(server, self.keeper.clone()).await.is_err() {
                (self.tell)(Change::LeftOpen);
            }
            return Err(e);
        }
        self.notice_its_end(kind, &server);
        Ok(server)
    }

    /// Waits for a server to stop by itself (its time was up, or it could listen no longer). One that somebody
    /// stopped is off the list by then, and is theirs to clean up after.
    fn notice_its_end(self: &Arc<Self>, kind: ServerKind, server: &Arc<ServerHandle>) {
        let (me, it, mut done) = (Arc::downgrade(self), Arc::downgrade(server), server.done.clone());
        tokio::spawn(async move {
            // An error means the server's task is gone, which ends it too.
            let _ = done.wait_for(|done| *done).await;
            let Some(me) = me.upgrade() else { return };
            let taken = {
                let mut list = me.list();
                let same = list.running.get(&kind).is_some_and(|s| Arc::as_ptr(s) == it.as_ptr());
                if same { list.running.remove(&kind) } else { None }
            };
            let Some(server) = taken else { return };
            (me.tell)(Change::Stopped(kind));
            if end(server, me.keeper.clone()).await.is_err() {
                (me.tell)(Change::LeftOpen);
            }
        });
    }

    /// Stop the server of this kind, then close what the firewall let in for it alone; a rule another server still
    /// needs stays. It is off the list from the call on. `None` when none runs.
    ///
    /// # Errors
    /// The future's: when the firewall wasn't closed. The server is stopped all the same.
    #[must_use = "the firewall closes only as the future runs"]
    pub fn stop(
        &self,
        kind: ServerKind,
    ) -> Option<impl Future<Output = std::result::Result<(), Trouble>> + Send + use<>> {
        let server = self.list().running.remove(&kind)?;
        Some(end(server, self.keeper.clone()))
    }

    /// Other computers may no longer connect: every server listening for them stops, and only then does the
    /// firewall close behind them, with one question for all. From the call on every start asked for earlier is
    /// turned away, also if they are let connect again meanwhile. Servers for this computer alone go on.
    ///
    /// # Errors
    /// The future's: when the firewall wasn't closed. The servers are stopped all the same.
    pub fn turn_others_away(&self) -> impl Future<Output = std::result::Result<(), Trouble>> + Send + use<> {
        // With the list held: a start that ends now is either among these, or finds its lease no longer honoured.
        let mut list = self.list();
        let shared = list.running.extract_if(.., |_, s| s.listens_for_others()).map(|(_, s)| s).collect();
        stop_then_close(shared, self.keeper.clone())
    }

    /// Shellglow is quitting: every server stops, then everything closes, also what a start still under way had
    /// opened. From the call on nothing starts any more.
    ///
    /// # Errors
    /// The future's: when the firewall wasn't closed. What is open stays written down for the next start.
    pub fn shut_down(&self) -> impl Future<Output = std::result::Result<(), Trouble>> + Send + use<> {
        let mut list = self.list();
        list.quitting = true;
        let all = std::mem::take(&mut list.running).into_values().collect();
        stop_then_close_all(all, self.keeper.clone())
    }
}

/// Stops a server that is off the list, then gives its lease back, off the async threads: the firewall may ask for
/// an administrator's yes.
async fn end(server: Arc<ServerHandle>, keeper: Arc<Keeper>) -> std::result::Result<(), Trouble> {
    server.stop().await;
    let Some(lease) = server.lease() else { return Ok(()) };
    tokio::task::spawn_blocking(move || keeper.release(&[lease])).await.unwrap_or(Err(Trouble::Failed))
}

#[cfg(test)]
#[path = "running_tests.rs"]
mod tests;
