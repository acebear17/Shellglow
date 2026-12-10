// SPDX-License-Identifier: GPL-3.0-only
//! Password managers, reached through their own command-line programs. They are only read from.
//! Passbolt is spoken to directly instead: see `passbolt`.

use super::runner::{CommandRunner, Output};
use super::{ProviderStatus, SecretName, SecretProvider, json};
use crate::secret::{Secret, SecretRef};
use crate::{Error, Result};
use std::sync::Arc;
use zeroize::Zeroizing;

/// One part of a reference: nothing a program could take for an option, a path or a second argument.
pub(super) fn safe_part(s: &str, extra: &str) -> bool {
    !s.is_empty()
        && s.len() <= 256
        && s.trim() == s
        && !matches!(s, "." | "..")
        && !s.starts_with('-')
        && s.chars().all(|c| c.is_alphanumeric() || "-_. ".contains(c) || extra.contains(c))
}

/// The id most managers give an item: 36 characters, digits and a to f in five groups.
pub(super) fn item_id(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

pub(super) fn bad(what: &str) -> Error {
    Error::Invalid(format!("that isn't a valid {what} reference"))
}

/// Turn bytes into a secret without leaving copies. One line ending at the end is not part of it.
pub(super) fn text(bytes: &[u8]) -> Result<Secret> {
    let s = std::str::from_utf8(bytes).map_err(|_| Error::Protocol("the answer isn't text".into()))?;
    let s = s.strip_suffix('\n').map_or(s, |s| s.strip_suffix('\r').unwrap_or(s));
    if s.is_empty() {
        return Err(Error::NotFound("that secret is empty".into()));
    }
    Ok(Secret::new(s))
}

/// The address of a manager's server, which must be an encrypted one. Without the `/` at its end.
pub fn https_address(address: &str) -> Result<String> {
    let address = address.trim().trim_end_matches('/');
    let rest = address.strip_prefix("https://").unwrap_or("");
    let plain = |c: char| c.is_ascii_alphanumeric() || "-._~:/[]%".contains(c);
    let ok = rest.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '[')
        && address.len() <= 2048
        && rest.chars().all(plain);
    ok.then(|| address.to_string())
        .ok_or_else(|| Error::Invalid("the address has to start with https:// and be a plain address".into()))
}

/// Most addresses one item's list is read for: 1Password shows a handful.
const MOST_URLS: usize = 32;
const KEY_BEGINS: &str = "-----BEGIN PGP PRIVATE KEY BLOCK-----";
const KEY_ENDS: &str = "-----END PGP PRIVATE KEY BLOCK-----";

/// The private key inside the text of a file such as Passbolt's recovery kit, without what is around it.
pub fn key_block(file: &Secret) -> Result<Secret> {
    block(file.expose()).map(Secret::new).ok_or_else(no_key)
}

fn block(all: &str) -> Option<&str> {
    let rest = all.get(all.find(KEY_BEGINS)?..)?;
    rest.get(..rest.find(KEY_ENDS)? + KEY_ENDS.len())
}

/// A file that holds no private key (a public key, an account kit, something else).
pub const NO_KEY: &str = "that file doesn't hold a private key";

fn no_key() -> Error {
    Error::Invalid(NO_KEY.into())
}

/// The private key in a file, read into memory that is wiped.
pub fn key_file(path: &std::path::Path) -> Result<Secret> {
    use std::io::Read;
    const MOST: u64 = 256 * 1024;
    // Only an ordinary file: a folder isn't one, and opening a pipe (on Linux) would wait for ever. Asked before
    // opening, and of what was opened, which on Linux never waits on a pipe put there in between.
    if !std::fs::metadata(path)?.is_file() {
        return Err(no_key());
    }
    let mut open = std::fs::OpenOptions::new();
    open.read(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut open, libc::O_NONBLOCK);
    let mut file = open.open(path)?;
    let meta = file.metadata()?;
    let len = meta.len();
    if !meta.is_file() || len > MOST {
        return Err(no_key());
    }
    // Room for all of it at once, so no half-filled copy is left behind while it grows.
    let mut bytes = Zeroizing::new(Vec::with_capacity(usize::try_from(len).unwrap_or(0) + 1));
    file.by_ref().take(MOST).read_to_end(&mut bytes)?;
    std::str::from_utf8(&bytes).ok().and_then(block).map(Secret::new).ok_or_else(no_key)
}

