// SPDX-License-Identifier: GPL-3.0-only
//! Checking whether saved hosts answer, from the engine (ADR 0028): which hosts, when, how many at once, and
//! what sessions tell along the way. The rules of a check and of the settled state are in [`crate::online`].

use super::{Core, Event};
use crate::live::{State, lock};
use crate::model::Id;
use crate::online::{AT_ONCE, BATCH, Found, Seen};
use std::collections::HashSet;
use std::sync::Arc;

/// The setting (and policy key) that turns checking on.
pub const CHECK: &str = "hosts.check_reachability";
/// The setting the Hosts page's "Hide offline" keeps.
pub const HIDE_OFFLINE: &str = "hosts.hide_offline";

/// What checking needs: its own room, so it never takes much.
pub(crate) struct Checks {
    pub board: std::sync::Mutex<crate::online::Board>,
    pub slots: Arc<tokio::sync::Semaphore>,
}

impl Default for Checks {
    fn default() -> Self {
        Self { board: Default::default(), slots: Arc::new(tokio::sync::Semaphore::new(AT_ONCE)) }
    }
}

/// What was last found on this computer for local hosts (ADR 0028).
#[derive(Default)]
pub(crate) struct LocalSeen {
    /// When; none before the first look.
    at: Option<std::time::Instant>,
    /// A look is on its way.
    looking: bool,
    shells: Vec<crate::session::local::Program>,
    wsl: Vec<String>,
    /// The programs local hosts name that were looked for, and those of them found.
    asked: HashSet<String>,
    found: HashSet<String>,
}

/// A host marked busy by a check: unmarked when the check is dropped before what it found was heard.
struct Busy {
    core: Arc<Core>,
    id: Id,
    /// [`Core::found`] took what it found, and unmarked it.
    heard: bool,
}

impl Drop for Busy {
    fn drop(&mut self) {
        if !self.heard {
            lock(&self.core.checks.board).drop_busy(&self.id);
        }
    }
}

