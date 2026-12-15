// SPDX-License-Identifier: GPL-3.0-only
//! Azure Blob Storage as folders: `/container/folder/file` (ADR 0061).
//!
//! Signed in with the account key (Shared Key) or a SAS token. Microsoft Entra ID is left for its own ADR: the
//! ways of signing in are a list, so it can be added as one more.

use super::http::{Endpoint, HttpClient, Request, Response};
use super::local::unfinished_name;
use super::net::{Clock, Dial, Tls};
use super::web::{Xml, encode, encode_query, escape, hmac, split_url};
use crate::fs::{
    BoxFuture, Capabilities, Capability, Entry, EntryKind, FileSystem, Strength, VersionToken, join, parent,
};
use crate::secret::Secret;
use crate::{Error, Result};
use base64::Engine;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc2822;
use zeroize::{Zeroize, Zeroizing};

#[cfg(test)]
mod tests;

/// The version of the REST API every request asks for.
const API_VERSION: &str = "2023-11-03";
const MIB: usize = 1024 * 1024;
/// The most an answer to read whole may hold. A page of a listing is well under 2 MiB.
const MAX_XML: usize = 4 * MIB;
/// Files being read, kept open: as many as the queue copies at once, so they do not push each other out.
const MAX_READERS: usize = 32;
/// The most one listing may hold, so a server can't fill the memory.
const MAX_LISTED: usize = 1_000_000;
/// The most answers one listing may take: some may be empty.
const MAX_PAGES: usize = 10_000;
/// How long a copy the server finishes later is waited for.
const COPY_WAIT: Duration = Duration::from_secs(600);

/// How to sign in. A list, so that Microsoft Entra ID can be added later as one more way.
#[derive(Clone, Debug)]
pub enum AzureSignIn {
    /// The storage account's key (Shared Key).
    AccountKey(Secret),
    /// A shared access signature, as the portal gives it, with or without the `?` in front.
    Sas(Secret),
}

impl AzureSignIn {
    /// The words a host keeps for each way, in the order the host editor shows them.
    pub const CHOICES: [&'static str; 2] = ["key", "sas"];

    /// The way named by a host's word, with its secret. An empty word is the account key.
    pub fn chosen(word: &str, secret: Secret) -> Result<Self> {
        match word {
            "" | "key" => Ok(Self::AccountKey(secret)),
            "sas" => Ok(Self::Sas(secret)),
            other => Err(Error::Unsupported(crate::words::fill(
                "Shellglow can't sign in to Azure with {} yet",
                &[other],
            ))),
        }
    }
}

/// Where the storage is and how to sign in.
#[derive(Clone, Debug)]
pub struct AzureConfig {
    /// The storage account's name. It may be empty only with a SAS token and an address of its own.
    pub account: String,
    /// `None` is Azure's usual address for the account. Otherwise an address such as Azurite's
    /// `http://127.0.0.1:10000/devstoreaccount1`, or a sovereign cloud's.
    pub endpoint: Option<String>,
    pub sign_in: AzureSignIn,
    /// Show only this container, for keys and tokens that may not list them all.
    pub container: Option<String>,
    /// Files larger than this are sent in blocks.
    pub block_size: usize,
    pub timeout: Duration,
}

impl AzureConfig {
    pub fn new(account: &str, endpoint: Option<&str>, sign_in: AzureSignIn) -> Self {
        Self {
            account: account.trim().to_string(),
            endpoint: endpoint.map(str::trim).filter(|e| !e.is_empty()).map(String::from),
            sign_in,
            container: None,
            block_size: 8 * MIB,
            timeout: Duration::from_secs(60),
        }
    }
}

/// Whether what is typed as the address means a connection without encryption.
#[must_use]
pub fn is_plain(address: &str) -> bool {
    split_url(address).is_ok_and(|(e, _)| !e.https)
}

/// What a request looks like to the signature.
pub(crate) struct Signable<'a> {
    pub(crate) method: &'a str,
    /// The path, as it is sent.
    pub(crate) path: &'a str,
    /// The query, not encoded.
    pub(crate) query: &'a [(String, String)],
    pub(crate) headers: &'a [(String, String)],
    pub(crate) length: usize,
}