const SIGN_IN: &[&str] = &[
    "sign in",
    "signed in",
    "signin",
    "log in",
    "login",
    "logged in",
    "session",
    "unauthor",
    "authenticat",
    "passphrase",
    "no accounts",
];
const NOT_THERE: &[&str] = &[
    "not found",
    "isn't an item",
    "no item",
    "isn't a vault",
    "doesn't exist",
    "does not exist",
    "could not find",
];

/// Why a manager's program gave no answer. Never its own words: they may hold secrets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Trouble {
    NotInstalled,
    Mfa,
    Refused,
    Unreachable,
    SignedOut,
    NotThere,
    Unknown,
    /// The person stopped it.
    Cancelled,
    /// The server's certificate isn't trusted by this computer.
    Untrusted,
}

/// A manager's command-line program, and the words that tell its troubles apart.
pub(super) struct Cli {
    pub name: &'static str,
    pub program: &'static str,
    /// It asks for a second step when signing in.
    pub mfa: &'static [&'static str],
    /// It didn't accept the key, passphrase or password.
    pub refused: &'static [&'static str],
    /// Its server's certificate isn't trusted: told apart before `unreachable`, which may name certificates
    /// in general.
    pub untrusted: &'static [&'static str],
    pub unreachable: &'static [&'static str],
    /// More ways it says nobody is signed in.
    pub signed_out: &'static [&'static str],
}

impl Cli {
    const fn plain(name: &'static str, program: &'static str) -> Self {
        Self { name, program, mfa: &[], refused: &[], untrusted: &[], unreachable: &[], signed_out: &[] }
    }

    /// Only the words for a manager reached without a program.
    pub(super) const fn words(name: &'static str) -> Self {
        Self::plain(name, "")
    }

    /// Run the program. What it printed when it failed is never repeated, only told apart.
    pub(super) fn attempt(
        &self,
        runner: &dyn CommandRunner,
        args: &[&str],
        env: &[(&str, &Secret)],
    ) -> Result<std::result::Result<Output, Trouble>> {
        self.attempt_until(runner, args, env, &|| false)
    }

