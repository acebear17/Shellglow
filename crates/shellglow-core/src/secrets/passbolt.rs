// SPDX-License-Identifier: GPL-3.0-only
//! Passbolt, spoken to directly (ADR 0023): its sign-in (GPGAuth) and the few requests that read a secret,
//! step by step as go-passbolt, Passbolt's own library for apps, takes them. OpenPGP is rPGP's, in pure
//! Rust. Nothing is ever written or changed on the server, and nothing needs installing.

use super::external::{Trouble, bad, https_address, item_id, key_block, read_only};
use super::vault::KeychainVault;
use super::{ProviderStatus, SecretName, SecretProvider, json};
use crate::secret::{Secret, SecretRef};
use crate::transfer::http::{Endpoint, HttpClient, Request};
use crate::transfer::net::{Dial, Tls};
use crate::{Error, Result};
use pgp::composed::{Deserializable, Esk, Message, SignedSecretKey, SignedSecretSubKey};
use pgp::crypto::public_key::PublicKeyAlgorithm;
use pgp::types::{KeyDetails, Password, SecretParams};
use std::cell::RefCell;
use std::collections::HashMap;
use std::future::Future;
use std::io::Read;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tokio::runtime::Handle;
use zeroize::{Zeroize, Zeroizing};

/// Most a server's answer may hold.
const MOST_ANSWER: usize = 16 << 20;
/// Most the list of every resource may hold: room for the most listed at once (`MOST_RESOURCES`), each a
/// few KiB with its metadata.
const MOST_LIST: usize = 256 << 20;
/// Most a decrypted secret or its details may hold.
const MOST_PLAIN: usize = 1 << 20;
/// Longest one request may take, from connecting to the last byte of the answer.
const WHOLE: Duration = Duration::from_secs(45);

/// One request to a Passbolt server.
pub struct WebRequest<'a> {
    pub post: bool,
    /// The path after the server's address, with its query.
    pub target: &'a str,
    /// The `Cookie` header, which holds the session.
    pub cookie: Option<&'a Secret>,
    pub csrf: Option<&'a Secret>,
    /// A JSON body (POST only).
    pub json: &'a [u8],
    /// Most the answer may hold.
    pub most: usize,
}

/// A server's whole answer.
pub struct WebAnswer {
    pub status: u16,
    /// Names in lower case. The values may hold the session, so they are kept where they are wiped.
    pub headers: Vec<(String, Secret)>,
    pub body: Zeroizing<Vec<u8>>,
}

impl WebAnswer {
    fn header<'a>(&'a self, name: &'a str) -> Option<&'a str> {
        self.all(name).next()
    }

    fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a str> {
        self.headers.iter().filter(move |(n, _)| n == name).map(|(_, v)| v.expose())
    }
}

/// How requests reach a Passbolt server. Tests give their own.
pub trait PassboltWeb: Send + Sync {
    /// Sends one request to the server at `address` (`https://host[:port][/path]`) and reads the whole
    /// answer. Blocks: call it from a thread that may wait, never from inside a running task.
    fn send(&self, address: &str, request: &WebRequest<'_>) -> Result<WebAnswer>;

    /// Sends one request without waiting for it, for what only courtesy asks (signing out).
    fn send_unwaited(&self, address: &str, request: &WebRequest<'_>) {
        let _ = self.send(address, request);
    }

    /// Lets go of the connections kept for later, whose buffers hold the last answers (a session's cookie).
    fn let_go(&self) {}
}

/// The real one: HTTPS through the connections the app makes, certificates checked by the system's rules,
/// requests run on the app's own runtime.
pub struct HttpsWeb {
    client: Arc<HttpClient>,
    runtime: Handle,
}

impl HttpsWeb {
    pub fn new(dial: Dial, runtime: Handle) -> Result<Self> {
        let client = HttpClient::new(dial, Tls::new(None)?, Duration::from_secs(30));
        Ok(Self { client: Arc::new(client), runtime })
    }

    /// The whole request as a task of its own, which gives up after [`WHOLE`].
    fn start(
        &self,
        address: &str,
        request: &WebRequest<'_>,
    ) -> Result<impl Future<Output = Result<WebAnswer>> + Send + 'static> {
        let (endpoint, base) = split_address(address)?;
        let target = format!("{base}{}", request.target);
        let method = if request.post { "POST" } else { "GET" };
        let mut headers = Headers(vec![
            ("Accept".into(), "application/json".into()),
            ("User-Agent".into(), concat!("Shellglow/", env!("CARGO_PKG_VERSION")).into()),
        ]);
        if request.post {
            headers.0.push(("Content-Type".into(), "application/json".into()));
        }
        if let Some(cookie) = request.cookie {
            headers.0.push(("Cookie".into(), cookie.expose().into()));
        }
        if let Some(csrf) = request.csrf {
            headers.0.push(("X-CSRF-Token".into(), csrf.expose().into()));
        }
        let body = Zeroizing::new(request.json.to_vec());
        let most = request.most;
        let client = self.client.clone();
        let answer = async move {
            let request = Request { method, target: &target, headers: &headers.0, body: &body };
            let mut response = client.send(&endpoint, &request).await?;
            let headers = Headers(response.take_headers());
            let said = headers.0.iter().find(|(n, _)| n.eq_ignore_ascii_case("content-length"));
            let size = said.and_then(|(_, v)| v.trim().parse::<usize>().ok()).unwrap_or(0);
            // Room for what it says it sends, within reason: more is made as it comes.
            let mut body = Zeroizing::new(Vec::with_capacity(size.min(256 * 1024)));
            loop {
                let part = Zeroizing::new(response.body.chunk(64 * 1024).await?);
                if part.is_empty() {
                    break;
                }
                if !grow(&mut body, &part, most) {
                    return Err(Error::Protocol("the server's answer is too large".into()));
                }
            }
            let headers =
                headers.0.iter().map(|(n, v)| (n.to_ascii_lowercase(), Secret::new(v.as_str()))).collect();
            Ok(WebAnswer { status: response.status, headers, body })
        };
        Ok(async move { tokio::time::timeout(WHOLE, answer).await.unwrap_or_else(|_| Err(unreachable())) })
    }
}

fn unreachable() -> Error {
    Error::Connect("Passbolt's server couldn't be reached".into())
}

/// The server and the path a Passbolt server's address may have after it.
fn split_address(address: &str) -> Result<(Endpoint, String)> {
    let address = https_address(address)?;
    let rest = address.get("https://".len()..).unwrap_or_default();
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let endpoint = Endpoint::parse(&format!("https://{host}"))?;
    let path = path.trim_end_matches('/');
    Ok((endpoint, if path.is_empty() { String::new() } else { format!("/{path}") }))
}

