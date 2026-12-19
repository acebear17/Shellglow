// SPDX-License-Identifier: GPL-3.0-only
//! KeePassXC, spoken to directly over its browser integration (ADR 0031): the same messages its browser
//! extension sends, encrypted with NaCl's `crypto_box`, over the socket (Linux) or named pipe (Windows)
//! KeePassXC opens for it. No program is started and nothing is installed: KeePassXC itself has to be open,
//! with "Browser Integration" turned on.
//!
//! Connecting asks KeePassXC to "associate" Shellglow with the open database: KeePassXC shows its own
//! dialog, where the person allows it and names it. What identifies the association (the name and a key) is
//! kept in the built-in vault, and nowhere else. KeePassXC has no way to list every entry: logins are asked
//! for one host at a time, by its address (`ssh://host[:port]`), and KeePassXC picks the entries whose URL
//! matches. A reference is `keepassxc://<entry uuid>/<the address asked>`.
//!
//! Nothing here runs while KeePassXC is turned off in Shellglow: the registry doesn't ask a provider that
//! isn't allowed, and nothing is opened before it is asked.

use super::vault::KeychainVault;
use super::{HostLogins, ProviderStatus, SecretName, SecretProvider, json, logins};
use crate::secret::{Secret, SecretRef};
use crate::{Error, Result};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use crypto_box::aead::AeadInPlace;
use crypto_box::{PublicKey, SalsaBox, SecretKey};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use zeroize::Zeroizing;

/// The name KeePassXC gave the association (the person types it in KeePassXC's dialog).
const ID: &str = "keepassxc/id";
/// The association's identification key, which KeePassXC keeps in the database and asks for again.
const KEY: &str = "keepassxc/key";

/// How long an ordinary answer may take.
const QUICK: Duration = Duration::from_secs(10);
/// How long KeePassXC's own dialog may wait for the person: allowing the association, or unlocking the
/// database to read a password.
const PERSON: Duration = Duration::from_secs(300);
/// The largest message read: a host's logins are a handful.
pub(crate) const MOST_MESSAGE: usize = 8 * 1024 * 1024;
/// Most messages KeePassXC may send unasked (it says when a database locks or opens) before the answer.
const MOST_SIGNALS: usize = 32;
/// Most entries read for one address.
const MOST_ENTRIES: usize = 512;

/// One conversation with KeePassXC: what is written, and what it answers.
pub trait KeePassXcConn: Send {
    fn send(&mut self, message: &[u8]) -> Result<()>;
    /// The next whole message KeePassXC sends, waiting at most `wait`; given up (`Error::Cancelled`) as soon as
    /// `stop` says so.
    fn receive(&mut self, wait: Duration, stop: &dyn Fn() -> bool) -> Result<Zeroizing<Vec<u8>>>;
}

/// How KeePassXC is reached: its own socket or pipe, or a stand-in in tests.
pub trait KeePassXcLink: Send + Sync {
    /// Reach the KeePassXC open for this account. `Error::NotFound` when there is none: not open, or its
    /// browser integration is off.
    fn open(&self) -> Result<Box<dyn KeePassXcConn>>;
}

/// Reaches nothing: for tests and pictures.
pub struct NoKeePassXc;

impl KeePassXcLink for NoKeePassXc {
    fn open(&self) -> Result<Box<dyn KeePassXcConn>> {
        Err(closed())
    }
}

fn closed() -> Error {
    Error::NotFound("KeePassXC isn't open, or its browser integration is off".into())
}

/// Why something asked of KeePassXC didn't work.
#[derive(Debug)]
enum Stop {
    /// KeePassXC isn't open, or its browser integration is off.
    Closed,
    /// Its database is locked.
    Locked,
    /// The person said no in KeePassXC.
    Denied,
    /// Shellglow isn't associated with the open database.
    NotAssociated,
    /// No entry matches the address.
    NoLogins,
    Error(Error),
}

impl From<Error> for Stop {
    fn from(e: Error) -> Self {
        match e {
            Error::NotFound(_) => Self::Closed,
            e => Self::Error(e),
        }
    }
}

impl Stop {
    fn status(self) -> ProviderStatus {
        match self {
            Self::Closed => ProviderStatus::NotInstalled,
            Self::Locked => ProviderStatus::SignedOut(String::new()),
            Self::Denied => ProviderStatus::Refused,
            Self::NotAssociated => ProviderStatus::NotConnected,
            Self::NoLogins => ProviderStatus::Ready,
            Self::Error(_) => ProviderStatus::Unreachable,
        }
    }