    /// The same, with the program stopped as soon as `stop` says so.
    pub(super) fn attempt_until(
        &self,
        runner: &dyn CommandRunner,
        args: &[&str],
        env: &[(&str, &Secret)],
        stop: &dyn Fn() -> bool,
    ) -> Result<std::result::Result<Output, Trouble>> {
        let out = match runner.run_until(self.program, args, env, None, stop) {
            Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Err(Trouble::NotInstalled));
            }
            other => other?,
        };
        if out.success {
            return Ok(Ok(out));
        }
        // Compared in place, whatever the case, without a copy: what it printed may hold something secret. The
        // words looked for are plain ASCII, so the bytes are compared as they are.
        let said = &out.stderr;
        let has = |words: &[&str]| {
            words
                .iter()
                .any(|w| !w.is_empty() && said.windows(w.len()).any(|x| x.eq_ignore_ascii_case(w.as_bytes())))
        };
        Ok(Err(if has(self.mfa) {
            Trouble::Mfa
        } else if has(self.refused) {
            Trouble::Refused
        } else if has(self.untrusted) {
            Trouble::Untrusted
        } else if has(self.unreachable) {
            Trouble::Unreachable
        } else if has(SIGN_IN) || has(self.signed_out) {
            Trouble::SignedOut
        } else if has(NOT_THERE) {
            Trouble::NotThere
        } else {
            Trouble::Unknown
        }))
    }

    pub(super) fn error(&self, trouble: Trouble) -> Error {
        let name = self.name;
        match trouble {
            Trouble::NotInstalled => {
                Error::NotFound(format!("{name}'s command-line program ({}) isn't installed", self.program))
            }
            Trouble::Mfa => Error::Unsupported(format!(
                "{name} accounts that ask for a second step (MFA) when signing in"
            )),
            Trouble::Refused => {
                Error::Auth(format!("{name} didn't accept what it was given to sign in with"))
            }
            Trouble::Unreachable => Error::Connect(format!("{name}'s server couldn't be reached")),
            Trouble::SignedOut => Error::Auth(format!("{name} needs you to sign in")),
            Trouble::NotThere => Error::NotFound(format!("{name} doesn't have that secret")),
            Trouble::Unknown => Error::Protocol(format!("{name} couldn't give the secret")),
            Trouble::Cancelled => Error::Cancelled,
            Trouble::Untrusted => {
                Error::HostKey(format!("{name}'s server certificate isn't trusted by this computer"))
            }
        }
    }

    pub(super) fn status_of(&self, trouble: Trouble) -> ProviderStatus {
        match trouble {
            Trouble::NotInstalled => ProviderStatus::NotInstalled,
            Trouble::Mfa => ProviderStatus::Mfa,
            Trouble::Refused => ProviderStatus::Refused,
            Trouble::Unreachable => ProviderStatus::Unreachable,
            Trouble::Untrusted => ProviderStatus::Untrusted,
            _ => ProviderStatus::SignedOut(format!("Sign in to {} first, then try again.", self.name)),
        }
    }

    /// Run the program and explain what went wrong.
    pub(super) fn ask(
        &self,
        runner: &dyn CommandRunner,
        args: &[&str],
        env: &[(&str, &Secret)],
    ) -> Result<Output> {
        self.attempt(runner, args, env)?.map_err(|t| self.error(t))
    }

    pub(super) fn status(
        &self,
        runner: &dyn CommandRunner,
        args: &[&str],
        env: &[(&str, &Secret)],
    ) -> ProviderStatus {
        match self.attempt(runner, args, env) {
            Ok(Ok(_)) => ProviderStatus::Ready,
            Ok(Err(t)) => self.status_of(t),
            Err(_) => self.status_of(Trouble::Unknown),
        }
    }
}

pub(super) fn read_only<T>(name: &str) -> Result<T> {
    Err(Error::Unsupported(format!("change this secret in {name}")))
}

const OP: Cli = Cli::plain("1Password", "op");
const PASS: Cli = Cli::plain("Proton Pass", "pass-cli");

/// Whether a name is on an organisation's list (ADR 0006 P5): an empty list allows every name. Case doesn't
/// matter; 1Password and Proton Pass don't tell names apart by it either.
fn listed(list: &[String], names: &[&str]) -> bool {
    list.is_empty() || list.iter().any(|l| names.iter().any(|n| l.trim().eq_ignore_ascii_case(n)))
}

/// 1Password, through `op`.
pub struct OnePassword {
    runner: Arc<dyn CommandRunner>,
    /// The accounts and vaults the organisation allows (ADR 0006 P5); empty allows all.
    accounts: Vec<String>,
    vaults: Vec<String>,
}

impl OnePassword {
    pub fn new(runner: Arc<dyn CommandRunner>) -> Self {
        Self { runner, accounts: Vec::new(), vaults: Vec::new() }
    }

    /// Only these accounts (sign-in address or id) and vaults (name or id); an empty list allows all.
    #[must_use]
    pub fn limited(mut self, accounts: Vec<String>, vaults: Vec<String>) -> Self {
        self.accounts = accounts;
        self.vaults = vaults;
        self
    }

    /// The account to read from: none when every account is allowed. Otherwise the one `op` is signed in to,
    /// when it is allowed, by its id: every read names it, so a switch in between can't bring another.
    fn account(&self) -> Result<Option<String>> {
        if self.accounts.is_empty() {
            return Ok(None);
        }
        let out = OP.ask(&*self.runner, &["whoami", "--format=json"], &[])?;
        self.allowed(&out).map(Some)
    }