/// Headers whose values may hold the session: wiped when dropped.
struct Headers(Vec<(String, String)>);

impl Drop for Headers {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl PassboltWeb for HttpsWeb {
    fn send(&self, address: &str, request: &WebRequest<'_>) -> Result<WebAnswer> {
        let answer = self.start(address, request)?;
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        self.runtime.spawn(async move {
            let _ = tx.send(answer.await);
        });
        // The task gives up by itself; this only guards against a runtime that never runs it.
        rx.recv_timeout(WHOLE + Duration::from_secs(5)).map_err(|_| unreachable())?
    }

    fn send_unwaited(&self, address: &str, request: &WebRequest<'_>) {
        if let Ok(answer) = self.start(address, request) {
            // Signing out: the connection it went over isn't kept either.
            let client = self.client.clone();
            self.runtime.spawn(async move {
                let _ = answer.await;
                client.let_go_idle();
            });
        }
    }

    fn let_go(&self) {
        self.client.let_go_idle();
    }
}

/// Used where no Passbolt server is ever reached (tests and pictures).
pub struct NoWeb;

impl PassboltWeb for NoWeb {
    fn send(&self, _: &str, _: &WebRequest<'_>) -> Result<WebAnswer> {
        Err(unreachable())
    }
}

/// What signing in to Passbolt takes: where the server is, the account's private key as text, and the
/// passphrase of that key.
pub struct PassboltAccount {
    pub address: String,
    pub key: Secret,
    pub passphrase: Secret,
}

const PASSBOLT_KEY: &str = "passbolt/key";
const PASSBOLT_PASSPHRASE: &str = "passbolt/passphrase";
/// Where the account was connected, kept with its key: the key only ever goes to that server.
const PASSBOLT_ADDRESS: &str = "passbolt/address";
const PASSBOLT: super::external::Cli = super::external::Cli::words("Passbolt");

type Step<T> = std::result::Result<T, Trouble>;

/// A part of a key: the key itself, or one of its subkeys.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Part {
    Primary,
    Sub(usize),
}

/// The account's key for one errand. Each part is unlocked only when a message is for it, at most once,
/// so no passphrase derivation is spent on a part nothing needs; its secret parts are wiped when dropped.
struct Key {
    key: RefCell<SignedSecretKey>,
    passphrase: Password,
    fingerprint: String,
    /// Parts that didn't unlock, not tried again: each try costs a passphrase derivation.
    failed: RefCell<Vec<Part>>,
}

impl Key {
    fn read(armored: &Secret, passphrase: &Secret) -> Step<Self> {
        let (key, _) = SignedSecretKey::from_string(armored.expose()).map_err(|_| Trouble::Refused)?;
        let fingerprint = format!("{:X}", key.fingerprint());
        let passphrase = Password::from(passphrase.expose());
        Ok(Self { key: RefCell::new(key), passphrase, fingerprint, failed: RefCell::default() })
    }

    /// Unlock one part, if it is locked: a wrong passphrase is told apart here.
    fn unlock(&self, part: Part) -> Step<()> {
        if self.failed.try_borrow().map_err(|_| Trouble::Unknown)?.contains(&part) {
            return Err(Trouble::Refused);
        }
        let mut key = self.key.try_borrow_mut().map_err(|_| Trouble::Unknown)?;
        let pw = &self.passphrase;
        let open = match part {
            Part::Primary => {
                let k = &mut key.primary_key;
                !k.secret_params().is_encrypted() || k.remove_password(pw).is_ok()
            }
            Part::Sub(i) => key
                .secret_subkeys
                .get_mut(i)
                .is_some_and(|s| !s.key.secret_params().is_encrypted() || s.key.remove_password(pw).is_ok()),
        };
        if !open {
            self.failed.try_borrow_mut().map_err(|_| Trouble::Unknown)?.push(part);
            return Err(Trouble::Refused);
        }
        Ok(())
    }

    /// Check the passphrase on the part messages are encrypted to, as senders choose it: the newest subkey
    /// marked for encrypting, else the newest that can encrypt, else the key itself. That is the part the
    /// sign-in token is for, so it costs nothing more.
    fn check(&self) -> Step<()> {
        let part = {
            let key = self.key.try_borrow().map_err(|_| Trouble::Unknown)?;
            // rPGP can't decrypt with ElGamal.
            let usable = |s: &SignedSecretSubKey| {
                let algorithm = s.key.algorithm();
                algorithm.can_encrypt()
                    && !matches!(algorithm, PublicKeyAlgorithm::Elgamal | PublicKeyAlgorithm::ElgamalEncrypt)
            };
            let marked = |s: &SignedSecretSubKey| {
                s.signatures
                    .iter()
                    .any(|sig| sig.key_flags().encrypt_comms() || sig.key_flags().encrypt_storage())
            };
            let subs = &key.secret_subkeys;
            let sub =
                subs.iter().rposition(|s| usable(s) && marked(s)).or_else(|| subs.iter().rposition(usable));
            sub.map_or(Part::Primary, Part::Sub)
        };
        self.unlock(part)
    }

    fn decrypt(&self, armored: &[u8]) -> Step<Zeroizing<Vec<u8>>> {
        let armored = sealed_text(armored)?;
        let (message, _) = Message::from_string(armored).map_err(|_| Trouble::Unknown)?;
        let part = recipient(&message, &*self.key.try_borrow().map_err(|_| Trouble::Unknown)?)?;
        self.unlock(part)?;
        open(message, &*self.key.try_borrow().map_err(|_| Trouble::Unknown)?, armored.len())
    }
}

/// Whether a key's secret parts are all in the clear, so using it costs no passphrase derivation.
fn open_key(key: &SignedSecretKey) -> bool {
    let plain = |p: &SecretParams| matches!(p, SecretParams::Plain(_));
    plain(key.primary_key.secret_params()) && key.secret_subkeys.iter().all(|s| plain(s.key.secret_params()))
}

/// Most an encrypted message may be before it is read: a secret at its largest, armored.
const MOST_SEALED: usize = 2 * MOST_PLAIN;
/// Most keys a message may be encrypted to. Passbolt encrypts each to one.
const MOST_RECIPIENTS: usize = 4;

/// An encrypted message's text, if it isn't too large to be one Passbolt sent.
fn sealed_text(armored: &[u8]) -> Step<&str> {
    if armored.len() > MOST_SEALED {
        return Err(Trouble::Unknown);
    }
    std::str::from_utf8(armored).map_err(|_| Trouble::Unknown)
}

