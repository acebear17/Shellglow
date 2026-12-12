// SPDX-License-Identifier: GPL-3.0-only
//! The vault file (ADR 0020): every saved secret, encrypted, in one file per account, tied to the signed-in
//! account and opened with the master password.
//!
//! A random data key (the DEK) encrypts the contents. Key slots hold the DEK encrypted under keys from the master
//! password (with the account's binding secret B), a recovery code, or the operating system. Before any prompt
//! the file's place, owner, access and owner tag are checked (D5), so another account's vault is never asked
//! about. While locked after an auto-lock, a PIN can bring the DEK back from memory only (D12).
//!
//! On disk: `SGVAULT1`, the header's length, the header (JSON), its check under B, the commitment under the DEK,
//! the body's nonce, then the body (the secrets, XChaCha20-Poly1305 under a key from the DEK).

pub use super::credtext::new_credential;
use super::credtext::{ruled, spellings};
use super::crypto::{self, KEY, Kdf, Key, MAC, NONCE};
use super::keychain::Keychain;
use crate::access::clock::Clock;
use crate::error::VaultError;
use crate::secret::Secret;
use crate::{Error, Result};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha512};
use shellglow_osbind::{Access, BindingError, BindingKind, BindingSource};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use zeroize::Zeroizing;

#[path = "vaultmove.rs"]
mod vaultmove;
use vaultmove::is_marker;

/// The vault, in the account's own folder.
pub const FILE: &str = "vault.sgv";
/// The binding secret B, sealed by the operating system for this account.
pub const BIND: &str = "vault.bind";
/// Held while the vault's files are replaced, so two copies of Shellglow never write at once.
const LOCK: &str = "vault.lock";
const MAGIC: &[u8; 8] = b"SGVAULT1";
/// The version Shellglow 0.1.0 writes, kept where it is until a credential is chosen anew (ADR 0035, 0036).
const LEGACY: u32 = 1;
const VERSION: u32 = 2;
/// Larger isn't a vault Shellglow wrote.
const MOST_BYTES: u64 = 64 * 1024 * 1024;
const MOST_ENTRIES: u32 = 100_000;

/// The PIN that opens Shellglow at start (ADR 0027): the DEK under a key from the PIN and B, beside the vault.
pub const START_PIN: &str = "vault.pin";
/// The shortest PIN anyone may choose, and the most an organisation may ask for (ADR 0027).
pub const PIN_MIN: usize = 4;
pub const PIN_MOST_MIN: usize = 12;
/// The shortest master password anyone may choose: a new or changed one needs at least this many characters, whatever
/// the rules say; an organisation may only ask for more. A vault made with a shorter one still opens.
pub const PASSWORD_LEAST: usize = 10;

const PASSWORD: &str = "password";
/// The chosen PIN's hardened form, kept in the vault under the DEK so it works again in later runs (ADR 0027).
const PIN_KEPT: &str = "pin";
const RECOVERY: &str = "recovery";
const OS: &str = "os";
const UNBOUND: &str = "none";

/// What policy and the person decided about the vault (ADR 0020 D9, D12).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VaultRules {
    /// Refuse to create or open a vault without the binding secret B.
    pub require_binding: bool,
    pub allow_os_unlock: bool,
    pub allow_recovery: bool,
    /// Always RFC 9106's second option, whatever the computer's memory.
    pub second_profile: bool,
    pub min_password: usize,
    pub allow_pin: bool,
    pub pin_min: usize,
    /// Wrong PINs before the master password is needed.
    pub pin_attempts: u32,
    /// Hours a PIN works after the master password; None is Never.
    pub pin_max_hours: Option<u32>,
    /// The first unlock of each run needs the master password; the PIN only opens later locks in that run
    /// (ADR 0027). Off, the PIN also opens Shellglow at start.
    pub pin_first_open: bool,
}

impl Default for VaultRules {
    fn default() -> Self {
        Self {
            require_binding: true,
            allow_os_unlock: true,
            allow_recovery: true,
            second_profile: false,
            min_password: PASSWORD_LEAST,
            allow_pin: true,
            pin_min: PIN_MIN,
            pin_attempts: 5,
            pin_max_hours: Some(12),
            pin_first_open: true,
        }
    }
}

/// Where the vault lives and how it is tied to the account: the real ones, or ones for tests.
pub struct VaultPlace {
    pub folder: PathBuf,
    pub bindings: Arc<dyn BindingSource>,
    /// The weakest password hardening a file may ask for.
    pub floor: Kdf,
    /// Always this hardening (tests only: the real one takes seconds and gigabytes).
    pub fixed: Option<Kdf>,
    /// The shortest new master password, whatever the rules say: [`PASSWORD_LEAST`]. Only a test lowers it, to make
    /// a vault the way one with a shorter password would have been made.
    pub(crate) least_password: usize,
    /// Where a test steps in (see [`Point`]).
    #[cfg(test)]
    pub(crate) seam: Option<Seam>,
}

/// Moments in the vault's work where a test can step in: to have something else happen right then, as another
/// copy of Shellglow would do it, or to have this computer answer as one that can't do something. Outside
/// tests nothing ever steps in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Point {
    /// A folder's lock was taken: true makes it one that doesn't lock (a network folder without a lock service).
    NoLocks,
    /// The new folder's owner is asked: true answers another account.
    NotMine,
    /// A new vault is in its folder and not yet the open one.
    Installed,
    /// Retirement is about to add to its record: true makes that write fail.
    RecordFails,
    /// Setting a vault aside has picked the folder it is in and not yet asked for that folder's lock.
    AsidePicked,
    /// An unlock holds the lock of the folder its vault was read from, which is still the vault's home.
    HomeHeld,
    /// A move is made and its locks are let go; the PIN at start is still to be looked at.
    MoveDone,
    /// A vault that was unlocked is about to be the open one.
    Opening,
    /// The record of a move (ADR 0038) can't be removed. True makes it so.
    RecordStays,
    /// A folder made for a vault is about to be renamed into place. True makes that fail.
    InstallFails,
    /// A PIN is in the vault's file and not yet the open vault's.
    PinWritten,
}

#[cfg(test)]
pub(crate) type Seam = Arc<dyn Fn(Point) -> bool + Send + Sync>;

impl VaultPlace {
    /// This account's folder (ADR 0020 D1) and this computer's bindings.
    pub fn system() -> Result<Self> {
        Ok(Self {
            folder: shellglow_osbind::vault_folder()?,
            bindings: Arc::new(shellglow_osbind::SystemBindings),
            floor: Kdf::SECOND,
            fixed: None,
            least_password: PASSWORD_LEAST,
            #[cfg(test)]
            seam: None,
        })
    }
    /// A vault in `folder` with cheap hardening, for tests.
    pub fn testing(folder: impl Into<PathBuf>, bindings: Arc<dyn BindingSource>) -> Self {
        let cheap = Kdf { m: 64, t: 1, p: 1 };
        Self {
            folder: folder.into(),
            bindings,
            floor: cheap,
            fixed: Some(cheap),
            least_password: PASSWORD_LEAST,
            #[cfg(test)]
            seam: None,
        }
    }
    /// A vault in `folder` tied to a pretend account that lasts as long as this run: for tests and pictures,
    /// never the person's own secrets.
    pub fn pretend(folder: impl Into<PathBuf>) -> Self {
        let binding = shellglow_osbind::MemoryBinding::new("pretend-account", "pretend-computer");
        Self::testing(folder, Arc::new(shellglow_osbind::OneBinding(Arc::new(binding))))
    }
}

/// What kept a check from being made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trouble {
    pub said: String,
    /// It was the system's keyring.
    pub keyring: bool,
}

impl From<String> for Trouble {
    fn from(said: String) -> Self {
        Self { said, keyring: false }
    }
}

/// How the vault is doing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VaultStatus {
    /// No vault yet: a master password makes one.
    Missing,
    /// There is a vault and it isn't open: the master password opens it.
    Locked,
    /// Locked after an auto-lock: the PIN opens it too.
    PinReady,
    Open,
    /// This vault belongs to another account or computer (ADR 0020 D5). Nothing is asked about it.
    OtherAccount,
    /// The file was changed or is damaged.
    Damaged,
    /// The organisation requires a vault tied to the account, and this one isn't, or this computer can't tie one.
    Unbound,
    /// The check couldn't be made just now (a locked keyring, say); what the system said.
    Blocked(Trouble),
    /// Made by a newer Shellglow: this one can't read it, and it must never be replaced.
    Newer,
}

pub const ROLLED_BACK: &str = "the vault file is older than the one Shellglow last saw, so it was put back; if that was you, quit Shellglow and open it again";

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Header {
    version: u32,
    id: String,
    counter: u64,
    kdf: Kdf,
    salt: String,
    binding: String,
    owner: String,
    slots: Vec<Slot>,
    /// The master password is used in its NFC form (ADR 0035). Never in a version 1 file, whose password is
    /// the exact bytes typed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    password_nfc: bool,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Slot {
    kind: String,
    nonce: String,
    wrapped: String,
    commit: String,
    /// The OS-unlock slot's key, sealed by the binding.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sealed: Option<String>,
}

/// A file read and split into its parts, nothing checked yet.
struct Parsed {
    raw: Vec<u8>,
    header: Header,
    header_mac: [u8; MAC],
    commit: [u8; MAC],
    nonce: [u8; NONCE],
    body: Vec<u8>,
}

fn fixed<const N: usize>(text: &str) -> Result<[u8; N]> {
    let bytes = Zeroizing::new(B64.decode(text).map_err(|_| crypto::changed())?);
    <[u8; N]>::try_from(bytes.as_slice()).map_err(|_| crypto::changed())
}

fn length(raw: &[u8]) -> Result<[u8; 4]> {
    u32::try_from(raw.len()).map(u32::to_le_bytes).map_err(|_| crypto::changed())
}

fn parse(bytes: &[u8]) -> Result<Parsed> {
    let rest = bytes.strip_prefix(MAGIC.as_slice()).ok_or_else(crypto::changed)?;
    let (len, rest) = rest.split_first_chunk::<4>().ok_or_else(crypto::changed)?;
    let len = usize::try_from(u32::from_le_bytes(*len)).map_err(|_| crypto::changed())?;
    let raw = rest.get(..len).ok_or_else(crypto::changed)?;
    let rest = rest.get(len..).ok_or_else(crypto::changed)?;
    let (header_mac, rest) = rest.split_first_chunk::<MAC>().ok_or_else(crypto::changed)?;
    let (commit, rest) = rest.split_first_chunk::<MAC>().ok_or_else(crypto::changed)?;
    let (nonce, body) = rest.split_first_chunk::<NONCE>().ok_or_else(crypto::changed)?;
    // The version first: a newer header may hold fields this one doesn't know, and is never "damaged".
    let version = serde_json::from_slice::<serde_json::Value>(raw)
        .ok()
        .and_then(|v| v.get("version").and_then(serde_json::Value::as_u64));
    match version {
        Some(v) if v > u64::from(VERSION) => return Err(Error::Vault(VaultError::Newer)),
        Some(v) if v == u64::from(LEGACY) || v == u64::from(VERSION) => {}
        _ => return Err(crypto::changed()),
    }
    let header: Header = serde_json::from_slice(raw).map_err(|_| crypto::changed())?;
    if header.version == LEGACY && header.password_nfc {
        return Err(crypto::changed());
    }
    Ok(Parsed {
        raw: raw.to_vec(),
        header,
        header_mac: *header_mac,
        commit: *commit,
        nonce: *nonce,
        body: body.to_vec(),
    })
}

/// What the password slot's key is salted with: the parts of the header a password change replaces.
fn header_hash(h: &Header) -> Result<[u8; 64]> {
    let mut d = Sha512::new();
    d.update(MAGIC);
    d.update(b"fixed");
    d.update(fixed::<KEY>(&h.id)?);
    d.update(h.kdf.m.to_le_bytes());
    d.update(h.kdf.t.to_le_bytes());
    d.update(h.kdf.p.to_le_bytes());
    d.update(fixed::<KEY>(&h.salt)?);
    Ok(d.finalize().into())
}

fn owner_tag(bound: &[u8], account: &str, machine: &str) -> Result<[u8; MAC]> {
    crypto::mac(bound, &[b"owner", &[0], account.as_bytes(), &[0], machine.as_bytes()])
}

fn header_check(bound: &[u8], id: &[u8], raw: &[u8]) -> Result<[u8; MAC]> {
    let key = crypto::derive(bound, id, "shellglow/vault/v1/header")?;
    crypto::mac(key.as_ref(), &[MAGIC, &length(raw)?, raw])
}

fn password_key(stretched: &Key, bound: &[u8], h: &Header) -> Result<Key> {
    let mut ikm = Zeroizing::new(Vec::with_capacity(KEY + bound.len()));
    ikm.extend_from_slice(stretched.as_ref());
    ikm.extend_from_slice(bound);
    crypto::derive(&ikm, &header_hash(h)?, "shellglow/vault/v1/password")
}

/// What a slot's commitment is bound to besides itself: the hardening and salt for the password slot (so a
/// password change replaces only it), the vault's id for the others.
fn context(kind: &str, h: &Header) -> Result<Vec<u8>> {
    if kind == PASSWORD { Ok(header_hash(h)?.to_vec()) } else { Ok(fixed::<KEY>(&h.id)?.to_vec()) }
}

fn make_slot(kind: &str, kek: &Key, h: &Header, dek: &Key) -> Result<Slot> {
    let id = fixed::<KEY>(&h.id)?;
    let nonce = *crypto::random::<NONCE>()?;
    let enc = crypto::derive(kek.as_ref(), &id, "shellglow/vault/v1/slot")?;
    let wrapped = crypto::seal(&enc, &nonce, &[kind.as_bytes(), &id].concat(), dek.as_ref())?;
    let commit_key = crypto::derive(kek.as_ref(), &id, "shellglow/vault/v1/slot-commit")?;
    let commit = crypto::mac(commit_key.as_ref(), &[kind.as_bytes(), &context(kind, h)?, &nonce, &wrapped])?;
    Ok(Slot {
        kind: kind.into(),
        nonce: B64.encode(nonce),
        wrapped: B64.encode(wrapped),
        commit: B64.encode(commit),
        sealed: None,
    })
}

/// The DEK from a slot, or None when `kek` isn't its key. The commitment is checked before anything is decrypted.
/// The vault this run opened (ADR 0020 D7): its id, the newest write counter seen, and a print of its key.
struct Seen {
    id: String,
    counter: u64,
    key: [u8; crypto::MAC],
}

/// A print of a vault's key, which tells two vaults apart without keeping the key itself.
fn key_print(dek: &Key, id: &str) -> Result<[u8; crypto::MAC]> {
    crypto::mac(dek.as_ref(), &[b"shellglow/vault/v1/seen", id.as_bytes()])
}

fn open_slot(kek: &Key, slot: &Slot, h: &Header) -> Result<Option<Key>> {
    let id = fixed::<KEY>(&h.id)?;
    let nonce = fixed::<NONCE>(&slot.nonce)?;
    let wrapped = B64.decode(&slot.wrapped).map_err(|_| crypto::changed())?;
    let commit = fixed::<MAC>(&slot.commit)?;
    let commit_key = crypto::derive(kek.as_ref(), &id, "shellglow/vault/v1/slot-commit")?;
    let expected = crypto::mac(
        commit_key.as_ref(),
        &[slot.kind.as_bytes(), &context(&slot.kind, h)?, &nonce, &wrapped],
    )?;
    if !crypto::same(&expected, &commit) {
        return Ok(None);
    }
    let enc = crypto::derive(kek.as_ref(), &id, "shellglow/vault/v1/slot")?;
    let dek = crypto::open(&enc, &nonce, &[slot.kind.as_bytes(), &id].concat(), &wrapped)?;
    let dek = <[u8; KEY]>::try_from(dek.as_slice()).map_err(|_| crypto::changed())?;
    Ok(Some(Zeroizing::new(dek)))
}