    fn error(self) -> Error {
        match self {
            Self::Closed => closed(),
            Self::Locked => Error::Auth("your KeePassXC database is locked: unlock it in KeePassXC".into()),
            Self::Denied => Error::Denied("KeePassXC didn't allow it".into()),
            Self::NotAssociated => Error::Auth("KeePassXC isn't connected yet".into()),
            Self::NoLogins => Error::NotFound("KeePassXC has no login for that host".into()),
            Self::Error(e) => e,
        }
    }
}

/// `n` + 1, as libsodium counts a nonce up (little-endian).
pub(crate) fn increment(n: &[u8; 24]) -> [u8; 24] {
    let mut out = *n;
    for b in &mut out {
        let (v, carry) = b.overflowing_add(1);
        *b = v;
        if !carry {
            break;
        }
    }
    out
}

/// Where the first whole JSON object in `buf` ends, just after its `}`. `Err` when what is there isn't one.
#[cfg(test)]
pub(crate) fn object_end(buf: &[u8]) -> std::result::Result<Option<usize>, ()> {
    Scan::default().end(buf)
}

/// Looks for where a JSON object ends in what is read, carrying on where it stopped as more comes, so what was
/// read already isn't looked at again.
#[derive(Default)]
pub(crate) struct Scan {
    /// How far it has looked.
    at: usize,
    depth: usize,
    text: bool,
    escaped: bool,
    started: bool,
}

impl Scan {
    /// Where the object `buf` starts with ends, just after its `}`. `buf` is what was given before, with more
    /// after it. `Err` when what is there isn't one.
    pub(crate) fn end(&mut self, buf: &[u8]) -> std::result::Result<Option<usize>, ()> {
        let new = buf.get(self.at..).unwrap_or_default();
        for &b in new {
            self.at = self.at.saturating_add(1);
            if !self.started {
                match b {
                    b' ' | b'\n' | b'\r' | b'\t' => continue,
                    b'{' => {
                        self.started = true;
                        self.depth = 1;
                        continue;
                    }
                    _ => return Err(()),
                }
            }
            if self.text {
                if self.escaped {
                    self.escaped = false;
                } else if b == b'\\' {
                    self.escaped = true;
                } else if b == b'"' {
                    self.text = false;
                }
                continue;
            }
            match b {
                b'"' => self.text = true,
                b'{' | b'[' => self.depth = self.depth.saturating_add(1),
                b'}' | b']' => {
                    self.depth = self.depth.saturating_sub(1);
                    if self.depth == 0 {
                        return Ok(Some(self.at));
                    }
                }
                _ => {}
            }
        }
        Ok(None)
    }
}

/// Random bytes from the system.
fn random<const N: usize>() -> Result<Zeroizing<[u8; N]>> {
    super::crypto::random::<N>().map_err(|_| Error::Protocol("no random numbers to be had".into()))
}

/// Base64 decoded into memory that is wiped, sized at once so nothing is left behind.
fn unbase64(text: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    let mut out = Zeroizing::new(Vec::with_capacity(base64::decoded_len_estimate(text.len())));
    B64.decode_vec(text, &mut out).ok()?;
    Some(out)
}

/// A JSON string for `s`, written into `out`, which has room for it (each byte at most six).
fn push_quoted(out: &mut Zeroizing<Vec<u8>>, s: &str) {
    use std::fmt::Write as _;
    out.push(b'"');
    for c in s.chars() {
        match c {
            '"' => out.extend_from_slice(b"\\\""),
            '\\' => out.extend_from_slice(b"\\\\"),
            c if u32::from(c) < 0x20 => {
                let mut e = String::with_capacity(6);
                let _ = write!(e, "\\u{:04x}", u32::from(c));
                out.extend_from_slice(e.as_bytes());
            }
            c => {
                let mut b = [0u8; 4];
                out.extend_from_slice(c.encode_utf8(&mut b).as_bytes());
            }
        }
    }
    out.push(b'"');
}

/// Room enough for JSON made of these parts, so it is never moved, leaving a copy behind.
fn room(parts: &[&str]) -> Zeroizing<Vec<u8>> {
    let size = parts.iter().map(|p| p.len().saturating_mul(6).saturating_add(2)).sum::<usize>();
    Zeroizing::new(Vec::with_capacity(size.saturating_add(256)))
}

/// A string field of a message.
fn text_of(message: &[u8], name: &str) -> Option<Secret> {
    json::field(message, name).and_then(json::string)
}