/// The one part of `key` a message is for. Every copy of the message's key has to name the key it is for
/// (none is for "anyone"), and only one may be for a part of `key`: each copy `key` could open is tried,
/// so a server could otherwise multiply what a read costs.
fn recipient(message: &Message<'_>, key: &SignedSecretKey) -> Step<Part> {
    let Message::Encrypted { esk, .. } = message else { return Err(Trouble::Unknown) };
    if esk.len() > MOST_RECIPIENTS {
        return Err(Trouble::Unknown);
    }
    let mut found = None;
    let mut ours = |part| if found.replace(part).is_some() { Err(Trouble::Unknown) } else { Ok(()) };
    for esk in esk {
        let Esk::PublicKeyEncryptedSessionKey(copy) = esk else { return Err(Trouble::Unknown) };
        let named = match copy.id() {
            Ok(id) => !id.is_wildcard(),
            Err(_) => matches!(copy.fingerprint(), Ok(Some(_))),
        };
        if !named {
            return Err(Trouble::Unknown);
        }
        if copy.match_identity(&key.primary_key) {
            ours(Part::Primary)?;
        }
        for (i, sub) in key.secret_subkeys.iter().enumerate() {
            if copy.match_identity(&sub.key) {
                ours(Part::Sub(i))?;
            }
        }
    }
    found.ok_or(Trouble::Unknown)
}

/// Most signatures a message may carry: each costs a hash of everything it holds.
const MOST_SIGNATURES: usize = 2;

/// What a message holds, read into memory that is wiped. The part it is for is already unlocked.
fn open(message: Message<'_>, key: &SignedSecretKey, hint: usize) -> Step<Zeroizing<Vec<u8>>> {
    match message.decrypt(&Password::empty(), key).map_err(|_| Trouble::Unknown)? {
        Message::Compressed { reader, .. } => {
            // Unfolded into memory that is wiped, and no further than a secret can be: a small message
            // mustn't unfold into a huge one. One compressed inside another is refused.
            let mut unfolding = reader.decompress().map_err(|_| Trouble::Unknown)?;
            let inner = read_wiped(&mut unfolding, hint, MOST_SEALED).ok_or(Trouble::Unknown)?;
            let message = Message::from_bytes(&inner[..]).map_err(|_| Trouble::Unknown)?;
            text(message, hint)
        }
        message => text(message, hint),
    }
}

/// The text of a message that is decrypted and unfolded: in the clear, or signed a few times at most.
fn text(mut message: Message<'_>, hint: usize) -> Step<Zeroizing<Vec<u8>>> {
    let plain = match &message {
        Message::Literal { .. } => true,
        Message::Signed { reader, .. } => {
            reader.num_signatures() <= MOST_SIGNATURES && matches!(reader.get_ref(), Message::Literal { .. })
        }
        _ => false,
    };
    if !plain {
        return Err(Trouble::Unknown);
    }
    read_wiped(&mut message, hint, MOST_PLAIN).ok_or(Trouble::Unknown)
}

/// The text inside a message encrypted to a key that is all in the clear.
fn decrypt(key: &SignedSecretKey, armored: &[u8]) -> Step<Zeroizing<Vec<u8>>> {
    let armored = sealed_text(armored)?;
    let (message, _) = Message::from_string(armored).map_err(|_| Trouble::Unknown)?;
    recipient(&message, key)?;
    open(message, key, armored.len())
}

/// Add `part` to `out`, at most `most` bytes in all. Grown by hand, so the old room is wiped as it is let go.
pub(super) fn grow(out: &mut Zeroizing<Vec<u8>>, part: &[u8], most: usize) -> bool {
    let size = out.len() + part.len();
    if size > most {
        return false;
    }
    if size > out.capacity() {
        let mut bigger = Zeroizing::new(Vec::with_capacity((out.capacity() * 2).max(size).min(most)));
        bigger.extend_from_slice(out);
        *out = bigger;
    }
    out.extend_from_slice(part);
    true
}

/// Everything `from` gives, at most `most` bytes. Every buffer it passes through is wiped.
fn read_wiped(from: &mut impl Read, hint: usize, most: usize) -> Option<Zeroizing<Vec<u8>>> {
    let mut out = Zeroizing::new(Vec::with_capacity(hint.max(64).min(most)));
    let mut chunk = Zeroizing::new([0u8; 4096]);
    loop {
        let n = from.read(&mut chunk[..]).ok()?;
        if n == 0 {
            return Some(out);
        }
        if !grow(&mut out, chunk.get(..n)?, most) {
            return None;
        }
    }
}

/// Text made of parts, at its full size at once, so that no copy is left behind while it grows.
fn joined(parts: &[&str]) -> Zeroizing<String> {
    let mut out = Zeroizing::new(String::with_capacity(parts.iter().map(|p| p.len()).sum()));
    parts.iter().for_each(|p| out.push_str(p));
    out
}

/// A signed-in session: the cookies to send back and the token that guards against forged requests.
#[derive(Clone)]
struct Session {
    cookie: Secret,
    csrf: Secret,
    /// The account's own id, which says which copy of a shared key is its own.
    user: String,
    /// Signed in for this errand, so the server has only just said it is good.
    fresh: bool,
}

/// The session signed in last, with the server and key it belongs to.
#[derive(Clone)]
struct Signed {
    address: String,
    fingerprint: String,
    session: Session,
}

/// What is kept between errands. `generation` changes whenever the account is connected or forgotten, so
/// a sign-in that was under way meanwhile isn't kept.
#[derive(Default)]
struct Kept {
    generation: u64,
    signed: Option<Signed>,
}

/// A JSON string as plain text, for what isn't secret (ids, kinds).
fn plain(value: Option<&[u8]>) -> Option<String> {
    value.and_then(json::string).map(|s| s.expose().to_string())
}

/// `name=value` of a `Set-Cookie` header.
fn cookie(header: &str) -> Option<(&str, &str)> {
    let first = header.split(';').next()?;
    let (name, value) = first.split_once('=')?;
    Some((name.trim(), value.trim()))
}

/// The value of the last cookie of that name the answer sets, leaving out one being deleted.
fn set_cookie<'a>(answer: &'a WebAnswer, names: &[&str]) -> Option<(&'a str, &'a str)> {
    answer
        .all("set-cookie")
        .filter_map(cookie)
        .filter(|(name, value)| names.contains(name) && !value.is_empty() && *value != "deleted")
        .last()
}