/// The `Authorization` header for a request signed with the account key (Shared Key, API 2009-09-19 and later).
pub(crate) fn shared_key(request: &Signable<'_>, account: &str, key: &Secret) -> Result<String> {
    let key =
        Zeroizing::new(base64::engine::general_purpose::STANDARD.decode(key.expose().trim()).map_err(
            |_| Error::Auth("the account key is not one Azure gives: it should end in ==".into()),
        )?);
    let header = |name: &str| {
        request.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map_or("", |(_, v)| v.as_str())
    };
    let length = if request.length == 0 { String::new() } else { request.length.to_string() };
    let mut text = format!("{}\n", request.method);
    for name in ["Content-Encoding", "Content-Language"] {
        let _ = writeln!(text, "{}", header(name));
    }
    let _ = writeln!(text, "{length}");
    for name in [
        "Content-MD5",
        "Content-Type",
        "Date",
        "If-Modified-Since",
        "If-Match",
        "If-None-Match",
        "If-Unmodified-Since",
        "Range",
    ] {
        let _ = writeln!(text, "{}", header(name));
    }
    let mut ms: Vec<(String, String)> = request
        .headers
        .iter()
        .filter(|(n, _)| n.to_ascii_lowercase().starts_with("x-ms-"))
        .map(|(n, v)| (n.to_ascii_lowercase(), v.split_whitespace().collect::<Vec<_>>().join(" ")))
        .collect();
    ms.sort();
    for (n, v) in &mut ms {
        let _ = writeln!(text, "{n}:{v}");
        // A copy's source holds a SAS token, where there is one.
        v.zeroize();
    }
    let _ = write!(text, "/{account}{}", request.path);
    let mut query: Vec<(String, String)> =
        request.query.iter().map(|(n, v)| (n.to_ascii_lowercase(), v.clone())).collect();
    query.sort();
    let mut i = 0;
    while let Some((name, _)) = query.get(i) {
        let values: Vec<&str> = query.iter().filter(|(n, _)| n == name).map(|(_, v)| v.as_str()).collect();
        let _ = write!(text, "\n{name}:{}", values.join(","));
        i += values.len();
    }
    let signature = base64::engine::general_purpose::STANDARD.encode(hmac(&key, text.as_bytes()));
    text.zeroize();
    Ok(format!("SharedKey {account}:{signature}"))
}

/// The date as Azure wants it in `x-ms-date`.
fn http_date(seconds: i64) -> Result<String> {
    let now = OffsetDateTime::from_unix_timestamp(seconds)
        .map_err(|_| Error::Invalid("this computer's clock is wrong".into()))?;
    let days = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    let months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let day = days.get(usize::from(now.weekday().number_days_from_monday())).copied().unwrap_or_default();
    let month = months.get(usize::from(u8::from(now.month())).saturating_sub(1)).copied().unwrap_or_default();
    Ok(format!(
        "{day}, {:02} {month} {:04} {:02}:{:02}:{:02} GMT",
        now.day(),
        now.year(),
        now.hour(),
        now.minute(),
        now.second()
    ))
}

/// A block's id: the same length for every block of a blob, as Azure requires.
fn block_id(number: usize) -> String {
    base64::engine::general_purpose::STANDARD.encode(format!("shellglow{number:015}"))
}

#[derive(Default)]
struct Upload {
    blocks: Vec<String>,
    buffer: Vec<u8>,
    total: u64,
}

struct Reader {
    path: String,
    offset: u64,
    response: Response,
}

struct Blob {
    name: String,
    size: u64,
    modified: Option<i64>,
}