fn slot<'a>(h: &'a Header, kind: &str) -> Option<&'a Slot> {
    h.slots.iter().find(|s| s.kind == kind)
}

/// The secrets, as bytes in wiped memory: a count, then each name and value with its length.
fn encode(entries: &BTreeMap<String, Secret>) -> Result<Zeroizing<Vec<u8>>> {
    let size = 4 + entries.iter().map(|(k, v)| 8 + k.len() + v.expose().len()).sum::<usize>();
    // Exactly enough room, so no half-filled copy is left behind while it grows.
    let mut out = Zeroizing::new(Vec::with_capacity(size));
    let count = u32::try_from(entries.len()).map_err(|_| Error::Vault(VaultError::HoldsTooMuch))?;
    out.extend_from_slice(&count.to_le_bytes());
    for (k, v) in entries {
        for part in [k.as_bytes(), v.expose().as_bytes()] {
            let len = u32::try_from(part.len()).map_err(|_| Error::Vault(VaultError::SecretTooLong))?;
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(part);
        }
    }
    Ok(out)
}

fn decode(bytes: &[u8]) -> Result<BTreeMap<String, Secret>> {
    let (count, mut rest) = bytes.split_first_chunk::<4>().ok_or_else(crypto::changed)?;
    let count = u32::from_le_bytes(*count);
    if count > MOST_ENTRIES {
        return Err(crypto::changed());
    }
    let mut take = || -> Result<&[u8]> {
        let (len, after) = rest.split_first_chunk::<4>().ok_or_else(crypto::changed)?;
        let len = usize::try_from(u32::from_le_bytes(*len)).map_err(|_| crypto::changed())?;
        let part = after.get(..len).ok_or_else(crypto::changed)?;
        rest = after.get(len..).ok_or_else(crypto::changed)?;
        Ok(part)
    };
    let mut entries = BTreeMap::new();
    for _ in 0..count {
        let name = std::str::from_utf8(take()?).map_err(|_| crypto::changed())?.to_string();
        let value = std::str::from_utf8(take()?).map_err(|_| crypto::changed())?;
        entries.insert(name, Secret::new(value));
    }
    Ok(entries)
}

/// Checks the file's commitment under the DEK, then opens its body.
fn read_body(dek: &Key, p: &Parsed) -> Result<BTreeMap<String, Secret>> {
    let id = fixed::<KEY>(&p.header.id)?;
    let len = length(&p.raw)?;
    let commit_key = crypto::derive(dek.as_ref(), &id, "shellglow/vault/v1/commit")?;
    let expected =
        crypto::mac(commit_key.as_ref(), &[MAGIC, &len, &p.raw, &p.header_mac, &p.nonce, &p.body])?;
    if !crypto::same(&expected, &p.commit) {
        return Err(crypto::changed());
    }
    let body_key = crypto::derive(dek.as_ref(), &id, "shellglow/vault/v1/body")?;
    let plain = crypto::open(
        &body_key,
        &p.nonce,
        &[MAGIC.as_slice(), &len, &p.raw, &p.header_mac].concat(),
        &p.body,
    )?;
    decode(&plain)
}

/// Grouped Base32 of the recovery code: 52 letters and digits, in groups of four.
fn recovery_text(code: &[u8; KEY]) -> Secret {
    const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let mut out = Zeroizing::new(String::with_capacity(70));
    let (mut bits, mut held, mut n) = (0u32, 0u32, 0usize);
    let mut push = |v: u32, out: &mut String| {
        if n > 0 && n % 4 == 0 {
            out.push('-');
        }
        out.push(char::from(*ALPHABET.get(usize::try_from(v & 31).unwrap_or(0)).unwrap_or(&b'A')));
        n += 1;
    };
    for b in code {
        bits = (bits << 8) | u32::from(*b);
        held += 8;
        while held >= 5 {
            held -= 5;
            push(bits >> held, &mut out);
        }
        bits &= (1 << held) - 1;
    }
    if held > 0 {
        push(bits << (5 - held), &mut out);
    }
    Secret::new(std::mem::take(&mut *out))
}

/// Whether this is written like a recovery code (the right letters and length), before anything slow is tried.
#[must_use]
pub fn looks_like_recovery_code(text: &Secret) -> bool {
    recovery_bytes(text).is_ok()
}

fn recovery_bytes(text: &Secret) -> Result<Zeroizing<[u8; KEY]>> {
    let bad = || Error::Vault(VaultError::NotACode);
    let mut out = Zeroizing::new([0u8; KEY]);
    let (mut bits, mut held, mut at) = (0u32, 0u32, 0usize);
    let mut letters = 0;
    for c in text.expose().chars().filter(|c| !matches!(c, '-' | ' ' | '\t' | '\n' | '\r')) {
        let c = c.to_ascii_uppercase();
        let v = match c {
            'A'..='Z' => u32::from(c) - u32::from('A'),
            '2'..='7' => u32::from(c) - u32::from('2') + 26,
            _ => return Err(bad()),
        };
        letters += 1;
        bits = (bits << 5) | v;
        held += 5;
        if held >= 8 {
            held -= 8;
            let byte = u8::try_from((bits >> held) & 0xff).map_err(|_| bad())?;
            *out.get_mut(at).ok_or_else(bad)? = byte;
            at += 1;
            bits &= (1 << held) - 1;
        }
    }
    if letters != 52 || at != KEY || bits != 0 {
        return Err(bad());
    }
    Ok(out)
}

/// The vault opened: its key, the binding secret, what it holds.
struct Opened {
    dek: Key,
    bound: Zeroizing<Vec<u8>>,
    header: Header,
    entries: BTreeMap<String, Secret>,
    /// When the master password last opened it, by both clocks.
    master_at: (i64, Duration),
    pin: Option<PinKey>,
}

/// The PIN's hardened form, kept while the vault is open so the DEK can be wrapped when it locks.
struct PinKey {
    salt: [u8; KEY],
    kdf: Kdf,
    stretched: Key,
    /// The PIN is used in its NFC form (ADR 0035).
    nfc: bool,
}

impl PinKey {
    fn copy(&self) -> Self {
        Self { salt: self.salt, kdf: self.kdf, stretched: self.stretched.clone(), nfc: self.nfc }
    }
}

/// Locked after an auto-lock with a PIN: the DEK and B, wrapped in memory under a key from the PIN and R.
struct Wrapped {
    /// The version of the vault it was made for: which home that was.
    version: u32,
    nfc: bool,
    salt: [u8; KEY],
    kdf: Kdf,
    r: Key,
    nonce: [u8; NONCE],
    sealed: Vec<u8>,
    commit: [u8; MAC],
    wrong: u32,
    master_at: (i64, Duration),
}

enum Inner {
    Missing,
    Locked,
    Open(Box<Opened>),
    Wrapped(Box<Wrapped>),
}

struct State {
    inner: Inner,
    /// Why the last check refused the vault, until it is checked again.
    refused: Option<VaultStatus>,
    rules: VaultRules,
    /// Wrong passwords and PINs in a row, and when the last was, by the clock nobody can change.
    wrong: u32,
    last_wrong: Option<Duration>,
    /// The vault this run opened, and the newest version of its file read or written: an older one put back in
    /// its place is refused, and so is any file not sealed under the same key, whatever its header says.
    seen: Option<Seen>,
    /// At start, the vault couldn't be checked and the person went on without saved passwords.
    without: bool,
    /// The PIN that opens Shellglow at start, as last read or written (its file checked under B): when the
    /// master password last opened the vault, and the wrong PINs counted so far. Nothing secret.
    start: Option<StartInfo>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct StartInfo {
    since: i64,
    wrong: u32,
    /// Whether its file is the moved vault's: a copy still on the old one never removes that.
    moved: bool,
}

/// The PIN that opens Shellglow at start, as written beside the vault (ADR 0027): the DEK under a key from the
/// PIN's Argon2id and B, so it opens only on this account. Its check is under B too, so nobody else can write
/// one that is believed. Nothing in it is readable without both.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StartPin {
    id: String,
    salt: String,
    kdf: Kdf,
    /// When the master password last opened the vault (Unix seconds): the PIN's hours count from it.
    since: i64,
    /// Wrong PINs in a row, counted before each try.
    wrong: u32,
    nonce: String,
    sealed: String,
    commit: String,
    check: String,
    /// The PIN is used in its NFC form (ADR 0035).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    nfc: bool,
}

/// Larger isn't a file Shellglow wrote.
const MOST_START_BYTES: u64 = 16 * 1024;
/// Nor is a larger header, sealed B or record.
const MOST_SMALL_BYTES: u64 = 1024 * 1024;

/// A vault file that passed every check before a prompt (D5).
struct Ready {
    parsed: Parsed,
    bound: Zeroizing<Vec<u8>>,
}

/// Wrong guesses that cost nothing, and the longest wait after more.
const FREE: u32 = 3;
const LONGEST_WAIT: u64 = 15 * 60;

fn wait_after(wrong: u32) -> u64 {
    match wrong.checked_sub(FREE) {
        None => 0,
        Some(n) => (5u64 << n.min(20)).min(LONGEST_WAIT),
    }
}

/// A new binding: its kind's name, B, and B sealed by it (none for a vault without one).
/// What the open vault holds for wrapping its key anew: header, B, the DEK and the PIN's hardened form.
type Rewrap = (Header, Zeroizing<Vec<u8>>, Key, Option<PinKey>);

type NewBinding = (String, Zeroizing<Vec<u8>>, Option<Vec<u8>>);

/// An item a binding sealed for a vault not written yet (a login-keyring entry): forgotten when dropped, unless
/// [`Unused::keep`] says the vault on disk now names it, so a failed write leaves nothing behind.
struct Unused<'a> {
    file: &'a VaultFile,
    binding: String,
    sealed: Option<Vec<u8>>,
}

impl Unused<'_> {
    fn keep(mut self) {
        self.sealed = None;
    }
}

impl Drop for Unused<'_> {
    fn drop(&mut self) {
        if let Some(s) = self.sealed.take() {
            self.file.forget_raw(&self.binding, &[s]);
        }
    }
}

/// The vault, its state and its file.
pub struct VaultFile {
    place: VaultPlace,
    clock: Arc<dyn Clock>,
    state: Mutex<State>,
    /// One slow change at a time (opening, making, restoring, choosing a PIN).
    slow: Mutex<()>,
    /// One write at a time. Writing happens outside `state`'s lock, so reading a secret never waits on the disk.
    writing: Mutex<()>,
    /// One change at a time to the PIN-at-start file (ADR 0027); never taken around another lock.
    start_writing: Mutex<()>,
}

/// The file system has no file locks (ENOLCK, or locking not supported).
fn no_locks_here(e: &std::io::Error) -> bool {
    #[cfg(target_os = "linux")]
    const ENOLCK: i32 = 37;
    #[cfg(not(target_os = "linux"))]
    const ENOLCK: i32 = -1;
    e.kind() == std::io::ErrorKind::Unsupported || e.raw_os_error() == Some(ENOLCK)
}

fn guard<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Why a binding couldn't give B. `Unavailable` here means this computer has no binding of that kind (a vault
/// made on another system); a binding that is there but didn't answer only blocks for now (ADR 0020 D5).
fn binding_error(e: &BindingError) -> VaultStatus {
    match e {
        BindingError::OtherAccount | BindingError::Unavailable => VaultStatus::OtherAccount,
        BindingError::System(said) => VaultStatus::Blocked(said.clone().into()),
        BindingError::Keyring(said) => VaultStatus::Blocked(Trouble { said: said.clone(), keyring: true }),
    }
}

/// A binding that exists but failed to open what it sealed: only its own "not this account" refuses the vault.
fn open_error(e: &BindingError) -> VaultStatus {
    match e {
        BindingError::OtherAccount => VaultStatus::OtherAccount,
        BindingError::Unavailable => VaultStatus::Blocked(
            "the system's way of tying the vault to you didn't answer".to_string().into(),
        ),
        BindingError::System(said) => VaultStatus::Blocked(said.clone().into()),
        BindingError::Keyring(said) => VaultStatus::Blocked(Trouble { said: said.clone(), keyring: true }),
    }
}

/// The error a refused vault gives to whoever asks for a secret.
fn refusal(status: &VaultStatus) -> Error {
    match status {
        VaultStatus::OtherAccount => Error::Vault(VaultError::OtherAccount),
        VaultStatus::Damaged => crypto::changed(),
        VaultStatus::Unbound => Error::Denied(
            "your organisation requires a vault tied to your account, and this one isn't".into(),
        ),
        VaultStatus::Blocked(Trouble { said, keyring }) => {
            let said = format!("the vault can't be checked: {said}");
            if *keyring { Error::Vault(VaultError::KeyringLocked(said)) } else { Error::Store(said) }
        }
        VaultStatus::Missing => Error::Denied("set a master password first".into()),
        VaultStatus::Locked | VaultStatus::PinReady => Error::Denied("Shellglow is locked".into()),
        VaultStatus::Open => Error::Store("the vault is already open".into()),
        VaultStatus::Newer => Error::Vault(VaultError::Newer),
    }
}

impl VaultFile {
    pub fn new(place: VaultPlace, clock: Arc<dyn Clock>, rules: VaultRules) -> Self {
        let mut vault = Self {
            place,
            clock,
            state: Mutex::new(State {
                inner: Inner::Missing,
                refused: None,
                rules,
                wrong: 0,
                last_wrong: None,
                seen: None,
                without: false,
                start: None,
            }),
            slow: Mutex::new(()),
            writing: Mutex::new(()),
            start_writing: Mutex::new(()),
        };
        // A moved vault that is gone is still there to be reported.
        if vault.path().exists() || vault.moved() && !vault.set_aside_at_home() {
            vault.state.get_mut().unwrap_or_else(PoisonError::into_inner).inner = Inner::Locked;
        }
        vault
    }

    fn path(&self) -> PathBuf {
        self.dir().join(FILE)
    }

    /// What a test has happen at `point`, or answers there (see [`Point`]).
    #[cfg(test)]
    fn at(&self, point: Point) -> bool {
        self.place.seam.as_ref().is_some_and(|step| step(point))
    }
    #[cfg(not(test))]
    #[allow(clippy::unused_self)] // The same call as in tests, where it asks the place.
    fn at(&self, _: Point) -> bool {
        false
    }

    fn now(&self) -> (i64, Duration) {
        (self.clock.unix(), self.clock.monotonic())
    }

    /// How the vault is doing, without checking anything.
    pub fn status(&self) -> VaultStatus {
        let s = guard(&self.state);
        if let Some(r) = &s.refused {
            return r.clone();
        }
        match &s.inner {
            Inner::Missing => VaultStatus::Missing,
            Inner::Locked if self.start_ready(&s) => VaultStatus::PinReady,
            Inner::Locked => VaultStatus::Locked,
            Inner::Open(_) => VaultStatus::Open,
            Inner::Wrapped(w) if self.pin_alive(&s, w) => VaultStatus::PinReady,
            Inner::Wrapped(_) => VaultStatus::Locked,
        }
    }

    /// Whether the person has to come back in: there is a vault of theirs and it isn't open. A vault refused
    /// at start (another account's, say) locks nothing: there is nothing of theirs in it. Once a vault was
    /// open in this run, nothing done to its files lets anyone past the lock: only opening it again does.
    pub fn is_locked(&self) -> bool {
        let (opened_before, without) = {
            let s = guard(&self.state);
            (s.seen.is_some(), s.without)
        };
        match self.status() {
            VaultStatus::Open => false,
            VaultStatus::Locked | VaultStatus::PinReady => true,
            // Until the person chose to go on without it, at start only.
            VaultStatus::Blocked(_) => opened_before || !without,
            VaultStatus::Missing
            | VaultStatus::OtherAccount
            | VaultStatus::Damaged
            | VaultStatus::Unbound
            | VaultStatus::Newer => opened_before,
        }
    }