/// A query value's `%XX` and `+`, as Passbolt sends its sign-in token.
fn unescape(text: &str) -> Option<Zeroizing<String>> {
    let bytes = text.as_bytes();
    let mut out = Zeroizing::new(Vec::with_capacity(bytes.len()));
    let mut at = 0;
    while let Some(&b) = bytes.get(at) {
        match b {
            b'%' => {
                let hex = bytes.get(at + 1..at + 3)?;
                if !hex.iter().all(u8::is_ascii_hexdigit) {
                    return None;
                }
                out.push(u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()?);
                at += 3;
            }
            b'+' => {
                out.push(b' ');
                at += 1;
            }
            _ => {
                out.push(b);
                at += 1;
            }
        }
    }
    let text = std::str::from_utf8(&out).ok()?;
    // As go-passbolt: a space the server escaped with a backslash is a space.
    let mut clean = Zeroizing::new(String::with_capacity(text.len()));
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("\\ ") {
        clean.push_str(before);
        clean.push(' ');
        rest = after;
    }
    clean.push_str(rest);
    Some(clean)
}

/// What Passbolt's sign-in token looks like once decrypted: `gpgauthv1.3.0|36|<uuid>|gpgauthv1.3.0`, and
/// nothing else: the server hasn't proven its key, so nothing it sends is decrypted for it unless it looks
/// exactly like that.
fn token_ok(token: &str) -> bool {
    const VERSION: &str = "gpgauthv1.3.0";
    let parts: Vec<&str> = token.split('|').collect();
    let [first, length, data, last] = parts.as_slice() else { return false };
    let uuid = data.len() == 36
        && data
            .char_indices()
            .all(|(i, c)| if [8, 13, 18, 23].contains(&i) { c == '-' } else { c.is_ascii_hexdigit() });
    *first == VERSION && *last == VERSION && *length == "36" && uuid
}

/// Speaks to one server, for one errand.
struct Talk<'a> {
    web: &'a dyn PassboltWeb,
    address: &'a str,
    /// Asked before each request while connecting.
    cancelled: Option<&'a dyn Fn() -> bool>,
}

impl Talk<'_> {
    fn send(&self, session: Option<&Session>, post: bool, target: &str, json: &[u8]) -> Step<WebAnswer> {
        self.send_at_most(session, post, target, json, MOST_ANSWER)
    }

    fn send_at_most(
        &self,
        session: Option<&Session>,
        post: bool,
        target: &str,
        json: &[u8],
        most: usize,
    ) -> Step<WebAnswer> {
        if self.cancelled.is_some_and(|c| c()) {
            return Err(Trouble::Cancelled);
        }
        let request = WebRequest {
            post,
            target,
            cookie: session.map(|s| &s.cookie),
            csrf: session.map(|s| &s.csrf),
            json,
            most,
        };
        self.web.send(self.address, &request).map_err(|e| match e {
            Error::HostKey(_) => Trouble::Untrusted,
            _ => Trouble::Unreachable,
        })
    }

    /// Ask for something, and read what Passbolt wraps every answer in.
    fn ask(&self, session: &Session, target: &str) -> Step<Opened> {
        self.ask_at_most(session, target, MOST_ANSWER)
    }

    fn ask_at_most(&self, session: &Session, target: &str, most: usize) -> Step<Opened> {
        let answer = self.send_at_most(Some(session), false, target, b"", most)?;
        // The answer is kept whole rather than copied: the body is where it is in it.
        let at = opened_at(&answer)?;
        Ok(Opened { at, answer })
    }

    /// Whether the server says a session has ended, as go-passbolt's `CheckSession` asks it; `None` when its
    /// answer says neither. One that never came is an error.
    fn session_ended(&self, session: &Session) -> Step<Option<bool>> {
        let answer = self.send(Some(session), false, "/auth/is-authenticated.json", b"")?;
        match opened(&answer) {
            Ok(_) => Ok(Some(false)),
            Err(Trouble::SignedOut) => Ok(Some(true)),
            Err(Trouble::Mfa) => Err(Trouble::Mfa),
            Err(_) => Ok(None),
        }
    }

    /// Only courtesy: the server ends a session by itself before long.
    fn sign_out(&self, session: &Session) {
        let request = WebRequest {
            post: true,
            target: "/auth/logout.json",
            cookie: Some(&session.cookie),
            csrf: Some(&session.csrf),
            json: b"",
            most: MOST_ANSWER,
        };
        self.web.send_unwaited(self.address, &request);
    }

    /// GPGAuth: the server encrypts a token to the account's key; giving it back decrypted signs in.
    fn sign_in(&self, key: &Key) -> Step<Session> {
        // A wrong passphrase is told apart before any server is asked.
        key.check()?;
        let first = format!(r#"{{"gpg_auth":{{"keyid":"{}"}}}}"#, key.fingerprint);
        let answer = self.send(None, true, "/auth/login.json", first.as_bytes())?;
        let Some(sealed) = answer.header("x-gpgauth-user-auth-token") else {
            // A Passbolt server that doesn't know the key; or no Passbolt server at all.
            let enveloped = json::field(&answer.body, "header").is_some();
            return Err(if enveloped { Trouble::Refused } else { Trouble::Unreachable });
        };
        let sealed = unescape(sealed).ok_or(Trouble::Unknown)?;
        // Not encrypted to this key: then the server doesn't know it.
        let token = key.decrypt(sealed.as_bytes()).map_err(|_| Trouble::Refused)?;
        let token = std::str::from_utf8(&token).map_err(|_| Trouble::Unknown)?;
        if !token_ok(token) {
            return Err(Trouble::Unknown);
        }
        let keyid = key.fingerprint.as_str();
        let second =
            joined(&[r#"{"gpg_auth":{"keyid":""#, keyid, r#"","user_token_result":""#, token, r#""}}"#]);
        let answer = self.send(None, true, "/auth/login.json", second.as_bytes())?;
        opened(&answer).map_err(|t| if t == Trouble::Mfa { t } else { Trouble::Refused })?;
        // The session's name: today's, older versions', and the cloud's.
        let (name, value) =
            set_cookie(&answer, &["passbolt_session", "CAKEPHP", "PHPSESSID"]).ok_or(Trouble::Refused)?;
        let session_cookie = joined(&[name, "=", value]);
        let mut signed = Session {
            cookie: Secret::new(session_cookie.as_str()),
            csrf: Secret::new(""),
            user: String::new(),
            fresh: true,
        };
        drop(answer);
        // Who the account is; this answer also gives the token that guards against forged requests.
        // Not cancelled half way: without this answer's token, the session couldn't even be signed out.
        let whole = Talk { cancelled: None, ..*self };
        let who = |signed: &mut Session| -> Step<()> {
            let answer = whole.send(Some(signed), false, "/users/me.json", b"")?;
            // Taken before the answer is read: one that asks for a second step has it too, as go-passbolt does.
            if let Some((_, csrf)) = set_cookie(&answer, &["csrfToken"]) {
                signed.cookie = Secret::new(joined(&[&session_cookie, "; csrfToken=", csrf]).as_str());
                signed.csrf = Secret::new(csrf);
            }
            let me = opened(&answer)?;
            signed.user = plain(json::field(me, "id")).filter(|id| item_id(id)).ok_or(Trouble::Unknown)?;
            Ok(())
        };
        match who(&mut signed) {
            Ok(()) => Ok(signed),
            Err(trouble) => {
                // Signed in, but no further (a second step asked for, cancelled): the session isn't left open.
                self.sign_out(&signed);
                Err(trouble)
            }
        }
    }
}

/// The body of a successful answer, kept in the answer it came in.
struct Opened {
    answer: WebAnswer,
    at: std::ops::Range<usize>,
}

impl std::ops::Deref for Opened {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        self.answer.body.get(self.at.clone()).unwrap_or_default()
    }
}

/// The body of a successful answer, or why there isn't one.
fn opened(answer: &WebAnswer) -> Step<&[u8]> {
    opened_at(answer).map(|at| answer.body.get(at).unwrap_or_default())
}

/// Where the body of a successful answer is in it (nowhere when it has none), or why there isn't one. Every
/// answer comes in a `header` and a `body`.
fn opened_at(answer: &WebAnswer) -> Step<std::ops::Range<usize>> {
    let Some(header) = json::field(&answer.body, "header") else {
        return Err(match answer.status {
            401 | 403 => Trouble::SignedOut,
            404 => Trouble::NotThere,
            _ => Trouble::Unknown,
        });
    };
    if plain(json::field(header, "status")).as_deref() == Some("success") {
        return Ok(json::field_at(&answer.body, "body").unwrap_or(0..0));
    }
    let code = json::field(header, "code").and_then(|c| std::str::from_utf8(c).ok()?.parse::<u16>().ok());
    let url = plain(json::field(header, "url")).unwrap_or_default();
    Err(match code.unwrap_or(answer.status) {
        403 if url.ends_with("/mfa/verify/error.json") => Trouble::Mfa,
        401 | 403 => Trouble::SignedOut,
        404 => Trouble::NotThere,
        _ => Trouble::Unknown,
    })
}

/// Most of the organisation's keys one errand tries to decrypt.
const MOST_SHARED_KEYS: usize = 4;
/// Most keys, or copies of one, a list of the organisation's keys may name.
const MOST_KEY_LIST: usize = 1000;
/// Most resources a list may name: far more than any Passbolt holds, far fewer than a hostile answer could.
const MOST_RESOURCES: usize = 100_000;
/// Most addresses one resource's list is read for: Passbolt shows a handful.
const MOST_URIS: usize = 32;
/// Most one of them may be, armored: an RSA-4096 key is about 7 KiB.
const MOST_SHARED_KEY: usize = 64 << 10;

/// A resource's details: the resource itself (v4), or what its metadata decrypts to (v5).
enum Details<'r> {
    Plain(&'r [u8]),
    Opened(Zeroizing<Vec<u8>>),
}

impl std::ops::Deref for Details<'_> {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        match self {
            Self::Plain(resource) => resource,
            Self::Opened(details) => details,
        }
    }
}

