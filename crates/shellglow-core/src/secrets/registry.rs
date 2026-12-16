// SPDX-License-Identifier: GPL-3.0-only
//! One place to get any secret from, with a short-lived cache that the app lock wipes. A value from a password
//! manager stays only as long as `vault.provider_cache_seconds` allows (ADR 0006 P4): 0, the default, asks it
//! each time. The built-in vault's values stay until the lock.
//!
//! Locked means the vault file is there and not open (ADR 0020): the master password opens it, or, after an
//! auto-lock, the PIN kept in memory only (D12).

use super::keychain::Keychain;
use super::vaultfile::{VaultFile, VaultStatus};
use super::{ProviderStatus, SecretName, SecretProvider, provider_of};
use crate::access::clock::Clock;
use crate::access::redact::{HIDDEN, Scrub};
use crate::secret::{Secret, SecretRef};
use crate::{Error, Result};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use zeroize::Zeroizing;

/// How far back, in seconds, the wall clock may step when the computer sets its time right (seen at 2 s on a
/// busy virtual machine) before it counts as set back.
const CLOCK_CORRECTION: i64 = 60;

#[derive(Clone, Copy, Debug)]
pub struct SecretsOptions {
    /// Lock after this many minutes without use. None never locks by itself.
    pub auto_lock_minutes: Option<u32>,
    /// How long a value from a password manager is kept, in seconds; 0 asks it each time.
    pub provider_cache_seconds: u32,
}

impl Default for SecretsOptions {
    fn default() -> Self {
        Self { auto_lock_minutes: Some(15), provider_cache_seconds: 0 }
    }
}

struct State {
    /// Each value, until when (on the steady clock) it may be used (none: until the lock), and the pieces of text
    /// that show it, made once and wiped with it.
    cache: HashMap<SecretRef, (Secret, Option<Duration>, Pieces)>,
    /// How long a password manager's value is kept.
    provider_cache: Duration,
    /// Goes up with every lock, so an answer that was on its way isn't kept.
    round: u64,
    /// Goes up with every change, so a value read before it isn't kept either.
    changes: u64,
    used: (i64, Duration),
    minutes: Option<u32>,
    allowed: Option<BTreeSet<String>>,
    /// Values handed out since the lock, hidden from text whether the cache keeps them or not, and after it
    /// lets them go; the [`MOST_HANDED`] most recently used, wiped with the lock.
    handed: VecDeque<Handed>,
    /// What the password managers listed (names, user names and addresses, never values), and until when it
    /// may be used: read again after [`LOGINS_KEPT`], and forgotten with the lock and when a source changes.
    logins: Option<(Duration, Listed)>,
}

