// SPDX-License-Identifier: GPL-3.0-only
//! WebDAV servers as folders (RFC 4918, ADR 0061): Nextcloud, ownCloud, NAS boxes, Apache and nginx.
//!
//! Paths start at the folder of the address the person gave: `/` is
//! `https://cloud.example.com/remote.php/dav/files/me/`.

use super::http::{Endpoint, HttpClient, Outgoing, Request, Response};
use super::local::{partial_path, unfinished_name};
use super::net::{Dial, Tls, hex};
use super::web::{Xml, decode, encode};
use crate::fs::{BoxFuture, Capabilities, Capability, Entry, EntryKind, FileSystem, Strength, VersionToken};
use crate::secret::Secret;
use crate::{Error, Result};
use base64::Engine;
use md5::Md5;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc2822;
use zeroize::{Zeroize, Zeroizing};

const MIB: usize = 1024 * 1024;
/// The most a listing may hold. A folder of a hundred thousand files is well under it.
const MAX_LISTING: usize = 64 * MIB;
/// The most an answer that isn't a listing or a file is read: error pages.
const MAX_SMALL: usize = MIB;
/// Files being read, kept open: as many as the queue copies at once, so they do not push each other out.
const MAX_READERS: usize = 32;
/// A file up to this size is sent whole with its size. A larger one goes in pieces as it is written, which
/// most servers take; the rest need its size first and are told so.
pub const WHOLE_UP_TO: usize = 16 * MIB;

/// The properties asked for: only what is shown.
const PROPFIND: &str = concat!(
    r#"<?xml version="1.0" encoding="utf-8"?>"#,
    r#"<d:propfind xmlns:d="DAV:"><d:prop>"#,
    "<d:resourcetype/><d:getcontentlength/><d:getlastmodified/><d:getetag/>",
    "</d:prop></d:propfind>"
);

/// Where the server is and how to sign in.
#[derive(Clone, Debug)]
pub struct WebDavConfig {
    /// The folder to start from, as typed: `https://cloud.example.com/remote.php/dav/files/me`.
    pub url: String,
    pub user: String,
    /// None for a server that asks nobody to sign in.
    pub password: Option<Secret>,
    pub timeout: Duration,
}

impl WebDavConfig {
    pub fn new(url: &str, user: &str, password: Option<Secret>) -> Self {
        Self { url: url.into(), user: user.into(), password, timeout: Duration::from_secs(60) }
    }
}

/// Whether what is typed as a server's address means a connection without encryption.
#[must_use]
pub fn is_plain(url: &str) -> bool {
    split_url(url).is_ok_and(|(e, _)| !e.https)
}

/// Splits `https://host:port/some/folder` into the server and the folder, decoded, without a `/` at the end.
fn split_url(url: &str) -> Result<(Endpoint, String)> {
    let url = url.trim();
    let after = url.find("://").map_or(0, |i| i + 3);
    let (server, path) = match url.get(after..).and_then(|rest| rest.find('/')) {
        Some(i) => url.split_at(after + i),
        None => (url, ""),
    };
    if path.contains(['?', '#']) {
        return Err(Error::Invalid(format!("{url} is not the address of a folder")));
    }
    let base = decode_path(path)?;
    Ok((Endpoint::parse(server)?, base.trim_end_matches('/').to_string()))
}

/// A path as a server writes it, decoded. `+` stays a `+`: it is a space only in queries.
fn decode_path(path: &str) -> Result<String> {
    let decoded = decode(&path.replace('+', "%2B"));
    if decoded.contains(['\0', '\r', '\n']) || decoded.split('/').any(|s| s == "..") {
        return Err(Error::Protocol("the server named a file in a way that is not allowed".into()));
    }
    Ok(decoded)
}

/// How the server wants to be signed in to, once it has said.
#[derive(Clone, Debug, Default)]
enum Auth {
    /// Not asked yet: requests go without, until the server asks.
    #[default]
    Unknown,
    Basic,
    Digest(Challenge),
}

/// The hash a Digest challenge is signed with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Algorithm {
    #[default]
    Sha256,
    /// Only when the server offers nothing better (ADR 0062).
    Md5,
}