    /// At start, a vault that can't be checked just now (a login keyring still locked): the person goes on
    /// without saved passwords. Nothing of the vault opens; the master password can still try again later. Only
    /// for a vault blocked before anything was opened in this run.
    pub fn go_without(&self) {
        let blocked = matches!(self.status(), VaultStatus::Blocked(_));
        let mut s = guard(&self.state);
        if blocked && s.seen.is_none() {
            s.without = true;
        }
    }

    /// Whether a vault was open (or made) in this run.
    pub fn opened_before(&self) -> bool {
        guard(&self.state).seen.is_some()
    }

    pub fn is_open(&self) -> bool {
        matches!(guard(&self.state).inner, Inner::Open(_))
    }

    /// The rules from policy and settings, again. A PIN no longer allowed stops working at once, and so do a
    /// recovery code or account unlock: their slots leave the open vault's file.
    pub fn set_rules(&self, rules: VaultRules) {
        {
            let mut s = guard(&self.state);
            s.rules = rules;
            if !rules.allow_pin {
                match &mut s.inner {
                    Inner::Open(o) => o.pin = None,
                    Inner::Wrapped(_) => s.inner = Inner::Locked,
                    _ => {}
                }
            }
        }
        // A PIN at start no longer allowed (or now past its hours) goes from the disk at once; one now allowed
        // is written while the vault is open.
        self.forget_stale_pin();
        self.prune();
        self.sync_start();
    }

    /// Removes the slots policy no longer allows (ADR 0020 D5b, D9) from the open vault. A file that can't be
    /// written now keeps them until the next time it is opened.
    fn prune(&self) {
        let rules = self.rules();
        let forbidden = move |k: &str| {
            (k == RECOVERY && !rules.allow_recovery)
                || (k == OS && !rules.allow_os_unlock)
                || (k == PIN_KEPT && !rules.allow_pin)
        };
        let any = matches!(&guard(&self.state).inner, Inner::Open(o) if o.header.slots.iter().any(|s| forbidden(&s.kind)));
        if any {
            let mut gone = (String::new(), Vec::new());
            let done = self.update(|h, _, _| {
                gone = (
                    h.binding.clone(),
                    h.slots
                        .iter()
                        .filter(|s| s.kind == OS && forbidden(&s.kind))
                        .filter_map(|s| s.sealed.clone())
                        .collect(),
                );
                h.slots.retain(|s| !forbidden(&s.kind));
                Ok(())
            });
            if done.is_ok() {
                self.forget_sealed(&gone.0, &gone.1);
            }
        }
    }

    /// Whether the open vault is tied to this account; a vault without a binding needs a warning (ADR 0020 D4).
    pub fn is_bound(&self) -> bool {
        match &guard(&self.state).inner {
            Inner::Open(o) => o.header.binding != UNBOUND,
            _ => true,
        }
    }

    /// Whether the open vault opens with the account alone (its OS-unlock slot is there).
    pub fn has_os_unlock(&self) -> bool {
        match &guard(&self.state).inner {
            Inner::Open(o) => slot(&o.header, OS).is_some(),
            _ => false,
        }
    }

    /// Whether a vault set aside earlier is still in the folder, for the recovery code to bring back.
    pub fn has_set_aside(&self) -> bool {
        self.newest_set_aside().is_some()
    }

    /// The file the recovery code is tried on: the vault here, or else the newest set aside.
    fn recovery_source(&self) -> Option<PathBuf> {
        let live = self.path();
        if live.exists() && !is_marker(&live) { Some(live) } else { self.newest_set_aside() }
    }

    /// Whether restoring now moves a version 1 vault, as [`Self::moves_on_new_credential`], set aside or not.
    /// Only the file's header is read; even so it is the disk, and is asked off the window's thread.
    pub fn moves_on_restore(&self) -> bool {
        !self.moved() && self.recovery_source().is_some_and(|p| version_of(&p) == Some(LEGACY))
    }

    /// The newest vault set aside, in either folder: one replaced before the move stays in the old one. The
    /// version 2 folder is looked into only when it is a folder of its own: a link there is never followed,
    /// here as when a vault is recovered into it.
    fn newest_set_aside(&self) -> Option<PathBuf> {
        let new = Some(self.new_folder()).filter(|dir| own_folder(dir));
        std::iter::once(self.place.folder.clone())
            .chain(new)
            .flat_map(|dir| set_asides(&dir))
            .max_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)))
            .map(|(_, _, p)| p)
    }

    /// Whether a vault was set aside in the moved vault's own folder: put there on purpose, when the person
    /// chose a new vault in its place. Only then is a moved vault that isn't there "missing". One set aside at
    /// the old place, before the move or by it, says nothing of the vault that moved: that one is damaged.
    fn set_aside_at_home(&self) -> bool {
        let home = self.dir();
        own_folder(&home) && !set_asides(&home).is_empty()
    }

    /// Temporary files a crash left behind: whole copies of the encrypted vault, its sealed B or its PIN-at-start
    /// file, never needed again.
    fn clear_leftovers(&self) {
        let _w = guard(&self.writing);
        // Another copy of Shellglow may be writing one of them right now.
        if self.moved() {
            let Ok((_old, locked)) = self.hold_files(&self.place.folder) else { return };
            if locked {
                self.clear_staging();
                self.record_move();
                // What the marker and the record of the move were written through.
                sweep(&self.place.folder, &[FILE, vaultmove::MOVED]);
            }
            // Retiring writes at the old place: under its lock (ADR 0036), or where no vault of 0.1.0's is
            // left there for a save to be lost to.
            let live = self.place.folder.join(FILE);
            if locked || !live.exists() || is_marker(&live) {
                self.retire();
            }
        }
        let dir = self.dir();
        let Ok((_held, locked)) = self.hold_files(&dir) else { return };
        if locked && dir == self.place.folder {
            self.clear_staging();
        }
        let _start = guard(&self.start_writing);
        // Where files can't be locked, another copy may be writing a start-up PIN: those are left alone.
        sweep(&dir, if locked { &[FILE, BIND, START_PIN, vaultmove::MOVED] } else { &[FILE, BIND] });
    }

    /// Refuses another vault than the one open earlier in this run (someone put theirs in its place), and a file
    /// older than one this run already saw: someone put an earlier copy back (ADR 0020 D7), perhaps one whose
    /// recovery code was replaced since. Not even the recovery code opens either while Shellglow runs.
    fn same_vault(&self, h: &Header) -> Result<()> {
        match &guard(&self.state).seen {
            Some(seen) if seen.id != h.id => Err(Error::Vault(VaultError::NotTheSame)),
            Some(seen) if h.counter < seen.counter => Err(Error::Store(ROLLED_BACK.into())),
            _ => Ok(()),
        }
    }

    /// The id and counter are plain text in the file: anyone may copy them into a vault of their own. Only the
    /// key a file is sealed under says it is the vault this run opened.
    fn same_key(&self, h: &Header, dek: &Key) -> Result<()> {
        let print = key_print(dek, &h.id)?;
        match &guard(&self.state).seen {
            Some(seen) if !crypto::same(&seen.key, &print) => Err(Error::Vault(VaultError::NotTheSame)),
            _ => Ok(()),
        }
    }

    fn saw(&self, h: &Header, dek: &Key) -> Result<()> {
        let key = key_print(dek, &h.id)?;
        guard(&self.state).seen = Some(Seen { id: h.id.clone(), counter: h.counter, key });
        Ok(())
    }

    pub fn rules(&self) -> VaultRules {
        guard(&self.state).rules
    }

    /// The four checks before any prompt (ADR 0020 D5): the place, the owner, who else may read it, and the owner
    /// tag under B. Records why when the vault is refused, so it is never asked about.
    pub fn check(&self) -> VaultStatus {
        let _one = guard(&self.slow);
        if matches!(guard(&self.state).inner, Inner::Open(_) | Inner::Wrapped(_)) {
            return self.status();
        }
        // Only once the folder and the file are known to be this account's (ADR 0020 D5): never a lock file made
        // or a file removed in another account's folder.
        let found = self.inspect().map(|ready| {
            self.clear_leftovers();
            self.load_start(&ready)
        });
        let mut s = guard(&self.state);
        match found {
            Ok(()) => {
                s.refused = None;
                s.inner = Inner::Locked;
            }
            Err(VaultStatus::Missing) => {
                s.refused = None;
                s.inner = Inner::Missing;
            }
            Err(why) => s.refused = Some(why),
        }
        drop(s);
        self.status()
    }

    /// Check 1 is where the folder came from: [`VaultPlace::system`] is this account's own (ADR 0020 D1).
    fn inspect(&self) -> std::result::Result<Ready, VaultStatus> {
        let dir = self.dir();
        let moved = dir != self.place.folder;
        let path = dir.join(FILE);
        let meta = match std::fs::symlink_metadata(&path) {
            Ok(m) => m,
            // A moved vault that is gone is reported, never made up for with an older copy (ADR 0036).
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(if moved && !self.set_aside_at_home() {
                    VaultStatus::Damaged
                } else {
                    VaultStatus::Missing
                });
            }
            // Kept from this account: another one's (a profile copied with its owner and access list).
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                return Err(VaultStatus::OtherAccount);
            }
            Err(e) => return Err(VaultStatus::Blocked(e.to_string().into())),
        };
        // Checks 2 and 3, for the folder and the file. A link is never followed: it could lead anywhere.
        if !meta.is_file() {
            return Err(VaultStatus::OtherAccount);
        }
        if moved && !std::fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir()) {
            return Err(VaultStatus::OtherAccount);
        }
        let places = [(self.place.folder.as_path(), true), (dir.as_path(), true), (path.as_path(), false)];
        for (p, folder) in places {
            match shellglow_osbind::access(p) {
                Ok(Access::Private) => {}
                Ok(Access::Wider) => {
                    shellglow_osbind::make_private(p, folder)
                        .map_err(|e| VaultStatus::Blocked(e.to_string().into()))?;
                }
                Ok(Access::NotMine) => return Err(VaultStatus::OtherAccount),
                Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                    return Err(VaultStatus::OtherAccount);
                }
                Err(e) => return Err(VaultStatus::Blocked(e.to_string().into())),
            }
        }
        let parsed = self.read_in(&dir).map_err(|e| match e {
            Error::Io(e) if e.kind() == std::io::ErrorKind::PermissionDenied => VaultStatus::OtherAccount,
            Error::Io(e) => VaultStatus::Blocked(e.to_string().into()),
            Error::Vault(VaultError::Newer) => VaultStatus::Newer,
            _ => VaultStatus::Damaged,
        })?;
        let h = &parsed.header;
        let rules = guard(&self.state).rules;
        let bound = if h.binding == UNBOUND {
            if rules.require_binding {
                return Err(VaultStatus::Unbound);
            }
            Zeroizing::new(Vec::new())
        } else {
            let kind = BindingKind::from_name(&h.binding).ok_or(VaultStatus::OtherAccount)?;
            let binding = self.place.bindings.of(kind).map_err(|e| binding_error(&e))?;
            let sealed = match read_small(&dir.join(BIND)) {
                Ok(b) => b,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(VaultStatus::OtherAccount),
                Err(e) => return Err(VaultStatus::Blocked(e.to_string().into())),
            };
            binding.open(&sealed).map_err(|e| open_error(&e))?
        };
        // Check 4: the owner tag, under B, for this account on this computer.
        let account = self.place.bindings.account().map_err(|e| binding_error(&e))?;
        let machine = self.place.bindings.machine().map_err(|e| binding_error(&e))?;
        let expected = owner_tag(&bound, &account, &machine).map_err(|_| VaultStatus::Damaged)?;
        let owner = fixed::<MAC>(&h.owner).map_err(|_| VaultStatus::Damaged)?;
        if !crypto::same(&expected, &owner) {
            return Err(VaultStatus::OtherAccount);
        }
        // Every header byte, under B, before anything is decrypted.
        let id = fixed::<KEY>(&h.id).map_err(|_| VaultStatus::Damaged)?;
        let check = header_check(&bound, &id, &parsed.raw).map_err(|_| VaultStatus::Damaged)?;
        if !crypto::same(&check, &parsed.header_mac) || !h.kdf.within(self.place.floor) {
            return Err(VaultStatus::Damaged);
        }
        Ok(Ready { parsed, bound })
    }

    fn read(&self) -> Result<Parsed> {
        self.read_in(&self.dir())
    }
}

/// Removes the temporary files `names` were being written through in `dir`.
fn sweep(dir: &Path, names: &[&str]) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let prefixes: Vec<_> = names.iter().map(|n| format!("{n}.")).collect();
    for e in entries.filter_map(|e| e.ok()) {
        let name = e.file_name();
        let name = name.to_string_lossy();
        let ours = prefixes.iter().any(|p| name.starts_with(p.as_str()));
        if ours && name.ends_with(".tmp") && e.file_type().is_ok_and(|t| t.is_file()) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Opens a file of the vault's for reading, and only a plain file: a pipe put at its name would keep Shellglow
/// waiting for ever, and a link could lead anywhere.
fn open_plain(path: &Path) -> std::io::Result<std::fs::File> {
    if !std::fs::symlink_metadata(path)?.is_file() {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "not a plain file"));
    }
    std::fs::File::open(path)
}

/// A small file of the vault's, whole: the sealed B, a record. Larger isn't one Shellglow wrote.
fn read_small(path: &Path) -> std::io::Result<Vec<u8>> {
    let file = open_plain(path)?;
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut std::io::Read::take(file, MOST_SMALL_BYTES + 1), &mut bytes)?;
    if u64::try_from(bytes.len()).map_or(true, |n| n > MOST_SMALL_BYTES) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "too large"));
    }
    Ok(bytes)
}

/// The binding file in `dir`, if there is one. That it can't be read is an error, never taken for its absence:
/// what it names would be left behind with nothing to forget it by.
fn bind_there(dir: &Path) -> Result<Option<Vec<u8>>> {
    match read_small(&dir.join(BIND)) {
        Ok(sealed) => Ok(Some(sealed)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Reads and parses a vault file, refusing one too large to be ours.
fn read_file(path: &Path) -> Result<Parsed> {
    let file = open_plain(path)?;
    if file.metadata()?.len() > MOST_BYTES {
        return Err(crypto::changed());
    }
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut std::io::Read::take(file, MOST_BYTES + 1), &mut bytes)?;
    parse(&bytes)
}

/// A folder itself, not a link to one.
fn own_folder(dir: &Path) -> bool {
    std::fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir())
}

/// The vaults set aside in `dir`: when (the number in the name), the name, and where.
fn set_asides(dir: &Path) -> Vec<(i64, String, PathBuf)> {
    let prefix = format!("{FILE}.set-aside-");
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    entries
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let stamp: i64 = name.strip_prefix(&prefix)?.split('-').next()?.parse().ok()?;
            Some((stamp, name, e.path()))
        })
        .collect()
}

/// The version a vault file says it is, from its header alone: nothing of its body is read.
fn version_of(path: &Path) -> Option<u32> {
    let version = head_of(path)?.get("version")?.as_u64()?;
    u32::try_from(version).ok()
}

/// Which vault a file is and how many times it was written, from its header alone. Plain text anyone can
/// copy: good for telling that another copy of Shellglow saved since, never for trusting a file.
fn generation(path: &Path) -> Option<(String, u64)> {
    let head = head_of(path)?;
    Some((head.get("id")?.as_str()?.to_string(), head.get("counter")?.as_u64()?))
}

