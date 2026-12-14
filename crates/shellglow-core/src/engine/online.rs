// SPDX-License-Identifier: GPL-3.0-only
//! Checking whether saved hosts answer, from the engine (ADR 0028): which hosts, when, how many at once, and
//! what sessions tell along the way. The rules of a check and of the settled state are in [`crate::online`].

use super::{Core, Event};
use crate::live::{State, lock};
use crate::model::Id;
use crate::online::{AT_ONCE, BATCH, Found, Seen};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// The setting (and policy key) that turns checking on.
pub const CHECK: &str = "hosts.check_reachability";
/// The setting the Hosts page's "Hide offline" keeps.
pub const HIDE_OFFLINE: &str = "hosts.hide_offline";

/// Cached reachability targets derived from the host inventory and policy.
#[derive(Clone)]
pub(crate) struct CachedTargets {
    key: (u64, i64, u64, u32),
    targets: Arc<Vec<(Id, String, u16)>>,
    ids: Arc<Vec<Id>>,
    by_id: Arc<HashMap<Id, usize>>,
}

/// What checking needs: its own room, so it never takes much.
pub(crate) struct Checks {
    pub board: std::sync::Mutex<crate::online::Board>,
    pub slots: Arc<tokio::sync::Semaphore>,
    pub targets: std::sync::Mutex<Option<CachedTargets>>,
}