impl Core {
    /// Whether hosts are checked: there is a way to check, and the person and the organisation want it.
    #[must_use]
    pub fn checks_on(&self) -> bool {
        self.knock.is_some() && self.settings.bool(CHECK)
    }
    /// What is known about whether a host answers; none when it isn't checked or not yet.
    #[must_use]
    pub fn host_reach(&self, id: &str) -> Option<Seen> {
        if !self.checks_on() {
            return None;
        }
        lock(&self.checks.board).seen(id)
    }
    /// Whether a host on this computer (a local shell, a WSL system) can be opened now: online when its program
    /// is found, offline when not (ADR 0028). Only from what was found already: the looking (the PATH, the WSL
    /// list) is done off this thread, and `None` until it is, after which [`Event::Reach`] is told. Nothing goes
    /// over the network, so it doesn't wait for host checks to be on. `None` for any other host, and while
    /// policy turns local shells off.
    #[must_use]
    pub fn local_reach(&self, h: &crate::model::Host) -> Option<crate::online::Reach> {
        use crate::model::Protocol;
        if !matches!(h.protocol, Protocol::Shell | Protocol::Wsl) || self.allowed(h.protocol).is_err() {
            return None;
        }
        let address = h.address.trim();
        // On another computer's share: never looked at, so not known either way.
        if h.protocol == Protocol::Shell && crate::import::is_elsewhere(address) {
            return None;
        }
        let reach = {
            let seen = lock(&self.local_found);
            // A program not looked for yet isn't said to be missing.
            let asked = h.protocol != Protocol::Shell || address.is_empty() || seen.asked.contains(address);
            (seen.at.is_some() && asked)
                .then(|| crate::online::local_reach(h, &seen.shells, &seen.wsl, &|p| seen.found.contains(p)))
                .flatten()
        };
        if reach.is_none() {
            self.look_for_local();
        }
        reach
    }
    /// Look again for the shells, the WSL systems and the programs local hosts open, off this thread, when it was
    /// a minute ago or a host names a program not looked for yet, while there are local hosts that may be opened.
    /// Called by `tick`, and when one isn't known.
    pub(crate) fn look_for_local(&self) {
        use crate::model::Protocol;
        // Nothing is learnt while locked (ADR 0028); one look at a time.
        if self.secrets.is_locked() || lock(&self.local_found).looking {
            return;
        }
        let hosts = self.hosts();
        let open = |p: Protocol| matches!(p, Protocol::Shell | Protocol::Wsl) && self.allowed(p).is_ok();
        if !hosts.iter().any(|h| open(h.protocol)) {
            return;
        }
        let wanted = crate::online::local_programs(&hosts);
        {
            let mut seen = lock(&self.local_found);
            let fresh = seen.at.is_some_and(|at| at.elapsed() < std::time::Duration::from_secs(60));
            if seen.looking || (fresh && wanted.is_subset(&seen.asked)) {
                return;
            }
            seen.looking = true;
        }
        let Some(me) = self.me.upgrade() else {
            lock(&self.local_found).looking = false;
            return;
        };
        self.runtime.spawn(async move {
            let look = move || {
                use crate::session::local;
                let shells = local::shells(&local::on_path);
                let wsl = local::wsl_names();
                let found = wanted.iter().filter(|a| local::program_found(a)).cloned().collect();
                (shells, wsl, found, wanted)
            };
            let looked = tokio::task::spawn_blocking(look).await;
            let changed = {
                let mut seen = lock(&me.local_found);
                seen.looking = false;
                let Ok((shells, wsl, found, asked)) = looked else { return };
                let changed = seen.at.is_none()
                    || seen.shells != shells
                    || seen.wsl != wsl
                    || seen.found != found
                    || seen.asked != asked;
                *seen = LocalSeen {
                    at: Some(std::time::Instant::now()),
                    looking: false,
                    shells,
                    wsl,
                    found,
                    asked,
                };
                changed
            };
            if changed {
                me.tell(Event::Reach);
            }
        });
    }
    /// Every saved host that is checked, with where.
    fn check_targets(&self) -> Vec<(Id, String, u16)> {
        let groups = self.groups();
        self.hosts()
            .into_iter()
            .filter(|h| !crate::import::is_hidden(h) && self.allowed(h.protocol).is_ok())
            .filter_map(|h| {
                let (address, port) = crate::online::target(&h, &crate::hosts::effective(&h, &groups))?;
                Some((h.id, address, port))
            })
            .collect()
    }
    /// Start the checks that are due. Called by `tick`; returns at once, the checks run on the runtime.
    /// Nothing is checked while Shellglow is locked, or when checking is off.
    pub fn check_hosts(&self) {
        if !self.checks_on() {
            // Turned off: nothing old is shown.
            let had = lock(&self.checks.board).clear();
            if had {
                self.tell(Event::Reach);
            }
            return;
        }
        if self.secrets.is_locked() {
            return;
        }
        let targets = self.check_targets();
        let ids: Vec<Id> = targets.iter().map(|(id, _, _)| id.clone()).collect();
        let (forgot, due) = {
            let mut board = lock(&self.checks.board);
            let forgot = board.keep(&ids.iter().cloned().collect::<HashSet<_>>());
            (forgot, board.due(&ids, self.clock.monotonic(), BATCH))
        };
        if forgot {
            self.tell(Event::Reach);
        }
        for (id, address, port) in targets.into_iter().filter(|(id, _, _)| due.contains(id)) {
            self.check_one(id, address, port);
        }
    }
    /// Check one host now, unless it is being checked already.
    pub fn check_host_now(&self, id: &str) {
        if !self.checks_on() || self.secrets.is_locked() {
            return;
        }
        let Some((id, address, port)) = self.check_targets().into_iter().find(|(h, _, _)| h == id) else {
            return;
        };
        let free = lock(&self.checks.board).take(&id);
        if free {
            self.check_one(id, address, port);
        }
    }
    /// One check, marked busy already, waiting for room among the others.
    fn check_one(&self, id: Id, address: String, port: u16) {
        let (Some(knock), Some(me)) = (self.knock.clone(), self.me.upgrade()) else {
            lock(&self.checks.board).drop_busy(&id);
            return;
        };
        let slots = self.checks.slots.clone();
        self.runtime.spawn(async move {
            // However the check ends (no room, a panic, the runtime stopping), the host isn't left busy.
            let mut busy = Busy { core: me, id, heard: false };
            let Ok(_room) = slots.acquire_owned().await else { return };
            let found = knock.knock(&address, port).await;
            busy.core.found(&busy.id, found);
            // Heard only once `found` is through: should it fail on the way, the host is still unmarked.
            busy.heard = true;
        });
    }
    /// What a check, or a session, found about a host.
    fn found(&self, id: &str, found: Found) {
        // A check that ends after locking is let go: nothing is learnt while locked.
        if self.secrets.is_locked() {
            lock(&self.checks.board).drop_busy(id);
            return;
        }
        let changed = lock(&self.checks.board).record(id, found, self.clock.monotonic(), self.now());
        // The time of the last check shows too.
        if changed || found.answered().is_some() {
            self.tell(Event::Reach);
        }
    }
    /// A session's state is evidence too: ready means the host answers; one that failed or dropped is
    /// checked again at once (its failure counts like any other check's).
    pub(crate) fn session_seen(&self, host: &str, state: &State) {
        if !self.checks_on() || self.secrets.is_locked() {
            return;
        }
        match state {
            State::Ready => {
                if self.check_targets().iter().any(|(h, _, _)| h == host) {
                    self.found(host, Found::Answered);
                }
            }
            State::Ended(_) | State::Retrying(_) => self.check_host_now(host),
            State::Connecting(_) => {}
        }
    }
}