/// A vault file's header as it is written, nothing of its body read.
fn head_of(path: &Path) -> Option<serde_json::Value> {
    use std::io::Read;
    let mut file = open_plain(path).ok()?;
    let mut start = [0u8; 12];
    file.read_exact(&mut start).ok()?;
    let (magic, len) = start.split_first_chunk::<8>()?;
    let len = u64::from(u32::from_le_bytes(<[u8; 4]>::try_from(len).ok()?));
    if magic != MAGIC || len > MOST_SMALL_BYTES {
        return None;
    }
    let mut raw = Vec::new();
    file.take(len).read_to_end(&mut raw).ok()?;
    serde_json::from_slice::<serde_json::Value>(&raw).ok()
}

impl VaultFile {
    /// Waits out the back-off after wrong guesses.
    fn may_guess(&self) -> Result<()> {
        let s = guard(&self.state);
        let wait = wait_after(s.wrong);
        if let Some(last) = s.last_wrong {
            let passed = self.clock.monotonic().saturating_sub(last).as_secs();
            if passed < wait {
                return Err(Error::Vault(VaultError::TooManyTries { seconds: wait - passed }));
            }
        }
        Ok(())
    }

    fn guessed(&self, right: bool) {
        let mut s = guard(&self.state);
        if right {
            s.wrong = 0;
            s.last_wrong = None;
        } else {
            s.wrong = s.wrong.saturating_add(1);
            s.last_wrong = Some(self.clock.monotonic());
        }
    }

    /// The hardening for a new password: the file's floor in tests, else RFC 9106's first option, or its second
    /// when policy says so or the computer has less than 8 GiB.
    fn profile(&self) -> Kdf {
        if let Some(k) = self.place.fixed {
            return k;
        }
        let small = shellglow_osbind::memory_bytes().is_none_or(|m| m < 8 * 1024 * 1024 * 1024);
        if guard(&self.state).rules.second_profile || small { Kdf::SECOND } else { Kdf::FIRST }
    }

    fn check_password(&self, password: &Secret) -> Result<()> {
        let min = guard(&self.state).rules.min_password.max(self.place.least_password);
        if new_credential(password).expose().chars().count() < min {
            return Err(Error::Vault(VaultError::PasswordTooShort { least: min }));
        }
        Ok(())
    }

    /// A new B for this account, sealed; or none, when policy allows a vault without one.
    fn new_binding(&self) -> Result<NewBinding> {
        let require = guard(&self.state).rules.require_binding;
        let made = self.place.bindings.best().and_then(|b| {
            let secret = crypto::random::<KEY>().map_err(|e| BindingError::System(e.to_string()))?;
            let sealed = b.seal(secret.as_ref())?;
            Ok((b.kind().name().to_string(), Zeroizing::new(secret.to_vec()), Some(sealed)))
        });
        match made {
            Ok(m) => Ok(m),
            Err(BindingError::System(said)) => Err(Error::Store(said)),
            Err(BindingError::Keyring(said)) => Err(Error::Vault(VaultError::KeyringLocked(said))),
            Err(_) if !require => Ok((UNBOUND.into(), Zeroizing::new(Vec::new()), None)),
            Err(_) => Err(Error::Vault(VaultError::NoBinding)),
        }
    }

    /// A header for a password over `dek`, keeping the other slots given. `password` is already in the form
    /// the header's input rule says.
    fn with_password(&self, h: &mut Header, password: &Secret, bound: &[u8], dek: &Key) -> Result<()> {
        h.kdf = self.profile();
        h.salt = B64.encode(*crypto::random::<KEY>()?);
        let stretched = crypto::stretch(password.expose().as_bytes(), &fixed::<KEY>(&h.salt)?, h.kdf)?;
        let kek = password_key(&stretched, bound, h)?;
        let new = make_slot(PASSWORD, &kek, h, dek)?;
        h.slots.retain(|s| s.kind != PASSWORD);
        h.slots.insert(0, new);
        Ok(())
    }

    /// Makes a new vault with this master password. With `recovery` (and policy allowing it), also a recovery
    /// code, returned to be shown once; Shellglow never keeps it.
    pub fn create(&self, password: &Secret, recovery: bool) -> Result<Option<Secret>> {
        self.make(password, recovery, false)
    }

    /// "Create a new vault" in place of one that can't be used: everything for the new one is ready before the
    /// old files are set aside, and they come back if the new one can't be written.
    pub fn replace(&self, password: &Secret, recovery: bool) -> Result<Option<Secret>> {
        self.make(password, recovery, true)
    }

    fn make(&self, password: &Secret, recovery: bool, replacing: bool) -> Result<Option<Secret>> {
        let _one = guard(&self.slow);
        // A new vault opens at once: behind a lock that would let whoever is at the desk in.
        {
            let s = guard(&self.state);
            if s.seen.is_some() && !matches!(s.inner, Inner::Open(_)) {
                return Err(Error::Vault(VaultError::NotTheSame));
            }
        }
        if !replacing && self.path().exists() {
            return Err(Error::Invalid("there already is a vault".into()));
        }
        if replacing && self.inspect().is_err_and(|s| s == VaultStatus::Newer) {
            return Err(Error::Vault(VaultError::Newer));
        }
        // What the person agreed to replace, and nothing that comes to be there meanwhile.
        let agreed = replacing.then(|| self.in_place());
        self.check_password(password)?;
        let (binding, bound, sealed) = self.new_binding()?;
        let fresh = Unused { file: self, binding: binding.clone(), sealed };
        let account = self.place.bindings.account().map_err(|e| Error::Store(e.to_string()))?;
        let machine = self.place.bindings.machine().map_err(|e| Error::Store(e.to_string()))?;
        let dek = crypto::random::<KEY>()?;
        let mut h = Header {
            version: VERSION,
            id: B64.encode(*crypto::random::<KEY>()?),
            counter: 0,
            kdf: self.profile(),
            salt: String::new(),
            binding,
            owner: B64.encode(owner_tag(&bound, &account, &machine)?),
            slots: Vec::new(),
            password_nfc: true,
        };
        self.with_password(&mut h, &new_credential(password), &bound, &dek)?;
        let code = if recovery && guard(&self.state).rules.allow_recovery {
            let code = crypto::random::<KEY>()?;
            let kek = crypto::derive(code.as_ref(), &fixed::<KEY>(&h.id)?, "shellglow/vault/v1/recovery")?;
            h.slots.push(make_slot(RECOVERY, &kek, &h, &dek)?);
            Some(recovery_text(&code))
        } else {
            None
        };
        self.prepare_folder()?;
        self.check_new_folder()?;
        let mut opened =
            Opened { dek, bound, header: h, entries: BTreeMap::new(), master_at: self.now(), pin: None };
        opened.header.counter = 1;
        let bytes = encode_file(&opened.dek, &opened.bound, &opened.header, &opened.entries)?;
        let print = key_print(&opened.dek, &opened.header.id)?;
        let _w = guard(&self.writing);
        let (_old, old_locked) = self.hold_files(&self.place.folder)?;
        // A vault of 0.1.0's gives its place up only under its folder's lock (ADR 0036): without it a save
        // by another copy could come in between, and be lost with the files set aside.
        if !old_locked && self.moves_on_new_credential() {
            return Err(Error::Vault(VaultError::CannotMove));
        }
        // A new vault always has its own folder: written there when there is one, installed whole when not.
        let there = self.new_folder_there();
        let target = self.new_folder();
        let _held = if there { Some(self.hold_files(&target)?) } else { None };
        // Another copy of Shellglow may have made one meanwhile: its recovery code must keep opening it.
        if !replacing && self.path().exists() {
            return Err(Error::Invalid("there already is a vault".into()));
        }
        // Nor has another copy moved the vault, or put another there, while this one waited: that one was never
        // asked about.
        if agreed.is_some_and(|agreed| agreed != self.in_place()) {
            return Err(Error::Vault(VaultError::ChangedElsewhere));
        }
        let moved = if replacing {
            self.put_aside(&if there { target.clone() } else { self.place.folder.clone() })?
        } else {
            Vec::new()
        };
        // Whether this is what made the record of the move, when the folder was installed.
        let written = (|| -> Result<bool> {
            if there {
                match &fresh.sealed {
                    Some(sealed) => write_atomic(&target, BIND, sealed)?,
                    None => remove_if_there(&target.join(BIND))?,
                }
                return write_atomic(&target, FILE, &bytes).map(|()| false);
            }
            let record = vaultmove::retire_record(&opened.header.id, &opened.header.binding, &[]);
            let mut files: Vec<(&str, &[u8])> = vec![(FILE, &bytes), (vaultmove::RETIRE, record.as_bytes())];
            if let Some(sealed) = &fresh.sealed {
                files.push((BIND, sealed));
            }
            self.install(&files, |dir| self.verify(dir, &opened.dek, &opened.bound, &opened.entries))
        })();
        // Locked while the password was hardened: the new vault isn't opened behind the lock. Checked and opened
        // under one hold of the state, so no lock comes in between.
        if written.is_ok() {
            let _ = self.at(Point::Installed);
        }
        let mut s = guard(&self.state);
        let installed = !there && written.is_ok();
        let recorded = written.as_ref().is_ok_and(|recorded| *recorded);
        let written = written.and_then(|_| {
            if s.seen.is_some() && !matches!(s.inner, Inner::Open(_)) {
                Err(Error::Vault(VaultError::NotTheSame))
            } else {
                Ok(())
            }
        });
        if let Err(e) = written {
            drop(s);
            // The old files go back where they were; nothing of the new one is left.
            if installed {
                if !self.take_back(&target, &bytes, recorded) {
                    // Another copy of Shellglow opened the new vault and saved to it: it stays, with what it
                    // is tied to the account by.
                    fresh.keep();
                    self.retire();
                    // Its recovery code was never shown, and isn't now: said, so a new one is made.
                    return Err(Error::Vault(VaultError::MadeWhileLocked));
                }
            } else if there {
                let _ = remove_if_there(&target.join(FILE));
                let _ = remove_if_there(&target.join(BIND));
            }
            for (from, to) in moved.iter().rev() {
                let _ = std::fs::rename(to, from);
            }
            return Err(e);
        }
        s.seen = Some(Seen { id: opened.header.id.clone(), counter: opened.header.counter, key: print });
        s.inner = Inner::Open(Box::new(opened));
        s.refused = None;
        drop(s);
        fresh.keep();
        // The marker at the old place, kept as a record until it is there.
        self.retire();
        // A PIN of a vault set aside opens nothing here.
        self.forget_start();
        Ok(code)
    }

    /// The home in use and the vault there, when it can be read: what "Create a new vault" takes the place of.
    /// With how many times it was written: a save by another copy since is a vault nobody agreed to replace.
    fn in_place(&self) -> (PathBuf, Option<(String, u64)>) {
        let home = self.dir();
        let plain = std::fs::symlink_metadata(home.join(FILE)).is_ok_and(|m| m.is_file());
        let vault =
            if plain { self.read_in(&home).ok().map(|p| (p.header.id, p.header.counter)) } else { None };
        (home, vault)
    }

    /// Takes back the folder of a vault just installed, as `bytes`, that isn't to be opened after all. Never
    /// one another copy of Shellglow has saved to since. Decided under the folder's lock, and the vault goes
    /// first: a save came before and is kept, or finds no vault and fails. False when it is kept. `recorded`
    /// says the record of the move is this vault's own: it goes before the folder does, as without the folder
    /// it would say a vault was lost.
    fn take_back(&self, target: &Path, bytes: &[u8], recorded: bool) -> bool {
        {
            // Only what is known: the lock held, the vault read and the same, and then gone. Anything less
            // and it may be one another copy saved to, which stays.
            let Ok((_held, true)) = self.hold_files(target) else { return false };
            if !std::fs::read(target.join(FILE)).is_ok_and(|now| now == bytes) {
                return false;
            }
            // The record before the vault: left behind without the folder, it would say a vault was lost.
            if recorded && remove_if_there(&self.place.folder.join(vaultmove::MOVED)).is_err() {
                return false;
            }
            if std::fs::remove_file(target.join(FILE)).is_err() {
                return false;
            }
        }
        let _ = std::fs::remove_dir_all(target);
        true
    }

    /// Makes the folder if needed, this account's alone.
    fn prepare_folder(&self) -> Result<()> {
        let folder = &self.place.folder;
        if !folder.exists() {
            let mut builder = std::fs::DirBuilder::new();
            builder.recursive(true);
            // Never readable by others, not even for a moment.
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
            builder.create(folder)?;
            shellglow_osbind::make_private(folder, true)?;
        }
        match shellglow_osbind::access(folder)? {
            Access::Private => Ok(()),
            Access::Wider => Ok(shellglow_osbind::make_private(folder, true)?),
            Access::NotMine => Err(Error::Vault(VaultError::FolderOfOtherAccount)),
        }
    }

    /// Opens the vault with the master password, after the checks of D5.
    pub fn unlock(&self, password: &Secret) -> Result<()> {
        let _one = guard(&self.slow);
        if matches!(guard(&self.state).inner, Inner::Open(_)) {
            return Ok(());
        }
        self.may_guess()?;
        let ready = match self.inspect() {
            Ok(r) => r,
            Err(why) => {
                let e = refusal(&why);
                if why != VaultStatus::Missing {
                    guard(&self.state).refused = Some(why);
                }
                return Err(e);
            }
        };
        let h = &ready.parsed.header;
        self.same_vault(h)?;
        let password_slot = slot(h, PASSWORD).ok_or_else(crypto::changed)?;
        let typed = ruled(password, h.password_nfc);
        let stretched = crypto::stretch(typed.expose().as_bytes(), &fixed::<KEY>(&h.salt)?, h.kdf)?;
        let kek = password_key(&stretched, &ready.bound, h)?;
        let Some(dek) = open_slot(&kek, password_slot, h)? else {
            self.guessed(false);
            return Err(Error::Vault(VaultError::WrongPassword));
        };
        if let Err(e) = self.same_key(h, &dek) {
            self.guessed(false);
            return Err(e);
        }
        self.guessed(true);
        let held = self.hold_home(&self.home(h.version))?;
        let entries = read_body(&dek, &ready.parsed)?;
        self.saw(h, &dek)?;
        let pin = self.kept(&dek, h);
        let opened = Opened {
            dek,
            bound: ready.bound,
            header: ready.parsed.header,
            entries,
            master_at: self.now(),
            pin,
        };
        let _ = self.at(Point::Opening);
        {
            let mut s = guard(&self.state);
            s.inner = Inner::Open(Box::new(opened));
            s.refused = None;
        }
        drop(held);
        self.prune();
        // The master password starts the PIN's hours again.
        self.sync_start();
        Ok(())
    }

    /// The vault the recovery code is for (the one here, or else the newest set aside: "Create a new vault"
    /// never deletes one), read and opened with the code. A wrong code counts as a guess.
    fn read_with_code(&self, code: &Secret) -> Result<(Parsed, Key)> {
        if !guard(&self.state).rules.allow_recovery {
            return Err(Error::Vault(VaultError::CodesNotAllowed));
        }
        self.may_guess()?;
        let code = recovery_bytes(code)?;
        let path = self.recovery_source().ok_or(Error::Vault(VaultError::NothingToRestore))?;
        // Only checks 2 and 3 apply: the old B is what is lost.
        if matches!(shellglow_osbind::access(&path)?, Access::NotMine) {
            return Err(refusal(&VaultStatus::OtherAccount));
        }
        let parsed = read_file(&path)?;
        let h = &parsed.header;
        // The new folder's vault is only ever the new version; a set-aside copy may be an old one.
        if path == self.new_folder().join(FILE) && h.version != VERSION {
            return Err(crypto::changed());
        }
        if !h.kdf.within(self.place.floor) {
            return Err(crypto::changed());
        }
        self.same_vault(h)?;
        let id = fixed::<KEY>(&h.id)?;
        let kek = crypto::derive(code.as_ref(), &id, "shellglow/vault/v1/recovery")?;
        let recovery_slot = slot(h, RECOVERY).ok_or(Error::Vault(VaultError::NoRecoveryCode))?;
        let Some(dek) = open_slot(&kek, recovery_slot, h)? else {
            self.guessed(false);
            return Err(Error::Vault(VaultError::WrongCode));
        };
        if let Err(e) = self.same_key(&parsed.header, &dek) {
            self.guessed(false);
            return Err(e);
        }
        self.guessed(true);
        Ok((parsed, dek))
    }