/// The address KeePassXC is asked about for a host: `ssh://host`, with its port unless it is 22.
pub fn address_for(host: &str, port: u16) -> Option<String> {
    let host = logins::host_of(host)?;
    let host = if host.contains(':') { format!("[{host}]") } else { host };
    Some(if port == 22 { format!("ssh://{host}") } else { format!("ssh://{host}:{port}") })
}

/// The entry and the address of `keepassxc://<uuid>/<address>`.
pub fn parse(reference: &str) -> Result<(&str, &str)> {
    let bad = || Error::Invalid("that isn't a valid KeePassXC reference".into());
    let rest = reference.strip_prefix("keepassxc://").ok_or_else(bad)?;
    let (uuid, address) = rest.split_once('/').ok_or_else(bad)?;
    let uuid_ok = !uuid.is_empty() && uuid.len() <= 64 && uuid.bytes().all(|b| b.is_ascii_hexdigit());
    let address_ok = address.starts_with("ssh://")
        && address.len() <= 2048
        && !address.chars().any(char::is_control)
        && logins::host_of(address).is_some();
    (uuid_ok && address_ok).then_some((uuid, address)).ok_or_else(bad)
}

/// One errand's conversation: the keys of this conversation, made for it and dropped with it.
struct Talk {
    conn: Box<dyn KeePassXcConn>,
    /// Shellglow's key for this conversation (as the browser extension makes one each time it starts).
    client: SecretKey,
    /// Encrypts to KeePassXC's key for this conversation.
    shared: SalsaBox,
    client_id: String,
}

impl Talk {
    /// Reach KeePassXC and trade this conversation's keys.
    fn start(link: &dyn KeePassXcLink, stop: &dyn Fn() -> bool) -> std::result::Result<Self, Stop> {
        let mut conn = link.open()?;
        let client = SecretKey::from(*random::<32>()?);
        let client_id = B64.encode(*random::<24>()?);
        let nonce = random::<24>()?;
        let public = B64.encode(client.public_key().as_bytes());
        let ask = format!(
            "{{\"action\":\"change-public-keys\",\"publicKey\":\"{public}\",\"nonce\":\"{}\",\"clientID\":\"{client_id}\"}}",
            B64.encode(*nonce)
        );
        conn.send(ask.as_bytes())?;
        let answer = answer_to(&mut *conn, "change-public-keys", QUICK, stop)?;
        refused(&answer)?;
        if text_of(&answer, "success").is_none_or(|s| s.expose() != "true") {
            return Err(Stop::Error(Error::Protocol("KeePassXC didn't take Shellglow's key".into())));
        }
        // Only an answer to this very question, as for every other one.
        let theirs = text_of(&answer, "nonce").and_then(|n| unbase64(n.expose().as_bytes()));
        if theirs.as_deref().map(Vec::as_slice) != Some(increment(&nonce).as_slice()) {
            return Err(Stop::Error(Error::Protocol("KeePassXC's answer isn't to this question".into())));
        }
        let host = text_of(&answer, "publicKey")
            .and_then(|k| unbase64(k.expose().as_bytes()))
            .and_then(|k| PublicKey::from_slice(&k).ok())
            .ok_or_else(|| Stop::Error(Error::Protocol("KeePassXC gave no key".into())))?;
        let shared = SalsaBox::new(&host, &client);
        Ok(Self { conn, client, shared, client_id })
    }

    /// Shellglow's key for this conversation, as text.
    fn public(&self) -> String {
        B64.encode(self.client.public_key().as_bytes())
    }

