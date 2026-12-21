// SPDX-License-Identifier: GPL-3.0-only
//! Bitwarden, in the cloud or on a server of one's own, through its command-line program `bw`. Only read
//! from. What `bw` needs to sign in goes to it through its environment, never its arguments, and the key
//! that opens the vault stays in memory.

use super::external::{Cli, Trouble, bad, item_id, read_only, text};
use super::runner::{CommandRunner, Output};
use super::vault::KeychainVault;
use super::{ProviderStatus, SecretName, SecretProvider, https_address, json};
use crate::secret::{Secret, SecretRef};
use crate::{Error, Result};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Why something asked of Bitwarden was given up: the app locked, or the account was connected again or
/// forgotten, while it ran.
const MEANWHILE: &str = "Shellglow was locked, or the Bitwarden account changed, meanwhile";

const BW: Cli = Cli {
    name: "Bitwarden",
    program: "bw",
    mfa: &["two-step", "two step", "two-factor", "2fa"],
    refused: &["invalid master password", "client_id or client_secret", "invalid_client", "incorrect"],
    // What Node, which `bw` runs on, says of a certificate it doesn't trust.
    untrusted: &["self signed", "self-signed", "unable to verify", "local issuer", "unable to get issuer"],
    unreachable: &[
        "fetch failed",
        "enotfound",
        "econnrefused",
        "etimedout",
        "getaddrinfo",
        "socket hang up",
        "certificate",
    ],
    signed_out: &["vault is locked", "master password", "not logged"],
};

const CLIENT_ID: &str = "bitwarden/client-id";
const CLIENT_SECRET: &str = "bitwarden/client-secret";
const PASSWORD: &str = "bitwarden/password";
/// The server the account was connected on: `bw` keeps the person's own settings, which they may change.
const SERVER: &str = "bitwarden/server";
/// Who `bw` was signed in as there: someone else may sign it in to the same server.
const USER: &str = "bitwarden/user";

/// What `bw status` says.
struct Seen {
    state: BitwardenState,
    server: String,
    /// Empty when nobody is signed in.
    user: String,
}

/// Where an account was connected: the server, and who `bw` was signed in as there.
struct Pin {
    server: Secret,
    user: Secret,
}

impl Pin {
    /// `bw` is where this account was: on its server, and signed in as it or not at all.
    fn fits(&self, seen: &Seen) -> bool {
        seen.server == self.server.expose()
            && (seen.state == BitwardenState::SignedOut || seen.user == self.user.expose())
    }
}

/// A server's address as `bw` is compared with it: its scheme and host in small letters, the rest (a
/// server's path may tell capitals apart) as it is.
pub(super) fn pointed(server: &str) -> String {
    let server = server.trim_end_matches('/');
    let (scheme, rest) = server.split_once("://").unwrap_or(("", server));
    let (host, path) = rest.find('/').map_or((rest, ""), |at| rest.split_at(at));
    let scheme =
        if scheme.is_empty() { String::new() } else { format!("{}://", scheme.to_ascii_lowercase()) };
    format!("{scheme}{}{path}", host.to_ascii_lowercase())
}

/// Never ask at a keyboard that isn't there.
const QUIET: &str = "--nointeraction";
/// Most addresses one item's list is read for: Bitwarden shows a handful.
const MOST_URIS: usize = 32;

/// What `bw` needs to sign in and open the vault: the account's own API key (from the web vault, under
/// Account settings, Security, Keys) and the master password.
pub struct BitwardenAccount {
    pub client_id: Secret,
    pub client_secret: Secret,
    pub password: Secret,
}

/// What `bw status` says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BitwardenState {
    /// Nobody is signed in (`unauthenticated`).
    SignedOut,
    Locked,
    Unlocked,
}

/// Why a step didn't work.
enum Stop {
    /// No account was given yet.
    NotConnected,
    /// The program said no, in one of the ways that can be told apart.
    Trouble(Trouble),
    Error(Error),
}

impl From<Error> for Stop {
    fn from(e: Error) -> Self {
        Self::Error(e)
    }
}