/// Azure Blob Storage as a file system.
pub struct AzureFs {
    config: AzureConfig,
    endpoint: Endpoint,
    /// The path the address itself has, as sent: Azurite's `/devstoreaccount1`, or nothing.
    base: String,
    /// The SAS token, without its `?`.
    sas: Option<Secret>,
    http: HttpClient,
    clock: Clock,
    uploads: Mutex<HashMap<String, Arc<tokio::sync::Mutex<Upload>>>>,
    readers: Mutex<Vec<Reader>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Splits `/container/blob` into its parts; either can be empty.
fn split(path: &str) -> (&str, &str) {
    let p = path.trim_start_matches('/');
    let (container, blob) = p.split_once('/').unwrap_or((p, ""));
    (container, blob.trim_end_matches('/'))
}

fn blob_path(path: &str) -> Result<(&str, &str)> {
    let (container, blob) = split(path);
    if container.is_empty() || blob.is_empty() {
        return Err(Error::Invalid("choose a container first: files can't be outside one".into()));
    }
    Ok((container, blob))
}

fn folder(name: &str) -> Entry {
    Entry { name: name.into(), kind: EntryKind::Folder, size: 0, modified: None, mode: None, owner: None }
}

fn last_part(path: &str) -> &str {
    path.trim_end_matches('/').rsplit('/').next().unwrap_or_default()
}

fn date(text: &str) -> Option<i64> {
    OffsetDateTime::parse(text, &Rfc2822).ok().map(OffsetDateTime::unix_timestamp)
}

fn already(what: &str) -> Error {
    Error::Invalid(crate::words::fill("{} already exists", &[what]))
}

/// Turns a failed answer into an error. The server's message is said, never the request: a SAS token is in it.
fn failure(status: u16, code: &str, message: &str, what: &str) -> Error {
    // Azure adds lines with the request's id and time.
    let message = message.lines().next().unwrap_or_default().trim();
    let quoted = || match message.is_empty() {
        true => crate::words::fill("the server answered {}", &[&status.to_string()]),
        false => crate::words::fill("the server said: {}", &[message]),
    };
    // Azurite says it with a code of its own, Azure with AuthenticationFailed.
    let unsigned = status == 403 && message.starts_with("Server failed to authenticate");
    match (status, code) {
        (_, "AuthenticationFailed" | "InvalidAuthenticationInfo" | "NoAuthenticationInformation") => {
            Error::Auth("Azure didn't accept the account key or SAS token".into())
        }
        _ if unsigned => Error::Auth("Azure didn't accept the account key or SAS token".into()),
        (_, "BlobAlreadyExists" | "ContainerAlreadyExists") => already(what),
        (404, _) => Error::NotFound(what.into()),
        // Asked for only where nothing may be there yet.
        (412, _) => already(what),
        (403, _) => Error::Denied(format!("{what}: {}", quoted())),
        _ => Error::Protocol(format!("{what}: {}", quoted())),
    }
}

impl AzureFs {
    pub fn new(config: AzureConfig, dial: Dial, tls: Tls, clock: Clock) -> Result<Self> {
        let account = config.account.as_str();
        let named = !account.is_empty()
            && account.len() <= 64
            && account.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
        if !account.is_empty() && !named {
            return Err(Error::Invalid(crate::words::fill("{} is not a storage account's name", &[account])));
        }
        let (endpoint, base) = match &config.endpoint {
            Some(url) => {
                let (endpoint, base) = split_url(url)?;
                (endpoint, encode(&base, true))
            }
            None if named => (
                Endpoint { https: true, host: format!("{account}.blob.core.windows.net"), port: 443 },
                String::new(),
            ),
            None => return Err(Error::Invalid("the storage account's name is needed".into())),
        };
        let sas = match &config.sign_in {
            AzureSignIn::AccountKey(_) if !named => {
                return Err(Error::Invalid("the storage account's name is needed".into()));
            }
            AzureSignIn::AccountKey(_) => None,
            AzureSignIn::Sas(token) => {
                // Pasted as the portal gives it: perhaps a whole address, perhaps with its `?`.
                let text = token.expose().trim();
                let text = text.rsplit_once('?').map_or(text, |(_, q)| q);
                if !text.split('&').any(|p| p.starts_with("sig=")) {
                    return Err(Error::Auth("that SAS token has no signature (sig=)".into()));
                }
                Some(Secret::new(text))
            }
        };
        let http = HttpClient::new(dial, tls, config.timeout);
        Ok(Self {
            config,
            endpoint,
            base,
            sas,
            http,
            clock,
            uploads: Mutex::default(),
            readers: Mutex::default(),
        })
    }

    /// The path of a container or blob as sent.
    fn path_of(&self, (container, blob): (&str, &str)) -> String {
        match (container.is_empty(), blob.is_empty()) {
            (true, _) => format!("{}/", self.base),
            (false, true) => format!("{}/{}", self.base, encode(container, false)),
            (false, false) => format!("{}/{}/{}", self.base, encode(container, false), encode(blob, true)),
        }
    }