    /// Ask KeePassXC one thing: `inner` is encrypted to it, and what it answers is decrypted into memory that
    /// is wiped. `extra` goes beside the encrypted message (`"triggerUnlock":"true"`).
    fn ask(
        &mut self,
        action: &str,
        inner: &[u8],
        extra: &str,
        wait: Duration,
        stop: &dyn Fn() -> bool,
    ) -> std::result::Result<Zeroizing<Vec<u8>>, Stop> {
        let nonce = random::<24>()?;
        let mut sealed = Zeroizing::new(Vec::with_capacity(inner.len().saturating_add(16)));
        sealed.extend_from_slice(inner);
        self.shared
            .encrypt_in_place(&crypto_box::Nonce::from(*nonce), b"", &mut *sealed)
            .map_err(|_| Stop::Error(Error::Protocol("the message couldn't be encrypted".into())))?;
        let message = B64.encode(&*sealed);
        let ask = format!(
            "{{\"action\":\"{action}\",\"message\":\"{message}\",\"nonce\":\"{}\",\"clientID\":\"{}\"{extra}}}",
            B64.encode(*nonce),
            self.client_id
        );
        self.conn.send(ask.as_bytes())?;
        let answer = answer_to(&mut *self.conn, action, wait, stop)?;
        refused(&answer)?;
        let unreadable = || Stop::Error(Error::Protocol("KeePassXC's answer can't be read".into()));
        // Only an answer to this very message: one sent again later (replayed) has another nonce.
        let theirs =
            text_of(&answer, "nonce").and_then(|n| unbase64(n.expose().as_bytes())).ok_or_else(unreadable)?;
        let expected = increment(&nonce);
        if theirs.as_slice() != expected.as_slice() {
            return Err(Stop::Error(Error::Protocol("KeePassXC's answer isn't to this question".into())));
        }
        let sealed = text_of(&answer, "message").ok_or_else(unreadable)?;
        let mut plain = unbase64(sealed.expose().as_bytes()).ok_or_else(unreadable)?;
        self.shared
            .decrypt_in_place(&crypto_box::Nonce::from(expected), b"", &mut *plain)
            .map_err(|_| Stop::Error(Error::Protocol("KeePassXC's answer couldn't be decrypted".into())))?;
        refused(&plain)?;
        if text_of(&plain, "success").is_none_or(|s| s.expose() != "true") {
            return Err(unreadable());
        }
        Ok(plain)
    }
}

/// The answer to `action`, passing over what KeePassXC says unasked meanwhile (a database locked or opened).
/// `wait` is for all of it, not for each message.
fn answer_to(
    conn: &mut dyn KeePassXcConn,
    action: &str,
    wait: Duration,
    stop: &dyn Fn() -> bool,
) -> std::result::Result<Zeroizing<Vec<u8>>, Stop> {
    let started = std::time::Instant::now();
    for _ in 0..MOST_SIGNALS {
        let left = wait.saturating_sub(started.elapsed());
        if left.is_zero() {
            break;
        }
        let message = conn.receive(left, stop)?;
        if text_of(&message, "action").is_some_and(|a| a.expose() == action) {
            return Ok(message);
        }
    }
    Err(Stop::Error(Error::Protocol("KeePassXC didn't answer".into())))
}

/// The error KeePassXC answered with, if it did.
fn refused(message: &[u8]) -> std::result::Result<(), Stop> {
    let Some(code) = json::field(message, "errorCode") else { return Ok(()) };
    let code = json::string(code)
        .map_or_else(|| String::from_utf8_lossy(code).trim().to_string(), |c| c.expose().trim().to_string());
    Err(match code.as_str() {
        // DATABASE_NOT_OPENED
        "1" => Stop::Locked,
        // ACTION_CANCELLED_OR_DENIED
        "6" => Stop::Denied,
        // ASSOCIATION_FAILED, NO_SAVED_DATABASES_FOUND
        "8" | "11" => Stop::NotAssociated,
        // NO_LOGINS_FOUND
        "15" => Stop::NoLogins,
        _ => Stop::Error(Error::Protocol("KeePassXC said no".into())),
    })
}

/// The association kept: its name and identification key.
struct Association {
    id: Secret,
    key: Secret,
}

pub struct KeePassXc {
    link: Arc<dyn KeePassXcLink>,
    vault: Option<Arc<KeychainVault>>,
    /// Goes up with every lock, so an association KeePassXC allows afterwards isn't kept.
    round: AtomicU64,
    /// Held while connecting, so two connects don't keep halves of each other.
    busy: Mutex<()>,
}

impl KeePassXc {
    pub fn new(link: Arc<dyn KeePassXcLink>) -> Self {
        Self { link, vault: None, round: AtomicU64::new(0), busy: Mutex::new(()) }
    }

    /// Keep the association in the built-in vault.
    #[must_use]
    pub fn keeping(mut self, vault: Arc<KeychainVault>) -> Self {
        self.vault = Some(vault);
        self
    }

    fn association(&self) -> Result<Option<Association>> {
        let Some(vault) = &self.vault else { return Ok(None) };
        match (vault.own(ID)?, vault.own(KEY)?) {
            (Some(id), Some(key)) => Ok(Some(Association { id, key })),
            _ => Ok(None),
        }
    }

    /// Whether an association is kept.
    pub fn kept(&self) -> bool {
        self.vault.as_ref().is_some_and(|v| [ID, KEY].iter().any(|n| v.own(n).is_ok_and(|x| x.is_some())))
    }