/// What the password managers listed, each with the id of the one that listed it.
pub type Listed = Arc<[(&'static str, SecretName)]>;

/// What the managers asked one host at a time keep for a host (ADR 0031).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AtHost {
    /// The logins, each with the id of the manager that keeps it.
    pub found: Vec<(&'static str, SecretName)>,
    /// The managers whose database is locked, so they couldn't say.
    pub locked: Vec<&'static str>,
}

/// Whether a source may be used. Nothing is, before the sources are chosen ([`Secrets::choose`]): a manager is
/// never reached before the settings say it is on.
fn may_use(allowed: Option<&BTreeSet<String>>, id: &str) -> bool {
    allowed.is_some_and(|a| a.contains(id))
}

/// How long what the password managers listed is used before they are asked again (ADR 0025).
const LOGINS_KEPT: Duration = Duration::from_secs(60);

/// Most values handed out that are remembered only to hide them.
const MOST_HANDED: usize = 256;

/// The pieces of text that show a value (see [`pieces_of`]), shared by those that keep the value, wiped when the
/// last of them lets go.
type Pieces = Arc<[Zeroizing<String>]>;

/// A value handed out, with the pieces of text that show it, made once.
struct Handed {
    value: Secret,
    pieces: Pieces,
}

impl State {
    /// Remember a value handed out, as the most recently used. Gives the pieces of text that show it.
    fn hand(&mut self, value: &Secret) -> Pieces {
        if let Some(at) = self.handed.iter().position(|h| h.value.expose() == value.expose())
            && let Some(h) = self.handed.remove(at)
        {
            let pieces = h.pieces.clone();
            self.handed.push_back(h);
            return pieces;
        }
        if self.handed.len() >= MOST_HANDED {
            self.handed.pop_front();
        }
        // Kept by the cache already: made then.
        let pieces = match self.cache.values().find(|(v, ..)| v.expose() == value.expose()) {
            Some((.., pieces)) => pieces.clone(),
            None => pieces_of(value.expose()).into(),
        };
        self.handed.push_back(Handed { value: value.clone(), pieces: pieces.clone() });
        pieces
    }

    fn check(&self, id: &str, locked: bool) -> Result<()> {
        if locked {
            return Err(Error::Denied("Shellglow is locked".into()));
        }
        if may_use(self.allowed.as_ref(), id) {
            Ok(())
        } else {
            Err(Error::Denied("your organisation doesn't allow this source of secrets".into()))
        }
    }
}

/// What the cache said about a reference.
enum Cached {
    Hit(Secret),
    /// Not there: asked for at this lock round and change count.
    Miss(u64, u64),
}

type Hook = Arc<dyn Fn() + Send + Sync>;

/// Every source of secrets behind one door.
pub struct Secrets {
    providers: BTreeMap<&'static str, Arc<dyn SecretProvider>>,
    clock: Arc<dyn Clock>,
    /// The vault file: whether Shellglow is locked, and where the built-in vault keeps its values. Taken after
    /// `state` when both are, never the other way round.
    vault: Arc<VaultFile>,
    state: Mutex<State>,
    /// Run each time the app locks, after every value here was wiped.
    hooks: Mutex<Vec<Hook>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Secrets {
    /// Starts locked when there is a vault: the master password opens it (ADR 0020 D12).
    pub fn new(vault: Arc<VaultFile>, clock: Arc<dyn Clock>, options: SecretsOptions) -> Self {
        let state = State {
            cache: HashMap::new(),
            provider_cache: Duration::from_secs(u64::from(options.provider_cache_seconds)),
            round: 0,
            changes: 0,
            used: (clock.unix(), clock.monotonic()),
            minutes: options.auto_lock_minutes,
            allowed: None,
            handed: VecDeque::new(),
            logins: None,
        };
        Self { providers: BTreeMap::new(), clock, vault, state: Mutex::new(state), hooks: Mutex::default() }
    }

    #[must_use]
    pub fn with(mut self, provider: Arc<dyn SecretProvider>) -> Self {
        self.providers.insert(provider.id(), provider);
        self
    }

    /// Where the built-in vault keeps its values: the vault file.
    pub fn keychain(&self) -> Arc<dyn Keychain> {
        self.vault.clone()
    }

    /// The vault file.
    pub fn vault(&self) -> &Arc<VaultFile> {
        &self.vault
    }

    /// Run `hook` each time the app locks, once every value held here is wiped. It runs with nothing held
    /// here, on whatever thread locked.
    pub fn when_locked(&self, hook: impl Fn() + Send + Sync + 'static) {
        lock(&self.hooks).push(Arc::new(hook));
    }

    fn locked_now(&self) {
        let hooks: Vec<Hook> = lock(&self.hooks).clone();
        for h in hooks {
            h();
        }
    }

    /// Choose the providers again, after the person set one up or took one away.
    /// Callers pass what policy already allowed, again each time: policy may have changed in between.
    pub fn choose(&self, allowed: BTreeSet<String>) {
        let mut s = lock(&self.state);
        s.cache.retain(|r, _| provider_of(r).is_some_and(|id| allowed.contains(id)));
        s.allowed = Some(allowed);
        s.logins = None;
        s.changes = s.changes.wrapping_add(1);
    }

    /// Forget what a source gave, once its account is forgotten: a read on its way then isn't kept either.
    pub fn forget_from(&self, id: &str) {
        let mut s = lock(&self.state);
        s.changes = s.changes.wrapping_add(1);
        s.cache.retain(|r, _| provider_of(r) != Some(id));
        s.logins = None;
    }

    pub fn set_auto_lock(&self, minutes: Option<u32>) {
        lock(&self.state).minutes = minutes;
    }

    /// How long a value from a password manager is kept (ADR 0006 P4); 0 asks it each time. Values kept longer
    /// than the new limit go at once.
    pub fn set_provider_cache(&self, seconds: u32) {
        let mut s = lock(&self.state);
        let limit = Duration::from_secs(u64::from(seconds));
        if limit < s.provider_cache {
            // Shorter now: what a password manager gave goes at once (dropping a value wipes it).
            s.cache.retain(|_, (_, until, _)| until.is_none());
        }
        s.provider_cache = limit;
    }

    /// Work on the state, after locking if it is time to. `f` is told whether the vault is locked.
    fn current<R>(&self, f: impl FnOnce(&mut State, bool) -> R) -> R {
        let (r, locked) = {
            let mut s = lock(&self.state);
            let locked = self.expire(&mut s);
            let shut = self.vault.is_locked();
            (f(&mut s, shut), locked)
        };
        if locked {
            self.locked_now();
        }
        r
    }

    /// Lock when nobody used it for long enough. True when that locked it. Values whose time is up go first.
    fn expire(&self, s: &mut State) -> bool {
        let now = self.clock.monotonic();
        // Dropping a value wipes it.
        s.cache.retain(|_, (_, until, _)| until.is_none_or(|u| now < u));
        let Some(m) = s.minutes else { return false };
        let limit = i64::from(m) * 60;
        let (wall, steady) = s.used;
        let passed = self.clock.unix().saturating_sub(wall);
        let steady = self.clock.monotonic().saturating_sub(steady).as_secs();
        // Either clock counts: one stops while the computer sleeps, the other can be changed. A clock set back
        // locks too, but not the small steps back of the computer setting its time right: the steady clock
        // goes on counting through them, so they keep nothing open for longer.
        let set_back = passed < -CLOCK_CORRECTION;
        if passed >= limit || set_back || i64::try_from(steady).unwrap_or(limit) >= limit {
            let was = self.vault.is_locked();
            self.close(s);
            return self.vault.is_locked() && !was;
        }
        false
    }

    /// Wipe everything, and lock the vault: its key goes, wrapped under the PIN when one works (ADR 0020 D12).
    fn close(&self, s: &mut State) {
        // Dropping the values wipes them.
        s.cache.clear();
        s.handed.clear();
        s.logins = None;
        for p in self.providers.values() {
            p.lock();
        }
        s.round = s.round.wrapping_add(1);
        s.used = self.now();
        self.vault.lock();
    }

    fn now(&self) -> (i64, Duration) {
        (self.clock.unix(), self.clock.monotonic())
    }

    /// Wipe every value in memory and lock the vault. Nothing is given out until it is opened again.
    pub fn lock(&self) {
        {
            let mut s = lock(&self.state);
            self.close(&mut s);
        }
        if self.vault.is_locked() {
            self.locked_now();
        }
    }

    pub fn is_locked(&self) -> bool {
        self.current(|_, locked| locked)
    }

    /// How the vault is doing, without checking anything.
    pub fn vault_status(&self) -> VaultStatus {
        self.current(|_, _| ());
        self.vault.status()
    }

    /// Whether the PIN opens Shellglow now, or would after the next lock (ADR 0020 D12, ADR 0027).
    pub fn has_pin(&self) -> bool {
        self.vault.has_pin()
    }

    /// Whether the PIN works only once the master password has been typed (ADR 0064).
    pub fn pin_waits(&self) -> bool {
        self.vault.pin_waits()
    }

    /// Call this every few seconds so the lock closes on time. True when locked.
    pub fn tick(&self) -> bool {
        self.vault.forget_stale_pin();
        self.is_locked()
    }

    /// The person is using the app.
    pub fn touch(&self) {
        let now = self.now();
        self.current(|s, locked| {
            if !locked {
                s.used = now;
            }
        });
    }

    /// The vault was just opened (made, or brought back with its recovery code): the time until it locks itself
    /// starts now, not from before the lock.
    pub fn opened_now(&self) {
        lock(&self.state).used = self.now();
    }

    /// Open the vault with the master password. Slow on purpose (ADR 0020 D3): call it off the window's thread.
    pub fn unlock(&self, password: &Secret) -> Result<()> {
        self.vault.unlock(password)?;
        lock(&self.state).used = self.now();
        Ok(())
    }

    /// Open the vault with the PIN, after an auto-lock (ADR 0020 D12).
    pub fn unlock_pin(&self, pin: &Secret) -> Result<()> {
        self.vault.unlock_pin(pin)?;
        lock(&self.state).used = self.now();
        Ok(())
    }

    /// Open the vault with the signed-in account alone, at the start of a run (ADR 0064). It can take seconds.
    pub fn unlock_with_account(&self) -> Result<()> {
        self.vault.unlock_with_account()?;
        lock(&self.state).used = self.now();
        Ok(())
    }

    /// Choose the PIN for this run. Slow on purpose.
    pub fn set_pin(&self, pin: &Secret) -> Result<()> {
        self.vault.set_pin(pin)
    }

    /// Turn the PIN off; the vault must be open (ADR 0027). It writes the vault: call it off the window's thread.
    pub fn clear_pin(&self) -> Result<()> {
        self.vault.clear_pin()
    }

    /// The provider of a reference, if it may be used right now.
    fn provider(&self, reference: &SecretRef) -> Result<Arc<dyn SecretProvider>> {
        let Some(id) = provider_of(reference) else {
            return Err(Error::Unsupported("this secret is asked for each time".into()));
        };
        self.current(|s, locked| s.check(id, locked))?;
        let p = self.providers.get(id).ok_or_else(|| Error::Unsupported(format!("{id} isn't set up")))?;
        Ok(p.clone())
    }

    /// Get a secret, from memory when it was used since the last lock.
    pub fn get(&self, reference: &SecretRef) -> Result<Secret> {
        self.get_until(reference, &|| false)
    }

    /// Get a secret as [`Self::get`] does, giving up as soon as `cancelled` says so when the password manager
    /// waits for the person (KeePassXC asking to open its database).
    pub fn get_until(&self, reference: &SecretRef, cancelled: &dyn Fn() -> bool) -> Result<Secret> {
        let provider = self.provider(reference)?;
        let id = provider.id();
        // Reading a secret isn't the person using the app: a connection made by an AI tool, or a reconnect,
        // must not keep the vault open. Only touch() does.
        let cached = self.current(|s, locked| -> Result<Cached> {
            s.check(id, locked)?;
            let hit = s.cache.get(reference).map(|(v, ..)| v.clone());
            Ok(match hit {
                // Used again: the last to be let go of among those hidden from text.
                Some(v) => {
                    s.hand(&v);
                    Cached::Hit(v)
                }
                None => Cached::Miss(s.round, s.changes),
            })
        })?;
        let (round, changes) = match cached {
            Cached::Hit(v) => return Ok(v),
            Cached::Miss(round, changes) => (round, changes),
        };
        let value = provider.get_until(reference, cancelled)?;
        let (stale, kept) = self.current(|s, locked| {
            let stale = s.round != round;
            // Locked while the password manager was thinking: the answer comes too late.
            let kept = s.check(id, locked).and_then(|()| {
                if stale { Err(Error::Denied("Shellglow was locked meanwhile".into())) } else { Ok(()) }
            });
            // Changed meanwhile: this may be the old value, so it is given but not kept.
            // A password manager's value only for as long as allowed: not at all when that is 0.
            let until = (id != "vault").then(|| self.clock.monotonic() + s.provider_cache);
            let keep = until.is_none_or(|_| !s.provider_cache.is_zero());
            let pieces = kept.is_ok().then(|| s.hand(&value));
            if let Some(pieces) = pieces
                && s.changes == changes
                && keep
            {
                s.cache.insert(reference.clone(), (value.clone(), until, pieces));
            }
            (stale, kept)
        });
        if stale {
            // Whatever it opened while answering would otherwise outlive the lock.
            provider.lock();
        }
        kept.map(|()| value)
    }

    /// The cache forgets a reference that changed, and any read on its way then.
    fn changed(&self, reference: &SecretRef) {
        let mut s = lock(&self.state);
        s.changes = s.changes.wrapping_add(1);
        s.cache.remove(reference);
    }

    pub fn put(&self, reference: &SecretRef, value: &Secret) -> Result<()> {
        let provider = self.provider(reference)?;
        let done = provider.put(reference, value);
        // Only after the change, or a read in between could bring the old value back.
        self.changed(reference);
        done
    }

    pub fn delete(&self, reference: &SecretRef) -> Result<()> {
        let provider = self.provider(reference)?;
        let done = provider.delete(reference);
        self.changed(reference);
        done
    }

    /// Names a provider has. Never values.
    pub fn list(&self, provider: &str) -> Result<Vec<SecretName>> {
        self.current(|s, locked| s.check(provider, locked))?;
        let p = self.providers.get(provider);
        p.ok_or_else(|| Error::Unsupported(format!("{provider} isn't set up")))?.list()
    }

    /// Every login the password managers that may be used list, with who it signs in as and its addresses:
    /// names only, never values (ADR 0025). Asked side by side; one that can't list (Proton Pass, or one
    /// signed out) adds nothing. Kept for [`LOGINS_KEPT`], and never while locked.
    pub fn logins(&self) -> Listed {
        let now = self.clock.monotonic();
        let asked = self.current(|s, locked| {
            if locked {
                return None;
            }
            if let Some((until, all)) = &s.logins
                && now < *until
            {
                return Some(Err(all.clone()));
            }
            Some(Ok((s.round, s.changes, s.allowed.clone())))
        });
        let (round, changes, allowed) = match asked {
            None => return Arc::from(Vec::new()),
            Some(Err(kept)) => return kept,
            Some(Ok(asked)) => asked,
        };
        let asking: Vec<&Arc<dyn SecretProvider>> = self
            .providers
            .iter()
            // The built-in vault keeps no addresses.
            .filter(|(id, _)| **id != "vault" && may_use(allowed.as_ref(), id))
            .map(|(_, p)| p)
            .collect();
        let listed: Vec<(&'static str, SecretName)> = std::thread::scope(|scope| {
            let running: Vec<_> = asking
                .iter()
                .map(|p| (p, std::thread::Builder::new().spawn_scoped(scope, || p.list())))
                .collect();
            running
                .into_iter()
                .flat_map(|(p, run)| {
                    let found = match run {
                        Ok(run) => run.join().ok().and_then(Result::ok),
                        // No thread to be had: asked here instead.
                        Err(_) => p.list().ok(),
                    };
                    let id = p.id();
                    found.unwrap_or_default().into_iter().map(move |n| (id, n))
                })
                .collect()
        });
        let listed: Listed = listed.into();
        self.current(|s, locked| {
            // Locked meanwhile, even if opened again: what was listed goes with the lock, as everything else. The
            // sources allowed changed meanwhile: what one no longer allowed listed isn't given either.
            if locked || s.round != round || s.allowed != allowed {
                return Arc::from(Vec::new());
            }
            // A source changed meanwhile: given, as names, but not kept.
            if s.changes == changes {
                s.logins = Some((now + LOGINS_KEPT, listed.clone()));
            }
            listed
        })
    }

    /// The logins kept for one host by the managers that are asked one host at a time (KeePassXC, ADR 0031):
    /// names only, never values, and never kept. Only those that may be used are asked; nothing while locked,
    /// and nothing that comes back after a lock or a change of the sources allowed.
    ///
    /// They may wait for the person (KeePassXC asks whether Shellglow may see them), until `cancelled` says
    /// so. Says which couldn't answer because their database is locked.
    pub fn logins_at(&self, address: &str, port: u16, cancelled: &dyn Fn() -> bool) -> AtHost {
        let Some((round, allowed)) =
            self.current(|s, locked| (!locked).then(|| (s.round, s.allowed.clone())))
        else {
            return AtHost::default();
        };
        let mut at = AtHost::default();
        for (id, p) in &self.providers {
            if *id == "vault" || !may_use(allowed.as_ref(), id) {
                continue;
            }
            let h = p.logins_at(address, port, cancelled).unwrap_or_default();
            if h.locked {
                at.locked.push(*id);
            }
            at.found.extend(h.names.into_iter().map(|n| (*id, n)));
        }
        self.current(
            |s, locked| {
                if locked || s.round != round || s.allowed != allowed { AtHost::default() } else { at }
            },
        )
    }

    /// The providers that may be used now, to ask each how it is with [`Self::status_of`]. None while locked.
    pub fn status_ids(&self) -> Vec<&'static str> {
        let Some(allowed) = self.current(|s, locked| (!locked).then(|| s.allowed.clone())) else {
            return Vec::new();
        };
        self.providers.keys().filter(|id| may_use(allowed.as_ref(), id)).copied().collect()
    }

    /// How one provider is doing; `None` while locked, or when it may not be used or isn't set up.
    pub fn status_of(&self, id: &str) -> Option<ProviderStatus> {
        let allowed = self.current(|s, locked| (!locked).then(|| may_use(s.allowed.as_ref(), id)));
        let p = self.providers.get(id).filter(|_| allowed == Some(true))?;
        Some(p.status())
    }

    /// The providers that may be used, with how they are doing. Nothing while locked: asking a password
    /// manager how it is may open it.
    pub fn status(&self) -> Vec<(&'static str, ProviderStatus)> {
        let Some(allowed) = self.current(|s, locked| (!locked).then(|| s.allowed.clone())) else {
            return Vec::new();
        };
        // Asked side by side: the wait is the slowest one's, not all of theirs added up.
        std::thread::scope(|scope| {
            let asking: Vec<_> = self
                .providers
                .iter()
                .filter(|(id, _)| may_use(allowed.as_ref(), id))
                .map(|(id, p)| (*id, p, std::thread::Builder::new().spawn_scoped(scope, || p.status())))
                .collect();
            let failed = || ProviderStatus::SignedOut(String::new());
            asking
                .into_iter()
                .map(|(id, p, asking)| {
                    let status = match asking {
                        Ok(asked) => asked.join().unwrap_or_else(|_| failed()),
                        // No thread to be had: asked here instead.
                        Err(_) => p.status(),
                    };
                    (id, status)
                })
                .collect()
        })
    }
}

/// Hides every value in memory, so AI access can't return one even when a server prints it: as it is, in any
/// mix of upper and lower case, and as the common encodings a command can turn it into (hex, base64 from any
/// starting byte, also wrapped in lines, percent- and form-encoded and JSON-escaped as the common encoders do). Other ways of rewriting it (reversed, split up) can't all be
/// known; those are what the person's approval and the record are for.
impl Scrub for Secrets {
    fn scrub(&self, text: &str) -> String {
        let s = lock(&self.state);
        // Made once for each value, when it was handed out or kept: a piece both have is looked for once.
        let all: Vec<Pieces> = s
            .handed
            .iter()
            .map(|h| h.pieces.clone())
            .chain(s.cache.values().map(|(.., p)| p.clone()))
            .collect();
        drop(s);
        hide_all(text, &all)
    }
}

/// `text` with every piece hidden.
fn hide_all(text: &str, all: &[Pieces]) -> String {
    // Longest first, so a secret inside another doesn't leave its ends showing; each piece once.
    let mut pieces: Vec<&str> = all.iter().flat_map(|p| p.iter().map(|p| p.as_str())).collect();
    pieces.sort_unstable_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
    pieces.dedup();
    let mut out = text.to_string();
    // Folded once, and again only after something was hidden: not once for every piece.
    let mut hay = Zeroizing::new(out.to_ascii_lowercase());
    for p in pieces {
        if hide(&mut out, &hay, p) {
            hay = Zeroizing::new(out.to_ascii_lowercase());
        }
    }
    out
}

#[cfg(test)]
impl Secrets {
    /// Hiding as it was done before the pieces were kept with the cache: every value's pieces made again.
    pub(crate) fn scrub_as_before(&self, text: &str) -> String {
        let s = lock(&self.state);
        let mut all: Vec<Pieces> = s.handed.iter().map(|h| pieces_of(h.value.expose()).into()).collect();
        for v in s.cache.values().map(|e| &e.0) {
            if !s.handed.iter().any(|h| h.value.expose() == v.expose()) {
                all.push(pieces_of(v.expose()).into());
            }
        }
        drop(s);
        hide_all(text, &all)
    }
}

#[cfg(test)]
thread_local! {
    static FORMS_MADE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many times a value's pieces were made on this thread.
#[cfg(test)]
pub(crate) fn forms_made() -> usize {
    FORMS_MADE.with(std::cell::Cell::get)
}

/// The longest value whose encodings are looked for too; longer ones are keys, whose lines are looked for.
const MOST_ENCODED: usize = 512;
/// Most lines of one value looked for: a key's lines, with room to spare (a 4096-bit RSA key has some 110).
const MOST_LINES: usize = 512;

/// The pieces of text that show a value, folded to lower case: its forms, and a key's lines.
fn pieces_of(value: &str) -> Vec<Zeroizing<String>> {
    #[cfg(test)]
    FORMS_MADE.with(|n| n.set(n.get() + 1));
    let v = value.trim();
    let mut pieces = Vec::new();
    // Shorter ones would hide half of any text.
    if v.len() >= 4 {
        pieces.extend(forms_of(v));
    }
    // Keys have several lines, which may be shown apart.
    if v.contains('\n') {
        let lines = v.lines().map(str::trim).filter(|l| l.len() >= 16 && !l.starts_with("-----"));
        pieces.extend(lines.take(MOST_LINES).map(|l| Zeroizing::new(l.to_string())));
    }
    for p in &mut pieces {
        p.make_ascii_lowercase();
    }
    pieces
}

/// A secret as it is, as the text cleaning makes it, and in the encodings a command can easily turn it into.
fn forms_of(value: &str) -> Vec<Zeroizing<String>> {
    use base64::Engine;
    use std::fmt::Write as _;
    let mut forms = vec![Zeroizing::new(value.to_string())];
    let plain = Zeroizing::new(crate::access::redact::plain(value));
    if plain.len() >= 4 {
        forms.push(plain);
    }
    if value.len() > MOST_ENCODED {
        return forms;
    }
    let bytes = value.as_bytes();
    let mut hex = Zeroizing::new(String::with_capacity(bytes.len() * 2));
    for b in bytes {
        let _ = write!(hex, "{b:02x}");
    }
    // Encoders wrap long output in lines (xxd -p at 60): each line is looked for too.
    forms.extend(lines_of(&hex, &[60]));
    forms.push(hex);
    // Percent-encoded as RFC 3986 asks, and as common encoders leave more or less as it is: Python's quote
    // (/), JavaScript's encodeURIComponent (!'()*) and encodeURI, and forms, which write a space as +
    // (PHP's urlencode writes ~ out; Java's URLEncoder and URLSearchParams leave * and write ~ out).
    for (keep, plus) in [
        (&b"-._~"[..], false),
        (b"-._~/", false),
        (b"-._~!'()*", false),
        (b"-._~;,/?:@&=+$#!'()*", false),
        (b"-._~", true),
        (b"-._", true),
        (b"-._*", true),
    ] {
        forms.push(percent(bytes, keep, plus));
    }
    // Written into room enough for the longest it can be, so it is never moved, leaving a copy behind.
    let mut json = Zeroizing::new(Vec::with_capacity(value.len().saturating_mul(6).saturating_add(2)));
    if serde_json::to_writer(&mut *json, value).is_ok()
        && let Some(inner) =
            json.get(1..json.len().saturating_sub(1)).and_then(|j| std::str::from_utf8(j).ok())
    {
        // Other encoders escape more: every character beyond ASCII (Python), & < > (Go), / as \/ (PHP).
        let ascii = unicode_escaped(inner, |c| !c.is_ascii());
        let go = unicode_escaped(inner, |c| matches!(c, '<' | '>' | '&'));
        let inner = Zeroizing::new(inner.to_string());
        for plain in [&inner, &ascii] {
            if plain.contains('/') {
                let mut slashed = Zeroizing::new(String::with_capacity(plain.len().saturating_mul(2)));
                for c in plain.chars() {
                    if c == '/' {
                        slashed.push('\\');
                    }
                    slashed.push(c);
                }
                forms.push(slashed);
            }
        }
        forms.extend([inner, ascii, go]);
    }
    // Base64 of the value wherever it starts in what is encoded: only the part that doesn't depend on what is
    // around it.
    for (lead, skip) in [(0usize, 0usize), (1, 2), (2, 3)] {
        let mut data = Zeroizing::new(vec![0u8; lead]);
        data.extend_from_slice(bytes);
        let whole = data.len() / 3 * 4;
        for engine in [
            base64::engine::general_purpose::STANDARD_NO_PAD,
            base64::engine::general_purpose::URL_SAFE_NO_PAD,
        ] {
            let encoded = Zeroizing::new(engine.encode(&*data));
            if let Some(part) = encoded.get(skip..whole).filter(|p| p.len() >= 8) {
                forms.push(Zeroizing::new(part.to_string()));
            }
        }
    }
    // Wrapped in lines when long: base64 and Python's encodebytes at 76, openssl base64 at 64.
    let padded = Zeroizing::new(base64::engine::general_purpose::STANDARD.encode(bytes));
    forms.extend(lines_of(&padded, &[64, 76]));
    forms
}

/// The lines an encoder that wraps its output at each of `widths` would write, when there would be more than
/// one; not the shortest ones, which would hide too much of other text.
fn lines_of(encoded: &str, widths: &[usize]) -> Vec<Zeroizing<String>> {
    let mut lines = Vec::new();
    for &width in widths.iter().filter(|w| **w > 0 && encoded.len() > **w) {
        let parts = encoded.as_bytes().chunks(width).filter_map(|c| std::str::from_utf8(c).ok());
        lines.extend(parts.filter(|p| p.len() >= 8).map(|p| Zeroizing::new(p.to_string())));
    }
    lines
}

/// Percent-encoded, leaving ASCII letters, digits and `keep` as they are; a space as + when `plus`.
fn percent(bytes: &[u8], keep: &[u8], plus: bool) -> Zeroizing<String> {
    use std::fmt::Write as _;
    // Room enough for the longest it can be, so it is never moved, leaving a copy behind.
    let mut out = Zeroizing::new(String::with_capacity(bytes.len().saturating_mul(3)));
    for b in bytes {
        if b.is_ascii_alphanumeric() || keep.contains(b) {
            out.push(char::from(*b));
        } else if plus && *b == b' ' {
            out.push('+');
        } else {
            let _ = write!(out, "%{b:02x}");
        }
    }
    out
}

/// `text` with the characters `pick` picks written as JSON's \uXXXX (a pair of them beyond the first plane).
fn unicode_escaped(text: &str, pick: impl Fn(char) -> bool) -> Zeroizing<String> {
    use std::fmt::Write as _;
    let mut out = Zeroizing::new(String::with_capacity(text.len().saturating_mul(6)));
    for c in text.chars() {
        if pick(c) {
            for unit in c.encode_utf16(&mut [0u16; 2]).iter() {
                let _ = write!(out, "\\u{unit:04x}");
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Hide every place a secret shows, in any mix of upper and lower case (base64 too: a few more letters hidden
/// cost nothing).
/// `hay` is `out` folded to lower case, and `needle` is folded already. True when something was hidden.
fn hide(out: &mut String, hay: &str, needle: &str) -> bool {
    // Upper and lower case keep their places in ASCII, so what is found in the folded copy is at the same place.
    if needle.is_empty() {
        return false;
    }
    let found = hay.matches(needle).count();
    if found == 0 {
        return false;
    }
    // Sized for what it becomes, so it is never moved, leaving a copy behind.
    let size = out.len().saturating_sub(found.saturating_mul(needle.len()));
    let mut result = String::with_capacity(size.saturating_add(found.saturating_mul(HIDDEN.len())));
    let mut from = 0;
    while let Some(at) = hay.get(from..).and_then(|h| h.find(needle)) {
        let start = from + at;
        result.push_str(out.get(from..start).unwrap_or(""));
        result.push_str(HIDDEN);
        from = start + needle.len();
    }
    result.push_str(out.get(from..).unwrap_or(""));
    // What showed it is wiped as it goes.
    drop(Zeroizing::new(std::mem::replace(out, result)));
    true
}