    /// The id of the account `op whoami --format=json` said, when the organisation allows it.
    fn allowed(&self, out: &Output) -> Result<String> {
        let get = |name: &str| json::field(&out.stdout, name).and_then(json::string);
        let (url, id) = (get("url"), get("account_uuid"));
        let id = id.filter(|id| safe_part(id.expose(), "") && !id.expose().is_empty());
        // `op` says its address with `https://`; an organisation may list it either way.
        let bare = |s: &str| {
            let s = s.trim();
            s.strip_prefix("https://").unwrap_or(s).trim_end_matches('/').to_string()
        };
        let allowed: Vec<String> = self.accounts.iter().map(|a| bare(a)).collect();
        match (url, id) {
            (Some(url), Some(id)) if listed(&allowed, &[&bare(url.expose()), id.expose()]) => {
                Ok(id.expose().to_string())
            }
            _ => Err(Error::Denied("your organisation doesn't allow this 1Password account".into())),
        }
    }

    /// Refuse a reference into a vault the organisation doesn't allow.
    fn vault_allowed(&self, reference: &str) -> Result<()> {
        let vault = reference.strip_prefix("op://").and_then(|r| r.split('/').next()).unwrap_or_default();
        if listed(&self.vaults, &[vault]) {
            return Ok(());
        }
        Err(Error::Denied("your organisation doesn't allow this 1Password vault".into()))
    }

    /// `op://vault/item/field` or `op://vault/item/section/field`, with an optional `?attribute=` or
    /// `?ssh-format=`.
    pub fn check(reference: &str) -> Result<()> {
        let err = || bad("1Password");
        let rest = reference.strip_prefix("op://").ok_or_else(err)?;
        let (path, query) = rest.split_once('?').map_or((rest, None), |(p, q)| (p, Some(q)));
        let parts: Vec<&str> = path.split('/').collect();
        let query_ok = query.is_none_or(|q| {
            q.split_once('=').is_some_and(|(k, v)| {
                matches!(k, "attribute" | "attr" | "ssh-format")
                    && !v.is_empty()
                    && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
            })
        });
        let ok = (3..=4).contains(&parts.len()) && parts.iter().all(|p| safe_part(p, "")) && query_ok;
        ok.then_some(()).ok_or_else(err)
    }
}