pub struct Bitwarden {
    runner: Arc<dyn CommandRunner>,
    /// Where the account is kept, to open the vault again after a restart.
    vault: Option<Arc<KeychainVault>>,
    /// The key of the open vault. Never kept anywhere else.
    session: Mutex<Option<Secret>>,
    /// Goes up each time the key is wiped, so a key that `bw` hands over afterwards isn't kept.
    wiped: AtomicU64,
    /// Held while signing in and opening the vault, and while connecting: `bw` keeps one account, which a
    /// connect changes, so nothing signs in with the one before meanwhile.
    busy: Mutex<()>,
    /// Held while `bw` runs: it keeps everything in one file, which two of it at once could spoil.
    calls: Mutex<()>,
    /// Told to `bw` each time, for the certificates this computer trusts.
    trust: Vec<(&'static str, Secret)>,
}

/// Node, which `bw` runs on, trusts only the certificates it was built with. Told to trust this computer's
/// too (where its version can), a server with a certificate of its own that the computer trusts is reached.
/// What the person set themselves is left as it is.
fn node_trust() -> Vec<(&'static str, Secret)> {
    let mut env = Vec::new();
    if std::env::var_os("NODE_USE_SYSTEM_CA").is_none() {
        env.push(("NODE_USE_SYSTEM_CA", Secret::new("1")));
    }
    #[cfg(target_os = "linux")]
    if std::env::var_os("NODE_EXTRA_CA_CERTS").is_none()
        && let Some(bundle) = ca_bundle(on_this_computer)
    {
        env.push(("NODE_EXTRA_CA_CERTS", Secret::new(bundle)));
    }
    env
}

/// Whether a file is there on the computer `bw` runs on. In a Flatpak, looked for in the computer's `/etc` as the
/// sandbox sees it, where a link is the computer's to follow; elsewhere on the computer can't be seen.
#[cfg(target_os = "linux")]
fn on_this_computer(p: &str) -> bool {
    let path = std::path::Path::new(p);
    if !shellglow_osbind::host::sandboxed() {
        return path.is_file();
    }
    path.starts_with("/etc") && std::fs::symlink_metadata(shellglow_osbind::host::system_file(path)).is_ok()
}

/// Where the distribution keeps the certificates it trusts, in one file.
#[cfg(any(target_os = "linux", test))]
pub(super) fn ca_bundle(exists: impl Fn(&str) -> bool) -> Option<&'static str> {
    [
        // Debian, Ubuntu, Arch.
        "/etc/ssl/certs/ca-certificates.crt",
        // Fedora, RHEL.
        "/etc/pki/tls/certs/ca-bundle.crt",
        // openSUSE.
        "/var/lib/ca-certificates/ca-bundle.pem",
        "/etc/ssl/cert.pem",
    ]
    .into_iter()
    .find(|p| exists(p))
}

impl Bitwarden {
    pub fn new(runner: Arc<dyn CommandRunner>) -> Self {
        Self {
            runner,
            vault: None,
            session: Mutex::default(),
            wiped: AtomicU64::new(0),
            busy: Mutex::new(()),
            calls: Mutex::new(()),
            trust: node_trust(),
        }
    }

    /// Run `bw` once, after any other run of it has ended; stopped as soon as `stop` says so.
    fn call(
        &self,
        args: &[&str],
        env: &[(&str, &Secret)],
        stop: &dyn Fn() -> bool,
    ) -> Result<std::result::Result<Output, Trouble>> {
        let mut all: Vec<(&str, &Secret)> = env.to_vec();
        all.extend(self.trust.iter().map(|(name, value)| (*name, value)));
        // Waiting for the run before to end can be stopped too.
        let _one = loop {
            match self.calls.try_lock() {
                Ok(one) => break one,
                Err(std::sync::TryLockError::Poisoned(one)) => break one.into_inner(),
                Err(std::sync::TryLockError::WouldBlock) if stop() => return Err(Error::Cancelled),
                Err(std::sync::TryLockError::WouldBlock) => {
                    std::thread::sleep(std::time::Duration::from_millis(10))
                }
            }
        };
        BW.attempt_until(&*self.runner, args, &all, stop)
    }