    /// The `get-logins` message for `address`, with the `keys` KeePassXC is shown to say who is asking: sized
    /// for all of it at once, so it is never moved, leaving the association's key behind.
    fn logins_message(address: &str, a: &Association) -> Zeroizing<Vec<u8>> {
        let mut out = room(&[address, a.id.expose(), a.key.expose()]);
        out.extend_from_slice(b"{\"action\":\"get-logins\",\"url\":");
        push_quoted(&mut out, address);
        out.extend_from_slice(b",\"keys\":[{\"id\":");
        push_quoted(&mut out, a.id.expose());
        out.extend_from_slice(b",\"key\":");
        push_quoted(&mut out, a.key.expose());
        out.extend_from_slice(b"}]}");
        out
    }

    /// Ask KeePassXC whether it still knows the association.
    fn test_associate(
        talk: &mut Talk,
        a: &Association,
        stop: &dyn Fn() -> bool,
    ) -> std::result::Result<(), Stop> {
        let mut inner = room(&[a.id.expose(), a.key.expose()]);
        inner.extend_from_slice(b"{\"action\":\"test-associate\",\"id\":");
        push_quoted(&mut inner, a.id.expose());
        inner.extend_from_slice(b",\"key\":");
        push_quoted(&mut inner, a.key.expose());
        inner.push(b'}');
        talk.ask("test-associate", &inner, "", QUICK, stop).map(drop)
    }

    /// Ask KeePassXC to associate Shellglow with the open database. KeePassXC shows its own dialog; this waits
    /// for the person there, until `cancelled` says so. `Ready` means it is connected and kept; anything else
    /// says why not, and the association kept before stays as it was.
    pub fn connect(&self, cancelled: &dyn Fn() -> bool) -> Result<ProviderStatus> {
        let Some(vault) = &self.vault else {
            return Err(Error::Unsupported("keeping a KeePassXC association".into()));
        };
        let _one = self.busy.lock().unwrap_or_else(PoisonError::into_inner);
        let round = self.round.load(Ordering::Acquire);
        let stop = || cancelled() || self.round.load(Ordering::Acquire) != round;
        let kept = self.association()?;
        let made = (|| -> std::result::Result<Option<Association>, Stop> {
            let mut talk = Talk::start(&*self.link, &stop)?;
            // Connected already: KeePassXC was only closed or locked, and a second association would be one
            // more for the person to clean up there. Associated again only once KeePassXC no longer knows it.
            if let Some(a) = &kept {
                match Self::test_associate(&mut talk, a, &stop) {
                    Ok(()) => return Ok(None),
                    Err(Stop::NotAssociated) => {}
                    Err(s) => return Err(s),
                }
            }
            // A key of its own for the association: KeePassXC keeps its public half in the database.
            let id_key = SecretKey::from(*random::<32>()?);
            let key = Secret::new(B64.encode(id_key.public_key().as_bytes()));
            let public = talk.public();
            let mut inner = room(&[&public, key.expose()]);
            inner.extend_from_slice(b"{\"action\":\"associate\",\"key\":");
            push_quoted(&mut inner, &public);
            inner.extend_from_slice(b",\"idKey\":");
            push_quoted(&mut inner, key.expose());
            inner.push(b'}');
            let answer = talk.ask("associate", &inner, "", PERSON, &stop)?;
            let id = text_of(&answer, "id")
                .filter(|i| !i.is_empty())
                .ok_or_else(|| Stop::Error(Error::Protocol("KeePassXC gave no name for it".into())))?;
            Ok(Some(Association { id, key }))
        })();
        match made {
            // Asked last, with nothing kept yet: once past here, the association is kept.
            Ok(_) if stop() => Err(Error::Cancelled),
            Ok(None) => Ok(ProviderStatus::Ready),
            Ok(Some(a)) => {
                vault.keep_own_all(&[(ID, Some(&a.id)), (KEY, Some(&a.key))])?;
                Ok(ProviderStatus::Ready)
            }
            Err(Stop::Error(e)) => Err(e),
            // Said no, or the association failed: as refused.
            Err(Stop::NotAssociated) => Ok(ProviderStatus::Refused),
            Err(stop) => Ok(stop.status()),
        }
    }

    /// Forget the association. KeePassXC keeps its half until the person removes it there (Settings, Browser
    /// Integration, or the database's settings).
    pub fn forget(&self) -> Result<()> {
        self.lock();
        let _one = self.busy.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(vault) = &self.vault else { return Ok(()) };
        vault.keep_own_all(&[(ID, None), (KEY, None)])
    }