impl Algorithm {
    fn name(self) -> &'static str {
        match self {
            Self::Sha256 => "SHA-256",
            Self::Md5 => "MD5",
        }
    }

    fn hex(self, text: &[u8]) -> String {
        match self {
            Self::Sha256 => hex(&Sha256::digest(text)),
            Self::Md5 => hex(&Md5::digest(text)),
        }
    }
}

/// What a server asking for Digest sign-in gave (RFC 7616).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Challenge {
    algorithm: Algorithm,
    realm: String,
    nonce: String,
    opaque: Option<String>,
    /// Whether `qop=auth` is offered; servers that give no qop are the old RFC 2069 kind.
    qop: bool,
    /// Requests signed with this nonce so far.
    count: u32,
}

/// The ways of signing in the server offered, best first.
#[derive(Debug, PartialEq, Eq)]
enum Offer {
    Digest(Challenge),
    Basic,
    /// Digest with an algorithm Shellglow doesn't sign with, such as `SHA-512-256` or `MD5-sess`.
    OtherDigest(String),
    Other(String),
}

/// Reads one `WWW-Authenticate` value.
fn offer(value: &str) -> Offer {
    let value = value.trim();
    let (scheme, rest) = value.split_once(' ').unwrap_or((value, ""));
    if scheme.eq_ignore_ascii_case("basic") {
        return Offer::Basic;
    }
    if !scheme.eq_ignore_ascii_case("digest") {
        return Offer::Other(scheme.to_string());
    }
    let params = params(rest);
    let get = |name: &str| params.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.clone());
    let named = get("algorithm").unwrap_or_else(|| "MD5".into());
    let algorithm = if named.eq_ignore_ascii_case("SHA-256") {
        Algorithm::Sha256
    } else if named.eq_ignore_ascii_case("MD5") {
        Algorithm::Md5
    } else {
        return Offer::OtherDigest(named);
    };
    let qop = get("qop").is_some_and(|q| q.split(',').any(|q| q.trim().eq_ignore_ascii_case("auth")));
    Offer::Digest(Challenge {
        algorithm,
        realm: get("realm").unwrap_or_default(),
        nonce: get("nonce").unwrap_or_default(),
        opaque: get("opaque"),
        qop,
        count: 0,
    })
}

/// `a=b, c="d, e"` as pairs; quotes and the backslashes in them are taken away.
fn params(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    loop {
        while chars.peek().is_some_and(|c| *c == ',' || c.is_whitespace()) {
            chars.next();
        }
        let name: String = chars.by_ref().take_while(|c| *c != '=').collect();
        if name.is_empty() {
            return out;
        }
        let mut value = String::new();
        if chars.peek() == Some(&'"') {
            chars.next();
            while let Some(c) = chars.next() {
                match c {
                    '\\' => value.extend(chars.next()),
                    '"' => break,
                    c => value.push(c),
                }
            }
        } else {
            while let Some(c) = chars.next_if(|c| *c != ',') {
                value.push(c);
            }
        }
        out.push((name.trim().to_string(), value.trim().to_string()));
    }
}