    /// The server the account kept was connected on, to show where it is.
    pub fn server(&self) -> Option<String> {
        let vault = self.vault.as_ref()?;
        vault.own(CLIENT_ID).ok().flatten()?;
        vault.own(SERVER).ok().flatten().map(|s| s.expose().to_string())
    }

    /// Keep the account in the built-in vault.
    #[must_use]
    pub fn keeping(mut self, vault: Arc<KeychainVault>) -> Self {
        self.vault = Some(vault);
        self
    }

    /// The id and field of `bw://item-id/field`. Without a field, the password. A field is `password`,
    /// `username`, `totp` (the code of the moment) or the name of one of the item's own fields.
    pub fn parse(reference: &str) -> Result<(&str, &str)> {
        let rest = reference.strip_prefix("bw://").unwrap_or("");
        let (id, field) = rest.split_once('/').unwrap_or((rest, "password"));
        let field_ok = !field.is_empty()
            && field.len() <= 256
            && field.trim() == field
            && !field.chars().any(char::is_control);
        (item_id(id) && field_ok).then_some((id, field)).ok_or_else(|| bad("Bitwarden"))
    }

    /// One field of an item as `bw get item` prints it. Only what is asked for is copied.
    pub fn pick(item: &[u8], field: &str) -> Option<Secret> {
        let found = match field {
            "password" | "username" => json::field(json::field(item, "login")?, field)?,
            name => {
                let named = |f: &&[u8]| {
                    json::field(f, "name").and_then(json::string).is_some_and(|n| n.expose() == name)
                };
                let own = json::items(json::field(item, "fields")?)?;
                json::field(own.into_iter().find(named)?, "value")?
            }
        };
        json::string(found).filter(|s| !s.is_empty())
    }

    /// What `bw status` printed.
    pub fn state_of(status: &[u8]) -> Option<BitwardenState> {
        let state = json::field(status, "status").and_then(json::string)?;
        match state.expose() {
            "unauthenticated" => Some(BitwardenState::SignedOut),
            "locked" => Some(BitwardenState::Locked),
            "unlocked" => Some(BitwardenState::Unlocked),
            _ => None,
        }
    }

    fn held(&self) -> MutexGuard<'_, Option<Secret>> {
        self.session.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// How many times the key was wiped so far.
    fn round(&self) -> u64 {
        self.wiped.load(Ordering::Acquire)
    }

    /// Hold the key of the open vault, unless it was wiped since `round`: the app locked meanwhile.
    fn keep(&self, round: u64, session: &Secret) -> bool {
        let mut held = self.held();
        let fresh = self.round() == round;
        if fresh {
            *held = Some(session.clone());
        }
        fresh
    }

    /// Let go of a key that no longer works, unless another took its place meanwhile. Not a lock: a vault
    /// being opened meanwhile keeps the key it gets.
    fn let_go_of(&self, stale: &Secret) {
        let mut held = self.held();
        if held.as_ref().is_some_and(|h| h.expose() == stale.expose()) {
            held.take();
        }
    }

    /// Whether the key of an open vault is held.
    #[cfg(test)]
    pub(super) fn holds_key(&self) -> bool {
        self.held().is_some()
    }

    /// A step that is stopped as soon as `stop` says so: one that waits on the network can take long.
    fn step_until(
        &self,
        args: &[&str],
        env: &[(&str, &Secret)],
        stop: &dyn Fn() -> bool,
    ) -> std::result::Result<Output, Stop> {
        self.call(args, env, stop)?.map_err(Stop::Trouble)
    }

    fn state(&self, session: Option<&Secret>) -> std::result::Result<BitwardenState, Stop> {
        self.seen(session, &|| false).map(|seen| seen.state)
    }

    /// The state, the server `bw` is pointed at, and who it is signed in as there.
    fn seen(&self, session: Option<&Secret>, stop: &dyn Fn() -> bool) -> std::result::Result<Seen, Stop> {
        let env: Vec<(&str, &Secret)> = session.iter().map(|s| ("BW_SESSION", *s)).collect();
        let out = self.step_until(&["status", QUIET], &env, stop)?;
        let state = Self::state_of(&out.stdout)
            .ok_or_else(|| Stop::Error(Error::Protocol("Bitwarden's answer can't be read".into())))?;
        let user = json::field(&out.stdout, "userId").and_then(json::string);
        Ok(Seen {
            state,
            server: Self::server_of(&out.stdout),
            user: user.as_ref().map_or_else(String::new, |u| u.expose().to_string()),
        })
    }