    /// Whether this recovery code opens the vault, before a new master password is chosen for it. Quick: the
    /// code isn't hardened (it is random). Nothing changes; a wrong one counts as a guess.
    pub fn check_recovery_code(&self, code: &Secret) -> Result<()> {
        let _one = guard(&self.slow);
        self.read_with_code(code).map(|_| ())
    }

    /// At start, the person went on without the vault.
    pub fn went_without(&self) -> bool {
        guard(&self.state).without
    }

    /// Whether a vault can be made here: tied to the account, or policy allows one that isn't. A binding that
    /// doesn't answer just now may still work, so it counts as one that can.
    pub fn can_make(&self) -> bool {
        let require = guard(&self.state).rules.require_binding;
        !require
            || !matches!(
                self.place.bindings.best(),
                Err(BindingError::Unavailable | BindingError::OtherAccount)
            )
    }

    /// Opens the vault with a recovery code (ADR 0020 D5b), on this account and computer: a new B and owner tag,
    /// a new master password; the recovery code keeps working. The OS-unlock slot goes with the old binding.
    pub fn restore(&self, code: &Secret, password: &Secret) -> Result<()> {
        let _one = guard(&self.slow);
        self.check_password(password)?;
        let (parsed, dek) = self.read_with_code(code)?;
        let entries = read_body(&dek, &parsed)?;
        let (binding, bound, sealed) = self.new_binding()?;
        let fresh = Unused { file: self, binding: binding.clone(), sealed };
        let account = self.place.bindings.account().map_err(|e| Error::Store(e.to_string()))?;
        let machine = self.place.bindings.machine().map_err(|e| Error::Store(e.to_string()))?;
        let mut header = parsed.header;
        let old_kind = std::mem::replace(&mut header.binding, binding);
        header.owner = B64.encode(owner_tag(&bound, &account, &machine)?);
        // What the old binding sealed for the OS-unlock slot, forgotten once the new vault is in place.
        let mut old_items: Vec<Vec<u8>> = header
            .slots
            .iter()
            .filter(|s| s.kind == OS)
            .filter_map(|s| s.sealed.as_ref().and_then(|v| B64.decode(v).ok()))
            .collect();
        header.slots.retain(|s| s.kind == RECOVERY);
        header.version = VERSION;
        header.password_nfc = true;
        self.with_password(&mut header, &new_credential(password), &bound, &dek)?;
        self.prepare_folder()?;
        self.check_new_folder()?;
        let mut opened = Opened { dek, bound, header, entries, master_at: self.now(), pin: None };
        opened.header.counter = opened.header.counter.saturating_add(1);
        // The new vault is written beside the old one first; the binding changes only once it is ready, and goes
        // back if the vault can't take the old one's place, so the old pair keeps opening with the password.
        let _w = guard(&self.writing);
        let there = self.new_folder_there();
        let home = self.files_home();
        let held = self.hold_files(&home)?;
        if there != self.new_folder_there() {
            return Err(Error::Vault(VaultError::ChangedElsewhere));
        }
        // The vault moved and its folder is lost (ADR 0038): what is at the old place is no vault of this
        // Shellglow's, but what a 0.1.0 still running wrote there since. Never read, and never written over.
        let lost = !there && self.moved();
        // Another copy of Shellglow wrote meanwhile, or put another vault in its place: never written over.
        // The marker of a vault moved away is no vault.
        let current = if lost || is_marker(&home.join(FILE)) {
            None
        } else {
            match self.read_in(&home) {
                Ok(on_disk) => Some(on_disk),
                // Recovery may use a set-aside copy when the live file is absent.
                Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(e) => return Err(e),
            }
        };
        // A live version 1 vault moves only with the lock held: nothing else may save to it meanwhile.
        if !there && current.is_some() && !held.1 {
            return Err(Error::Vault(VaultError::CannotMove));
        }
        if let Some(on_disk) = &current
            && (on_disk.header.id != opened.header.id || on_disk.header.counter >= opened.header.counter)
        {
            return Err(Error::Vault(VaultError::ChangedElsewhere));
        }
        let bytes = encode_file(&opened.dek, &opened.bound, &opened.header, &opened.entries)?;
        if there {
            let staged = Staged::new(&home, FILE, &bytes)?;
            let bind = home.join(BIND);
            let old_bind = bind_there(&home)?;
            match &fresh.sealed {
                Some(sealed) => write_atomic(&home, BIND, sealed)?,
                None => remove_if_there(&bind)?,
            }
            if let Err(e) = staged.commit() {
                let _ = match &old_bind {
                    Some(b) => write_atomic(&home, BIND, b),
                    None => remove_if_there(&bind),
                };
                return Err(e);
            }
            fresh.keep();
            old_items.extend(old_bind);
        } else {
            // A version 1 vault: installed in its own folder, the old files retired only once it is there.
            let mut files: Vec<(&str, &[u8])> = vec![(FILE, &bytes)];
            // What retirement has to forget and mark is recorded with the folder, so it is retried until done.
            let (kind, items) = if current.is_some() {
                let mut items = old_items.clone();
                items.extend(bind_there(&home)?);
                (old_kind.clone(), items)
            } else {
                // No vault at the old place, but its binding file may have stayed: what that names was
                // sealed by the binding of the vault recovered here, not by the new one's.
                (old_kind.clone(), Vec::new())
            };
            // Set aside like any vault a new one takes the place of: retiring would write over it.
            let displaced = if lost { self.put_aside(&home)? } else { Vec::new() };
            let record = vaultmove::retire_record(&opened.header.id, &kind, &items);
            files.push((vaultmove::RETIRE, record.as_bytes()));
            if let Some(sealed) = &fresh.sealed {
                files.push((BIND, sealed));
            }
            let installed =
                self.install(&files, |dir| self.verify(dir, &opened.dek, &opened.bound, &opened.entries));
            if let Err(e) = installed {
                // Back where they were: tried again, the code is tried on the same copy as this time.
                for (from, to) in displaced.iter().rev() {
                    let _ = std::fs::rename(to, from);
                }
                return Err(e);
            }
            fresh.keep();
            if current.is_some() {
                // Retiring forgets the old binding's items itself.
                old_items.clear();
            }
            self.retire();
        }
        drop(held);
        drop(_w);
        // The old binding's items (login-keyring entries): B and the OS-unlock key have nothing left to open.
        self.forget_raw(&old_kind, &old_items);
        self.saw(&opened.header, &opened.dek)?;
        let _ = self.at(Point::Opening);
        {
            let mut s = guard(&self.state);
            s.inner = Inner::Open(Box::new(opened));
            s.refused = None;
        }
        // The PIN went with the old binding: it is chosen again.
        self.forget_start();
        Ok(())
    }

    /// "Create a new vault" in place of one that isn't this account's: the old files are set aside under new
    /// names, never deleted, and a new vault can be made.
    pub fn set_aside(&self) -> Result<()> {
        let _one = guard(&self.slow);
        // Never the vault this run had open: the person would be locked out until Shellglow quits.
        if guard(&self.state).seen.is_some() {
            return Err(Error::Vault(VaultError::NotTheSame));
        }
        {
            let _w = guard(&self.writing);
            // Never through a link where the new folder belongs, nor in a folder of another account's.
            self.check_new_folder()?;
            let home = self.files_home();
            let _ = self.at(Point::AsidePicked);
            let _held = self.hold_files(&home)?;
            // Waiting for the lock, another copy may have installed the new folder: not set aside from here.
            if self.files_home() != home {
                return Err(Error::Vault(VaultError::ChangedElsewhere));
            }
            self.put_aside(&home)?;
        }
        let mut s = guard(&self.state);
        s.inner = Inner::Missing;
        s.refused = None;
        Ok(())
    }

    /// Renames the vault's files out of the way; what was moved, as (from, to). Never over an existing name.
    fn put_aside(&self, dir: &Path) -> Result<Vec<(PathBuf, PathBuf)>> {
        let stamp = self.clock.unix();
        let tag: String = crypto::random::<4>()?.iter().map(|b| format!("{b:02x}")).collect();
        let mut moved = Vec::new();
        for name in [FILE, BIND] {
            let from = dir.join(name);
            // The marker is no vault.
            if from.exists() && !is_marker(&from) {
                let to = dir.join(format!("{name}.set-aside-{stamp}-{tag}"));
                if to.exists() {
                    return Err(Error::Store("a vault set aside earlier has the same name".into()));
                }
                std::fs::rename(&from, &to)?;
                moved.push((from, to));
            }
        }
        Ok(moved)
    }