    /// The entries KeePassXC has for `address`, with their passwords, in memory that is wiped. Waits at most
    /// `wait`, and stops as soon as `cancelled` says so or the app locks.
    fn entries(
        &self,
        address: &str,
        unlock: bool,
        wait: Duration,
        cancelled: &dyn Fn() -> bool,
    ) -> std::result::Result<Zeroizing<Vec<u8>>, Stop> {
        let Some(a) = self.association()? else { return Err(Stop::NotAssociated) };
        let round = self.round.load(Ordering::Acquire);
        let stop = || cancelled() || self.round.load(Ordering::Acquire) != round;
        let mut talk = Talk::start(&*self.link, &stop)?;
        let inner = Self::logins_message(address, &a);
        // Opening the database is asked for in KeePassXC only when a password is wanted, not to list.
        let extra = if unlock { ",\"triggerUnlock\":\"true\"" } else { "" };
        talk.ask("get-logins", &inner, extra, wait, &stop)
    }

    /// The logins KeePassXC keeps for the host at `address`, reached on `port`: names and user names, never
    /// passwords. None when it isn't connected, its database is locked (said) or it has none. KeePassXC may
    /// ask the person first whether Shellglow may see them: that answer is waited for as long as a password's
    /// would be, until `cancelled` says so (the sign-in it is for went).
    pub fn logins_at(&self, address: &str, port: u16, cancelled: &dyn Fn() -> bool) -> Result<HostLogins> {
        let Some(url) = address_for(address, port) else { return Ok(HostLogins::default()) };
        // Nothing is asked before an association is kept: no conversation at all.
        if !self.kept() {
            return Ok(HostLogins::default());
        }
        let plain = match self.entries(&url, false, PERSON, cancelled) {
            Ok(p) => p,
            Err(Stop::Locked) => return Ok(HostLogins { names: Vec::new(), locked: true }),
            Err(
                Stop::NoLogins
                | Stop::NotAssociated
                | Stop::Closed
                | Stop::Denied
                | Stop::Error(Error::Cancelled),
            ) => return Ok(HostLogins::default()),
            Err(s) => return Err(s.error()),
        };
        let entries = json::field(&plain, "entries")
            .and_then(|e| json::items_at_most(e, MOST_ENTRIES))
            .ok_or_else(|| Error::Protocol("KeePassXC's list can't be read".into()))?;
        let names = entries
            .into_iter()
            .filter_map(|e| {
                let uuid = text_of(e, "uuid")?;
                let reference = format!("keepassxc://{}/{url}", uuid.expose());
                parse(&reference).ok()?;
                let label = text_of(e, "name").map_or_else(String::new, |n| n.expose().to_string());
                let mut name = SecretName::new(SecretRef::KeePassXc(reference), label);
                name.username = text_of(e, "login").map(|l| l.expose().to_string()).filter(|l| !l.is_empty());
                name.addresses = vec![url.clone()];
                Some(name)
            })
            .collect();
        Ok(HostLogins { names, locked: false })
    }
}

impl SecretProvider for KeePassXc {
    fn id(&self) -> &'static str {
        "keepassxc"
    }
    fn get(&self, reference: &SecretRef) -> Result<Secret> {
        self.get_until(reference, &|| false)
    }
    fn get_until(&self, reference: &SecretRef, cancelled: &dyn Fn() -> bool) -> Result<Secret> {
        let SecretRef::KeePassXc(r) = reference else {
            return Err(Error::Invalid("that isn't a valid KeePassXC reference".into()));
        };
        let (uuid, address) = parse(r)?;
        // A locked database is opened in KeePassXC, which asks the person: waited for, until the sign-in goes.
        let plain = self.entries(address, true, PERSON, cancelled).map_err(Stop::error)?;
        let entries = json::field(&plain, "entries")
            .and_then(|e| json::items_at_most(e, MOST_ENTRIES))
            .ok_or_else(|| Error::Protocol("KeePassXC's list can't be read".into()))?;
        entries
            .into_iter()
            .find(|e| text_of(e, "uuid").is_some_and(|u| u.expose().eq_ignore_ascii_case(uuid)))
            .and_then(|e| text_of(e, "password"))
            .filter(|p| !p.is_empty())
            .ok_or_else(|| Error::NotFound("KeePassXC doesn't have that login for this host".into()))
    }
    fn put(&self, _: &SecretRef, _: &Secret) -> Result<()> {
        super::external::read_only("KeePassXC")
    }
    fn delete(&self, _: &SecretRef) -> Result<()> {
        super::external::read_only("KeePassXC")
    }
    /// KeePassXC lists nothing whole: its logins are asked for one host at a time ([`Self::logins_at`]).
    fn list(&self) -> Result<Vec<SecretName>> {
        Ok(Vec::new())
    }
    fn logins_at(&self, address: &str, port: u16, cancelled: &dyn Fn() -> bool) -> Result<HostLogins> {
        KeePassXc::logins_at(self, address, port, cancelled)
    }
    fn status(&self) -> ProviderStatus {
        let a = match self.association() {
            Ok(Some(a)) => a,
            // Not connected yet: whether KeePassXC is there to connect to.
            Ok(None) => {
                return match self.link.open() {
                    Ok(_) => ProviderStatus::NotConnected,
                    Err(_) => ProviderStatus::NotInstalled,
                };
            }
            Err(_) => return ProviderStatus::SignedOut(String::new()),
        };
        let round = self.round.load(Ordering::Acquire);
        let stop = || self.round.load(Ordering::Acquire) != round;
        let checked =
            Talk::start(&*self.link, &stop).and_then(|mut talk| Self::test_associate(&mut talk, &a, &stop));
        match checked {
            Ok(()) => ProviderStatus::Ready,
            Err(s) => s.status(),
        }
    }
    fn lock(&self) {
        // A connect waiting for KeePassXC's dialog stops; nothing else is held between errands.
        self.round.fetch_add(1, Ordering::AcqRel);
    }
}