    /// The server `bw status` says it is pointed at: Bitwarden's US cloud when it names none.
    pub fn server_of(status: &[u8]) -> String {
        let named = json::field(status, "serverUrl").and_then(json::string);
        pointed(named.as_ref().map_or("https://vault.bitwarden.com", |s| s.expose()))
    }

    /// The account kept, and where it was connected: none for one an earlier build kept.
    fn account(&self) -> Result<Option<(BitwardenAccount, Option<Pin>)>> {
        let Some(vault) = &self.vault else { return Ok(None) };
        let (Some(client_id), Some(client_secret), Some(password)) =
            (vault.own(CLIENT_ID)?, vault.own(CLIENT_SECRET)?, vault.own(PASSWORD)?)
        else {
            return Ok(None);
        };
        let pin = match (vault.own(SERVER)?, vault.own(USER)?) {
            (Some(server), Some(user)) => Some(Pin { server, user }),
            _ => None,
        };
        Ok(Some((BitwardenAccount { client_id, client_secret, password }, pin)))
    }

    /// Whether anything of an account is kept.
    pub fn kept(&self) -> bool {
        self.vault.as_ref().is_some_and(|v| {
            [CLIENT_ID, CLIENT_SECRET, PASSWORD, SERVER, USER]
                .iter()
                .any(|n| v.own(n).is_ok_and(|x| x.is_some()))
        })
    }

    fn sign_in(&self, a: &BitwardenAccount, stop: &dyn Fn() -> bool) -> std::result::Result<(), Stop> {
        let env = [("BW_CLIENTID", &a.client_id), ("BW_CLIENTSECRET", &a.client_secret)];
        self.step_until(&["login", "--apikey", QUIET], &env, stop).map(|_| ())
    }

    /// Open the vault with the master password. The key that comes back is for the caller to hold.
    fn unlock(&self, a: &BitwardenAccount, stop: &dyn Fn() -> bool) -> std::result::Result<Secret, Stop> {
        let args = ["unlock", "--passwordenv", "BW_PASSWORD", "--raw", QUIET];
        let out = self.step_until(&args, &[("BW_PASSWORD", &a.password)], stop)?;
        text(&out.stdout)
            .map_err(|_| Stop::Error(Error::Protocol("Bitwarden gave no key for the vault".into())))
    }

    /// The key of the open vault, signing in and opening it first when that is needed. It is held in
    /// memory only, and not at all when the app locked while `bw` was opening the vault.
    fn session(&self) -> std::result::Result<Secret, Stop> {
        let round = self.round();
        if let Some(s) = self.held().clone() {
            return Ok(s);
        }
        let _one = self.busy.lock().unwrap_or_else(PoisonError::into_inner);
        // Opened meanwhile, by a connect or by whoever went first.
        if let Some(s) = self.held().clone() {
            return Ok(s);
        }
        let Some((a, server)) = self.account()? else {
            return Err(Stop::NotConnected);
        };
        // Kept by an earlier build, which didn't keep where: connected again once, since nothing says whose
        // sign-in `bw` holds now.
        let Some(pin) = server else {
            return Err(Stop::NotConnected);
        };
        // The app locking meanwhile stops what `bw` is doing: what it gave wouldn't be kept anyway.
        let locked = || self.round() != round;
        let said = |stop: Stop| match stop {
            Stop::Error(Error::Cancelled) if locked() => Error::Denied(MEANWHILE.into()).into(),
            other => other,
        };
        let seen = self.seen(None, &locked).map_err(said)?;
        // Pointed at another server since, or signed in there as someone else (the person's own use of `bw`):
        // nothing of this account goes there, not even its master password to open the vault.
        if !pin.fits(&seen) {
            return Err(Stop::NotConnected);
        }
        let signed_out = seen.state == BitwardenState::SignedOut;
        if signed_out {
            // Pointed at its server again, which also undoes any other address set for signing in there
            // since (`bw status` doesn't show those): the API key goes to that server only.
            self.step_until(&["config", "server", pin.server.expose(), QUIET], &[], &locked).map_err(said)?;
            self.sign_in(&a, &locked).map_err(said)?;
        }
        let session = self.unlock(&a, &locked).map_err(said)?;
        // `bw` reads from its own copy of the vault, which only signing in brings up to date by itself.
        if !signed_out {
            self.sync(&session, &locked);
        }
        if !self.keep(round, &session) {
            return Err(Error::Denied(MEANWHILE.into()).into());
        }
        Ok(session)
    }