    /// Held while the vault's files are read, checked and replaced, so another copy of Shellglow (another
    /// profile, or a portable copy) waits instead of writing at the same moment. Released when dropped.
    /// The second value says whether it is really locked.
    fn hold_files(&self, dir: &Path) -> Result<(std::fs::File, bool)> {
        let f = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join(LOCK))?;
        match f.lock() {
            Ok(()) if self.at(Point::NoLocks) => {
                let _ = f.unlock();
                Ok((f, false))
            }
            Ok(()) => Ok((f, true)),
            // Some network home folders (NFS without a lock service) can't lock files at all. Writing still
            // never lands on another copy's vault: the id and write counter on disk are checked first.
            Err(e) if no_locks_here(&e) => Ok((f, false)),
            Err(e) => Err(Error::Store(format!("the vault's lock file can't be held: {e}"))),
        }
    }

    /// Asks the binding to drop what the given OS-unlock slots sealed (a login-keyring item).
    fn forget_sealed(&self, binding: &str, sealed: &[String]) {
        let bytes: Vec<Vec<u8>> = sealed.iter().filter_map(|s| B64.decode(s).ok()).collect();
        self.forget_raw(binding, &bytes);
    }

    /// Asks the binding to drop what it sealed (a login-keyring item). Best effort, and nowhere to log a failure
    /// (Shellglow logs nothing): an item left behind opens nothing without the vault that named it. False when one
    /// couldn't be dropped, for a caller that tries again.
    fn forget_raw(&self, binding: &str, sealed: &[Vec<u8>]) -> bool {
        if sealed.is_empty() {
            return true;
        }
        let Some(kind) = BindingKind::from_name(binding) else { return true };
        let Ok(b) = self.place.bindings.of(kind) else { return false };
        // Every one is tried, whatever the others answered.
        sealed.iter().filter(|s| b.forget(s).is_err()).count() == 0
    }

    /// The master password of the open vault, checked again (it counts as a guess). Gives what the open vault
    /// holds for rewrapping its key.
    fn master_again(&self, password: &Secret) -> Result<Rewrap> {
        self.may_guess()?;
        let (header, bound, dek, pin) = {
            let s = guard(&self.state);
            let Inner::Open(o) = &s.inner else { return Err(refusal(&VaultStatus::Locked)) };
            let pin = o.pin.as_ref().map(PinKey::copy);
            (o.header.clone(), o.bound.clone(), o.dek.clone(), pin)
        };
        let password_slot = slot(&header, PASSWORD).ok_or_else(crypto::changed)?;
        let typed = ruled(password, header.password_nfc);
        let stretched = crypto::stretch(typed.expose().as_bytes(), &fixed::<KEY>(&header.salt)?, header.kdf)?;
        if open_slot(&password_key(&stretched, &bound, &header)?, password_slot, &header)?.is_none() {
            self.guessed(false);
            return Err(Error::Vault(VaultError::WrongPassword));
        }
        self.guessed(true);
        Ok((header, bound, dek, pin))
    }

    /// A new recovery code in place of the old one, which stops working; shown once, never kept. It opens the
    /// vault without the account, so the master password is asked for it (ADR 0020 D5b). The vault's key is
    /// new too, and every slot made anew over it (ADR 0022): someone who once had a copy of the file and the
    /// old code learns the old key only, which opens none of the versions written from now on.
    pub fn new_recovery_code(&self, password: &Secret) -> Result<Secret> {
        let _one = guard(&self.slow);
        if !guard(&self.state).rules.allow_recovery {
            return Err(Error::Vault(VaultError::CodesNotAllowed));
        }
        let (mut header, bound, old, pin) = self.master_again(password)?;
        // Unlocking with the account is carried over: its key is asked of the binding, and must open the slot.
        let account = match slot(&header, OS) {
            Some(os) => {
                let carried = self.account_key(&header, os).ok().filter(|kek| {
                    open_slot(kek, os, &header)
                        .ok()
                        .flatten()
                        .is_some_and(|d| crypto::same(d.as_ref(), old.as_ref()))
                });
                Some((carried.ok_or(Error::Vault(VaultError::AccountNotCarried))?, os.sealed.clone()))
            }
            None => None,
        };
        let dek = crypto::random::<KEY>()?;
        // The same password, so under the rule it already has.
        let same = ruled(password, header.password_nfc);
        self.with_password(&mut header, &same, &bound, &dek)?;
        let (kdf, salt) = (header.kdf, header.salt.clone());
        let password_slot =
            header.slots.into_iter().find(|s| s.kind == PASSWORD).ok_or_else(crypto::changed)?;
        let code = crypto::random::<KEY>()?;
        let (new_key, code_ref) = (&dek, &code);
        self.update_keyed(Some(new_key), move |h, _, _| {
            h.kdf = kdf;
            h.salt = salt;
            let kek =
                crypto::derive(code_ref.as_ref(), &fixed::<KEY>(&h.id)?, "shellglow/vault/v1/recovery")?;
            let mut slots = vec![password_slot, make_slot(RECOVERY, &kek, h, new_key)?];
            if let Some((kek, sealed)) = &account {
                let mut os = make_slot(OS, kek, h, new_key)?;
                os.sealed.clone_from(sealed);
                slots.push(os);
            }
            // The PIN is carried over too, kept under the new key.
            if let Some(pin) = &pin {
                slots.push(keep_pin_slot(new_key, h, pin)?);
            }
            // Only slots over the new key: one of a kind not known here couldn't be made anew, so it goes.
            h.slots = slots;
            Ok(())
        })?;
        // The PIN at start held the old key: written again over the new one.
        self.sync_start();
        Ok(recovery_text(&code))
    }

    /// A new master password; the contents aren't encrypted again, only the DEK is wrapped anew (ADR 0020 D2).
    /// It is used in its NFC form from then on (ADR 0035); the PIN keeps the rule it was chosen under. A
    /// version 1 vault moves to its own folder with it (ADR 0036).
    pub fn change_password(&self, old: &Secret, new: &Secret) -> Result<()> {
        let _one = guard(&self.slow);
        self.check_password(new)?;
        let chosen = new_credential(new);
        let (mut header, bound, dek, pin) = self.master_again(old)?;
        // The PIN can't become the master password this way either. A PIN chosen with 0.1.0 is known only by
        // the hardened form of the bytes typed then: every way of writing the new password is tried against it
        // (ADR 0039), and one with too many ways waits until the PIN is chosen again.
        if let Some(pin) = &pin {
            let tried = if pin.nfc {
                vec![chosen.clone()]
            } else {
                spellings(&chosen).ok_or(Error::Vault(VaultError::RenewPinFirst))?
            };
            for form in tried {
                let as_pin = crypto::stretch(form.expose().as_bytes(), &pin.salt, pin.kdf)?;
                if crypto::same(as_pin.as_ref(), pin.stretched.as_ref()) {
                    return Err(Error::Vault(VaultError::MasterIsPin));
                }
            }
        }
        self.with_password(&mut header, &chosen, &bound, &dek)?;
        let (version, kdf, salt) = (header.version, header.kdf, header.salt.clone());
        let slot = header.slots.into_iter().find(|s| s.kind == PASSWORD).ok_or_else(crypto::changed)?;
        // Into the header as it is now: what changed meanwhile stays.
        let put = move |h: &mut Header| {
            h.kdf = kdf;
            h.salt = salt;
            h.password_nfc = true;
            h.slots.retain(|s| s.kind != PASSWORD);
            h.slots.insert(0, slot);
        };
        if version == LEGACY {
            let staged = self.move_with(
                |h, _| {
                    put(h);
                    Ok(())
                },
                None,
            )?;
            self.sync_start_after_move(staged);
            Ok(())
        } else {
            self.update(|h, _, _| {
                put(h);
                Ok(())
            })
        }
    }

    /// Adds the OS-unlock slot (ADR 0020 D2): a random key sealed by the same binding as B.
    pub fn enable_os_unlock(&self) -> Result<()> {
        let _one = guard(&self.slow);
        let binding = {
            let s = guard(&self.state);
            if !s.rules.allow_os_unlock {
                return Err(Error::Denied(
                    "your organisation doesn't allow unlocking with your account".into(),
                ));
            }
            let Inner::Open(o) = &s.inner else { return Err(refusal(&VaultStatus::Locked)) };
            o.header.binding.clone()
        };
        let kind = BindingKind::from_name(&binding).ok_or(Error::Vault(VaultError::NoBinding))?;
        let binding = self.place.bindings.of(kind).map_err(|_| Error::Vault(VaultError::NoBinding))?;
        let kek = crypto::random::<KEY>()?;
        // Sealing can take seconds (a TPM): nothing is locked meanwhile.
        let sealed = binding.seal(kek.as_ref()).map_err(|e| Error::Store(e.to_string()))?;
        let fresh = Unused { file: self, binding: binding.kind().name().to_string(), sealed: Some(sealed) };
        let encoded = fresh.sealed.as_ref().map(|s| B64.encode(s));
        let mut gone = (String::new(), Vec::new());
        self.update(|h, _, o| {
            let mut new = make_slot(OS, &kek, h, &o.dek)?;
            new.sealed = encoded;
            gone = (
                h.binding.clone(),
                h.slots.iter().filter(|s| s.kind == OS).filter_map(|s| s.sealed.clone()).collect(),
            );
            h.slots.retain(|s| s.kind != OS);
            h.slots.push(new);
            Ok(())
        })?;
        fresh.keep();
        // The slot replaced: what the binding sealed for it has nothing left to open.
        self.forget_sealed(&gone.0, &gone.1);
        Ok(())
    }

    pub fn disable_os_unlock(&self) -> Result<()> {
        let _one = guard(&self.slow);
        let mut gone = (String::new(), Vec::new());
        self.update(|h, _, _| {
            gone = (
                h.binding.clone(),
                h.slots.iter().filter(|s| s.kind == OS).filter_map(|s| s.sealed.clone()).collect(),
            );
            h.slots.retain(|s| s.kind != OS);
            Ok(())
        })?;
        self.forget_sealed(&gone.0, &gone.1);
        Ok(())
    }

    /// Opens the vault with the account alone, when the OS-unlock slot is there and allowed.
    pub fn unlock_with_account(&self) -> Result<()> {
        let _one = guard(&self.slow);
        if !guard(&self.state).rules.allow_os_unlock {
            return Err(Error::Denied("your organisation doesn't allow unlocking with your account".into()));
        }
        let ready = self.inspect().map_err(|why| refusal(&why))?;
        let h = &ready.parsed.header;
        self.same_vault(h)?;
        let os = slot(h, OS)
            .ok_or_else(|| Error::Invalid("unlocking with your account isn't turned on".into()))?;
        let kek = self.account_key(h, os)?;
        let dek = open_slot(&kek, os, h)?.ok_or_else(crypto::changed)?;
        self.same_key(h, &dek)?;
        let held = self.hold_home(&self.home(h.version))?;
        let entries = read_body(&dek, &ready.parsed)?;
        self.saw(h, &dek)?;
        let pin = self.kept(&dek, h);
        let opened = Opened {
            dek,
            bound: ready.bound,
            header: ready.parsed.header,
            entries,
            master_at: self.now(),
            pin,
        };
        let _ = self.at(Point::Opening);
        {
            let mut s = guard(&self.state);
            s.inner = Inner::Open(Box::new(opened));
            s.refused = None;
        }
        drop(held);
        self.prune();
        self.sync_start();
        Ok(())
    }

    /// The lock of the folder a vault was read from, taken once the slow work is done and kept until the vault
    /// is open here, with that folder still the vault's home. A move by another copy of Shellglow needs the
    /// same lock: it comes before, and is seen here, or after this copy has opened the vault, as when it was
    /// open all along. Where the folder can't be locked just now (one that can't be written to) the vault
    /// still opens: nothing moves out of such a folder either.
    fn hold_home(&self, home: &Path) -> Result<Option<std::fs::File>> {
        let held = self.hold_files(home).ok().map(|(file, _)| file);
        if home != self.dir() {
            return Err(Error::Vault(VaultError::ChangedElsewhere));
        }
        let _ = self.at(Point::HomeHeld);
        Ok(held)
    }

    /// The open vault's PIN from now on, as its file already says. False when the vault isn't open any more:
    /// if it locked in between, it locked with the PIN there was before, which the file no longer knows. That
    /// one is dropped; the master password opens the vault, and the PIN is read from it then.
    fn adopt_pin(&self, pin: Option<PinKey>) -> bool {
        let mut s = guard(&self.state);
        match &mut s.inner {
            Inner::Open(o) => {
                o.pin = pin;
                true
            }
            Inner::Wrapped(_) => {
                s.inner = Inner::Locked;
                false
            }
            Inner::Locked | Inner::Missing => false,
        }
    }

    /// The key of the OS-unlock slot, opened by the binding that sealed it. Can take seconds (a TPM).
    fn account_key(&self, h: &Header, os: &Slot) -> Result<Key> {
        let sealed = B64.decode(os.sealed.as_deref().unwrap_or_default()).map_err(|_| crypto::changed())?;
        let kind = BindingKind::from_name(&h.binding).ok_or_else(crypto::changed)?;
        let binding = self.place.bindings.of(kind).map_err(|e| refusal(&binding_error(&e)))?;
        let kek = binding.open(&sealed).map_err(|e| refusal(&open_error(&e)))?;
        Ok(Zeroizing::new(<[u8; KEY]>::try_from(kek.as_slice()).map_err(|_| crypto::changed())?))
    }

    // ---- the PIN (ADR 0020 D12, ADR 0027) ----

    /// Chooses (or changes) the PIN, with the vault open. Its hardened form is kept inside the vault, under the
    /// DEK, so it works again after the master password in later runs; nothing that opens anything with the PIN
    /// alone is written. Where the first unlock of a run may use it, a copy of the DEK under the PIN and B is
    /// written beside the vault ([`START_PIN`]).
    pub fn set_pin(&self, pin: &Secret) -> Result<()> {
        let _one = guard(&self.slow);
        let (rules, salt, kdf, bound, header) = {
            let s = guard(&self.state);
            let Inner::Open(o) = &s.inner else { return Err(refusal(&VaultStatus::Locked)) };
            (s.rules, fixed::<KEY>(&o.header.salt)?, o.header.kdf, o.bound.clone(), o.header.clone())
        };
        let chosen = new_credential(pin);
        if !rules.allow_pin {
            return Err(Error::Vault(VaultError::PinNotAllowed));
        }
        // Never below the least anyone may choose, whatever the rules say.
        let min = pin_min(rules);
        if chosen.expose().chars().count() < min {
            return Err(Error::Vault(VaultError::PinTooShort { least: min }));
        }
        // Never the master password: tried as one, it mustn't open the vault. Against a master password chosen
        // with 0.1.0, in every way the PIN can be written (ADR 0039).
        let password_slot = slot(&header, PASSWORD).ok_or_else(crypto::changed)?;
        let tried = if header.password_nfc {
            vec![chosen.clone()]
        } else {
            spellings(&chosen).ok_or(Error::Vault(VaultError::RenewMasterFirst))?
        };
        for form in tried {
            let as_master = crypto::stretch(form.expose().as_bytes(), &salt, kdf)?;
            if open_slot(&password_key(&as_master, &bound, &header)?, password_slot, &header)?.is_some() {
                return Err(Error::Vault(VaultError::PinIsMaster));
            }
        }
        let pin_salt = *crypto::random::<KEY>()?;
        let pin_kdf = self.profile();
        let stretched = crypto::stretch(chosen.expose().as_bytes(), &pin_salt, pin_kdf)?;
        let chosen = PinKey { salt: pin_salt, kdf: pin_kdf, stretched, nfc: true };
        // Kept in the vault first: if that can't be written, nothing changes. A version 1 vault moves to its own
        // folder with it, its password slot as it was (ADR 0036).
        let put = |h: &mut Header, dek: &Key| -> Result<()> {
            let kept = keep_pin_slot(dek, h, &chosen)?;
            h.slots.retain(|s| s.kind != PIN_KEPT);
            h.slots.push(kept);
            Ok(())
        };
        if header.version == LEGACY {
            // The open vault takes the PIN with the header that holds it.
            let staged = self.move_with(put, Some(&chosen))?;
            self.sync_start_after_move(staged);
            return Ok(());
        } else {
            // Another copy of Shellglow saved since: the write below would be refused, and the PIN at start
            // could no longer be told to be this copy's to put back. Refused before anything of it goes.
            // Looked at and removed under one hold of the folder's lock, which every save takes: a save by
            // another copy comes before, and is seen here, or after, and then finds this copy's file gone
            // and writes its own.
            {
                let home = self.dir();
                let _held = self.hold_files(&home)?;
                if !self.is_current() {
                    return Err(Error::Vault(VaultError::ChangedElsewhere));
                }
                // Nothing the PIN there was opens at start is left while the new one goes in: locked in
                // between, neither is on disk. If the new one can't be written the old one's file is made
                // again, unless another copy saved meanwhile.
                self.forget_start_in(&home);
            }
            let put_in = self.update(|h, _, o| put(h, &o.dek));
            if put_in.is_err() {
                self.sync_start();
            }
            put_in?;
            let _ = self.at(Point::PinWritten);
            // Locked meanwhile: the PIN is in the vault all the same, and is read from it at the next unlock.
            self.adopt_pin(Some(chosen));
        }
        // The PIN at start as the rules want it now: they may have changed while the PIN was hardened or the
        // vault moved.
        self.sync_start();
        Ok(())
    }

    /// Turns the PIN off, with the vault open (ADR 0027: changing or removing it needs a current unlock). It
    /// leaves the vault and the disk; from then on only the master password opens Shellglow.
    pub fn clear_pin(&self) -> Result<()> {
        let _one = guard(&self.slow);
        if !self.is_open() {
            return Err(refusal(&VaultStatus::Locked));
        }
        self.update(|h, _, _| {
            h.slots.retain(|s| s.kind != PIN_KEPT);
            Ok(())
        })?;
        let _ = self.at(Point::PinWritten);
        self.adopt_pin(None);
        self.forget_start();
        Ok(())
    }

    /// Drops what the PIN could open once it no longer may (its hours are up, too many wrong tries, it isn't
    /// allowed, or the master password is wanted first): the wrapped DEK and R in memory, and the PIN-at-start
    /// file on disk. From then on they are only memory to wipe.
    pub fn forget_stale_pin(&self) {
        let stale_start = {
            let mut s = guard(&self.state);
            if let Inner::Wrapped(w) = &s.inner
                && !self.pin_alive(&s, w)
            {
                s.inner = Inner::Locked;
            }
            s.start.filter(|i| !self.start_alive(&s, *i))
        };
        // The home it was read from, whatever has moved since.
        if let Some(i) = stale_start {
            self.forget_start_in(&if i.moved { self.new_folder() } else { self.place.folder.clone() });
        }
    }

    /// Whether the PIN opens Shellglow now, or would after the next lock.
    pub fn has_pin(&self) -> bool {
        let s = guard(&self.state);
        match &s.inner {
            Inner::Open(o) => o.pin.is_some(),
            Inner::Wrapped(w) => self.pin_alive(&s, w),
            Inner::Locked => self.start_ready(&s),
            Inner::Missing => false,
        }
    }

    /// The PIN-at-start file can be tried now: there is one, still allowed and within its hours, and either
    /// the master password already opened the vault in this run or the person doesn't want it first.
    fn start_ready(&self, s: &State) -> bool {
        s.start.is_some_and(|i| self.start_alive(s, i))
    }

    fn start_alive(&self, s: &State, i: StartInfo) -> bool {
        s.rules.allow_pin
            && !s.rules.pin_first_open
            && i.wrong < s.rules.pin_attempts.max(1)
            && self.within_wall_hours(s.rules, i.since)
    }

    /// Across runs only the wall clock is known: one set back counts as past the hours.
    fn within_wall_hours(&self, rules: VaultRules, since: i64) -> bool {
        let Some(hours) = rules.pin_max_hours else { return true };
        let wall = self.clock.unix().saturating_sub(since);
        wall >= 0 && wall < i64::from(hours) * 3600
    }

    /// The PIN kept in the open vault, when policy allows one.
    fn kept(&self, dek: &Key, h: &Header) -> Option<PinKey> {
        if !guard(&self.state).rules.allow_pin {
            return None;
        }
        kept_pin(dek, h, self.place.floor)
    }

    /// Writes the PIN-at-start file for the open vault when it is wanted (a PIN, allowed, not the master
    /// password first, a vault tied to the account, within its hours), and removes it otherwise. Quick: the
    /// PIN's hardened form is already in memory.
    fn sync_start(&self) {
        let (home, made, open) = {
            let s = guard(&self.state);
            let Inner::Open(o) = &s.inner else { return };
            // Another copy of Shellglow moved the vault: its files aren't this one's to write.
            let home = self.home(o.header.version);
            if home != self.dir() {
                return;
            }
            let wanted = self.start_wanted(&s, &o.header.binding, o.master_at);
            let made = match (&o.pin, wanted) {
                (Some(pin), true) => seal_start(pin, &o.bound, &o.dek, &o.header.id, o.master_at.0).ok(),
                _ => None,
            };
            (home, made, (o.header.id.clone(), o.header.counter))
        };
        // The same process lock as temporary-file cleanup, always before the instance lock.
        let Ok(_held) = self.hold_files(&home) else { return self.forget_start_in(&home) };
        // Another copy of Shellglow saved to the vault since this one last did: its PIN at start is the
        // newer one, and is left as it is, neither written over nor removed.
        if generation(&home.join(FILE)).is_none_or(|on_disk| on_disk != open) {
            return;
        }
        match made {
            Some(file) => {
                if self.put_start(&file, &home).is_err() {
                    self.forget_start_in(&home);
                }
            }
            None => self.forget_start_in(&home),
        }
    }

    /// Whether the vault on disk is the open one as this copy last read or wrote it.
    fn is_current(&self) -> bool {
        let s = guard(&self.state);
        let Inner::Open(o) = &s.inner else { return false };
        let on_disk = generation(&self.home(o.header.version).join(FILE));
        on_disk.is_some_and(|(id, counter)| id == o.header.id && counter == o.header.counter)
    }

    /// After a move. The PIN at start went in with the new folder, as the rules were then, so it is written
    /// again only where the rules now want something else. Another copy may have counted a wrong try in that
    /// file since, or used the last one up: written again, the count would start over.
    fn sync_start_after_move(&self, staged: bool) {
        let _ = self.at(Point::MoveDone);
        let wanted = {
            let s = guard(&self.state);
            let Inner::Open(o) = &s.inner else { return };
            o.pin.is_some() && self.start_wanted(&s, &o.header.binding, o.master_at)
        };
        if staged != wanted {
            self.sync_start();
        }
    }

    fn start_wanted(&self, s: &State, binding: &str, master_at: (i64, Duration)) -> bool {
        s.rules.allow_pin
            && !s.rules.pin_first_open
            // Without B a short PIN could be guessed from the file alone.
            && binding != UNBOUND
            && self.within_hours(s.rules, master_at)
    }

    /// Writes the PIN-at-start file into `home`, the folder it was checked against: gone if the vault has
    /// moved since, never written into the folder that took its place.
    fn write_start_in(&self, file: &StartPin, home: &Path) -> Result<()> {
        // The same process lock as temporary-file cleanup, always before the instance lock.
        let _held = self.hold_files(home)?;
        self.put_start(file, home)
    }

    /// As [`Self::write_start_in`], for a caller that holds the folder's lock.
    fn put_start(&self, file: &StartPin, home: &Path) -> Result<()> {
        let _w = guard(&self.start_writing);
        if self.dir() != home {
            return Err(Error::Vault(VaultError::ChangedElsewhere));
        }
        let bytes = serde_json::to_vec(file)?;
        write_atomic(home, START_PIN, &bytes)?;
        guard(&self.state).start =
            Some(StartInfo { since: file.since, wrong: file.wrong, moved: home != self.place.folder });
        Ok(())
    }

    /// Removes the PIN-at-start file: from then on the master password opens Shellglow at start.
    fn forget_start(&self) {
        self.forget_start_in(&self.dir());
    }

    /// As [`Self::forget_start`] for the folder a check was made in, never the one that has taken its place.
    fn forget_start_in(&self, home: &Path) {
        let _w = guard(&self.start_writing);
        let _ = remove_if_there(&home.join(START_PIN));
        let moved = home != self.place.folder;
        let mut s = guard(&self.state);
        if s.start.is_some_and(|i| i.moved == moved) {
            s.start = None;
        }
    }

    /// The PIN-at-start file, believed only when its check under B holds and it is this vault's.
    fn read_start(&self, home: &Path, bound: &[u8], id: &str) -> Option<StartPin> {
        let file = open_plain(&home.join(START_PIN)).ok()?;
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut std::io::Read::take(file, MOST_START_BYTES + 1), &mut bytes).ok()?;
        if u64::try_from(bytes.len()).map_or(true, |n| n > MOST_START_BYTES) {
            return None;
        }
        let p: StartPin = serde_json::from_slice(&bytes).ok()?;
        let check = fixed::<MAC>(&p.check).ok()?;
        let expected = start_check(bound, &p).ok()?;
        (p.id == id && crypto::same(&expected, &check)).then_some(p)
    }

    /// After the checks before any prompt: the PIN-at-start file there is read, or removed when it isn't
    /// believed (another vault's, changed, or the vault isn't tied to the account). All in the home of the
    /// vault that was checked: one moved meanwhile by another copy has its own file, which isn't touched.
    fn load_start(&self, ready: &Ready) {
        let h = &ready.parsed.header;
        let home = self.home(h.version);
        let found = if h.binding == UNBOUND { None } else { self.read_start(&home, &ready.bound, &h.id) };
        match found {
            Some(p) => {
                let moved = home != self.place.folder;
                guard(&self.state).start = Some(StartInfo { since: p.since, wrong: p.wrong, moved });
            }
            None => self.forget_start_in(&home),
        }
    }

    /// Whether the PIN still works: allowed, and within its hours of the master password.
    fn pin_alive(&self, s: &State, w: &Wrapped) -> bool {
        s.rules.allow_pin && w.wrong < s.rules.pin_attempts.max(1) && self.within_hours(s.rules, w.master_at)
    }

    fn within_hours(&self, rules: VaultRules, master_at: (i64, Duration)) -> bool {
        let Some(hours) = rules.pin_max_hours else { return true };
        let limit = i64::from(hours) * 3600;
        let wall = self.clock.unix().saturating_sub(master_at.0);
        let steady = self.clock.monotonic().saturating_sub(master_at.1).as_secs();
        // Either clock counts: one stops while the computer sleeps, the other can be changed.
        wall >= 0 && wall < limit && i64::try_from(steady).unwrap_or(limit) < limit
    }

    /// Locks: the DEK and everything read go. With a PIN that still works, the DEK and B are first wrapped in
    /// memory under a key from the PIN and a fresh random R.
    pub fn lock(&self) {
        let mut s = guard(&self.state);
        if !matches!(s.inner, Inner::Open(_)) {
            return;
        }
        let Inner::Open(o) = std::mem::replace(&mut s.inner, Inner::Locked) else { return };
        let rules = s.rules;
        // With the PIN-at-start file there, it alone is tried, so its count of wrong PINs is the only one and
        // quitting Shellglow never gives fresh tries.
        if self.start_ready(&s) {
            return;
        }
        let alive = rules.allow_pin && self.within_hours(rules, o.master_at);
        if let (Some(pin), true) = (&o.pin, alive)
            && let Ok(w) = wrap(pin, &o)
        {
            s.inner = Inner::Wrapped(Box::new(w));
        }
        // Dropping `o` wipes the DEK, B and every secret.
    }

    /// Opens a vault locked with a PIN. Wrong PINs cost a hardening each and the back-off; after the allowed
    /// number, or after the PIN's hours, only the master password opens it.
    pub fn unlock_pin(&self, pin: &Secret) -> Result<()> {
        let _one = guard(&self.slow);
        self.may_guess()?;
        let from_disk = {
            let s = guard(&self.state);
            matches!(s.inner, Inner::Locked) && self.start_ready(&s)
        };
        if from_disk {
            return self.unlock_start_pin(pin);
        }
        self.unlock_wrapped(pin)?;
        self.sync_start();
        Ok(())
    }

    /// The PIN in memory, after a lock in this run.
    fn unlock_wrapped(&self, pin: &Secret) -> Result<()> {
        let (salt, kdf, r, nonce, sealed, commit, master_at, nfc, home) = {
            let mut s = guard(&self.state);
            let alive = match &s.inner {
                Inner::Wrapped(w) => self.pin_alive(&s, w),
                _ => return Err(Error::Vault(VaultError::PasswordNeeded)),
            };
            // Another copy moved the vault since: this PIN is of the old one.
            let moved_on = matches!(&s.inner, Inner::Wrapped(w) if self.home(w.version) != self.dir());
            if !alive || moved_on {
                s.inner = Inner::Locked;
                return Err(Error::Vault(VaultError::PasswordNeeded));
            }
            let Inner::Wrapped(w) = &s.inner else {
                return Err(Error::Vault(VaultError::PasswordNeeded));
            };
            let home = self.home(w.version);
            (w.salt, w.kdf, w.r.clone(), w.nonce, w.sealed.clone(), w.commit, w.master_at, w.nfc, home)
        };
        let stretched = crypto::stretch(ruled(pin, nfc).expose().as_bytes(), &salt, kdf)?;
        let key = pin_key(&stretched, &r, &salt)?;
        let commit_key = crypto::derive(key.as_ref(), &salt, "shellglow/vault/v1/pin-commit")?;
        let expected = crypto::mac(commit_key.as_ref(), &[&nonce, &sealed])?;
        if !crypto::same(&expected, &commit) {
            self.guessed(false);
            let mut s = guard(&self.state);
            let attempts = s.rules.pin_attempts.max(1);
            if let Inner::Wrapped(w) = &mut s.inner {
                w.wrong = w.wrong.saturating_add(1);
                if w.wrong >= attempts {
                    // Wiped: R and the wrapped DEK go, and only the master password is left.
                    s.inner = Inner::Locked;
                    return Err(Error::Vault(VaultError::PinGone));
                }
            }
            return Err(Error::Vault(VaultError::WrongPin));
        }
        self.guessed(true);
        let plain = crypto::open(&key, &nonce, &salt, &sealed)?;
        let dek = Zeroizing::new(
            <[u8; KEY]>::try_from(plain.get(..KEY).ok_or_else(crypto::changed)?)
                .map_err(|_| crypto::changed())?,
        );
        let bound = Zeroizing::new(plain.get(KEY..).ok_or_else(crypto::changed)?.to_vec());
        // Another copy moved the vault while the PIN was hardened: this PIN is of the old one, and the moved
        // vault keeps its key and B, so nothing below would tell them apart. Nor does it move from here on,
        // until it is open: its folder's lock is held.
        let Ok(held) = self.hold_home(&home) else {
            guard(&self.state).inner = Inner::Locked;
            return Err(Error::Vault(VaultError::PasswordNeeded));
        };
        let parsed = self.read_in(&home)?;
        // The file must still be the one this B was for: one restored meanwhile by another copy has a new B,
        // and writing over it with the old one would leave a file the next start can't open.
        let id = fixed::<KEY>(&parsed.header.id)?;
        if !crypto::same(&header_check(&bound, &id, &parsed.raw)?, &parsed.header_mac) {
            guard(&self.state).inner = Inner::Locked;
            return Err(Error::Vault(VaultError::PasswordNeeded));
        }
        self.same_vault(&parsed.header)?;
        let entries = read_body(&dek, &parsed)?;
        let mut s = guard(&self.state);
        // Policy, or the PIN being turned off, may have changed while the PIN was being hardened; and the vault
        // may have moved since it was read.
        let still = matches!(&s.inner, Inner::Wrapped(w) if w.commit == commit && self.pin_alive(&s, w))
            && home == self.dir();
        if !still {
            if matches!(s.inner, Inner::Wrapped(_)) {
                s.inner = Inner::Locked;
            }
            return Err(Error::Vault(VaultError::PasswordNeeded));
        }
        let pin = s.rules.allow_pin.then_some(PinKey { salt, kdf, stretched, nfc });
        if let Some(seen) = &mut s.seen {
            seen.counter = seen.counter.max(parsed.header.counter);
        }
        s.refused = None;
        let _ = self.at(Point::Opening);
        s.inner =
            Inner::Open(Box::new(Opened { dek, bound, header: parsed.header, entries, master_at, pin }));
        drop(s);
        drop(held);
        self.prune();
        Ok(())
    }

    /// The PIN-at-start file (ADR 0027), after the checks before any prompt. Each try is counted on disk before
    /// the PIN is hardened, so stopping Shellglow halfway gives no extra try; after the allowed number the file
    /// goes and only the master password opens Shellglow.
    fn unlock_start_pin(&self, pin: &Secret) -> Result<()> {
        let needed = || Error::Vault(VaultError::PasswordNeeded);
        let ready = self.inspect().map_err(|why| refusal(&why))?;
        let h = &ready.parsed.header;
        // The folder of the vault that was checked: this try is made there, to the end.
        let home = self.home(h.version);
        self.same_vault(h)?;
        let found = if h.binding == UNBOUND { None } else { self.read_start(&home, &ready.bound, &h.id) };
        let Some(mut file) = found else {
            self.forget_start_in(&home);
            return Err(needed());
        };
        let (alive, attempts) = {
            let s = guard(&self.state);
            (
                self.start_alive(
                    &s,
                    StartInfo { since: file.since, wrong: file.wrong, moved: home != self.place.folder },
                ),
                s.rules.pin_attempts.max(1),
            )
        };
        if !alive || !file.kdf.within(self.place.floor) {
            self.forget_start_in(&home);
            return Err(needed());
        }
        file.wrong = file.wrong.saturating_add(1);
        file.check = B64.encode(start_check(&ready.bound, &file)?);
        self.write_start_in(&file, &home)?;
        let salt = fixed::<KEY>(&file.salt)?;
        let nonce = fixed::<NONCE>(&file.nonce)?;
        let sealed = B64.decode(&file.sealed).map_err(|_| crypto::changed())?;
        let commit = fixed::<MAC>(&file.commit)?;
        let stretched = crypto::stretch(ruled(pin, file.nfc).expose().as_bytes(), &salt, file.kdf)?;
        let key = start_key(&stretched, &ready.bound, &salt)?;
        let commit_key = crypto::derive(key.as_ref(), &salt, "shellglow/vault/v1/pin-start-commit")?;
        if !crypto::same(&crypto::mac(commit_key.as_ref(), &[&nonce, &sealed])?, &commit) {
            self.guessed(false);
            if file.wrong >= attempts {
                self.forget_start_in(&home);
                return Err(Error::Vault(VaultError::PinGone));
            }
            return Err(Error::Vault(VaultError::WrongPin));
        }
        self.guessed(true);
        let id = fixed::<KEY>(&h.id)?;
        let plain = crypto::open(&key, &nonce, &id, &sealed)?;
        let dek = Zeroizing::new(<[u8; KEY]>::try_from(plain.as_slice()).map_err(|_| crypto::changed())?);
        self.same_key(h, &dek)?;
        let entries = read_body(&dek, &ready.parsed)?;
        // The hours still count from the master password, by the steady clock too from now on.
        let (now_wall, now_steady) = self.now();
        let ago = u64::try_from(now_wall.saturating_sub(file.since)).unwrap_or(0);
        let master_at = (file.since, now_steady.saturating_sub(Duration::from_secs(ago)));
        // Policy, or the PIN being turned off, may have changed while the PIN was being hardened.
        // (This try is already counted: the last one allowed may still be the right one.)
        // Nor does it open a vault another copy moved meanwhile: that one has a PIN of its own. From this
        // look until the vault is open its folder's lock is held, so it doesn't move in between either.
        let held = self.hold_home(&home);
        let still = held.is_ok() && {
            let s = guard(&self.state);
            s.start.is_some_and(|i| self.start_alive(&s, StartInfo { since: file.since, wrong: 0, ..i }))
        };
        if !still {
            drop(held);
            self.forget_start_in(&home);
            return Err(needed());
        }
        // Only now is it the vault this run opened: a try that opened nothing leaves no vault to be held to.
        self.saw(h, &dek)?;
        let opened = Opened {
            dek,
            bound: ready.bound,
            header: ready.parsed.header,
            entries,
            master_at,
            pin: Some(PinKey { salt, kdf: file.kdf, stretched, nfc: file.nfc }),
        };
        let _ = self.at(Point::Opening);
        {
            let mut s = guard(&self.state);
            s.inner = Inner::Open(Box::new(opened));
            s.refused = None;
        }
        drop(held);
        self.prune();
        // The count of wrong PINs starts again.
        self.sync_start();
        Ok(())
    }

    // ---- writing ----

    /// Changes the open vault and writes it anew (a new file renamed over the old one, so a crash keeps the
    /// previous version). The change is made on a copy and encrypted under the state's lock, written to disk
    /// outside it, one writer at a time, and held only once it is on disk: on failure nothing changes.
    fn update(
        &self,
        change: impl FnOnce(&mut Header, &mut BTreeMap<String, Secret>, &Opened) -> Result<()>,
    ) -> Result<()> {
        self.update_keyed(None, change)
    }

    /// As [`Self::update`], sealed under `rekey` when given: the vault's key from then on (ADR 0022).
    fn update_keyed(
        &self,
        rekey: Option<&Key>,
        change: impl FnOnce(&mut Header, &mut BTreeMap<String, Secret>, &Opened) -> Result<()>,
    ) -> Result<()> {
        let _w = guard(&self.writing);
        let (header, entries, bytes, print) = {
            let s = guard(&self.state);
            if let Some(r) = &s.refused {
                return Err(refusal(r));
            }
            let o = match &s.inner {
                Inner::Open(o) => o,
                Inner::Missing => return Err(refusal(&VaultStatus::Missing)),
                _ => return Err(refusal(&VaultStatus::Locked)),
            };
            let (mut header, mut entries) = (o.header.clone(), o.entries.clone());
            change(&mut header, &mut entries, o)?;
            header.counter = header.counter.saturating_add(1);
            let dek = rekey.unwrap_or(&o.dek);
            let bytes = encode_file(dek, &o.bound, &header, &entries)?;
            let print = rekey.map(|k| key_print(k, &header.id)).transpose()?;
            (header, entries, bytes, print)
        };
        let home = self.home(header.version);
        let _held = self.hold_files(&home)?;
        // Another copy of Shellglow wrote a newer version meanwhile, put another vault in its place, or moved
        // this one to the new folder: never write over any of those.
        if home != self.dir() {
            return Err(Error::Vault(VaultError::ChangedElsewhere));
        }
        let on_disk = self.read_in(&home)?;
        if on_disk.header.id != header.id || on_disk.header.counter >= header.counter {
            return Err(Error::Vault(VaultError::ChangedElsewhere));
        }
        write_atomic(&home, FILE, &bytes)?;
        let mut s = guard(&self.state);
        if let Some(seen) = &mut s.seen
            && seen.id == header.id
        {
            seen.counter = header.counter;
            // Sealed under a new key: only files sealed under it are this vault's from now on.
            if let Some(print) = print {
                seen.key = print;
            }
        }
        if let Inner::Open(o) = &mut s.inner
            && o.header.id == header.id
        {
            o.header = header;
            o.entries = entries;
            if let Some(k) = rekey {
                o.dek = k.clone();
            }
        }
        Ok(())
    }

    /// Changes what the open vault holds and writes it; on failure nothing changes.
    fn change(&self, name: &str, value: Option<&Secret>) -> Result<()> {
        self.update(|_, entries, _| {
            match value {
                Some(v) => entries.insert(name.to_string(), v.clone()),
                None => entries.remove(name),
            };
            Ok(())
        })
    }

    /// Reads the file again with the open vault's key and holds what it holds from now on: the move from the
    /// keychain then reads back what was written to disk, not what is in memory (ADR 0020 D10).
    pub fn reload(&self) -> Result<()> {
        let parsed = self.read()?;
        let mut s = guard(&self.state);
        let Inner::Open(o) = &mut s.inner else { return Err(refusal(&VaultStatus::Locked)) };
        if parsed.header.id != o.header.id || parsed.header.counter < o.header.counter {
            return Err(crypto::changed());
        }
        o.entries = read_body(&o.dek, &parsed)?;
        Ok(())
    }
}