/// The keys a resource's details (v5) are encrypted to, found as they are needed.
struct DetailKeys<'a> {
    talk: &'a Talk<'a>,
    session: &'a Session,
    key: &'a Key,
    /// The account's own copy of each of the organisation's keys, by id, still encrypted: asked for at most
    /// once per errand, and only when a resource needs one.
    copies: Option<HashMap<String, String>>,
    /// Those keys, decrypted as they are needed; `None` for one that can't be had.
    shared: HashMap<String, Option<SignedSecretKey>>,
    /// How many copies have been decrypted, whether or not a key came of it.
    tried: usize,
    /// Why the organisation's keys couldn't be had, when they couldn't.
    unavailable: Option<Trouble>,
}

impl<'a> DetailKeys<'a> {
    fn new(talk: &'a Talk<'a>, session: &'a Session, key: &'a Key) -> Self {
        Self { talk, session, key, copies: None, shared: HashMap::new(), tried: 0, unavailable: None }
    }

    /// A resource's details: in the clear (v4), or decrypted (v5).
    fn details<'r>(&mut self, resource: &'r [u8]) -> Step<Details<'r>> {
        let Some(sealed) = json::field(resource, "metadata").and_then(json::string).filter(|m| !m.is_empty())
        else {
            return Ok(Details::Plain(resource));
        };
        if plain(json::field(resource, "metadata_key_type")).as_deref() != Some("shared_key") {
            return self.key.decrypt(sealed.expose().as_bytes()).map(Details::Opened);
        }
        let id = plain(json::field(resource, "metadata_key_id")).ok_or(Trouble::Unknown)?;
        if !self.shared.contains_key(&id) {
            let found = self.shared_key(&id)?;
            self.shared.insert(id.clone(), found);
        }
        let key = self.shared.get(&id).and_then(Option::as_ref).ok_or(Trouble::Unknown)?;
        decrypt(key, sealed.expose().as_bytes()).map(Details::Opened)
    }

    /// An organisation's key for details, of which every member has a copy encrypted to their own key.
    /// `None` when there is none to be had; only a session that ended is an error.
    fn shared_key(&mut self, id: &str) -> Step<Option<SignedSecretKey>> {
        if self.copies.is_none() {
            let copies = match self.own_copies() {
                Ok(copies) => copies,
                // A server without the organisation's keys has none to give.
                Err(Trouble::NotThere) => HashMap::new(),
                Err(trouble) => {
                    self.unavailable = Some(trouble);
                    return Err(trouble);
                }
            };
            self.copies = Some(copies);
        }
        let Some(sealed) = self.copies.as_ref().and_then(|c| c.get(id)) else { return Ok(None) };
        // Passbolt has one or two; a server naming more is given no more room or time.
        if self.tried >= MOST_SHARED_KEYS {
            return Ok(None);
        }
        self.tried += 1;
        let Ok(opened) = self.key.decrypt(sealed.as_bytes()) else { return Ok(None) };
        let Some(armored) = json::field(&opened, "armored_key").and_then(json::string) else {
            return Ok(None);
        };
        if armored.expose().len() > MOST_SHARED_KEY {
            return Ok(None);
        }
        let Ok((key, _)) = SignedSecretKey::from_string(armored.expose()) else { return Ok(None) };
        // Passbolt's shared keys have no passphrase; one locked anyway would cost a derivation the server
        // chose, so it isn't used.
        Ok(open_key(&key).then_some(key))
    }

    /// The account's own copy of every key the organisation has.
    fn own_copies(&self) -> Step<HashMap<String, String>> {
        let all = self.talk.ask(self.session, "/metadata/keys.json?contain%5Bmetadata_private_keys%5D=1")?;
        let user = Some(self.session.user.as_str());
        let mut copies = HashMap::new();
        for wanted in json::items_at_most(&all, MOST_KEY_LIST).ok_or(Trouble::Unknown)? {
            let Some(id) = plain(json::field(wanted, "id")) else { continue };
            let all = json::field(wanted, "metadata_private_keys")
                .and_then(|all| json::items_at_most(all, MOST_KEY_LIST))
                .unwrap_or_default();
            let mine = all.into_iter().find(|c| plain(json::field(c, "user_id")).as_deref() == user);
            if let Some(sealed) = mine.and_then(|m| plain(json::field(m, "data"))) {
                copies.insert(id, sealed);
            }
        }
        Ok(copies)
    }
}