/// A value for a quoted Digest parameter.
fn quoted(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

/// The `Authorization` value for one request signed with a Digest challenge.
fn digest(c: &Challenge, user: &str, password: &Secret, method: &str, uri: &str, cnonce: &str) -> String {
    // The password is in the first line: no copy of it is left behind.
    let mut first =
        Zeroizing::new(String::with_capacity(user.len() + c.realm.len() + 2 + password.expose().len()));
    for part in [user, ":", c.realm.as_str(), ":", password.expose()] {
        first.push_str(part);
    }
    let h = |text: &str| c.algorithm.hex(text.as_bytes());
    let ha1 = Zeroizing::new(h(&first));
    let ha2 = h(&format!("{method}:{uri}"));
    let nc = format!("{:08x}", c.count);
    let response = if c.qop {
        h(&format!("{}:{}:{nc}:{cnonce}:auth:{ha2}", ha1.as_str(), c.nonce))
    } else {
        h(&format!("{}:{}:{ha2}", ha1.as_str(), c.nonce))
    };
    let mut out = format!(
        r#"Digest username="{}", realm="{}", nonce="{}", uri="{}", algorithm={}, response="{response}""#,
        quoted(user),
        quoted(&c.realm),
        quoted(&c.nonce),
        quoted(uri),
        c.algorithm.name(),
    );
    if c.qop {
        out.push_str(&format!(r#", qop=auth, nc={nc}, cnonce="{cnonce}""#));
    }
    if let Some(o) = &c.opaque {
        out.push_str(&format!(r#", opaque="{}""#, quoted(o)));
    }
    out
}

fn cnonce() -> String {
    let mut b = [0u8; 16];
    // Without randomness the counter and the time still make each value differ.
    if getrandom::fill(&mut b).is_err() {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        b = t.as_nanos().to_le_bytes();
    }
    hex(&b)
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn last_part(path: &str) -> &str {
    path.trim_end_matches('/').rsplit('/').next().unwrap_or_default()
}

/// Turns a path of this place into one with exactly one `/` before each name and none at the end.
fn tidy(path: &str) -> Result<String> {
    let mut out = String::with_capacity(path.len() + 1);
    for part in path.split('/').filter(|p| !p.is_empty() && *p != ".") {
        if part == ".." {
            return Err(Error::Invalid(format!("{path} climbs out of the folder")));
        }
        out.push('/');
        out.push_str(part);
    }
    Ok(out)
}

/// What a failed answer means, for `what`.
fn failure(status: u16, what: &str) -> Error {
    match status {
        401 => Error::Auth("the server refused the user name or password".into()),
        403 => Error::Denied(what.into()),
        404 | 410 => Error::NotFound(what.into()),
        405 => Error::Unsupported(format!("the server doesn't allow that for {what}")),
        409 => Error::NotFound(format!("the folder that holds {what}")),
        412 => Error::Invalid(format!("{what} already exists")),
        411 => Error::Unsupported(format!(
            "this server needs a file's size before it is sent, so files over {} MiB can't be sent to it",
            WHOLE_UP_TO / MIB
        )),
        413 => Error::Invalid(format!("{what} is larger than the server takes")),
        423 => Error::Invalid(format!("{what} is locked on the server")),
        507 => Error::Invalid("the server has no space left".into()),
        s => Error::Protocol(format!("the server answered {s} for {what}")),
    }
}

struct Reader {
    path: String,
    offset: u64,
    response: Response,
}

/// A file being written: kept here until it is large enough to send in pieces.
#[derive(Default)]
struct Upload {
    buffer: Vec<u8>,
    total: u64,
    stream: Option<Outgoing>,
}

/// One entry of a listing, with the server's tag.
struct Found {
    path: String,
    entry: Entry,
    tag: Option<String>,
}

/// A WebDAV server as a file system.
pub struct WebDavFs {
    config: WebDavConfig,
    endpoint: Endpoint,
    /// The folder of the address, decoded, without a `/` at the end; empty for the server's root.
    base: String,
    http: HttpClient,
    auth: Mutex<Auth>,
    uploads: Mutex<HashMap<String, Arc<tokio::sync::Mutex<Upload>>>>,
    readers: Mutex<Vec<Reader>>,
}

impl WebDavFs {
    pub fn new(config: WebDavConfig, dial: Dial, tls: Tls) -> Result<Self> {
        let (endpoint, base) = split_url(&config.url)?;
        let http = HttpClient::new(dial, tls, config.timeout);
        Ok(Self {
            config,
            endpoint,
            base,
            http,
            auth: Mutex::default(),
            uploads: Mutex::default(),
            readers: Mutex::default(),
        })
    }

    /// The request target of a path of this place; folders end with `/`.
    fn target(&self, path: &str, folder: bool) -> Result<String> {
        let mut t = encode(&format!("{}{}", self.base, tidy(path)?), true);
        if t.is_empty() || folder && !t.ends_with('/') {
            t.push('/');
        }
        Ok(t)
    }

    /// The whole address of a path, for `Destination`.
    fn address(&self, path: &str, folder: bool) -> Result<String> {
        let scheme = if self.endpoint.https { "https" } else { "http" };
        Ok(format!("{scheme}://{}{}", self.endpoint.authority(), self.target(path, folder)?))
    }

    /// The path of this place an `href` of the server names, or None when it is outside the folder.
    fn path_of(&self, href: &str) -> Result<Option<String>> {
        let href = href.trim();
        let href = match href.find("://") {
            Some(i) => href.get(i + 3..).and_then(|r| r.find('/').map(|j| &r[j..])).unwrap_or("/"),
            None => href,
        };
        let decoded = decode_path(href)?;
        let Some(rest) = decoded.strip_prefix(&self.base) else { return Ok(None) };
        if !rest.is_empty() && !rest.starts_with('/') {
            return Ok(None);
        }
        Ok(Some(tidy(rest)?))
    }

    /// The `Authorization` header for a request, if the server has asked for one.
    fn authorization(&self, method: &str, target: &str) -> Option<(String, String)> {
        let password = self.config.password.as_ref()?;
        let mut auth = lock(&self.auth);
        let value = match &mut *auth {
            Auth::Unknown => return None,
            Auth::Basic => {
                let mut pair = Zeroizing::new(String::with_capacity(
                    self.config.user.len() + 1 + password.expose().len(),
                ));
                for part in [self.config.user.as_str(), ":", password.expose()] {
                    pair.push_str(part);
                }
                format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(pair.as_bytes()))
            }
            Auth::Digest(c) => {
                c.count = c.count.wrapping_add(1);
                digest(c, &self.config.user, password, method, target, &cnonce())
            }
        };
        Some(("Authorization".into(), value))
    }

    /// Learns from a 401 how to sign in. False when trying again can't help.
    fn learn(&self, response: &mut Response, tries: u8) -> Result<bool> {
        if self.config.password.is_none() {
            return Err(Error::Auth("the server asks for a user name and password".into()));
        }
        let offers: Vec<Offer> = response
            .take_headers()
            .into_iter()
            .filter(|(n, _)| n.eq_ignore_ascii_case("www-authenticate"))
            .map(|(_, v)| offer(&v))
            .collect();
        let stale = |c: &Challenge| matches!(&*lock(&self.auth), Auth::Digest(old) if old.realm == c.realm && old.nonce != c.nonce);
        let digest_with = |algorithm| {
            offers.iter().find_map(|o| match o {
                Offer::Digest(c) if c.algorithm == algorithm => Some(c),
                _ => None,
            })
        };
        // Digest SHA-256 first, then Basic, and MD5 only when the server offers nothing else (ADR 0062).
        let chosen = match digest_with(Algorithm::Sha256) {
            Some(c) => Some(c),
            None if offers.contains(&Offer::Basic) => None,
            None => digest_with(Algorithm::Md5),
        };
        let next = if let Some(c) = chosen {
            // A new nonce for the same realm is a nonce that ran out, not a refusal: tried again once.
            if tries >= 2 || tries == 1 && !stale(c) {
                return Ok(false);
            }
            Auth::Digest(c.clone())
        } else if offers.contains(&Offer::Basic) {
            if tries > 0 {
                return Ok(false);
            }
            Auth::Basic
        } else if let Some(Offer::OtherDigest(a)) = offers.iter().find(|o| matches!(o, Offer::OtherDigest(_)))
        {
            return Err(Error::Unsupported(format!(
                "the server only signs in with Digest {a}; Shellglow signs in with Basic or Digest SHA-256 or MD5"
            )));
        } else {
            let named = offers.iter().find_map(|o| match o {
                Offer::Other(s) => Some(s.as_str()),
                _ => None,
            });
            return Err(Error::Unsupported(format!(
                "the server signs in with {}; Shellglow signs in with Basic or Digest",
                named.unwrap_or("a way it doesn't name")
            )));
        };
        *lock(&self.auth) = next;
        Ok(true)
    }

    /// Sends one request, signing in when the server asks and waiting when it says it is busy.
    async fn call(
        &self,
        method: &str,
        target: &str,
        extra: &[(String, String)],
        body: &[u8],
    ) -> Result<Response> {
        let mut tries = 0;
        let mut busy = 0;
        loop {
            let mut headers = extra.to_vec();
            headers.extend(self.authorization(method, target));
            let request = Request { method, target, headers: &headers, body };
            let sent = self.http.send(&self.endpoint, &request).await;
            for (_, value) in &mut headers {
                value.zeroize();
            }
            let mut response = sent?;
            if response.status == 401 {
                let _ = response.body.all(MAX_SMALL).await;
                if self.learn(&mut response, tries)? {
                    tries += 1;
                    continue;
                }
                return Err(failure(401, target));
            }
            if matches!(response.status, 429 | 502 | 503) && busy < 3 {
                let _ = response.body.all(MAX_SMALL).await;
                tokio::time::sleep(Duration::from_millis(100 << busy)).await;
                busy += 1;
                continue;
            }
            return Ok(response);
        }
    }

    /// A request whose answer only says whether it worked.
    async fn done(
        &self,
        method: &str,
        target: &str,
        extra: &[(String, String)],
        body: &[u8],
        what: &str,
    ) -> Result<Response> {
        let mut response = self.call(method, target, extra, body).await?;
        let _ = response.body.all(MAX_SMALL).await;
        if response.status >= 300 {
            return Err(failure(response.status, what));
        }
        Ok(response)
    }

    /// The entries at `path`: the path itself with `Depth: 0`, and what is in it as well with `Depth: 1`.
    async fn propfind(&self, path: &str, depth: &str, folder: bool) -> Result<Vec<Found>> {
        let headers = [
            ("Depth".to_string(), depth.to_string()),
            ("Content-Type".to_string(), "application/xml; charset=utf-8".to_string()),
        ];
        let mut target = self.target(path, folder)?;
        let mut moved = false;
        let mut response = loop {
            let mut response = self.call("PROPFIND", &target, &headers, PROPFIND.as_bytes()).await?;
            // A folder asked for without its `/` is often sent to the address with it.
            if matches!(response.status, 301 | 302 | 307 | 308) && !moved && !target.ends_with('/') {
                let _ = response.body.all(MAX_SMALL).await;
                target.push('/');
                moved = true;
                continue;
            }
            break response;
        };
        if response.status != 207 {
            let _ = response.body.all(MAX_SMALL).await;
            return Err(failure(response.status, path));
        }
        let xml = Xml::parse(&response.body.all(MAX_LISTING).await?)?;
        let mut out = Vec::new();
        for r in xml.each("response") {
            let Some(at) = self.path_of(r.value("href"))? else { continue };
            let props = r.each("propstat").find(|p| p.value("status").split(' ').nth(1) == Some("200"));
            let Some(prop) = props.and_then(|p| p.find("prop")) else { continue };
            let folder = prop.find("resourcetype").is_some_and(|t| t.find("collection").is_some());
            let entry = Entry {
                name: last_part(&at).into(),
                kind: if folder { EntryKind::Folder } else { EntryKind::File },
                size: if folder { 0 } else { prop.value("getcontentlength").parse().unwrap_or(0) },
                modified: OffsetDateTime::parse(prop.value("getlastmodified"), &Rfc2822)
                    .ok()
                    .map(OffsetDateTime::unix_timestamp),
                mode: None,
                owner: None,
            };
            let tag = Some(prop.value("getetag").to_string()).filter(|t| !t.is_empty());
            out.push(Found { path: at, entry, tag });
        }
        Ok(out)
    }

    async fn look(&self, path: &str) -> Result<Found> {
        let at = tidy(path)?;
        let found = self.propfind(&at, "0", false).await?;
        let mut found =
            found.into_iter().find(|f| f.path == at).ok_or_else(|| Error::NotFound(path.into()))?;
        if at.is_empty() {
            found.entry.name = "/".into();
        }
        Ok(found)
    }

    async fn list_at(&self, path: &str) -> Result<Vec<Entry>> {
        let at = tidy(path)?;
        let found = self.propfind(&at, "1", true).await?;
        if found.len() == 1 && found.iter().all(|f| f.path == at && f.entry.kind == EntryKind::File) {
            return Err(Error::Invalid(format!("{path} is a file, not a folder")));
        }
        let shown =
            |f: &Found| f.path != at && !f.entry.name.is_empty() && unfinished_name(&f.entry.name).is_none();
        Ok(found.into_iter().filter(shown).map(|f| f.entry).collect())
    }

    async fn open(&self, path: &str, offset: u64) -> Result<Option<Response>> {
        let target = self.target(path, false)?;
        let range = [("Range".to_string(), format!("bytes={offset}-"))];
        let extra = if offset > 0 { &range[..] } else { &[] };
        let mut response = self.call("GET", &target, extra, &[]).await?;
        if response.status == 416 {
            let _ = response.body.all(MAX_SMALL).await;
            return Ok(None);
        }
        if response.status >= 300 {
            let _ = response.body.all(MAX_SMALL).await;
            return Err(failure(response.status, path));
        }
        if offset > 0 && response.status != 206 {
            return Err(Error::Unsupported("this server cannot read from the middle of a file".into()));
        }
        Ok(Some(response))
    }

    async fn read_at(&self, path: &str, offset: u64, len: usize) -> Result<Vec<u8>> {
        let parked = {
            let mut readers = lock(&self.readers);
            let at = readers.iter().position(|r| r.path == path && r.offset == offset);
            at.map(|i| readers.remove(i).response)
        };
        let mut fresh = parked.is_none();
        let mut response = match parked {
            Some(r) => r,
            None => match self.open(path, offset).await? {
                Some(r) => r,
                None => return Ok(Vec::new()),
            },
        };
        let mut out = Vec::with_capacity(len.min(MIB));
        while out.len() < len {
            match response.body.chunk(len - out.len()).await {
                Ok(more) if more.is_empty() => return Ok(out),
                Ok(more) => out.extend_from_slice(&more),
                Err(e) if fresh => return Err(e),
                // A kept answer the server stopped sending: asked again from here.
                Err(_) => {
                    fresh = true;
                    match self.open(path, offset + out.len() as u64).await? {
                        Some(r) => response = r,
                        None => return Ok(out),
                    }
                }
            }
        }
        let mut readers = lock(&self.readers);
        if readers.len() >= MAX_READERS {
            readers.remove(0);
        }
        readers.push(Reader { path: path.into(), offset: offset + out.len() as u64, response });
        Ok(out)
    }

    fn upload(&self, path: &str) -> Option<Arc<tokio::sync::Mutex<Upload>>> {
        lock(&self.uploads).get(path).cloned()
    }

    /// Lets go of an upload; a body being sent is cut off, so the server keeps nothing of it.
    fn abandon(&self, path: &str) -> bool {
        lock(&self.uploads).remove(path).is_some()
    }

    /// The headers of a `PUT`; `new` refuses to replace anything there.
    fn put_headers(new: bool) -> Vec<(String, String)> {
        let mut h = vec![("Content-Type".to_string(), "application/octet-stream".to_string())];
        if new {
            h.push(("If-None-Match".into(), "*".into()));
        }
        h
    }

    async fn write_at(&self, path: &str, offset: u64, data: &[u8]) -> Result<()> {
        // A file sent in pieces goes under a hidden name beside its place, and is moved there once whole.
        let target = self.target(&partial_path(path), false)?;
        if offset == 0 {
            self.abandon(path);
            lock(&self.uploads).insert(path.into(), Arc::default());
        }
        let refuse = || Error::Unsupported("a file here cannot be continued from the middle".into());
        let upload = self.upload(path).ok_or_else(refuse)?;
        let mut upload = upload.lock().await;
        if upload.total != offset {
            return Err(refuse());
        }
        upload.total += data.len() as u64;
        if upload.stream.is_none() && upload.buffer.len() + data.len() <= WHOLE_UP_TO {
            upload.buffer.extend_from_slice(data);
            return Ok(());
        }
        if upload.stream.is_none() {
            let mut headers = Self::put_headers(false);
            headers.extend(self.authorization("PUT", &target));
            let request = Request { method: "PUT", target: &target, headers: &headers, body: &[] };
            let begun = self.http.begin(&self.endpoint, &request).await;
            for (_, value) in &mut headers {
                value.zeroize();
            }
            upload.stream = Some(begun?);
            let buffer = std::mem::take(&mut upload.buffer);
            self.send_piece(&mut upload, &buffer, path).await?;
        }
        self.send_piece(&mut upload, data, path).await
    }

    /// Sends a piece of a body being sent; when the server stopped listening, says why it did.
    async fn send_piece(&self, upload: &mut Upload, data: &[u8], path: &str) -> Result<()> {
        let Some(stream) = upload.stream.as_mut() else { return Ok(()) };
        if stream.send(data).await.is_ok() {
            return Ok(());
        }
        let refused = match upload.stream.take() {
            Some(s) => s.end().await,
            None => return Err(Error::Protocol("the upload was cut off".into())),
        };
        self.abandon(path);
        Err(match refused {
            Ok(mut r) => {
                let _ = r.body.all(MAX_SMALL).await;
                failure(r.status, path)
            }
            Err(e) => e,
        })
    }

    async fn finish_upload(&self, path: &str, new: bool) -> Result<()> {
        let target = self.target(path, false)?;
        let upload = self.upload(path).ok_or_else(|| crate::fs::vanished(path))?;
        let mut upload = upload.lock().await;
        let Some(stream) = upload.stream.take() else {
            let buffer = std::mem::take(&mut upload.buffer);
            let sent = self.done("PUT", &target, &Self::put_headers(new), &buffer, path).await;
            upload.buffer = buffer;
            drop(upload);
            // Kept after a lost connection, so that finishing again sends it again.
            if sent.is_ok() || !matches!(sent, Err(Error::Io(_) | Error::Protocol(_))) {
                self.abandon(path);
            }
            return sent.map(drop);
        };
        // What was sent in pieces can't be sent again: from here, only the hidden file is left.
        drop(upload);
        self.abandon(path);
        let partial = partial_path(path);
        let sent = match stream.end().await {
            Ok(mut r) => {
                let _ = r.body.all(MAX_SMALL).await;
                if r.status < 300 { Ok(()) } else { Err(failure(r.status, path)) }
            }
            Err(e) => Err(e),
        };
        let placed = match sent {
            Ok(()) => self.put_in_place(&partial, path, !new).await,
            Err(e) => Err(e),
        };
        if placed.is_err() {
            let _ = self.remove_at(&partial, false).await;
        }
        placed
    }

    /// Moves a file sent under a hidden name to its place; `replace` lets it take the place of what is there.
    async fn put_in_place(&self, from: &str, to: &str, replace: bool) -> Result<()> {
        let headers = [
            ("Destination".to_string(), self.address(to, false)?),
            ("Overwrite".to_string(), if replace { "T" } else { "F" }.to_string()),
        ];
        let mut response = self.call("MOVE", &self.target(from, false)?, &headers, &[]).await?;
        let _ = response.body.all(MAX_SMALL).await;
        match response.status {
            s if s < 300 => Ok(()),
            404 => Err(crate::fs::vanished(to)),
            s => Err(failure(s, to)),
        }
    }

    async fn make(&self, path: &str) -> Result<()> {
        let at = tidy(path)?;
        if at.is_empty() {
            return Err(Error::Invalid("the folder needs a name".into()));
        }
        let mut response = self.call("MKCOL", &self.target(&at, true)?, &[], &[]).await?;
        let _ = response.body.all(MAX_SMALL).await;
        match response.status {
            s if s < 300 => Ok(()),
            405 => Err(Error::Invalid(format!("{path} already exists"))),
            s => Err(failure(s, path)),
        }
    }

    /// `MOVE` or `COPY` to a name nothing has: the server refuses in the same step when it is taken.
    async fn move_or_copy(&self, method: &str, from: &str, to: &str) -> Result<()> {
        let (source, target) = (tidy(from)?, tidy(to)?);
        if source.is_empty() || target.is_empty() {
            return Err(Error::Invalid("the starting folder can't be moved or copied".into()));
        }
        if source == target {
            return if method == "MOVE" {
                Ok(())
            } else {
                Err(Error::Invalid(format!("{to} already exists")))
            };
        }
        if target.starts_with(&format!("{source}/")) {
            return Err(Error::Invalid("a folder cannot be moved into itself".into()));
        }
        let folder = self.look(&source).await?.entry.kind == EntryKind::Folder;
        let headers = [
            ("Destination".to_string(), self.address(&target, folder)?),
            ("Overwrite".to_string(), "F".to_string()),
        ];
        let mut response = self.call(method, &self.target(&source, folder)?, &headers, &[]).await?;
        let _ = response.body.all(MAX_SMALL).await;
        match response.status {
            s if s < 300 => Ok(()),
            412 => Err(Error::Invalid(format!("{to} already exists"))),
            // Some servers answer for the destination's folder.
            409 => Err(Error::NotFound(format!("the folder that holds {to}"))),
            s => Err(failure(s, from)),
        }
    }

    async fn remove_at(&self, path: &str, is_folder: bool) -> Result<()> {
        let at = tidy(path)?;
        if at.is_empty() {
            return Err(Error::Denied("the starting folder cannot be removed".into()));
        }
        // A folder goes with everything in it: WebDAV removes a collection whole.
        self.done("DELETE", &self.target(&at, is_folder)?, &[], &[], path).await.map(drop)
    }
}

impl FileSystem for WebDavFs {
    fn label(&self) -> String {
        self.endpoint.host.clone()
    }
    fn protocol(&self) -> &'static str {
        "webdav"
    }
    fn identity(&self) -> String {
        let e = &self.endpoint;
        let scheme = if e.https { "https" } else { "http" };
        format!("webdav {scheme}://{}:{}{}", e.host.to_lowercase(), e.port, self.base)
    }
    fn home(&self) -> BoxFuture<'_, Result<String>> {
        Box::pin(async { Ok("/".into()) })
    }
    fn real_path<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            let at = tidy(path)?;
            Ok(if at.is_empty() { "/".into() } else { at })
        })
    }
    fn list<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Vec<Entry>>> {
        Box::pin(self.list_at(path))
    }
    fn stat<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Entry>> {
        Box::pin(async move { Ok(self.look(path).await?.entry) })
    }
    fn read<'a>(&'a self, path: &'a str, offset: u64, len: usize) -> BoxFuture<'a, Result<Vec<u8>>> {
        Box::pin(self.read_at(path, offset, len))
    }
    fn done_reading<'a>(&'a self, path: &'a str) -> BoxFuture<'a, ()> {
        Box::pin(async move { lock(&self.readers).retain(|r| r.path != path) })
    }
    fn write<'a>(&'a self, path: &'a str, offset: u64, data: &'a [u8]) -> BoxFuture<'a, Result<()>> {
        Box::pin(self.write_at(path, offset, data))
    }
    fn finish<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(self.finish_upload(path, false))
    }
    fn finish_new<'a>(&'a self, path: &'a str, _mode: Option<u32>) -> BoxFuture<'a, Result<()>> {
        Box::pin(self.finish_upload(path, true))
    }
    fn discard_unfinished<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<()>> {
        // What was kept here, or the body being sent, is let go, and the hidden file a larger one went to.
        Box::pin(async move {
            self.abandon(path);
            match self.remove_at(&partial_path(path), false).await {
                Ok(()) | Err(Error::NotFound(_)) => Ok(()),
                Err(e) => Err(e),
            }
        })
    }
    fn mkdir<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(self.make(path))
    }
    fn rename<'a>(&'a self, from: &'a str, to: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(self.move_or_copy("MOVE", from, to))
    }
    fn rename_new<'a>(&'a self, from: &'a str, to: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(self.move_or_copy("MOVE", from, to))
    }
    fn remove<'a>(&'a self, path: &'a str, is_folder: bool) -> BoxFuture<'a, Result<()>> {
        Box::pin(self.remove_at(path, is_folder))
    }
    fn chmod<'a>(&'a self, _: &'a str, _: u32) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Err(Error::Unsupported("WebDAV servers have no file permissions".into())) })
    }
    fn set_modified<'a>(&'a self, _: &'a str, _: i64) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Err(Error::Unsupported("WebDAV servers set their own dates".into())) })
    }
    fn capabilities(&self) -> Capabilities {
        Capabilities::basic().with([
            Capability::RandomAccess,
            Capability::ServerSideCopy,
            Capability::ExclusiveRename,
        ])
    }
    fn version<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<VersionToken>> {
        Box::pin(async move {
            let found = self.look(path).await?;
            let base = VersionToken::from_entry(&found.entry);
            // A weak tag (`W/"…"`) may stay the same when the file changes a little.
            let strong = found.tag.as_deref().is_some_and(|t| !t.starts_with("W/"));
            let strength = if strong { Strength::Strong } else { base.strength };
            Ok(VersionToken { tag: found.tag, strength, ..base })
        })
    }
    fn copy_within<'a>(&'a self, from: &'a str, to: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(self.move_or_copy("COPY", from, to))
    }
}

#[cfg(test)]
mod tests;