/// The whole file for this header and these entries (ADR 0020 D7).
fn encode_file(
    dek: &Key,
    bound: &[u8],
    header: &Header,
    entries: &BTreeMap<String, Secret>,
) -> Result<Vec<u8>> {
    if u32::try_from(entries.len()).map_or(true, |n| n > MOST_ENTRIES) {
        return Err(Error::Vault(VaultError::TooManyPasswords));
    }
    let raw = serde_json::to_vec(header)?;
    let len = length(&raw)?;
    let id = fixed::<KEY>(&header.id)?;
    let header_mac = header_check(bound, &id, &raw)?;
    let plain = encode(entries)?;
    let nonce = *crypto::random::<NONCE>()?;
    let body_key = crypto::derive(dek.as_ref(), &id, "shellglow/vault/v1/body")?;
    let body =
        crypto::seal(&body_key, &nonce, &[MAGIC.as_slice(), &len, &raw, &header_mac].concat(), &plain)?;
    let commit_key = crypto::derive(dek.as_ref(), &id, "shellglow/vault/v1/commit")?;
    let commit = crypto::mac(commit_key.as_ref(), &[MAGIC, &len, &raw, &header_mac, &nonce, &body])?;
    let mut bytes = Vec::with_capacity(MAGIC.len() + 4 + raw.len() + 2 * MAC + NONCE + body.len());
    for part in [MAGIC.as_slice(), &len, &raw, &header_mac, &commit, &nonce, &body] {
        bytes.extend_from_slice(part);
    }
    if u64::try_from(bytes.len()).map_or(true, |n| n > MOST_BYTES) {
        return Err(Error::Vault(VaultError::TooLarge));
    }
    Ok(bytes)
}