/// KeePassXC's own socket (Linux) or named pipe (Windows), reached on the core's runtime.
pub struct LocalKeePassXc {
    runtime: tokio::runtime::Handle,
}

impl LocalKeePassXc {
    pub fn new(runtime: tokio::runtime::Handle) -> Self {
        Self { runtime }
    }
}

trait Duplex: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send {}
impl<T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send> Duplex for T {}

type Shared = Arc<tokio::sync::Mutex<Box<dyn Duplex>>>;

/// The name of the socket KeePassXC listens on for browsers and for Shellglow.
const BROWSER_SERVER: &str = "org.keepassxc.KeePassXC.BrowserServer";

/// Where KeePassXC listens for this account, newest place first (KeePassXC 2.7.2 moved it on Linux).
#[cfg(all(unix, not(target_os = "macos")))]
fn places() -> Vec<std::path::PathBuf> {
    let user = std::env::var("USER").ok();
    places_from(dirs::runtime_dir(), dirs::home_dir(), user.as_deref())
}

/// On macOS KeePassXC listens in the account's own temporary folder (`$TMPDIR`).
#[cfg(target_os = "macos")]
fn places() -> Vec<std::path::PathBuf> {
    vec![std::env::temp_dir().join(BROWSER_SERVER)]
}

/// Where KeePassXC listens, given the runtime folder, the home folder and the user's name. Without a runtime
/// folder KeePassXC (through Qt) uses `/tmp/runtime-<user>`, and older versions `/tmp` itself: a socket there
/// is spoken to only when its other end runs as this account.
#[cfg_attr(not(all(unix, not(target_os = "macos"))), allow(dead_code))]
fn places_from(
    runtime: Option<std::path::PathBuf>,
    home: Option<std::path::PathBuf>,
    user: Option<&str>,
) -> Vec<std::path::PathBuf> {
    use std::path::PathBuf;
    const NAME: &str = BROWSER_SERVER;
    let mut all = Vec::new();
    if let Some(run) = runtime {
        all.push(run.join("app").join("org.keepassxc.KeePassXC").join(NAME));
        all.push(run.join(NAME));
    } else {
        if let Some(user) = user.filter(|u| !u.is_empty() && !u.contains(['/', '\0']) && *u != "..") {
            let run = PathBuf::from("/tmp").join(format!("runtime-{user}"));
            all.push(run.join("app").join("org.keepassxc.KeePassXC").join(NAME));
        }
        all.push(PathBuf::from("/tmp").join(NAME));
    }
    // The snap keeps it in its own folder.
    if let Some(home) = home {
        all.push(home.join("snap").join("keepassxc").join("common").join(NAME));
    }
    all
}

#[cfg(unix)]
async fn reach() -> Result<Box<dyn Duplex>> {
    // Who this process runs as: works when the process isn't dumpable, where `/proc/self` can't be read.
    let me = shellglow_osbind::effective_uid();
    for place in places() {
        let Ok(stream) = tokio::net::UnixStream::connect(&place).await else { continue };
        // Only a KeePassXC of this account: another's socket in the same place is never spoken to.
        if stream.peer_cred().is_ok_and(|c| c.uid() == me) {
            return Ok(Box::new(stream));
        }
    }
    Err(closed())
}