    /// Fetch what changed on the server. Without it (no network, say) the copy on this computer still does.
    fn sync(&self, session: &Secret, stop: &dyn Fn() -> bool) {
        let _ = self.call(&["sync", QUIET], &[("BW_SESSION", session)], stop);
    }

    /// Run something that needs the vault open. When the key held for it no longer counts (the person
    /// locked or signed out with `bw` itself), the vault is opened again, once.
    fn with_vault(&self, args: &[&str]) -> std::result::Result<Output, Stop> {
        let round = self.round();
        // Stopped, while it runs or waits its turn, when the app locks: its answer isn't wanted then.
        let locked = || self.round() != round;
        let said = |e: Error| match e {
            Error::Cancelled if locked() => Error::Denied(MEANWHILE.into()),
            other => other,
        };
        let old = self.held().is_some();
        let session = self.session()?;
        match self.call(args, &[("BW_SESSION", &session)], &locked).map_err(said)? {
            Ok(out) => Ok(out),
            Err(Trouble::SignedOut) if old => {
                self.let_go_of(&session);
                let session = self.session()?;
                // Stopped when the app locks, as the first try was.
                self.call(args, &[("BW_SESSION", &session)], &locked).map_err(said)?.map_err(Stop::Trouble)
            }
            // It may have been made since the copy on this computer was fetched.
            Err(Trouble::NotThere) => {
                // Stopped when the app locks, as opening the vault is.
                self.sync(&session, &locked);
                self.call(args, &[("BW_SESSION", &session)], &locked).map_err(said)?.map_err(Stop::Trouble)
            }
            Err(t) => Err(Stop::Trouble(t)),
        }
    }

    fn ask(&self, args: &[&str]) -> Result<Output> {
        self.with_vault(args).map_err(|stop| match stop {
            Stop::Error(e) => e,
            Stop::NotConnected => Error::Auth("Bitwarden isn't connected yet".into()),
            Stop::Trouble(t) => BW.error(t),
        })
    }

    /// The same, as a state to show.
    fn status_of(stop: Stop) -> ProviderStatus {
        match stop {
            Stop::NotConnected => ProviderStatus::NotConnected,
            Stop::Trouble(t) => BW.status_of(t),
            Stop::Error(_) => BW.status_of(Trouble::Unknown),
        }
    }