impl Default for Checks {
    fn default() -> Self {
        Self {
            board: Default::default(),
            slots: Arc::new(tokio::sync::Semaphore::new(AT_ONCE)),
            targets: Default::default(),
        }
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
        let snap = self.inventory_snapshot();
        let has_open_local = (snap.has_shell && self.allowed(Protocol::Shell).is_ok())
            || (snap.has_wsl && self.allowed(Protocol::Wsl).is_ok());
        if !has_open_local {
            return;
        }
        let wanted = snap.local_programs;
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
        let wanted = (*wanted).clone();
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
    /// Bitmask of TCP-checked protocols currently permitted by policy.
    fn checked_protocols_mask(&self) -> u32 {
        use crate::model::Protocol as P;
        const CHECKED: [P; 8] = [P::Ssh, P::Mosh, P::Telnet, P::Rlogin, P::Sftp, P::Ftp, P::Vnc, P::Rdp];
        let mut mask = 0u32;
        for (bit, p) in CHECKED.into_iter().enumerate() {
            if self.allowed(p).is_ok() {
                mask |= 1u32 << bit;
            }
        }
        mask
    }
    /// Cached reachability targets; rebuilt only when the inventory or protocol policy changes.
    fn cached_targets(&self) -> (CachedTargets, bool) {
        let snap = self.inventory_snapshot();
        let key = (snap.rev.0, snap.rev.1, snap.rev.2, self.checked_protocols_mask());
        if let Some(cached) = lock(&self.checks.targets).as_ref()
            && cached.key == key
        {
            return (cached.clone(), false);
        }
        let tree = crate::hosts::GroupTree::new(snap.groups.as_ref().clone());
        let mut targets = Vec::new();
        let mut ids = Vec::new();
        let mut by_id = HashMap::new();
        for h in snap.hosts.iter() {
            if crate::import::is_hidden(h) || self.allowed(h.protocol).is_err() {
                continue;
            }
            let Some((address, port)) = crate::online::target(h, &crate::hosts::effective(h, &tree)) else {
                continue;
            };
            let idx = targets.len();
            ids.push(h.id.clone());
            by_id.insert(h.id.clone(), idx);
            targets.push((h.id.clone(), address, port));
        }
        let cached = CachedTargets {
            key,
            targets: Arc::new(targets),
            ids: Arc::new(ids),
            by_id: Arc::new(by_id),
        };
        *lock(&self.checks.targets) = Some(cached.clone());
        (cached, true)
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
        let (cached, changed) = self.cached_targets();
        let (forgot, due) = {
            let mut board = lock(&self.checks.board);
            let forgot = if changed {
                board.invalidate_due();
                board.keep_if(|id| cached.by_id.contains_key(id))
            } else {
                false
            };
            (forgot, board.due(&cached.ids, self.clock.monotonic(), BATCH))
        };
        if forgot {
            self.tell(Event::Reach);
        }
        for id in due {
            if let Some(&idx) = cached.by_id.get(&id)
                && let Some((id, address, port)) = cached.targets.get(idx)
            {
                self.check_one(id.clone(), address.clone(), *port);
            }
        }
    }
    /// Check one host now, unless it is being checked already.
    pub fn check_host_now(&self, id: &str) {
        if !self.checks_on() || self.secrets.is_locked() {
            return;
        }
        let (cached, _) = self.cached_targets();
        let Some(&idx) = cached.by_id.get(id) else {
            return;
        };
        let Some((id, address, port)) = cached.targets.get(idx) else {
            return;
        };
        let free = lock(&self.checks.board).take(id);
        if free {
            self.check_one(id.clone(), address.clone(), *port);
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
                if self.cached_targets().0.by_id.contains_key(host) {
                    self.found(host, Found::Answered);
                }
            }
            State::Ended(_) | State::Retrying(_) => self.check_host_now(host),
            State::Connecting(_) => {}
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::engine::Parts;
    use crate::model::{Host, Protocol};
    use crate::online::Knock;
    use crate::secrets::{MemoryKeychain, VaultPlace};
    use crate::store::Store;

    struct AlwaysAnswers;
    impl Knock for AlwaysAnswers {
        fn knock<'a>(&'a self, _host: &'a str, _port: u16) -> crate::fs::BoxFuture<'a, Found> {
            Box::pin(async { Found::Answered })
        }
    }

    #[test]
    fn inventory_and_targets_cache_reuse_and_invalidate_on_all_mutations() {
        let dir = std::env::temp_dir().join(format!("sg-inv-cache-{}", crate::model::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut parts = Parts::system(&dir, Arc::new(|_| {}), rt.handle().clone()).unwrap();
        parts.keychain = Arc::new(MemoryKeychain::default());
        parts.vault = VaultPlace::pretend(dir.join("vault"));
        parts.web = None;
        parts.passbolt = None;
        parts.keepassxc = None;
        parts.knock = Some(Arc::new(AlwaysAnswers));
        let core = Core::new(parts).unwrap();

        let h1 = Host {
            id: "h1".into(),
            label: "web-1".into(),
            address: "10.0.0.1".into(),
            protocol: Protocol::Ssh,
            ..Default::default()
        };
        core.store.put(&h1).unwrap();

        // First tick populates both caches; second tick reuses the exact same Arcs.
        core.tick();
        let snap1 = core.inventory_snapshot();
        let (targets1, changed1) = core.cached_targets();
        assert!(!changed1);
        core.tick();
        let snap2 = core.inventory_snapshot();
        let (targets2, changed2) = core.cached_targets();
        assert!(!changed2);
        assert!(Arc::ptr_eq(&snap1.hosts, &snap2.hosts));
        assert!(Arc::ptr_eq(&snap1.groups, &snap2.groups));
        assert!(Arc::ptr_eq(&targets1.targets, &targets2.targets));

        // Edit invalidates immediately.
        core.store.edit::<Host>("h1", "rename", |h| h.label = "web-1-renamed".into()).unwrap();
        assert_eq!(core.hosts()[0].label, "web-1-renamed");

        // Remove + undo both invalidate immediately.
        let undo_id = core.store.remove::<Host>(&["h1".into()], "remove h1").unwrap().unwrap();
        assert!(core.hosts().is_empty());
        let (after_remove, changed3) = core.cached_targets();
        assert!(changed3);
        assert!(after_remove.targets.is_empty());
        core.store.undo(undo_id).unwrap();
        assert_eq!(core.hosts().len(), 1);

        // External connection writing to the same SQLite file invalidates via PRAGMA data_version.
        let other = Store::open(&crate::legacy::database(&dir).unwrap()).unwrap();
        other
            .put(&Host {
                id: "h2".into(),
                label: "web-2".into(),
                address: "10.0.0.2".into(),
                protocol: Protocol::Ssh,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(core.hosts().len(), 2);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