    /// A blob's whole address, which a copy names as its source. With a SAS token it holds the token.
    fn url_of(&self, at: (&str, &str)) -> Zeroizing<String> {
        let e = &self.endpoint;
        let scheme = if e.https { "https" } else { "http" };
        let mut url = Zeroizing::new(format!("{scheme}://{}{}", e.authority(), self.path_of(at)));
        if let Some(sas) = &self.sas {
            url.push('?');
            url.push_str(sas.expose());
        }
        url
    }

    /// Sends one signed request, waiting when the server says it is busy.
    async fn call(
        &self,
        method: &str,
        at: (&str, &str),
        query: &[(&str, &str)],
        extra: &[(String, String)],
        body: &[u8],
    ) -> Result<Response> {
        let query: Vec<(String, String)> =
            query.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        let path = self.path_of(at);
        let own = encode_query(&query);
        // With a SAS token the address holds it.
        let mut target = Zeroizing::new(path.clone());
        for part in [own.as_str(), self.sas.as_ref().map_or("", |s| s.expose())] {
            if !part.is_empty() {
                let joint = if target.contains('?') { '&' } else { '?' };
                target.push(joint);
                target.push_str(part);
            }
        }
        let mut busy = 0;
        loop {
            let mut headers = extra.to_vec();
            headers.push(("x-ms-date".into(), http_date((self.clock)())?));
            headers.push(("x-ms-version".into(), API_VERSION.into()));
            if let AzureSignIn::AccountKey(key) = &self.config.sign_in {
                let signable =
                    Signable { method, path: &path, query: &query, headers: &headers, length: body.len() };
                let signed = shared_key(&signable, &self.config.account, key);
                headers.push(("Authorization".into(), signed?));
            }
            let request = Request { method, target: &target, headers: &headers, body };
            let sent = self.http.send(&self.endpoint, &request).await;
            for (_, value) in &mut headers {
                value.zeroize();
            }
            let mut response = sent?;
            if matches!(response.status, 429 | 500 | 502 | 503) && busy < 3 {
                let _ = response.body.all(MAX_XML).await;
                tokio::time::sleep(Duration::from_millis(100 << busy)).await;
                busy += 1;
                continue;
            }
            return Ok(response);
        }
    }

    /// The answer when it says all went well; otherwise the error it gives.
    async fn check(&self, mut response: Response, what: &str) -> Result<Response> {
        if response.status < 300 {
            return Ok(response);
        }
        let header = response.header("x-ms-error-code").unwrap_or_default().to_string();
        let body = response.body.all(MAX_XML).await.unwrap_or_default();
        let xml = Xml::parse(&body).unwrap_or_default();
        let code = if header.is_empty() { xml.value("Code") } else { header.as_str() };
        Err(failure(response.status, code, xml.value("Message"), what))
    }

    async fn done(
        &self,
        method: &str,
        at: (&str, &str),
        query: &[(&str, &str)],
        extra: &[(String, String)],
        body: &[u8],
    ) -> Result<Response> {
        let what = if at.1.is_empty() { at.0 } else { at.1 };
        let response = self.call(method, at, query, extra, body).await?;
        let mut response = self.check(response, what).await?;
        if method != "HEAD" {
            response.body.all(MAX_XML).await?;
        }
        Ok(response)
    }

    async fn xml(&self, at: (&str, &str), query: &[(&str, &str)]) -> Result<Xml> {
        let what = if at.0.is_empty() { "/" } else { at.0 };
        let response = self.call("GET", at, query, &[], &[]).await?;
        let mut response = self.check(response, what).await?;
        Xml::parse(&response.body.all(MAX_XML).await?)
    }