fn pin_key(stretched: &Key, r: &Key, salt: &[u8]) -> Result<Key> {
    let mut ikm = Zeroizing::new([0u8; 2 * KEY]);
    ikm.get_mut(..KEY).ok_or_else(crypto::changed)?.copy_from_slice(stretched.as_ref());
    ikm.get_mut(KEY..).ok_or_else(crypto::changed)?.copy_from_slice(r.as_ref());
    crypto::derive(ikm.as_ref(), salt, "shellglow/vault/v1/pin")
}

/// The DEK and B under `K_pin = HKDF-SHA-512(Argon2id(PIN) ‖ R)` (ADR 0020 D12), R new each time.
fn wrap(pin: &PinKey, o: &Opened) -> Result<Wrapped> {
    let r = crypto::random::<KEY>()?;
    let key = pin_key(&pin.stretched, &r, &pin.salt)?;
    let nonce = *crypto::random::<NONCE>()?;
    let mut plain = Zeroizing::new(Vec::with_capacity(KEY + o.bound.len()));
    plain.extend_from_slice(o.dek.as_ref());
    plain.extend_from_slice(&o.bound);
    let sealed = crypto::seal(&key, &nonce, &pin.salt, &plain)?;
    let commit_key = crypto::derive(key.as_ref(), &pin.salt, "shellglow/vault/v1/pin-commit")?;
    let commit = crypto::mac(commit_key.as_ref(), &[&nonce, &sealed])?;
    Ok(Wrapped {
        version: o.header.version,
        nfc: pin.nfc,
        salt: pin.salt,
        kdf: pin.kdf,
        r,
        nonce,
        sealed,
        commit,
        wrong: 0,
        master_at: o.master_at,
    })
}

/// The shortest PIN the rules allow, never below [`PIN_MIN`] nor above [`PIN_MOST_MIN`] (ADR 0027).
fn pin_min(rules: VaultRules) -> usize {
    rules.pin_min.clamp(PIN_MIN, PIN_MOST_MIN)
}

/// The PIN's hardened form kept in the vault (ADR 0027): its salt, hardening and Argon2id output, sealed under
/// a key from the DEK. It opens nothing by itself; it lets the PIN work again once the master password opened
/// the vault.
fn keep_pin_slot(dek: &Key, h: &Header, pin: &PinKey) -> Result<Slot> {
    let id = fixed::<KEY>(&h.id)?;
    let key = crypto::derive(dek.as_ref(), &id, "shellglow/vault/v1/pin-kept")?;
    let nonce = *crypto::random::<NONCE>()?;
    let mut plain = Zeroizing::new(Vec::with_capacity(2 * KEY + 13));
    plain.extend_from_slice(&pin.salt);
    for n in [pin.kdf.m, pin.kdf.t, pin.kdf.p] {
        plain.extend_from_slice(&n.to_le_bytes());
    }
    plain.extend_from_slice(pin.stretched.as_ref());
    // Only a PIN used in its NFC form says so: one kept by 0.1.0 reads back as the exact bytes typed.
    if pin.nfc {
        plain.push(1);
    }
    let wrapped = crypto::seal(&key, &nonce, &[PIN_KEPT.as_bytes(), &id].concat(), &plain)?;
    let commit_key = crypto::derive(dek.as_ref(), &id, "shellglow/vault/v1/pin-kept-commit")?;
    let commit = crypto::mac(commit_key.as_ref(), &[PIN_KEPT.as_bytes(), &id, &nonce, &wrapped])?;
    Ok(Slot {
        kind: PIN_KEPT.into(),
        nonce: B64.encode(nonce),
        wrapped: B64.encode(wrapped),
        commit: B64.encode(commit),
        sealed: None,
    })
}

/// The PIN kept in the vault, if there is one that is believable.
fn kept_pin(dek: &Key, h: &Header, floor: Kdf) -> Option<PinKey> {
    let s = slot(h, PIN_KEPT)?;
    let id = fixed::<KEY>(&h.id).ok()?;
    let nonce = fixed::<NONCE>(&s.nonce).ok()?;
    let wrapped = B64.decode(&s.wrapped).ok()?;
    let commit = fixed::<MAC>(&s.commit).ok()?;
    let commit_key = crypto::derive(dek.as_ref(), &id, "shellglow/vault/v1/pin-kept-commit").ok()?;
    let expected = crypto::mac(commit_key.as_ref(), &[PIN_KEPT.as_bytes(), &id, &nonce, &wrapped]).ok()?;
    if !crypto::same(&expected, &commit) {
        return None;
    }
    let key = crypto::derive(dek.as_ref(), &id, "shellglow/vault/v1/pin-kept").ok()?;
    let plain = crypto::open(&key, &nonce, &[PIN_KEPT.as_bytes(), &id].concat(), &wrapped).ok()?;
    let salt = <[u8; KEY]>::try_from(plain.get(..KEY)?).ok()?;
    let word = |at: usize| -> Option<u32> {
        Some(u32::from_le_bytes(<[u8; 4]>::try_from(plain.get(KEY + at * 4..KEY + at * 4 + 4)?).ok()?))
    };
    let kdf = Kdf { m: word(0)?, t: word(1)?, p: word(2)? };
    let stretched = Zeroizing::new(<[u8; KEY]>::try_from(plain.get(KEY + 12..2 * KEY + 12)?).ok()?);
    let nfc = match plain.get(2 * KEY + 12..)? {
        [] => false,
        [1] => true,
        _ => return None,
    };
    kdf.within(floor).then_some(PinKey { salt, kdf, stretched, nfc })
}

/// `K = HKDF-SHA-512(Argon2id(PIN) ‖ B)`: the key of the PIN-at-start file (ADR 0027).
fn start_key(stretched: &Key, bound: &[u8], salt: &[u8]) -> Result<Key> {
    let mut ikm = Zeroizing::new(Vec::with_capacity(KEY + bound.len()));
    ikm.extend_from_slice(stretched.as_ref());
    ikm.extend_from_slice(bound);
    crypto::derive(&ikm, salt, "shellglow/vault/v1/pin-start")
}

/// The PIN-at-start file's check under B, over everything in it.
fn start_check(bound: &[u8], p: &StartPin) -> Result<[u8; MAC]> {
    let id = fixed::<KEY>(&p.id)?;
    // The input rule is part of the check, through the key it is made under.
    let purpose =
        if p.nfc { "shellglow/vault/v2/pin-start-file-nfc" } else { "shellglow/vault/v1/pin-start-file" };
    let key = crypto::derive(bound, &id, purpose)?;
    let salt = fixed::<KEY>(&p.salt)?;
    let nonce = fixed::<NONCE>(&p.nonce)?;
    let commit = fixed::<MAC>(&p.commit)?;
    let sealed = B64.decode(&p.sealed).map_err(|_| crypto::changed())?;
    crypto::mac(
        key.as_ref(),
        &[
            &id,
            &salt,
            &p.kdf.m.to_le_bytes(),
            &p.kdf.t.to_le_bytes(),
            &p.kdf.p.to_le_bytes(),
            &p.since.to_le_bytes(),
            &p.wrong.to_le_bytes(),
            &nonce,
            &commit,
            &sealed,
        ],
    )
}

/// The DEK under the PIN and B, for the first unlock of a run (ADR 0027).
fn seal_start(pin: &PinKey, bound: &[u8], dek: &Key, id: &str, since: i64) -> Result<StartPin> {
    let id_bytes = fixed::<KEY>(id)?;
    let key = start_key(&pin.stretched, bound, &pin.salt)?;
    let nonce = *crypto::random::<NONCE>()?;
    let sealed = crypto::seal(&key, &nonce, &id_bytes, dek.as_ref())?;
    let commit_key = crypto::derive(key.as_ref(), &pin.salt, "shellglow/vault/v1/pin-start-commit")?;
    let commit = crypto::mac(commit_key.as_ref(), &[&nonce, &sealed])?;
    let mut file = StartPin {
        id: id.into(),
        salt: B64.encode(pin.salt),
        kdf: pin.kdf,
        since,
        wrong: 0,
        nonce: B64.encode(nonce),
        sealed: B64.encode(sealed),
        commit: B64.encode(commit),
        check: String::new(),
        nfc: pin.nfc,
    };
    file.check = B64.encode(start_check(bound, &file)?);
    Ok(file)
}

fn remove_if_there(path: &Path) -> Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

/// A file written beside the one it will replace, this account's alone; it takes that one's place only on
/// `commit`, and is removed if it never does.
struct Staged {
    temporary: PathBuf,
    folder: PathBuf,
    name: String,
    done: bool,
}

impl Staged {
    fn new(folder: &Path, name: &str, bytes: &[u8]) -> Result<Self> {
        use std::io::Write;
        let tag: String = crypto::random::<8>()?.iter().map(|b| format!("{b:02x}")).collect();
        let temporary = folder.join(format!("{name}.{tag}.tmp"));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&temporary)?;
        let staged = Self { temporary, folder: folder.to_path_buf(), name: name.to_string(), done: false };
        #[cfg(windows)]
        shellglow_osbind::make_private(&staged.temporary, false)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(staged)
    }

    fn commit(mut self) -> Result<()> {
        rename_over(&self.temporary, &self.folder.join(&self.name))?;
        self.done = true;
        #[cfg(unix)]
        if let Ok(dir) = std::fs::File::open(&self.folder) {
            let _ = dir.sync_all();
        }
        Ok(())
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        if !self.done {
            let _ = std::fs::remove_file(&self.temporary);
        }
    }
}

/// Renames `from` over `to`. On Windows a virus scanner, the search indexer or a backup tool may hold the old file
/// open for a moment (a sharing violation, seen as access denied): tried again a few times over about 250 ms.
fn rename_over(from: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    for _ in 0..5 {
        const SHARING_VIOLATION: i32 = 32;
        match std::fs::rename(from, to) {
            Err(e)
                if e.kind() == std::io::ErrorKind::PermissionDenied
                    || e.raw_os_error() == Some(SHARING_VIOLATION) =>
            {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            done => return done,
        }
    }
    std::fs::rename(from, to)
}

/// Writes `name` in `folder` by writing a new file, this account's alone, and renaming it over the old one.
fn write_atomic(folder: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    Staged::new(folder, name, bytes)?.commit()
}

/// The vault as a store of named entries, for [`super::vault::KeychainVault`] on top of it.
impl Keychain for VaultFile {
    fn get(&self, name: &str) -> Result<Option<Secret>> {
        let s = guard(&self.state);
        if let Some(r) = &s.refused {
            return Err(refusal(r));
        }
        match &s.inner {
            Inner::Open(o) => Ok(o.entries.get(name).cloned()),
            // Nothing can have been kept where there is no vault.
            Inner::Missing => Ok(None),
            _ => Err(refusal(&VaultStatus::Locked)),
        }
    }
    fn set(&self, name: &str, value: &Secret) -> Result<()> {
        self.change(name, Some(value))
    }
    fn delete(&self, name: &str) -> Result<()> {
        if matches!(guard(&self.state).inner, Inner::Missing) {
            return Ok(());
        }
        self.change(name, None)
    }
    /// In one write: a lock halfway leaves all of them or none.
    fn change_all(&self, changes: &[(&str, Option<&Secret>)]) -> Result<()> {
        if changes.iter().all(|(_, v)| v.is_none()) && matches!(guard(&self.state).inner, Inner::Missing) {
            return Ok(());
        }
        self.update(|_, entries, _| {
            for (name, value) in changes {
                match value {
                    Some(v) => entries.insert((*name).to_string(), (*v).clone()),
                    None => entries.remove(*name),
                };
            }
            Ok(())
        })
    }
    fn max_len(&self) -> usize {
        1024 * 1024
    }
}

#[cfg(test)]
#[path = "vaultfile_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "vaultmove_tests.rs"]
mod move_tests;