/// Kinds of secret that are the password alone, not a JSON object.
const PLAIN_PASSWORDS: [&str; 2] = ["password-string", "v5-password-string"];

/// Most kinds of resource remembered: Passbolt has a handful.
const MOST_KINDS: usize = 64;
/// Longest slug of a kind of resource: Passbolt's are a few words.
const MOST_SLUG: usize = 64;

/// What kind of resource each type is, by server and type id: asked once, as kinds don't change.
type Kinds = Mutex<HashMap<String, String>>;

/// The slug of a type of resource, as go-passbolt asks for it.
fn kind_of(talk: &Talk<'_>, session: &Session, kinds: &Kinds, id: &str) -> Step<Option<String>> {
    let known = format!("{} {id}", talk.address);
    if let Some(slug) = kinds.lock().unwrap_or_else(PoisonError::into_inner).get(&known) {
        return Ok(Some(slug.clone()));
    }
    // Only a slug shaped as Passbolt's are is kept, so a server can't make it hold much.
    let found = talk.ask(session, &format!("/resource-types/{id}.json"))?;
    let shaped = |s: &String| s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    let slug = plain(json::field(&found, "slug").filter(|s| s.len() <= MOST_SLUG + 2)).filter(shaped);
    if let Some(slug) = &slug {
        let mut kinds = kinds.lock().unwrap_or_else(PoisonError::into_inner);
        if kinds.len() >= MOST_KINDS {
            kinds.clear();
        }
        kinds.insert(known, slug.clone());
    }
    Ok(slug)
}

struct Asked<'a> {
    talk: &'a Talk<'a>,
    session: &'a Session,
    key: &'a Key,
    kinds: &'a Kinds,
}

fn from_secret(asked: &Asked<'_>, id: &str, resource: &[u8], field: &str) -> Step<Option<Secret>> {
    let Asked { talk, session, key, kinds } = *asked;
    let secret = talk.ask(session, &format!("/secrets/resource/{id}.json"))?;
    let sealed = json::field(&secret, "data").and_then(json::string).ok_or(Trouble::Unknown)?;
    let opened = key.decrypt(sealed.expose().as_bytes())?;
    // Its kind: the resource names its type, whose slug says what the secret is.
    let kind = match plain(json::field(resource, "resource_type_id")).filter(|t| item_id(t)) {
        Some(kind) => kind_of(talk, session, kinds, &kind)?,
        None => None,
    };
    let whole = match kind {
        Some(kind) => PLAIN_PASSWORDS.contains(&kind.as_str()),
        // Of a kind not known: the password alone unless it is a JSON object, which is never sent whole.
        None => !json::is_object(&opened),
    };
    Ok(if whole {
        (field == "password").then(|| std::str::from_utf8(&opened).ok().map(Secret::new)).flatten()
    } else {
        json::field(&opened, field).and_then(json::string)
    })
}

/// One field of a resource.
fn field_of(asked: &Asked<'_>, id: &str, field: &str) -> Step<Option<Secret>> {
    let Asked { talk, session, key, .. } = *asked;
    let resource = talk.ask(session, &format!("/resources/{id}.json"))?;
    // The password is in the secret alone: the details aren't decrypted for it.
    if field == "password" {
        return Ok(from_secret(asked, id, &resource, field)?.filter(|s| !s.is_empty()));
    }
    let mut keys = DetailKeys::new(talk, session, key);
    let details = keys.details(&resource)?;
    let from_details =
        |name: &str| json::field(&details, name).and_then(json::string).filter(|s| !s.is_empty());
    let found = match field {
        // v5 keeps a list of addresses; the first is the one shown.
        "uri" => from_details("uri")
            .or_else(|| json::field(&details, "uris").and_then(json::first).and_then(json::string)),
        // Kept in the secret when the details have none (v5, and v4's password-and-description).
        "description" => match from_details(field) {
            Some(found) => Some(found),
            None => from_secret(asked, id, &resource, field)?,
        },
        _ => from_details(field),
    };
    Ok(found.filter(|s| !s.is_empty()))
}