    /// Blobs below a prefix, and (with `by_folder`) the folders directly in it.
    async fn blobs(
        &self,
        container: &str,
        prefix: &str,
        by_folder: bool,
        most: Option<usize>,
    ) -> Result<(Vec<Blob>, Vec<String>)> {
        let (mut blobs, mut folders) = (Vec::new(), Vec::new());
        let mut marker = String::new();
        let mut pages = 0;
        let limit = most.unwrap_or(5000).to_string();
        loop {
            let mut query = vec![("restype", "container"), ("comp", "list"), ("maxresults", limit.as_str())];
            if !prefix.is_empty() {
                query.push(("prefix", prefix));
            }
            if by_folder {
                query.push(("delimiter", "/"));
            }
            if !marker.is_empty() {
                query.push(("marker", marker.as_str()));
            }
            let xml = self.xml((container, ""), &query).await?;
            let list = xml.find("Blobs");
            for b in list.into_iter().flat_map(|l| l.each("Blob")) {
                let props = b.find("Properties");
                let prop = |name: &str| props.map_or("", |p| p.value(name));
                blobs.push(Blob {
                    // Names may begin or end with spaces, so they are not trimmed.
                    name: b.find("Name").map(|n| n.text.clone()).unwrap_or_default(),
                    size: prop("Content-Length").parse().unwrap_or(0),
                    modified: date(prop("Last-Modified")),
                });
            }
            folders.extend(
                list.into_iter()
                    .flat_map(|l| l.each("BlobPrefix"))
                    .map(|p| p.find("Name").map(|n| n.text.clone()).unwrap_or_default()),
            );
            let next = xml.value("NextMarker");
            if most.is_some() || next.is_empty() {
                return Ok((blobs, folders));
            }
            // A listing that points back where it was would never end.
            if next == marker {
                return Err(Error::Protocol("the server's listing stops half-way".into()));
            }
            pages += 1;
            if blobs.len() + folders.len() > MAX_LISTED || pages > MAX_PAGES {
                return Err(Error::Invalid("there are too many files to list".into()));
            }
            marker = next.to_string();
        }
    }

    async fn containers(&self) -> Result<Vec<Entry>> {
        if let Some(c) = &self.config.container {
            return Ok(vec![folder(c)]);
        }
        let mut out = Vec::new();
        let mut marker = String::new();
        for _ in 0..MAX_PAGES {
            let mut query = vec![("comp", "list")];
            if !marker.is_empty() {
                query.push(("marker", marker.as_str()));
            }
            let xml = self.xml(("", ""), &query).await?;
            for c in xml.find("Containers").into_iter().flat_map(|l| l.each("Container")) {
                let modified = c.find("Properties").and_then(|p| date(p.value("Last-Modified")));
                out.push(Entry { modified, ..folder(c.value("Name")) });
            }
            let next = xml.value("NextMarker");
            if next.is_empty() || next == marker {
                return Ok(out);
            }
            marker = next.to_string();
        }
        Err(Error::Invalid("there are too many containers to list".into()))
    }

    /// What is at a path, and for a blob its ETag, both from one answer.
    async fn look(&self, path: &str) -> Result<(Entry, Option<String>)> {
        let (container, blob) = split(path);
        if container.is_empty() {
            return Ok((folder("/"), None));
        }
        if blob.is_empty() {
            self.blobs(container, "", true, Some(1)).await?;
            return Ok((folder(container), None));
        }
        let response = self.call("HEAD", (container, blob), &[], &[], &[]).await?;
        if response.status == 200 {
            let entry = Entry {
                kind: EntryKind::File,
                size: response.header("content-length").and_then(|v| v.parse().ok()).unwrap_or(0),
                modified: response.header("last-modified").and_then(date),
                ..folder(last_part(blob))
            };
            let tag = response.header("etag").map(str::to_string).filter(|t| !t.is_empty());
            return Ok((entry, tag));
        }
        if response.status != 404 {
            let code = response.header("x-ms-error-code").unwrap_or_default().to_string();
            return Err(failure(response.status, &code, "", path));
        }
        let (blobs, folders) = self.blobs(container, &format!("{blob}/"), true, Some(1)).await?;
        if blobs.is_empty() && folders.is_empty() {
            return Err(Error::NotFound(path.into()));
        }
        Ok((folder(last_part(blob)), None))
    }

    async fn find(&self, path: &str) -> Result<Entry> {
        Ok(self.look(path).await?.0)
    }