impl SecretProvider for OnePassword {
    fn id(&self) -> &'static str {
        "1password"
    }
    fn get(&self, reference: &SecretRef) -> Result<Secret> {
        let SecretRef::OnePassword(r) = reference else { return Err(bad("1Password")) };
        Self::check(r)?;
        self.vault_allowed(r)?;
        match self.account()? {
            Some(account) => {
                text(&OP.ask(&*self.runner, &["read", "--account", &account, "--no-newline", r], &[])?.stdout)
            }
            None => text(&OP.ask(&*self.runner, &["read", "--no-newline", r], &[])?.stdout),
        }
    }
    fn put(&self, _: &SecretRef, _: &Secret) -> Result<()> {
        read_only("1Password")
    }
    fn delete(&self, _: &SecretRef) -> Result<()> {
        read_only("1Password")
    }
    fn list(&self) -> Result<Vec<SecretName>> {
        let out = match self.account()? {
            Some(account) => {
                OP.ask(&*self.runner, &["item", "list", "--account", &account, "--format=json"], &[])?
            }
            None => OP.ask(&*self.runner, &["item", "list", "--format=json"], &[])?,
        };
        let rows = json::items(&out.stdout)
            .ok_or_else(|| Error::Protocol("1Password's list can't be read".into()))?;
        let get = |row: &[u8], name: &str| json::field(row, name).and_then(json::string);
        Ok(rows
            .into_iter()
            .filter_map(|row| {
                let id = get(row, "id")?;
                let held = json::field(row, "vault")?;
                let vault = get(held, "id")?;
                // Items of a vault the organisation doesn't allow aren't offered (ADR 0006 P7).
                let vault_name = get(held, "name");
                let names = [vault.expose(), vault_name.as_ref().map_or("", |n| n.expose())];
                if !listed(&self.vaults, &names) {
                    return None;
                }
                // Named as the organisation allowed it, so reading it is allowed the same way.
                let by = if listed(&self.vaults, &[vault.expose()]) {
                    vault.expose()
                } else {
                    vault_name.as_ref().map_or("", |n| n.expose())
                };
                let reference = format!("op://{by}/{}/password", id.expose());
                Self::check(&reference).ok()?;
                let label = get(row, "title")?.expose().to_string();
                let mut name = SecretName::new(SecretRef::OnePassword(reference), label);
                // In the same list, at no extra cost (ADR 0025): a login's addresses, and its user name,
                // which the list gives as the login's "additional information".
                let text = |s: Secret| Some(s.expose().to_string()).filter(|t| !t.trim().is_empty());
                let urls = json::field(row, "urls").and_then(|u| json::items_at_most(u, MOST_URLS));
                name.addresses = urls
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(|u| get(u, "href").and_then(text))
                    .collect();
                if get(row, "category").is_some_and(|c| c.expose() == "LOGIN") {
                    name.username = get(row, "additional_information").and_then(text);
                }
                Some(name)
            })
            .collect())
    }
    fn status(&self) -> ProviderStatus {
        if self.accounts.is_empty() {
            return OP.status(&*self.runner, &["whoami"], &[]);
        }
        // One run says both whether it is signed in and to which account: one the organisation doesn't allow
        // would have every read refused.
        match OP.attempt(&*self.runner, &["whoami", "--format=json"], &[]) {
            Ok(Ok(out)) => match self.allowed(&out) {
                Ok(_) => ProviderStatus::Ready,
                Err(Error::Denied(why)) => ProviderStatus::SignedOut(why),
                Err(_) => OP.status_of(Trouble::Unknown),
            },
            Ok(Err(t)) => OP.status_of(t),
            Err(_) => OP.status_of(Trouble::Unknown),
        }
    }
}

/// Proton Pass, through `pass-cli`.
pub struct ProtonPass {
    runner: Arc<dyn CommandRunner>,
    /// The vaults (shares) the organisation allows (ADR 0006 P5); empty allows all.
    vaults: Vec<String>,
}

impl ProtonPass {
    pub fn new(runner: Arc<dyn CommandRunner>) -> Self {
        Self { runner, vaults: Vec::new() }
    }

    /// Only these vaults (share ids); an empty list allows all.
    #[must_use]
    pub fn limited(mut self, vaults: Vec<String>) -> Self {
        self.vaults = vaults;
        self
    }

    /// `pass://share/item/field`.
    pub fn check(reference: &str) -> Result<()> {
        let parts: Vec<&str> = reference.strip_prefix("pass://").unwrap_or("").split('/').collect();
        let ok = parts.len() == 3 && parts.iter().all(|p| safe_part(p, "="));
        ok.then_some(()).ok_or_else(|| bad("Proton Pass"))
    }
}

impl SecretProvider for ProtonPass {
    fn id(&self) -> &'static str {
        "proton_pass"
    }
    fn get(&self, reference: &SecretRef) -> Result<Secret> {
        let SecretRef::ProtonPass(r) = reference else { return Err(bad("Proton Pass")) };
        Self::check(r)?;
        let share = r.strip_prefix("pass://").and_then(|r| r.split('/').next()).unwrap_or_default();
        if !listed(&self.vaults, &[share]) {
            return Err(Error::Denied("your organisation doesn't allow this Proton Pass vault".into()));
        }
        text(&PASS.ask(&*self.runner, &["item", "view", r], &[])?.stdout)
    }
    fn put(&self, _: &SecretRef, _: &Secret) -> Result<()> {
        read_only("Proton Pass")
    }
    fn delete(&self, _: &SecretRef) -> Result<()> {
        read_only("Proton Pass")
    }
    fn list(&self) -> Result<Vec<SecretName>> {
        Err(Error::Unsupported("copy the reference (pass://...) from Proton Pass".into()))
    }
    fn status(&self) -> ProviderStatus {
        PASS.status(&*self.runner, &["test"], &[])
    }
}