type Errand<'e, T> = &'e dyn Fn(&Talk<'_>, &Session, &Key) -> Step<T>;

/// Passbolt, reached directly. The account is kept in the built-in vault; the session lives only in memory.
pub struct Passbolt {
    web: Arc<dyn PassboltWeb>,
    vault: Option<Arc<KeychainVault>>,
    /// The address the settings give, which has to be the one the account was connected at.
    address: Mutex<String>,
    kept: Mutex<Kept>,
    /// Held while the account is read, connected or forgotten, so it is never read half changed. Taken
    /// before `kept`, never after it.
    accounts: Mutex<()>,
    /// One sign-in at a time: others wait for it and use the session it made.
    signing: Mutex<()>,
    kinds: Kinds,
}

impl Passbolt {
    pub fn new(web: Arc<dyn PassboltWeb>) -> Self {
        Self {
            web,
            vault: None,
            address: Mutex::default(),
            kept: Mutex::default(),
            accounts: Mutex::default(),
            signing: Mutex::default(),
            kinds: Mutex::default(),
        }
    }

    /// Keep the account in the built-in vault.
    #[must_use]
    pub fn keeping(mut self, vault: Arc<KeychainVault>) -> Self {
        self.vault = Some(vault);
        self
    }

    /// Where the settings say the server is.
    pub fn set_address(&self, address: &str) {
        *self.address.lock().unwrap_or_else(PoisonError::into_inner) = address.trim().to_string();
    }

    /// The id and field of `passbolt://id/field`.
    pub fn parse(reference: &str) -> Result<(&str, &str)> {
        let rest = reference.strip_prefix("passbolt://").unwrap_or("");
        let (id, field) = rest.split_once('/').unwrap_or((rest, "password"));
        let field_ok = matches!(field, "password" | "username" | "uri" | "name" | "description");
        (item_id(id) && field_ok).then_some((id, field)).ok_or_else(|| bad("Passbolt"))
    }

    /// The account that was connected, if one was, with the generation it belongs to. Its address is the
    /// one kept with its key: settings can be changed from outside, and the key never goes anywhere else.
    /// Settings that name another server mean it has to be connected again.
    fn account(&self) -> Result<Option<(u64, PassboltAccount)>> {
        let Some(vault) = &self.vault else { return Ok(None) };
        let _steady = self.accounts.lock().unwrap_or_else(PoisonError::into_inner);
        let generation = self.generation();
        let (Some(key), Some(passphrase)) = (vault.own(PASSBOLT_KEY)?, vault.own(PASSBOLT_PASSPHRASE)?)
        else {
            return Ok(None);
        };
        let set = self.address.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let set = (!set.is_empty()).then(|| https_address(&set).ok());
        let address = match vault.own(PASSBOLT_ADDRESS)? {
            Some(kept) => https_address(kept.expose())?,
            // Connected before the address was kept with the key: taken from the settings this once.
            None => {
                let Some(Some(address)) = set.clone() else { return Ok(None) };
                vault.keep_own(PASSBOLT_ADDRESS, &Secret::new(address.as_str()))?;
                address
            }
        };
        if set.is_some_and(|s| s.as_ref() != Some(&address)) {
            return Ok(None);
        }
        Ok(Some((generation, PassboltAccount { address, key, passphrase })))
    }

    fn generation(&self) -> u64 {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner).generation
    }

    /// Start a new generation, and let the session go: signed out without waiting for the server.
    fn end_session(&self) {
        let signed = {
            let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
            kept.generation += 1;
            kept.signed.take()
        };
        if let Some(signed) = signed {
            Talk { web: &*self.web, address: &signed.address, cancelled: None }.sign_out(&signed.session);
        }
        self.web.let_go();
    }

    /// The session kept for this account, if there is one.
    fn kept_session(&self, account: &PassboltAccount, key: &Key) -> Option<Session> {
        let kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        let signed = kept.signed.as_ref()?;
        (signed.address == account.address && signed.fingerprint == key.fingerprint)
            .then(|| Session { fresh: false, ..signed.session.clone() })
    }

    /// Keep a new session, unless the account was connected or forgotten, or the app locked, while it was
    /// made: then it is signed out. `generation` is the one seen before signing in. `connected` when the
    /// account was just connected, which starts a new generation. A session it replaces is signed out too,
    /// unless it is this account's own, which had ended.
    fn keep_session(&self, generation: u64, connected: bool, signed: Signed, talk: &Talk<'_>) -> bool {
        let (refused, replaced) = {
            let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
            if generation != kept.generation {
                (Some(signed), None)
            } else if connected {
                kept.generation += 1;
                (None, kept.signed.replace(signed))
            } else {
                let same = |o: &Signed| o.address == signed.address && o.fingerprint == signed.fingerprint;
                let old = kept.signed.take().filter(|o| !same(o));
                kept.signed = Some(signed);
                (None, old)
            }
        };
        if let Some(old) = replaced {
            Talk { address: &old.address, ..*talk }.sign_out(&old.session);
        }
        match refused {
            Some(ours) => {
                talk.sign_out(&ours.session);
                false
            }
            None => true,
        }
    }

    /// Do an errand signed in: with the session kept from before, or, when there is none or it has ended,
    /// a new one. `generation` is the one the account was read in: if it has changed, the account was
    /// connected again, forgotten or locked meanwhile, and no new session is made for it.
    fn signed_in<T>(&self, generation: u64, account: &PassboltAccount, errand: Errand<'_, T>) -> Step<T> {
        let key = Key::read(&account.key, &account.passphrase)?;
        let talk = Talk { web: &*self.web, address: &account.address, cancelled: None };
        let mut ended = None;
        if let Some(session) = self.kept_session(account, &key) {
            match errand(&talk, &session, &key) {
                // Refused: signed in again only when the session has ended, as go-passbolt checks it. One
                // still signed in was refused for another reason, which signing in again wouldn't change.
                Err(Trouble::SignedOut) => match talk.session_ended(&session)? {
                    Some(true) => ended = Some(session.cookie),
                    Some(false) => return Err(Trouble::Unknown),
                    // Can't tell: signed out, so no second session is left open when signing in again.
                    None => {
                        talk.sign_out(&session);
                        ended = Some(session.cookie);
                    }
                },
                done => return done,
            }
        }
        let session = {
            let _one = self.signing.lock().unwrap_or_else(PoisonError::into_inner);
            match self.kept_session(account, &key) {
                // Another errand signed in meanwhile.
                Some(session) if ended.as_ref() != Some(&session.cookie) => session,
                _ => {
                    if self.generation() != generation {
                        return Err(Trouble::SignedOut);
                    }
                    let session = talk.sign_in(&key)?;
                    let signed = Signed {
                        address: account.address.clone(),
                        fingerprint: key.fingerprint.clone(),
                        session: session.clone(),
                    };
                    if !self.keep_session(generation, false, signed, &talk) {
                        // Forgotten or connected again meanwhile.
                        return Err(Trouble::SignedOut);
                    }
                    session
                }
            }
        };
        errand(&talk, &session, &key)
    }

    fn connected<T>(&self, errand: Errand<'_, T>) -> Result<T> {
        let (generation, account) =
            self.account()?.ok_or_else(|| Error::Auth("connect Passbolt first".into()))?;
        self.signed_in(generation, &account, errand).map_err(|t| PASSBOLT.error(t))
    }

    /// Try an account, and keep it when Passbolt accepts it. `Ready` means it is connected; anything else
    /// says why not, and nothing is kept: an account connected before stays as it was. `cancelled` is asked
    /// before each request and once the server has answered.
    pub fn connect(&self, account: &PassboltAccount, cancelled: &dyn Fn() -> bool) -> Result<ProviderStatus> {
        self.connect_then(account, cancelled, &|| Ok(()))
    }

    /// [`connect`](Self::connect), keeping with the account whatever `commit` keeps: when that fails, the
    /// account connected before is put back as it was.
    pub fn connect_then(
        &self,
        account: &PassboltAccount,
        cancelled: &dyn Fn() -> bool,
        commit: &dyn Fn() -> Result<()>,
    ) -> Result<ProviderStatus> {
        let Some(vault) = &self.vault else {
            return Err(Error::Unsupported("keeping a Passbolt account".into()));
        };
        let address = https_address(&account.address)?;
        if account.passphrase.is_empty() {
            return Err(Error::Invalid("the passphrase of the key is needed".into()));
        }
        let account = PassboltAccount {
            address,
            key: key_block(&account.key)?,
            passphrase: account.passphrase.clone(),
        };
        let talk = Talk { web: &*self.web, address: &account.address, cancelled: Some(cancelled) };
        let key = match Key::read(&account.key, &account.passphrase) {
            Ok(key) => key,
            Err(trouble) => return Ok(PASSBOLT.status_of(trouble)),
        };
        let session = match talk.sign_in(&key) {
            Ok(session) => session,
            Err(Trouble::Cancelled) => return Err(Error::Cancelled),
            Err(trouble) => return Ok(PASSBOLT.status_of(trouble)),
        };
        let _steady = self.accounts.lock().unwrap_or_else(PoisonError::into_inner);
        // Asked last, with nothing written yet: once past here, the account is kept.
        if cancelled() {
            talk.sign_out(&session);
            return Err(Error::Cancelled);
        }
        // Locking the app meanwhile lets the session go: it starts a new generation.
        let generation = self.generation();
        let names = [PASSBOLT_KEY, PASSBOLT_PASSPHRASE, PASSBOLT_ADDRESS];
        let before = names.map(|name| vault.own(name).map(|old| (name, old)));
        let before = match before.into_iter().collect::<Result<Vec<_>>>() {
            Ok(before) => before,
            Err(e) => {
                talk.sign_out(&session);
                return Err(e);
            }
        };
        // In one write: a lock halfway leaves this account or the one before, never a mix of both.
        let address = Secret::new(account.address.as_str());
        let kept = vault
            .keep_own_all(&[
                (PASSBOLT_KEY, Some(&account.key)),
                (PASSBOLT_PASSPHRASE, Some(&account.passphrase)),
                (PASSBOLT_ADDRESS, Some(&address)),
            ])
            .and_then(|()| commit());
        if let Err(e) = kept {
            // Not kept, or the rest failed: the account connected before is put back as it was.
            let back: Vec<(&str, Option<&Secret>)> =
                before.iter().map(|(name, old)| (*name, old.as_ref())).collect();
            let _ = vault.keep_own_all(&back);
            talk.sign_out(&session);
            return Err(e);
        }
        self.set_address(&account.address);
        let signed =
            Signed { address: account.address.clone(), fingerprint: key.fingerprint.clone(), session };
        self.keep_session(generation, true, signed, &Talk { cancelled: None, ..talk });
        Ok(ProviderStatus::Ready)
    }

    /// Whether anything of an account is kept.
    pub fn kept(&self) -> bool {
        self.vault.as_ref().is_some_and(|v| {
            [PASSBOLT_KEY, PASSBOLT_PASSPHRASE, PASSBOLT_ADDRESS]
                .iter()
                .any(|n| v.own(n).is_ok_and(|x| x.is_some()))
        })
    }

    /// Forget the account that was connected, and sign its session out without waiting for the server.
    pub fn forget(&self) -> Result<()> {
        let _steady = self.accounts.lock().unwrap_or_else(PoisonError::into_inner);
        let forgotten = match &self.vault {
            Some(vault) => vault.keep_own_all(&[
                (PASSBOLT_KEY, None),
                (PASSBOLT_PASSPHRASE, None),
                (PASSBOLT_ADDRESS, None),
            ]),
            None => Ok(()),
        };
        self.kinds.lock().unwrap_or_else(PoisonError::into_inner).clear();
        self.end_session();
        forgotten
    }
}