    async fn open(&self, path: &str, offset: u64) -> Result<Option<Response>> {
        let at = blob_path(path)?;
        let range = [("Range".to_string(), format!("bytes={offset}-"))];
        let extra = if offset > 0 { &range[..] } else { &[] };
        let mut response = self.call("GET", at, &[], extra, &[]).await?;
        if response.status == 416 {
            let _ = response.body.all(MAX_XML).await;
            return Ok(None);
        }
        let response = self.check(response, path).await?;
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
                Err(_) => {
                    // The connection was lost while nothing was read from it: open it again, once.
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

    /// Forgets an unfinished upload. Blocks sent but never put in a list are dropped by Azure after a week.
    fn abandon(&self, path: &str) -> bool {
        lock(&self.uploads).remove(path).is_some()
    }

    async fn write_at(&self, path: &str, offset: u64, data: &[u8]) -> Result<()> {
        let at = blob_path(path)?;
        if offset == 0 {
            lock(&self.uploads).insert(path.into(), Arc::default());
        }
        let refuse = || Error::Unsupported("a file here cannot be continued from the middle".into());
        let upload = self.upload(path).ok_or_else(refuse)?;
        let mut upload = upload.lock().await;
        if upload.total != offset {
            return Err(refuse());
        }
        upload.buffer.extend_from_slice(data);
        upload.total += data.len() as u64;
        // Blocks grow so that even very large files stay under the limit of 50 000 blocks.
        let size = self.config.block_size.max(1) * (1 + upload.blocks.len() / 5000);
        if upload.buffer.len() >= size {
            self.send_block(at, &mut upload).await?;
        }
        Ok(())
    }

    async fn send_block(&self, at: (&str, &str), upload: &mut Upload) -> Result<()> {
        let id = block_id(upload.blocks.len() + 1);
        self.done("PUT", at, &[("comp", "block"), ("blockid", id.as_str())], &[], &upload.buffer).await?;
        upload.blocks.push(id);
        upload.buffer.clear();
        Ok(())
    }

    /// Puts what was written in place. With `new`, nothing already there is replaced.
    async fn finish_upload(&self, path: &str, new: bool) -> Result<()> {
        let at = blob_path(path)?;
        // Given up by someone meanwhile: the blob there is still the old one.
        let upload = self.upload(path).ok_or_else(|| crate::fs::vanished(path))?;
        let mut extra = Vec::new();
        if new {
            extra.push(("If-None-Match".to_string(), "*".to_string()));
        }
        {
            let mut upload = upload.lock().await;
            if upload.blocks.is_empty() {
                extra.push(("x-ms-blob-type".into(), "BlockBlob".into()));
                self.done("PUT", at, &[], &extra, &upload.buffer).await?;
            } else {
                if !upload.buffer.is_empty() {
                    self.send_block(at, &mut upload).await?;
                }
                let mut list = String::from(r#"<?xml version="1.0" encoding="utf-8"?><BlockList>"#);
                for id in &upload.blocks {
                    let _ = write!(list, "<Latest>{}</Latest>", escape(id));
                }
                list.push_str("</BlockList>");
                self.done("PUT", at, &[("comp", "blocklist")], &extra, list.as_bytes()).await?;
            }
        }
        lock(&self.uploads).remove(path);
        Ok(())
    }

    /// Copies a blob within the account, refusing to replace one. A copy the server finishes later is waited for.
    async fn copy(&self, from: (&str, &str), to: (&str, &str)) -> Result<()> {
        let what = format!("/{}/{}", to.0, to.1);
        let mut extra = vec![
            ("x-ms-copy-source".to_string(), self.url_of(from).to_string()),
            ("If-None-Match".to_string(), "*".to_string()),
        ];
        let sent = self.done("PUT", to, &[], &extra, &[]).await;
        for (_, value) in &mut extra {
            value.zeroize();
        }
        let response = sent?;
        let mut status = response.header("x-ms-copy-status").unwrap_or("success").to_string();
        let id = response.header("x-ms-copy-id").unwrap_or_default().to_string();
        let started = std::time::Instant::now();
        let mut wait = Duration::from_millis(200);
        while status == "pending" {
            if started.elapsed() > COPY_WAIT {
                let abort = [("x-ms-copy-action".to_string(), "abort".to_string())];
                let _ = self.done("PUT", to, &[("comp", "copy"), ("copyid", id.as_str())], &abort, &[]).await;
                let _ = self.done("DELETE", to, &[], &[], &[]).await;
                return Err(Error::Protocol(crate::words::fill("Azure took too long to copy {}", &[&what])));
            }
            tokio::time::sleep(wait).await;
            wait = (wait * 2).min(Duration::from_secs(5));
            let response = self.done("HEAD", to, &[], &[], &[]).await?;
            status = response.header("x-ms-copy-status").unwrap_or("success").to_string();
        }
        if status != "success" {
            let _ = self.done("DELETE", to, &[], &[], &[]).await;
            return Err(Error::Protocol(crate::words::fill(
                "Azure couldn't copy {} ({})",
                &[&what, &status],
            )));
        }
        Ok(())
    }

    async fn rename_all(&self, from: &str, to: &str) -> Result<()> {
        let (source, target) = (blob_path(from)?, blob_path(to)?);
        if source == target {
            return Ok(());
        }
        // Renaming never replaces.
        match self.find(to).await {
            Err(Error::NotFound(_)) => {}
            Err(e) => return Err(e),
            Ok(_) => return Err(already(to)),
        }
        let found = self.find(from).await?;
        if found.kind == EntryKind::File {
            self.copy(source, target).await?;
            self.done("DELETE", source, &[], &[], &[]).await?;
            return Ok(());
        }
        let prefix = format!("{}/", source.1);
        let target_prefix = format!("{}/", target.1);
        if source.0 == target.0 && target_prefix.starts_with(&prefix) {
            return Err(Error::Invalid("a folder cannot be moved into itself".into()));
        }
        let (blobs, _) = self.blobs(source.0, &prefix, false, None).await?;
        // Everything is copied before anything is removed.
        for b in &blobs {
            let rest = b.name.strip_prefix(&prefix).unwrap_or_default();
            self.copy((source.0, &b.name), (target.0, &format!("{target_prefix}{rest}"))).await?;
        }
        for b in &blobs {
            self.done("DELETE", (source.0, &b.name), &[], &[], &[]).await?;
        }
        Ok(())
    }

    async fn remove_all(&self, path: &str, is_folder: bool) -> Result<()> {
        let (container, blob) = split(path);
        if container.is_empty() {
            return Err(Error::Denied("the list of containers cannot be removed".into()));
        }
        // A blob's snapshots go with it.
        let snapshots = [("x-ms-delete-snapshots".to_string(), "include".to_string())];
        if blob.is_empty() {
            // Azure removes a container with everything in it: only an empty one is let go.
            let (blobs, folders) = self.blobs(container, "", true, Some(1)).await?;
            if !blobs.is_empty() || !folders.is_empty() {
                return Err(Error::Invalid(crate::words::fill(
                    "{} isn't empty: remove what is in it first",
                    &[container],
                )));
            }
            self.done("DELETE", (container, ""), &[("restype", "container")], &[], &[]).await?;
            return Ok(());
        }
        if !is_folder {
            if let Some(name) = unfinished_name(last_part(path))
                && self.abandon(&join(&parent(path), name))
            {
                return Ok(());
            }
            self.done("DELETE", (container, blob), &[], &snapshots, &[]).await?;
            return Ok(());
        }
        let (blobs, _) = self.blobs(container, &format!("{blob}/"), false, None).await?;
        for b in blobs {
            self.done("DELETE", (container, &b.name), &[], &snapshots, &[]).await?;
        }
        Ok(())
    }

    async fn make(&self, path: &str) -> Result<()> {
        let (container, blob) = split(path);
        if container.is_empty() {
            return Err(Error::Invalid("the folder needs a name".into()));
        }
        if blob.is_empty() {
            self.done("PUT", (container, ""), &[("restype", "container")], &[], &[]).await?;
            return Ok(());
        }
        // A folder is an empty blob whose name ends in `/`, which listings show as a folder.
        let extra = [("x-ms-blob-type".to_string(), "BlockBlob".to_string())];
        self.done("PUT", (container, &format!("{blob}/")), &[], &extra, &[]).await?;
        Ok(())
    }
}

impl FileSystem for AzureFs {
    fn label(&self) -> String {
        self.config.container.clone().unwrap_or_else(|| {
            if self.config.account.is_empty() {
                self.endpoint.host.clone()
            } else {
                self.config.account.clone()
            }
        })
    }
    fn protocol(&self) -> &'static str {
        "azure_blob"
    }
    /// The account's address, not the container's name, which another account may have too.
    fn identity(&self) -> String {
        let e = &self.endpoint;
        let scheme = if e.https { "https" } else { "http" };
        format!("azure_blob {scheme}://{}:{}{}", e.host.to_lowercase(), e.port, self.base)
    }
    fn home(&self) -> BoxFuture<'_, Result<String>> {
        Box::pin(async move { Ok(self.config.container.as_ref().map_or("/".into(), |c| format!("/{c}"))) })
    }
    /// Blob storage has no links: a path leads where it says.
    fn real_path<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            let (container, blob) = split(path);
            Ok(if blob.is_empty() { format!("/{container}") } else { format!("/{container}/{blob}") })
        })
    }
    fn list<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Vec<Entry>>> {
        Box::pin(async move {
            let (container, blob) = split(path);
            if container.is_empty() {
                return self.containers().await;
            }
            let prefix = if blob.is_empty() { String::new() } else { format!("{blob}/") };
            let (blobs, folders) = self.blobs(container, &prefix, true, None).await?;
            let mut out = Vec::with_capacity(blobs.len() + folders.len());
            for f in &folders {
                let name = f.strip_prefix(&prefix).unwrap_or(f).trim_end_matches('/');
                if !name.is_empty() && unfinished_name(name).is_none() {
                    out.push(folder(name));
                }
            }
            for b in &blobs {
                let name = b.name.strip_prefix(&prefix).unwrap_or(&b.name);
                // The folder's own marker has nothing after the prefix.
                if !name.is_empty() && unfinished_name(name).is_none() {
                    out.push(Entry {
                        kind: EntryKind::File,
                        size: b.size,
                        modified: b.modified,
                        ..folder(name)
                    });
                }
            }
            Ok(out)
        })
    }
    fn stat<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Entry>> {
        Box::pin(self.find(path))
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
    /// Refused by Azure itself when a blob came there meanwhile. Blobs have no permissions.
    fn finish_new<'a>(&'a self, path: &'a str, _mode: Option<u32>) -> BoxFuture<'a, Result<()>> {
        Box::pin(self.finish_upload(path, true))
    }
    fn mkdir<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(self.make(path))
    }
    fn rename<'a>(&'a self, from: &'a str, to: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(self.rename_all(from, to))
    }
    fn remove<'a>(&'a self, path: &'a str, is_folder: bool) -> BoxFuture<'a, Result<()>> {
        Box::pin(self.remove_all(path, is_folder))
    }
    fn chmod<'a>(&'a self, _: &'a str, _: u32) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Err(Error::Unsupported("blob storage has no file permissions".into())) })
    }
    fn set_modified<'a>(&'a self, _: &'a str, _: i64) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Err(Error::Unsupported("blob storage sets its own dates".into())) })
    }
    fn capabilities(&self) -> Capabilities {
        // A blob appears whole when its block list is put, and the server copies blobs itself. Blocks are kept
        // in memory only while the place is open, so Resume is not claimed. Renaming copies and removes, and a
        // folder is many blobs, so ExclusiveRename is not claimed either.
        Capabilities::basic().with([
            Capability::RandomAccess,
            Capability::AtomicReplace,
            Capability::ServerSideCopy,
            Capability::Multipart,
        ])
    }
    fn version<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<VersionToken>> {
        Box::pin(async move {
            let (entry, tag) = self.look(path).await?;
            let strength =
                if tag.is_some() { Strength::Strong } else { VersionToken::from_entry(&entry).strength };
            Ok(VersionToken { tag, strength, ..VersionToken::from_entry(&entry) })
        })
    }
    fn copy_within<'a>(&'a self, from: &'a str, to: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let (source, target) = (blob_path(from)?, blob_path(to)?);
            // Azure refuses the copy itself when a blob is there; a folder of that name is looked for first.
            match self.find(to).await {
                Err(Error::NotFound(_)) => {}
                Ok(_) => return Err(already(to)),
                Err(e) => return Err(e),
            }
            self.copy(source, target).await
        })
    }
}