    /// Point `bw` at a server, sign in with the account's API key and open the vault with the master
    /// password. `Ready` means it is connected and the account is kept; anything else says why not, and
    /// nothing is kept. `cancelled` is asked between the steps.
    pub fn connect(
        &self,
        server: &str,
        account: &BitwardenAccount,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<ProviderStatus> {
        let Some(vault) = &self.vault else {
            return Err(Error::Unsupported("keeping a Bitwarden account".into()));
        };
        let server = https_address(server)?;
        let given = |s: &Secret| !s.is_empty() && s.expose().trim() == s.expose();
        if !given(&account.client_id) || !given(&account.client_secret) || account.password.is_empty() {
            return Err(Error::Invalid("the API key's two parts and the master password are needed".into()));
        }
        // The account before is on its way out: a read opening its vault stops now rather than be waited for.
        self.lock();
        let _one = self.busy.lock().unwrap_or_else(PoisonError::into_inner);
        // Taken back, or the app locked, while waiting for its turn: nothing was done (but let go of the key
        // of the open vault, which is opened again when next needed), so nothing is undone.
        if cancelled() {
            return Err(Error::Cancelled);
        }
        // The account before goes first: one that doesn't finish leaves none behind, even when the app locks
        // halfway and nothing could be forgotten then.
        self.forget_kept()?;
        let round = self.round();
        let signing = std::cell::Cell::new(false);
        match self.connect_steps(&server, account, cancelled, &signing) {
            // Asked last, with nothing kept yet: once past here, the account is kept.
            Ok(_) if cancelled() => {
                self.undo(signing.get());
                Err(Error::Cancelled)
            }
            Ok((session, seen)) => {
                // In one write: a lock halfway leaves all of it or none. Where, as `bw` itself says it, to be
                // compared in the same words.
                let at = Secret::new(seen.server);
                let user = Secret::new(seen.user);
                let kept = vault.keep_own_all(&[
                    (CLIENT_ID, Some(&account.client_id)),
                    (CLIENT_SECRET, Some(&account.client_secret)),
                    (PASSWORD, Some(&account.password)),
                    (SERVER, Some(&at)),
                    (USER, Some(&user)),
                ]);
                if let Err(e) = kept {
                    self.undo(signing.get());
                    return Err(e);
                }
                // Locked meanwhile: connected all the same, and the vault is opened again when next used.
                self.keep(round, &session);
                Ok(ProviderStatus::Ready)
            }
            // Nothing ran, so there is nothing to take back.
            Err(Stop::Trouble(Trouble::NotInstalled)) => Ok(ProviderStatus::NotInstalled),
            // Stopped halfway: `bw` may be signed out, or pointed at another server, so what was kept before
            // no longer fits it.
            Err(Stop::Error(e)) => {
                self.undo(signing.get());
                Err(e)
            }
            Err(stop) => {
                self.undo(signing.get());
                Ok(Self::status_of(stop))
            }
        }
    }

    fn connect_steps(
        &self,
        server: &str,
        account: &BitwardenAccount,
        cancelled: &dyn Fn() -> bool,
        signing: &std::cell::Cell<bool>,
    ) -> std::result::Result<(Secret, Seen), Stop> {
        // The server can only be changed while nobody is signed in.
        if self.state(None)? != BitwardenState::SignedOut {
            self.step_until(&["logout", QUIET], &[], cancelled)?;
        }
        self.step_until(&["config", "server", server, QUIET], &[], cancelled)?;
        if cancelled() {
            return Err(Error::Cancelled.into());
        }
        signing.set(true);
        self.sign_in(account, cancelled)?;
        if cancelled() {
            return Err(Error::Cancelled.into());
        }
        let session = self.unlock(account, cancelled)?;
        let seen = self.seen(Some(&session), cancelled)?;
        if seen.state != BitwardenState::Unlocked {
            return Err(Stop::Trouble(Trouble::SignedOut));
        }
        if cancelled() {
            return Err(Error::Cancelled.into());
        }
        Ok((session, seen))
    }

    /// Sign `bw` out and forget everything, after a connection that didn't finish.
    /// `signed_in`: it got as far as signing in. Before that, `bw` is as it was, or already signed out.
    fn undo(&self, signed_in: bool) {
        let _ = self.forget_kept();
        if signed_in {
            let _ = self.call(&["logout", QUIET], &[], &|| false);
        }
    }

    /// Forget the account that was connected and the key of the open vault, and sign `bw` out of it; not
    /// out of the person's own sign-in on another server.
    pub fn forget(&self) -> Result<()> {
        // A read opening the vault stops now rather than be waited for.
        self.lock();
        let _one = self.busy.lock().unwrap_or_else(PoisonError::into_inner);
        let account = self.account();
        let done = self.forget_kept();
        // Only out of this account, where it was: not out of the person's own sign-in, nor out of one whose
        // place isn't known.
        if let Ok(Some((_, Some(pin)))) = account
            && self
                .seen(None, &|| false)
                .is_ok_and(|seen| seen.state != BitwardenState::SignedOut && pin.fits(&seen))
        {
            let _ = self.call(&["logout", QUIET], &[], &|| false);
        }
        done
    }

    /// Forget what was kept to sign in, and the key of the open vault.
    fn forget_kept(&self) -> Result<()> {
        self.lock();
        let Some(vault) = &self.vault else { return Ok(()) };
        vault.keep_own_all(&[
            (CLIENT_ID, None),
            (CLIENT_SECRET, None),
            (PASSWORD, None),
            (SERVER, None),
            (USER, None),
        ])
    }

    /// The items whose name, user name or address holds some text; all of them when it is empty. Names
    /// only, for picking one.
    pub fn search(&self, words: &str) -> Result<Vec<SecretName>> {
        let words = words.trim();
        if words.len() > 256 || words.starts_with('-') || words.chars().any(char::is_control) {
            return Err(Error::Invalid("that can't be searched for".into()));
        }
        let mut args = vec!["list", "items"];
        if !words.is_empty() {
            args.extend(["--search", words]);
        }
        args.push(QUIET);
        let out = self.ask(&args)?;
        let rows = json::items(&out.stdout)
            .ok_or_else(|| Error::Protocol("Bitwarden's list can't be read".into()))?;
        Ok(rows
            .into_iter()
            .filter_map(|row| {
                // Only what one signs in with: notes, cards and identities have no password.
                let login = json::field(row, "login").filter(|l| l.first() == Some(&b'{'))?;
                let id = json::field(row, "id").and_then(json::string)?;
                let reference = format!("bw://{}/password", id.expose());
                Self::parse(&reference).ok()?;
                let label = json::field(row, "name").and_then(json::string)?.expose().to_string();
                let mut name = SecretName::new(SecretRef::Bitwarden(reference), label);
                // In the same list, at no extra cost: who it signs in as, and where (ADR 0025).
                let text = |v: Option<&[u8]>| v.and_then(json::string).map(|s| s.expose().to_string());
                name.username = text(json::field(login, "username")).filter(|u| !u.is_empty());
                let uris = json::field(login, "uris").and_then(|u| json::items_at_most(u, MOST_URIS));
                name.addresses = uris
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(|u| text(json::field(u, "uri")))
                    .filter(|u| !u.trim().is_empty())
                    .collect();
                Some(name)
            })
            .collect())
    }
}

impl SecretProvider for Bitwarden {
    fn id(&self) -> &'static str {
        "bitwarden"
    }
    fn get(&self, reference: &SecretRef) -> Result<Secret> {
        let SecretRef::Bitwarden(r) = reference else { return Err(bad("Bitwarden")) };
        let (id, field) = Self::parse(r)?;
        if field == "totp" {
            // The code of this moment, worked out by the program itself.
            return text(&self.ask(&["get", "totp", id, QUIET])?.stdout);
        }
        let out = self.ask(&["get", "item", id, QUIET])?;
        Self::pick(&out.stdout, field)
            .ok_or_else(|| Error::NotFound("Bitwarden doesn't have that secret".into()))
    }
    fn put(&self, _: &SecretRef, _: &Secret) -> Result<()> {
        read_only("Bitwarden")
    }
    fn delete(&self, _: &SecretRef) -> Result<()> {
        read_only("Bitwarden")
    }
    fn list(&self) -> Result<Vec<SecretName>> {
        self.search("")
    }
    fn status(&self) -> ProviderStatus {
        let open = || -> std::result::Result<(), Stop> {
            // A key held from before is checked, not trusted.
            let held = self.held().clone();
            if let Some(s) = held {
                if self.state(Some(&s))? == BitwardenState::Unlocked {
                    return Ok(());
                }
                self.let_go_of(&s);
            }
            let session = self.session()?;
            match self.state(Some(&session))? {
                BitwardenState::Unlocked => Ok(()),
                _ => Err(Stop::Trouble(Trouble::SignedOut)),
            }
        };
        match open() {
            Ok(()) => ProviderStatus::Ready,
            // Without an account, still say when the program itself is missing.
            Err(Stop::NotConnected) => match self.state(None) {
                Err(Stop::Trouble(Trouble::NotInstalled)) => ProviderStatus::NotInstalled,
                _ => ProviderStatus::NotConnected,
            },
            Err(stop) => Self::status_of(stop),
        }
    }
    fn lock(&self) {
        let mut held = self.held();
        self.wiped.fetch_add(1, Ordering::AcqRel);
        // Dropping it wipes it.
        held.take();
    }
}