impl SecretProvider for Passbolt {
    fn id(&self) -> &'static str {
        "passbolt"
    }
    fn get(&self, reference: &SecretRef) -> Result<Secret> {
        let SecretRef::Passbolt(r) = reference else { return Err(bad("Passbolt")) };
        let (id, field) = Self::parse(r)?;
        self.connected(&|talk, session, key| {
            field_of(&Asked { talk, session, key, kinds: &self.kinds }, id, field)
        })?
        .ok_or_else(|| Error::NotFound("Passbolt doesn't have that secret".into()))
    }
    fn put(&self, _: &SecretRef, _: &Secret) -> Result<()> {
        read_only("Passbolt")
    }
    fn delete(&self, _: &SecretRef) -> Result<()> {
        read_only("Passbolt")
    }
    fn list(&self) -> Result<Vec<SecretName>> {
        self.connected(&|talk, session, key| {
            let all = talk.ask_at_most(session, "/resources.json", MOST_LIST)?;
            let rows = json::items_at_most(&all, MOST_RESOURCES).ok_or(Trouble::Unknown)?;
            let mut keys = DetailKeys::new(talk, session, key);
            let mut names = Vec::new();
            // A list a server made too costly to read is given up, not read for ever.
            let started = std::time::Instant::now();
            for row in rows {
                if started.elapsed() > WHOLE {
                    return Err(Trouble::Unknown);
                }
                let Some(id) = plain(json::field(row, "id")).filter(|id| item_id(id)) else { continue };
                // One that can't be read is left out, not the whole list.
                let details = match keys.details(row) {
                    Ok(details) => details,
                    Err(Trouble::SignedOut) => return Err(Trouble::SignedOut),
                    // Without the organisation's keys, what they open would be left out without a word.
                    Err(trouble) if keys.unavailable.is_some() => return Err(trouble),
                    Err(_) => continue,
                };
                let Some(label) = plain(json::field(&details, "name")) else { continue };
                let reference = SecretRef::Passbolt(format!("passbolt://{id}/password"));
                let mut name = SecretName::new(reference, label);
                name.username = plain(json::field(&details, "username")).filter(|u| !u.is_empty());
                // v4 keeps one address; v5 a list of them.
                name.addresses.extend(plain(json::field(&details, "uri")));
                let listed = json::field(&details, "uris").and_then(|u| json::items_at_most(u, MOST_URIS));
                name.addresses.extend(listed.unwrap_or_default().into_iter().filter_map(|u| plain(Some(u))));
                name.addresses.retain(|a| !a.trim().is_empty());
                names.push(name);
            }
            Ok(names)
        })
    }
    /// The session goes when the app locks; the account stays in the vault, which locks with the app.
    fn lock(&self) {
        self.end_session();
    }
    fn status(&self) -> ProviderStatus {
        let (generation, account) = match self.account() {
            Ok(Some(found)) => found,
            Ok(None) => return ProviderStatus::NotConnected,
            Err(_) => return PASSBOLT.status_of(Trouble::Unknown),
        };
        // A session signed in for this check was just found good; one kept from before is asked.
        let check: Errand<'_, ()> = &|talk, session, _| {
            if session.fresh { Ok(()) } else { talk.ask(session, "/users/me.json").map(drop) }
        };
        match self.signed_in(generation, &account, check) {
            Ok(()) => ProviderStatus::Ready,
            Err(t) => PASSBOLT.status_of(t),
        }
    }
}

#[cfg(test)]
#[path = "passbolt_tests.rs"]
mod tests;