#[cfg(windows)]
async fn reach() -> Result<Box<dyn Duplex>> {
    let user = std::env::var("USERNAME").map_err(|_| closed())?;
    let name = format!(r"\\.\pipe\{BROWSER_SERVER}_{user}");
    let pipe = tokio::net::windows::named_pipe::ClientOptions::new().open(&name).map_err(|_| closed())?;
    // Only a KeePassXC of this account: a pipe another account made first under this name is never spoken to.
    match shellglow_osbind::pipe_server_is_mine(&pipe) {
        Ok(true) => Ok(Box::new(pipe)),
        Ok(false) => Err(closed()),
        // Never spoken to either, but not said to be closed: something is there that couldn't be checked.
        Err(e) => {
            Err(Error::Connect(format!("KeePassXC's connection couldn't be checked as this account's: {e}")))
        }
    }
}

impl LocalKeePassXc {
    /// Run `work` on the runtime and wait for it, at most `wait`, giving up as soon as `stop` says so.
    fn run<T: Send + 'static>(
        &self,
        work: impl std::future::Future<Output = Result<T>> + Send + 'static,
        wait: Duration,
        stop: &dyn Fn() -> bool,
    ) -> Result<T> {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let task = self.runtime.spawn(async move {
            let done = tokio::time::timeout(wait, work).await;
            let _ = tx.send(done.unwrap_or_else(|_| Err(Error::Connect("KeePassXC didn't answer".into()))));
        });
        loop {
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(done) => return done,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) if stop() => {
                    task.abort();
                    return Err(Error::Cancelled);
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(Error::Connect("KeePassXC didn't answer".into()));
                }
            }
        }
    }
}

impl KeePassXcLink for LocalKeePassXc {
    fn open(&self) -> Result<Box<dyn KeePassXcConn>> {
        let stream = self.run(reach(), QUICK, &|| false)?;
        Ok(Box::new(LocalConn {
            runtime: LocalKeePassXc { runtime: self.runtime.clone() },
            stream: Arc::new(tokio::sync::Mutex::new(stream)),
            rest: Some(Zeroizing::new(Vec::new())),
        }))
    }
}

struct LocalConn {
    runtime: LocalKeePassXc,
    stream: Shared,
    /// What was read past the last whole message. None once a read was given up halfway.
    rest: Option<Zeroizing<Vec<u8>>>,
}

impl KeePassXcConn for LocalConn {
    fn send(&mut self, message: &[u8]) -> Result<()> {
        use tokio::io::AsyncWriteExt as _;
        let stream = self.stream.clone();
        let message = Zeroizing::new(message.to_vec());
        self.runtime.run(
            async move {
                let mut s = stream.lock().await;
                s.write_all(&message).await?;
                s.flush().await?;
                Ok(())
            },
            QUICK,
            &|| false,
        )
    }

    fn receive(&mut self, wait: Duration, stop: &dyn Fn() -> bool) -> Result<Zeroizing<Vec<u8>>> {
        use tokio::io::AsyncReadExt as _;
        let rest = self.rest.take().ok_or_else(|| Error::Connect("KeePassXC didn't answer".into()))?;
        let stream = self.stream.clone();
        let (message, rest) = self.runtime.run(
            async move {
                let mut buf = rest;
                let mut chunk = Zeroizing::new([0u8; 16 * 1024]);
                let mut s = stream.lock().await;
                // Carries on where it stopped after each read: a large answer isn't looked through again and again.
                let mut scan = Scan::default();
                loop {
                    match scan.end(&buf) {
                        Err(()) => return Err(Error::Protocol("KeePassXC's answer can't be read".into())),
                        Ok(Some(end)) => {
                            let mut message = Zeroizing::new(Vec::with_capacity(end));
                            message.extend_from_slice(buf.get(..end).unwrap_or_default());
                            let mut rest = Zeroizing::new(Vec::with_capacity(buf.len().saturating_sub(end)));
                            rest.extend_from_slice(buf.get(end..).unwrap_or_default());
                            return Ok((message, rest));
                        }
                        Ok(None) => {}
                    }
                    let n = s.read(chunk.as_mut_slice()).await?;
                    if n == 0 {
                        return Err(Error::Connect("KeePassXC closed the connection".into()));
                    }
                    if !crate::wiped::extend_within(
                        &mut buf,
                        chunk.get(..n).unwrap_or_default(),
                        MOST_MESSAGE,
                    ) {
                        return Err(Error::Protocol("KeePassXC's answer is too large".into()));
                    }
                }
            },
            wait,
            stop,
        )?;
        self.rest = Some(rest);
        Ok(message)
    }
}

#[cfg(test)]
#[path = "keepassxc_tests.rs"]
mod tests;
