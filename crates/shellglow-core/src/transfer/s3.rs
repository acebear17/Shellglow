// SPDX-License-Identifier: GPL-3.0-only
//! S3 and compatible object storage as folders: `/bucket/folder/file`.

use super::http::{Endpoint, HttpClient, Request, Response};
use super::local::unfinished_name;
use super::net::{Clock, Dial, Tls, hex};
use crate::fs::{
    BoxFuture, Capabilities, Capability, Entry, EntryKind, FileSystem, Strength, VersionToken, join, parent,
};
use crate::secret::Secret;
use crate::{Error, Result};
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use time::OffsetDateTime;
use time::format_description::well_known::{Rfc2822, Rfc3339};
use zeroize::Zeroize;
use zeroize::Zeroizing;

const MIB: usize = 1024 * 1024;
/// The most an answer to read whole may hold. A page of a listing is well under 2 MiB.
const MAX_XML: usize = 4 * MIB;
/// Files being read, kept open: as many as the queue copies at once, so they do not push each other out.
const MAX_READERS: usize = 32;
/// The largest object a single copy may move.
const MAX_COPY: u64 = 5 << 30;
const COPY_PART: u64 = 1 << 30;

/// Where the storage is and how to sign in.
#[derive(Clone, Debug)]
pub struct S3Config {
    /// `None` is Amazon. Otherwise an address such as `http://localhost:9000`.
    pub endpoint: Option<String>,
    pub region: String,
    pub access_key: String,
    pub secret_key: Secret,
    pub session_token: Option<Secret>,
    /// Put the bucket in the path instead of the host name. Most self-hosted servers need this.
    pub path_style: bool,
    /// Show only this bucket, for keys that may not list them all.
    pub bucket: Option<String>,
    /// Files larger than this are sent in parts. Amazon's smallest part is 5 MiB.
    pub part_size: usize,
    pub timeout: Duration,
}

/// Whether what is typed as a server's address means a connection without encryption.
#[must_use]
pub fn is_plain(address: &str) -> bool {
    Endpoint::parse(address).is_ok_and(|e| !e.https)
}

impl S3Config {
    pub fn new(region: &str, access_key: &str, secret_key: Secret) -> Self {
        Self {
            endpoint: None,
            region: region.into(),
            access_key: access_key.into(),
            secret_key,
            session_token: None,
            path_style: false,
            bucket: None,
            part_size: 8 * MIB,
            timeout: Duration::from_secs(60),
        }
    }
    /// A compatible server at its own address, with buckets in the path.
    pub fn custom(endpoint: &str, region: &str, access_key: &str, secret_key: Secret) -> Self {
        Self {
            endpoint: Some(endpoint.into()),
            path_style: true,
            ..Self::new(region, access_key, secret_key)
        }
    }
}

/// What a request looks like to the signature.
pub struct Signable<'a> {
    pub method: &'a str,
    /// The path, already encoded.
    pub path: &'a str,
    pub query: &'a [(String, String)],
    /// Every header to sign, including `host`.
    pub headers: &'a [(String, String)],
    /// SHA-256 of the body, as hex.
    pub body_hash: &'a str,
}

/// The `Authorization` header for a request (AWS Signature Version 4).
pub fn sign_v4(
    request: &Signable<'_>,
    access_key: &str,
    secret_key: &Secret,
    region: &str,
    service: &str,
    amz_date: &str,
) -> String {
    let mut headers: Vec<(String, String)> = request
        .headers
        .iter()
        .map(|(n, v)| (n.to_ascii_lowercase(), v.split_whitespace().collect::<Vec<_>>().join(" ")))
        .collect();
    headers.sort();
    let names = headers.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>().join(";");
    // A session token is among the values: no copy of it is left behind.
    let size = headers.iter().map(|(n, v)| n.len() + v.len() + 2).sum::<usize>();
    let mut lines = Zeroizing::new(String::with_capacity(size));
    for (n, v) in &mut headers {
        let _ = writeln!(lines, "{n}:{v}");
        v.zeroize();
    }
    let query = encode_query(request.query);
    let parts =
        [request.method, request.path, query.as_str(), lines.as_str(), names.as_str(), request.body_hash];
    // Made at its full size at once, so that growing never leaves a copy behind.
    let mut canonical = Zeroizing::new(String::with_capacity(parts.iter().map(|p| p.len() + 1).sum()));
    for (i, part) in parts.iter().enumerate() {
        if i > 0 {
            canonical.push('\n');
        }
        canonical.push_str(part);
    }
    let day = amz_date.get(..8).unwrap_or(amz_date);
    let scope = format!("{day}/{region}/{service}/aws4_request");
    let to_sign =
        format!("AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{}", hex(&Sha256::digest(canonical.as_bytes())));
    // Sized at once, so no copy of the key is left behind while it grows.
    let mut key = Zeroizing::new(Vec::with_capacity(4 + secret_key.expose().len()));
    key.extend_from_slice(b"AWS4");
    key.extend_from_slice(secret_key.expose().as_bytes());
    for part in [day, region, service, "aws4_request", &to_sign] {
        key = Zeroizing::new(hmac(&key, part.as_bytes()));
    }
    format!(
        "AWS4-HMAC-SHA256 Credential={access_key}/{scope}, SignedHeaders={names}, Signature={}",
        hex(&key)
    )
}

fn hmac(key: &[u8], data: &[u8]) -> Vec<u8> {
    // HMAC accepts keys of any length, so this never fails.
    Hmac::<Sha256>::new_from_slice(key).map_or_else(
        |_| Vec::new(),
        |mut mac| {
            mac.update(data);
            mac.finalize().into_bytes().to_vec()
        },
    )
}

fn encode(text: &str, keep_slash: bool) -> String {
    text.bytes().fold(String::with_capacity(text.len()), |mut s, b| {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => s.push(char::from(b)),
            b'/' if keep_slash => s.push('/'),
            _ => {
                let _ = write!(s, "%{b:02X}");
            }
        }
        s
    })
}

fn decode(text: &str) -> String {
    let mut out = Vec::with_capacity(text.len());
    let mut bytes = text.bytes();
    while let Some(b) = bytes.next() {
        match b {
            b'+' => out.push(b' '),
            b'%' => {
                let pair = [bytes.next().unwrap_or(b'0'), bytes.next().unwrap_or(b'0')];
                let code = std::str::from_utf8(&pair).ok().and_then(|p| u8::from_str_radix(p, 16).ok());
                out.push(code.unwrap_or(b'?'));
            }
            _ => out.push(b),
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn encode_query(query: &[(String, String)]) -> String {
    let mut pairs: Vec<(String, String)> =
        query.iter().map(|(n, v)| (encode(n, false), encode(v, false))).collect();
    pairs.sort();
    pairs.iter().map(|(n, v)| format!("{n}={v}")).collect::<Vec<_>>().join("&")
}

#[derive(Default, Debug)]
struct Xml {
    name: String,
    text: String,
    children: Vec<Xml>,
}

impl Xml {
    fn parse(bytes: &[u8]) -> Result<Xml> {
        use quick_xml::events::Event;
        let bad = || Error::Protocol("the server sent an answer that could not be read".into());
        let text = std::str::from_utf8(bytes).map_err(|_| bad())?;
        let mut reader = quick_xml::Reader::from_str(text);
        let mut open = vec![Xml::default()];
        loop {
            match reader.read_event().map_err(|_| bad())? {
                Event::Start(e) => {
                    if open.len() > 32 {
                        return Err(bad());
                    }
                    let name = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                    open.push(Xml { name, ..Xml::default() });
                }
                Event::Empty(e) => {
                    let name = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                    open.last_mut().ok_or_else(bad)?.children.push(Xml { name, ..Xml::default() });
                }
                Event::End(_) => {
                    let done = open.pop().ok_or_else(bad)?;
                    open.last_mut().ok_or_else(bad)?.children.push(done);
                }
                Event::Text(t) => {
                    let t = t.decode().map_err(|_| bad())?;
                    open.last_mut().ok_or_else(bad)?.text.push_str(&t);
                }
                Event::CData(t) => {
                    let t = t.decode().map_err(|_| bad())?;
                    open.last_mut().ok_or_else(bad)?.text.push_str(&t);
                }
                Event::GeneralRef(r) => {
                    let into = &mut open.last_mut().ok_or_else(bad)?.text;
                    if let Some(c) = r.resolve_char_ref().map_err(|_| bad())? {
                        into.push(c);
                    } else {
                        let name = r.decode().map_err(|_| bad())?;
                        let known = quick_xml::escape::resolve_predefined_entity(&name).ok_or_else(bad)?;
                        into.push_str(known);
                    }
                }
                Event::Eof => break,
                _ => {}
            }
        }
        open.pop().and_then(|mut root| root.children.pop()).ok_or_else(bad)
    }
    fn find(&self, name: &str) -> Option<&Xml> {
        self.children.iter().find(|c| c.name == name)
    }
    fn value(&self, name: &str) -> &str {
        self.find(name).map_or("", |c| c.text.trim())
    }
    fn each<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Xml> {
        self.children.iter().filter(move |c| c.name == name)
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

#[derive(Default)]
struct Upload {
    id: Option<String>,
    tags: Vec<String>,
    buffer: Vec<u8>,
    total: u64,
}

struct Reader {
    path: String,
    offset: u64,
    response: Response,
}

struct Object {
    key: String,
    size: u64,
    modified: Option<i64>,
}

/// Object storage as a file system.
pub struct S3Fs {
    config: S3Config,
    endpoint: Endpoint,
    http: HttpClient,
    clock: Clock,
    regions: Mutex<HashMap<String, String>>,
    uploads: Mutex<HashMap<String, Arc<tokio::sync::Mutex<Upload>>>>,
    readers: Mutex<Vec<Reader>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Splits `/bucket/key` into its parts; either can be empty.
fn split(path: &str) -> (&str, &str) {
    let p = path.trim_start_matches('/');
    let (bucket, key) = p.split_once('/').unwrap_or((p, ""));
    (bucket, key.trim_end_matches('/'))
}

fn object_path(path: &str) -> Result<(&str, &str)> {
    let (bucket, key) = split(path);
    if bucket.is_empty() || key.is_empty() {
        return Err(Error::Invalid("choose a bucket first: files can't be outside one".into()));
    }
    Ok((bucket, key))
}

fn folder(name: &str) -> Entry {
    Entry { name: name.into(), kind: EntryKind::Folder, size: 0, modified: None, mode: None, owner: None }
}

fn last_part(path: &str) -> &str {
    path.trim_end_matches('/').rsplit('/').next().unwrap_or_default()
}

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
}

/// The most one listing may hold, so a server can't fill the memory.
const MAX_LISTED: usize = 1_000_000;
/// The most answers one listing may take: some may be empty.
const MAX_PAGES: usize = 10_000;

impl S3Fs {
    pub fn new(config: S3Config, dial: Dial, tls: Tls, clock: Clock) -> Result<Self> {
        let endpoint = match &config.endpoint {
            Some(url) => Endpoint::parse(url)?,
            None => Self::amazon(&config.region)?,
        };
        let http = HttpClient::new(dial, tls, config.timeout);
        Ok(Self {
            config,
            endpoint,
            http,
            clock,
            regions: Mutex::default(),
            uploads: Mutex::default(),
            readers: Mutex::default(),
        })
    }

    fn amazon(region: &str) -> Result<Endpoint> {
        if region.is_empty() || !region.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err(Error::Invalid(format!("{region} is not a region")));
        }
        let end = if region.starts_with("cn-") { "amazonaws.com.cn" } else { "amazonaws.com" };
        Ok(Endpoint { https: true, host: format!("s3.{region}.{end}"), port: 443 })
    }

    /// Sends one signed request, following the bucket's region and waiting when asked to slow down.
    async fn call(
        &self,
        method: &str,
        (bucket, key): (&str, &str),
        query: &[(&str, &str)],
        extra: &[(String, String)],
        body: &[u8],
    ) -> Result<Response> {
        let query = pairs(query);
        let body_hash = hex(&Sha256::digest(body));
        let mut busy = 0;
        let mut moved = false;
        loop {
            let region =
                lock(&self.regions).get(bucket).cloned().unwrap_or_else(|| self.config.region.clone());
            let mut endpoint = match &self.config.endpoint {
                Some(_) => self.endpoint.clone(),
                None => Self::amazon(&region)?,
            };
            let in_host = !self.config.path_style && !bucket.is_empty() && !bucket.contains('.');
            let mut path = format!("/{}", encode(key, true));
            if in_host {
                if !bucket.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
                    return Err(Error::Invalid(format!("{bucket} is not a bucket name")));
                }
                endpoint.host = format!("{bucket}.{}", endpoint.host);
            } else if !bucket.is_empty() {
                path = if key.is_empty() {
                    format!("/{}", encode(bucket, false))
                } else {
                    format!("/{}{path}", encode(bucket, false))
                };
            }
            let now = OffsetDateTime::from_unix_timestamp((self.clock)())
                .map_err(|_| Error::Invalid("this computer's clock is wrong".into()))?;
            let amz_date = format!(
                "{:04}{:02}{:02}T{:02}{:02}{:02}Z",
                now.year(),
                u8::from(now.month()),
                now.day(),
                now.hour(),
                now.minute(),
                now.second()
            );
            let mut headers = extra.to_vec();
            headers.push(("x-amz-content-sha256".into(), body_hash.clone()));
            headers.push(("x-amz-date".into(), amz_date.clone()));
            if let Some(token) = &self.config.session_token {
                headers.push(("x-amz-security-token".into(), token.expose().into()));
            }
            let mut signed = headers.clone();
            signed.push(("host".into(), endpoint.authority()));
            let signable =
                Signable { method, path: &path, query: &query, headers: &signed, body_hash: &body_hash };
            let authorization = sign_v4(
                &signable,
                &self.config.access_key,
                &self.config.secret_key,
                &region,
                "s3",
                &amz_date,
            );
            headers.push(("Authorization".into(), authorization));
            for (_, value) in &mut signed {
                value.zeroize();
            }
            let target =
                if query.is_empty() { path.clone() } else { format!("{path}?{}", encode_query(&query)) };
            let request = Request { method, target: &target, headers: &headers, body };
            let sent = self.http.send(&endpoint, &request).await;
            for (_, value) in &mut headers {
                value.zeroize();
            }
            let mut response = sent?;
            if matches!(response.status, 301 | 307 | 400 | 403) && !moved && !bucket.is_empty() {
                let real = response.header("x-amz-bucket-region").map(str::to_string);
                if let Some(real) = real.filter(|r| *r != region) {
                    let _ = response.body.all(MAX_XML).await;
                    lock(&self.regions).insert(bucket.to_string(), real);
                    moved = true;
                    continue;
                }
            }
            if matches!(response.status, 429 | 500 | 502 | 503) && busy < 3 {
                let _ = response.body.all(MAX_XML).await;
                tokio::time::sleep(Duration::from_millis(100 << busy)).await;
                busy += 1;
                continue;
            }
            return Ok(response);
        }
    }

    /// Turns a failed answer into an error.
    async fn check(&self, mut response: Response, what: &str) -> Result<Response> {
        if response.status < 300 {
            return Ok(response);
        }
        let body = response.body.all(MAX_XML).await.unwrap_or_default();
        let xml = Xml::parse(&body).unwrap_or_default();
        Err(failure(response.status, &xml, what))
    }

    async fn xml(
        &self,
        method: &str,
        at: (&str, &str),
        query: &[(&str, &str)],
        extra: &[(String, String)],
        body: &[u8],
    ) -> Result<Xml> {
        let response = self.call(method, at, query, extra, body).await?;
        let what = if at.1.is_empty() { at.0 } else { at.1 };
        let mut response = self.check(response, what).await?;
        let xml = Xml::parse(&response.body.all(MAX_XML).await?)?;
        // Copying and completing can fail after the headers said 200.
        if xml.name == "Error" { Err(failure(200, &xml, what)) } else { Ok(xml) }
    }

    async fn done(
        &self,
        method: &str,
        at: (&str, &str),
        query: &[(&str, &str)],
        extra: &[(String, String)],
        body: &[u8],
    ) -> Result<Response> {
        let response = self.call(method, at, query, extra, body).await?;
        let mut response = self.check(response, if at.1.is_empty() { at.0 } else { at.1 }).await?;
        response.body.all(MAX_XML).await?;
        Ok(response)
    }

    /// Objects below a prefix, and (with `by_folder`) the folders directly in it.
    async fn objects(
        &self,
        bucket: &str,
        prefix: &str,
        by_folder: bool,
        most: Option<usize>,
    ) -> Result<(Vec<Object>, Vec<String>)> {
        let (mut objects, mut folders) = (Vec::new(), Vec::new());
        let mut token = String::new();
        let mut pages = 0;
        let limit = most.unwrap_or(1000).to_string();
        loop {
            let mut query = vec![
                ("list-type", "2"),
                ("encoding-type", "url"),
                ("prefix", prefix),
                ("max-keys", limit.as_str()),
            ];
            if by_folder {
                query.push(("delimiter", "/"));
            }
            if !token.is_empty() {
                query.push(("continuation-token", token.as_str()));
            }
            let xml = self.xml("GET", (bucket, ""), &query, &[], &[]).await?;
            let encoded = xml.value("EncodingType") == "url";
            // Keys may begin or end with spaces, so they are not trimmed.
            let name = |x: Option<&Xml>| {
                let text = x.map(|k| k.text.as_str()).unwrap_or_default();
                if encoded { decode(text) } else { text.to_string() }
            };
            for c in xml.each("Contents") {
                objects.push(Object {
                    key: name(c.find("Key")),
                    size: c.value("Size").parse().unwrap_or(0),
                    modified: OffsetDateTime::parse(c.value("LastModified"), &Rfc3339)
                        .ok()
                        .map(OffsetDateTime::unix_timestamp),
                });
            }
            folders.extend(xml.each("CommonPrefixes").map(|c| name(c.find("Prefix"))));
            let next = xml.value("NextContinuationToken");
            if most.is_some() || xml.value("IsTruncated") != "true" {
                return Ok((objects, folders));
            }
            // A listing that says there is more but not where: acting on part of it would leave the rest.
            if next.is_empty() || next == token {
                return Err(Error::Protocol("the server's listing stops half-way".into()));
            }
            pages += 1;
            if objects.len() + folders.len() > MAX_LISTED || pages > MAX_PAGES {
                return Err(Error::Invalid("there are too many files to list".into()));
            }
            token = next.to_string();
        }
    }

    async fn buckets(&self) -> Result<Vec<Entry>> {
        if let Some(bucket) = &self.config.bucket {
            return Ok(vec![folder(bucket)]);
        }
        let xml = self.xml("GET", ("", ""), &[], &[], &[]).await?;
        Ok(xml
            .each("Buckets")
            .flat_map(|b| b.each("Bucket"))
            .map(|b| Entry {
                modified: OffsetDateTime::parse(b.value("CreationDate"), &Rfc3339)
                    .ok()
                    .map(OffsetDateTime::unix_timestamp),
                ..folder(b.value("Name"))
            })
            .collect())
    }

    /// What is at a path, and for an object its ETag, both from one answer.
    async fn look(&self, path: &str) -> Result<(Entry, Option<String>)> {
        let (bucket, key) = split(path);
        if bucket.is_empty() {
            return Ok((folder("/"), None));
        }
        if key.is_empty() {
            self.objects(bucket, "", true, Some(1)).await?;
            return Ok((folder(bucket), None));
        }
        let response = self.call("HEAD", (bucket, key), &[], &[], &[]).await?;
        if response.status == 200 {
            let entry = Entry {
                kind: EntryKind::File,
                size: response.header("content-length").and_then(|v| v.parse().ok()).unwrap_or(0),
                modified: response
                    .header("last-modified")
                    .and_then(|v| OffsetDateTime::parse(v, &Rfc2822).ok())
                    .map(OffsetDateTime::unix_timestamp),
                ..folder(last_part(key))
            };
            let tag = response.header("etag").map(str::to_string).filter(|t| !t.is_empty());
            return Ok((entry, tag));
        }
        if response.status != 404 && response.status != 403 {
            return Err(failure(response.status, &Xml::default(), path));
        }
        // Keys without the right to list get 403 for names that do not exist.
        let denied = response.status == 403;
        match self.objects(bucket, &format!("{key}/"), true, Some(1)).await {
            Ok((objects, folders)) if !objects.is_empty() || !folders.is_empty() => {
                Ok((folder(last_part(key)), None))
            }
            Ok(_) if denied => Err(Error::Denied(path.into())),
            Ok(_) => Err(Error::NotFound(path.into())),
            Err(e) => Err(e),
        }
    }

    async fn find(&self, path: &str) -> Result<Entry> {
        Ok(self.look(path).await?.0)
    }

    async fn open(&self, path: &str, offset: u64) -> Result<Option<Response>> {
        let at = object_path(path)?;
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

    /// Forgets an unfinished upload, here and on the server.
    async fn abandon(&self, path: &str) -> bool {
        let Some(upload) = lock(&self.uploads).remove(path) else { return false };
        let id = upload.lock().await.id.take();
        if let (Some(id), Ok(at)) = (id, object_path(path)) {
            let _ = self.done("DELETE", at, &[("uploadId", id.as_str())], &[], &[]).await;
        }
        true
    }

    async fn write_at(&self, path: &str, offset: u64, data: &[u8]) -> Result<()> {
        let at = object_path(path)?;
        if offset == 0 {
            self.abandon(path).await;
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
        // Parts grow so that even very large files stay under the limit of 10 000 parts.
        let part_size = self.config.part_size.max(1) * (1 + upload.tags.len() / 1000);
        if upload.buffer.len() >= part_size {
            self.send_part(at, &mut upload).await?;
        }
        Ok(())
    }

    async fn send_part(&self, at: (&str, &str), upload: &mut Upload) -> Result<()> {
        let id = match &upload.id {
            Some(id) => id.clone(),
            None => {
                let xml = self.xml("POST", at, &[("uploads", "")], &[], &[]).await?;
                let id = xml.value("UploadId").to_string();
                if id.is_empty() {
                    return Err(Error::Protocol("the server did not start the upload".into()));
                }
                upload.id = Some(id.clone());
                id
            }
        };
        let number = (upload.tags.len() + 1).to_string();
        let query = [("partNumber", number.as_str()), ("uploadId", id.as_str())];
        let response = self.done("PUT", at, &query, &[], &upload.buffer).await?;
        let tag = response.header("etag").unwrap_or_default().to_string();
        upload.tags.push(tag);
        upload.buffer.clear();
        Ok(())
    }

    async fn complete(&self, at: (&str, &str), id: &str, tags: &[String]) -> Result<()> {
        let mut body = String::from("<CompleteMultipartUpload>");
        for (i, tag) in tags.iter().enumerate() {
            let _ =
                write!(body, "<Part><PartNumber>{}</PartNumber><ETag>{}</ETag></Part>", i + 1, escape(tag));
        }
        body.push_str("</CompleteMultipartUpload>");
        self.xml("POST", at, &[("uploadId", id)], &[], body.as_bytes()).await?;
        Ok(())
    }

    async fn finish_upload(&self, path: &str) -> Result<()> {
        let at = object_path(path)?;
        // Given up by someone meanwhile: the object there is still the old one.
        let upload = self.upload(path).ok_or_else(|| crate::fs::vanished(path))?;
        {
            let mut upload = upload.lock().await;
            if upload.id.is_some() {
                if !upload.buffer.is_empty() {
                    self.send_part(at, &mut upload).await?;
                }
                let id = upload.id.clone().unwrap_or_default();
                self.complete(at, &id, &upload.tags).await?;
            } else {
                self.done("PUT", at, &[], &[], &upload.buffer).await?;
            }
        }
        lock(&self.uploads).remove(path);
        Ok(())
    }

    async fn copy(&self, from: (&str, &str), to: (&str, &str), size: u64) -> Result<()> {
        let source = format!("/{}/{}", encode(from.0, false), encode(from.1, true));
        let source = ("x-amz-copy-source".to_string(), source);
        if size <= MAX_COPY {
            self.xml("PUT", to, &[], &[source], &[]).await?;
            return Ok(());
        }
        self.copy_parts(from, to, size, COPY_PART).await
    }

    /// Copies a large object in parts of `part` bytes, all of one version of it: the server refuses a part once the
    /// object has changed, and then there is no copy.
    async fn copy_parts(&self, from: (&str, &str), to: (&str, &str), size: u64, part: u64) -> Result<()> {
        let source = format!("/{}/{}", encode(from.0, false), encode(from.1, true));
        let source = ("x-amz-copy-source".to_string(), source);
        let path = format!("/{}/{}", from.0, from.1);
        let (now, tag) = self.look(&path).await?;
        if now.kind != EntryKind::File || now.size != size {
            return Err(Error::Invalid(format!("{path} changed before it was copied")));
        }
        let tag = tag.ok_or_else(|| {
            Error::Unsupported(
                "this server can't copy a file this large without risk of mixing versions".into(),
            )
        })?;
        let same = ("x-amz-copy-source-if-match".to_string(), tag);
        let id = self.xml("POST", to, &[("uploads", "")], &[], &[]).await?.value("UploadId").to_string();
        let parts = async {
            let mut tags = Vec::new();
            let mut start = 0;
            while start < size {
                let end = start.saturating_add(part).min(size);
                let range = (
                    "x-amz-copy-source-range".to_string(),
                    format!("bytes={start}-{}", end.saturating_sub(1)),
                );
                let number = (tags.len() + 1).to_string();
                let query = [("partNumber", number.as_str()), ("uploadId", id.as_str())];
                let extra = [source.clone(), same.clone(), range];
                let xml = self.xml("PUT", to, &query, &extra, &[]).await?;
                tags.push(xml.value("ETag").to_string());
                start = end;
            }
            self.complete(to, &id, &tags).await
        };
        let result = parts.await;
        if result.is_err() {
            let _ = self.done("DELETE", to, &[("uploadId", id.as_str())], &[], &[]).await;
        }
        result
    }

    async fn rename_all(&self, from: &str, to: &str) -> Result<()> {
        let (source, target) = (object_path(from)?, object_path(to)?);
        if source == target {
            return Ok(());
        }
        // Renaming never replaces.
        match self.find(to).await {
            Err(Error::NotFound(_)) => {}
            Err(e) => return Err(e),
            Ok(_) => return Err(Error::Invalid(crate::words::fill("{} already exists", &[to]))),
        }
        let found = self.find(from).await?;
        if found.kind == EntryKind::File {
            self.copy(source, target, found.size).await?;
            self.done("DELETE", source, &[], &[], &[]).await?;
            return Ok(());
        }
        let prefix = format!("{}/", source.1);
        let target_prefix = format!("{}/", target.1);
        if source.0 == target.0 && target_prefix.starts_with(&prefix) {
            return Err(Error::Invalid("a folder cannot be moved into itself".into()));
        }
        let (objects, _) = self.objects(source.0, &prefix, false, None).await?;
        // Everything is copied before anything is removed.
        for o in &objects {
            let rest = o.key.strip_prefix(&prefix).unwrap_or_default();
            let key = format!("{target_prefix}{rest}");
            self.copy((source.0, &o.key), (target.0, &key), o.size).await?;
        }
        for o in &objects {
            self.done("DELETE", (source.0, &o.key), &[], &[], &[]).await?;
        }
        Ok(())
    }

    async fn remove_all(&self, path: &str, is_folder: bool) -> Result<()> {
        let (bucket, key) = split(path);
        if bucket.is_empty() {
            return Err(Error::Denied("the list of buckets cannot be removed".into()));
        }
        if key.is_empty() {
            // Only an empty bucket goes: the server refuses the others.
            self.done("DELETE", (bucket, ""), &[], &[], &[]).await?;
            return Ok(());
        }
        if !is_folder {
            if let Some(name) = unfinished_name(last_part(path))
                && self.abandon(&join(&parent(path), name)).await
            {
                return Ok(());
            }
            self.done("DELETE", (bucket, key), &[], &[], &[]).await?;
            return Ok(());
        }
        let (objects, _) = self.objects(bucket, &format!("{key}/"), false, None).await?;
        for o in objects {
            self.done("DELETE", (bucket, &o.key), &[], &[], &[]).await?;
        }
        Ok(())
    }

    async fn make(&self, path: &str) -> Result<()> {
        let (bucket, key) = split(path);
        if bucket.is_empty() {
            return Err(Error::Invalid("the folder needs a name".into()));
        }
        if !key.is_empty() {
            self.done("PUT", (bucket, &format!("{key}/")), &[], &[], &[]).await?;
            return Ok(());
        }
        let region = &self.config.region;
        let body = if region == "us-east-1" {
            String::new()
        } else {
            format!(
                "<CreateBucketConfiguration><LocationConstraint>{}</LocationConstraint></CreateBucketConfiguration>",
                escape(region)
            )
        };
        self.done("PUT", (bucket, ""), &[], &[], body.as_bytes()).await?;
        Ok(())
    }
}

fn failure(status: u16, xml: &Xml, what: &str) -> Error {
    let code = xml.value("Code");
    let message = xml.value("Message");
    let said = if message.is_empty() { format!("the server answered {status}") } else { message.to_string() };
    let quoted = || match message.is_empty() {
        true => crate::words::fill("the server answered {}", &[&status.to_string()]),
        false => crate::words::fill("the server said: {}", &[message]),
    };
    match (status, code) {
        (_, "InvalidAccessKeyId" | "SignatureDoesNotMatch" | "ExpiredToken" | "InvalidToken") => {
            Error::Auth(said)
        }
        (_, "RequestTimeTooSkewed") => Error::Auth("this computer's clock differs from the server's".into()),
        (404, _) => Error::NotFound(what.into()),
        // Asked for only where a file must still be the one that was looked at.
        (412, _) => Error::Invalid(crate::words::fill("{} changed meanwhile", &[what])),
        (401 | 403, _) => Error::Denied(format!("{what}: {}", quoted())),
        _ => Error::Protocol(format!("{what}: {}", quoted())),
    }
}

impl FileSystem for S3Fs {
    fn label(&self) -> String {
        self.config.bucket.clone().unwrap_or_else(|| self.endpoint.host.clone())
    }
    fn protocol(&self) -> &'static str {
        "s3"
    }
    /// The server, not the bucket's name, which another server may have too.
    fn identity(&self) -> String {
        let e = &self.endpoint;
        format!("s3 {}://{}:{}", if e.https { "https" } else { "http" }, e.host.to_lowercase(), e.port)
    }
    fn home(&self) -> BoxFuture<'_, Result<String>> {
        Box::pin(async move { Ok(self.config.bucket.as_ref().map_or("/".into(), |b| format!("/{b}"))) })
    }
    /// Object storage has no links: a path leads where it says.
    fn real_path<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            let (bucket, key) = split(path);
            Ok(if key.is_empty() { format!("/{bucket}") } else { format!("/{bucket}/{key}") })
        })
    }
    fn list<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Vec<Entry>>> {
        Box::pin(async move {
            let (bucket, key) = split(path);
            if bucket.is_empty() {
                return self.buckets().await;
            }
            let prefix = if key.is_empty() { String::new() } else { format!("{key}/") };
            let (objects, folders) = self.objects(bucket, &prefix, true, None).await?;
            let mut out = Vec::with_capacity(objects.len() + folders.len());
            for f in &folders {
                let name = f.strip_prefix(&prefix).unwrap_or(f).trim_end_matches('/');
                if !name.is_empty() && unfinished_name(name).is_none() {
                    out.push(folder(name));
                }
            }
            for o in &objects {
                let name = o.key.strip_prefix(&prefix).unwrap_or(&o.key);
                // Files still being written are not there yet.
                if !name.is_empty() && unfinished_name(name).is_none() {
                    out.push(Entry {
                        kind: EntryKind::File,
                        size: o.size,
                        modified: o.modified,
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
        Box::pin(self.finish_upload(path))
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
        Box::pin(async { Err(Error::Unsupported("object storage has no file permissions".into())) })
    }
    fn set_modified<'a>(&'a self, _: &'a str, _: i64) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Err(Error::Unsupported("object storage sets its own dates".into())) })
    }
    fn capabilities(&self) -> Capabilities {
        // An object appears whole when its upload completes, and the server copies objects itself. An upload is
        // continued only within one connection's life (its parts are kept in memory), so Resume is not claimed.
        // ETags are not checksums, and conditional writes (If-Match) are not sent, so neither is claimed.
        Capabilities::basic().with([
            Capability::RandomAccess,
            Capability::AtomicReplace,
            Capability::ServerSideCopy,
            Capability::Multipart,
        ])
    }
    fn version<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<VersionToken>> {
        Box::pin(async move {
            // A bucket and a folder, which is only the beginning of other names, have nothing but their kind.
            let (entry, tag) = self.look(path).await?;
            let strength =
                if tag.is_some() { Strength::Strong } else { VersionToken::from_entry(&entry).strength };
            Ok(VersionToken { tag, strength, ..VersionToken::from_entry(&entry) })
        })
    }
    fn copy_within<'a>(&'a self, from: &'a str, to: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let (source, target) = (object_path(from)?, object_path(to)?);
            let size = self.find(from).await?.size;
            // Looked at first; S3 has no copy that refuses to replace, so one written in between is replaced.
            match self.find(to).await {
                Err(Error::NotFound(_)) => {}
                Ok(_) => return Err(Error::Invalid(crate::words::fill("{} already exists", &[to]))),
                Err(e) => return Err(e),
            }
            self.copy(source, target, size).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transfer::net::{direct_dial, system_clock};
    use crate::transfer::testing::test_tls;
    use std::collections::BTreeMap;

    #[test]
    fn a_bucket_name_alone_does_not_make_two_servers_one() {
        let at = |url: &str, bucket: &str| Server::elsewhere(url, bucket).identity();
        assert!(is_plain(" http://nas:9000/"));
        assert!(!is_plain("https://nas") && !is_plain("nas:9000") && !is_plain(""));
        assert_ne!(at("http://127.0.0.1:9000", "backups"), at("http://127.0.0.1:9001", "backups"));
        assert_ne!(at("http://127.0.0.1:9000", "backups"), at("https://127.0.0.1:9000", "backups"));
        assert_eq!(at("http://Localhost:9000", "backups"), at("http://localhost:9000", "other"));
    }
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

    const EMPTY: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

    type Pairs<'a> = &'a [(&'a str, &'a str)];

    fn signature(
        request: (&str, &str, Pairs<'_>, Pairs<'_>, &str),
        key: (&str, &str),
        service: &str,
        date: &str,
    ) -> String {
        let (method, path, query, headers, body_hash) = request;
        let signable = Signable { method, path, query: &pairs(query), headers: &pairs(headers), body_hash };
        let all = sign_v4(&signable, key.0, &Secret::new(key.1), "us-east-1", service, date);
        all.rsplit_once("Signature=").unwrap().1.to_string()
    }

    #[test]
    fn signatures_match_amazons_published_examples() {
        let suite = ("AKIDEXAMPLE", "wJalrXUtnFEMI/K7MDENG+bPxRfiCYEXAMPLEKEY");
        let when = "20150830T123600Z";
        let base = [("host", "example.amazonaws.com"), ("x-amz-date", when)];
        assert_eq!(
            signature(("GET", "/", &[], &base, EMPTY), suite, "service", when),
            "5fa00fa31553b73ebf1942676e86291e8372ff2a2260956d9b8aae1d763fbf31"
        );
        assert_eq!(
            signature(
                ("GET", "/", &[("Param2", "value2"), ("Param1", "value1")], &base, EMPTY),
                suite,
                "service",
                when
            ),
            "b97d918cfa904a5beff61c982a1b6f458b799221646efd99d3219ec94cdf2500"
        );
        // The examples in the S3 documentation.
        let s3 = ("AKIAIOSFODNN7EXAMPLE", "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY");
        let when = "20130524T000000Z";
        let host = ("host", "examplebucket.s3.amazonaws.com");
        let date = ("x-amz-date", when);
        let none = ("x-amz-content-sha256", EMPTY);
        assert_eq!(
            signature(
                ("GET", "/test.txt", &[], &[host, ("Range", "bytes=0-9"), none, date], EMPTY),
                s3,
                "s3",
                when
            ),
            "f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41"
        );
        let body = hex(&Sha256::digest(b"Welcome to Amazon S3."));
        let headers = [
            host,
            ("date", "Fri, 24 May 2013 00:00:00 GMT"),
            ("x-amz-storage-class", "REDUCED_REDUNDANCY"),
            ("x-amz-content-sha256", body.as_str()),
            date,
        ];
        assert_eq!(
            signature(("PUT", &encode("/test$file.text", true), &[], &headers, &body), s3, "s3", when),
            "98ad721746da40c64f1a55b78f14c238d841ea1380cd77a1b5971af0ece108bd"
        );
        assert_eq!(
            signature(("GET", "/", &[("lifecycle", "")], &[host, none, date], EMPTY), s3, "s3", when),
            "fea454ca298b7da1c68078a5d1bdbfbbe0d65c699e0f91ac7a200a0136783543"
        );
        let query = [("max-keys", "2"), ("prefix", "J")];
        assert_eq!(
            signature(("GET", "/", &query, &[host, none, date], EMPTY), s3, "s3", when),
            "34b48302e7b5fa45bde8084f4b7868a86f0a534bc59db6670ed5711ef69dc6f7"
        );
    }

    #[derive(Default)]
    struct Store {
        objects: BTreeMap<String, Vec<u8>>,
        parts: BTreeMap<String, BTreeMap<u32, Vec<u8>>>,
        log: Vec<String>,
        busy: u32,
        /// Said instead of the real continuation token; empty leaves it out.
        token: Option<&'static str>,
        /// Once this many parts were copied, this object changes.
        change_after_parts: Option<(usize, &'static str)>,
    }

    /// A small S3 server: one bucket called `box`, path style, two keys per list page.
    struct Server {
        store: Arc<Mutex<Store>>,
        port: u16,
    }

    impl Server {
        async fn start() -> Self {
            let store = Arc::new(Mutex::new(Store::default()));
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let shared = store.clone();
            tokio::spawn(async move {
                while let Ok((socket, _)) = listener.accept().await {
                    tokio::spawn(Self::serve(socket, shared.clone()));
                }
            });
            Self { store, port }
        }
        fn put(&self, key: &str, data: &[u8]) {
            lock(&self.store).objects.insert(key.into(), data.to_vec());
        }
        fn log(&self) -> Vec<String> {
            lock(&self.store).log.clone()
        }
        fn client(&self) -> S3Fs {
            self.client_with("AKID", 10)
        }
        fn elsewhere(url: &str, bucket: &str) -> S3Fs {
            let config = S3Config {
                bucket: Some(bucket.into()),
                ..S3Config::custom(url, "us-east-1", "AKID", Secret::new("secret"))
            };
            S3Fs::new(config, direct_dial(), test_tls(false), system_clock()).unwrap()
        }
        fn client_with(&self, access_key: &str, part_size: usize) -> S3Fs {
            let url = format!("http://127.0.0.1:{}", self.port);
            let config = S3Config {
                part_size,
                ..S3Config::custom(&url, "us-east-1", access_key, Secret::new("secret"))
            };
            S3Fs::new(config, direct_dial(), test_tls(false), system_clock()).unwrap()
        }
        async fn serve(socket: tokio::net::TcpStream, store: Arc<Mutex<Store>>) {
            let mut socket = BufReader::new(socket);
            loop {
                let mut head = Vec::new();
                while !head.ends_with(b"\r\n\r\n") {
                    if socket.read_until(b'\n', &mut head).await.unwrap_or(0) == 0 {
                        return;
                    }
                }
                let head = String::from_utf8(head).unwrap();
                let header = |name: &str| {
                    head.lines().find_map(|l| {
                        let (n, v) = l.split_once(": ")?;
                        n.eq_ignore_ascii_case(name).then(|| v.to_string())
                    })
                };
                let size: usize = header("content-length").unwrap().parse().unwrap();
                let mut body = vec![0; size];
                socket.read_exact(&mut body).await.unwrap();
                let mut first = head.split(' ');
                let method = first.next().unwrap().to_string();
                let target = first.next().unwrap().to_string();
                let (status, extra, answer) = Self::answer(&store, &method, &target, &header, &body);
                // Listings come back in chunks, the rest with a length.
                let mut out = format!("HTTP/1.1 {status} X\r\n{extra}").into_bytes();
                if answer.starts_with(b"<List") {
                    out.extend_from_slice(b"Transfer-Encoding: chunked\r\n\r\n");
                    for part in answer.chunks(50) {
                        out.extend_from_slice(format!("{:x}\r\n", part.len()).as_bytes());
                        out.extend_from_slice(part);
                        out.extend_from_slice(b"\r\n");
                    }
                    out.extend_from_slice(b"0\r\n\r\n");
                } else if method == "HEAD" {
                    out.extend_from_slice(b"\r\n");
                } else {
                    out.extend_from_slice(format!("Content-Length: {}\r\n\r\n", answer.len()).as_bytes());
                    out.extend_from_slice(&answer);
                }
                socket.write_all(&out).await.unwrap();
            }
        }
        fn tag(data: &[u8]) -> String {
            format!("\"{}\"", &hex(&Sha256::digest(data))[..16])
        }
        fn answer(
            store: &Mutex<Store>,
            method: &str,
            target: &str,
            header: &dyn Fn(&str) -> Option<String>,
            body: &[u8],
        ) -> (u16, String, Vec<u8>) {
            let mut s = lock(store);
            s.log.push(format!("{method} {target}"));
            let error = |status: u16, code: &str| {
                let xml = format!("<Error><Code>{code}</Code><Message>{code} &amp; more</Message></Error>");
                (status, String::new(), xml.into_bytes())
            };
            if s.busy > 0 {
                s.busy -= 1;
                return error(503, "SlowDown");
            }
            let auth = header("authorization").unwrap();
            if !auth.starts_with("AWS4-HMAC-SHA256 Credential=AKID/") {
                return error(403, "InvalidAccessKeyId");
            }
            assert_eq!(header("x-amz-content-sha256").unwrap(), hex(&Sha256::digest(body)));
            let (path, query) = target.split_once('?').unwrap_or((target, ""));
            let query: BTreeMap<String, String> = query
                .split('&')
                .filter_map(|p| p.split_once('='))
                .map(|(a, b)| (decode(a), decode(b)))
                .collect();
            let ok = |xml: String| (200, String::new(), xml.into_bytes());
            if path == "/" {
                return ok("<ListAllMyBucketsResult><Buckets><Bucket><Name>box</Name><CreationDate>2024-01-02T03:04:05.000Z</CreationDate></Bucket></Buckets></ListAllMyBucketsResult>".into());
            }
            let Some(key) = path.strip_prefix("/box") else { return error(404, "NoSuchBucket") };
            let key = decode(key.trim_start_matches('/'));
            if key.is_empty() && method == "GET" {
                assert_eq!(query["list-type"], "2");
                let prefix = &query["prefix"];
                let mut keys: Vec<String> = Vec::new();
                for k in s.objects.keys().filter(|k| k.starts_with(prefix.as_str())) {
                    let rest = &k[prefix.len()..];
                    let name = match rest.find('/') {
                        Some(i) if query.contains_key("delimiter") => format!("{prefix}{}", &rest[..=i]),
                        _ => k.clone(),
                    };
                    if !keys.contains(&name) || !name.ends_with('/') {
                        keys.push(name);
                    }
                }
                let skip: usize = query.get("continuation-token").map_or(0, |t| t.parse().unwrap());
                let mut xml = "<ListBucketResult><EncodingType>url</EncodingType>".to_string();
                for k in keys.iter().skip(skip).take(2) {
                    let shown = encode(k, true);
                    if k.ends_with('/') && query.contains_key("delimiter") && k != prefix {
                        xml += &format!("<CommonPrefixes><Prefix>{shown}</Prefix></CommonPrefixes>");
                    } else {
                        let size = s.objects[k].len();
                        xml += &format!(
                            "<Contents><Key>{shown}</Key><LastModified>2024-02-28T10:15:00.000Z</LastModified><Size>{size}</Size></Contents>"
                        );
                    }
                }
                if keys.len() > skip + 2 {
                    let next = s.token.map_or_else(|| (skip + 2).to_string(), str::to_string);
                    xml += "<IsTruncated>true</IsTruncated>";
                    if !next.is_empty() {
                        xml += &format!("<NextContinuationToken>{next}</NextContinuationToken>");
                    }
                }
                return ok(xml + "</ListBucketResult>");
            }
            match method {
                "HEAD" | "GET" => {
                    let Some(data) = s.objects.get(&key) else { return error(404, "NoSuchKey") };
                    let from = header("range").map(|r| {
                        r.trim_start_matches("bytes=").trim_end_matches('-').parse::<usize>().unwrap()
                    });
                    if from.is_some_and(|f| f >= data.len()) {
                        return error(416, "InvalidRange");
                    }
                    let extra = if method == "HEAD" {
                        format!(
                            "Content-Length: {}\r\nLast-Modified: Wed, 28 Feb 2024 10:15:00 GMT\r\nETag: {}\r\n",
                            data.len(),
                            Self::tag(data)
                        )
                    } else {
                        String::new()
                    };
                    (if from.is_some() { 206 } else { 200 }, extra, data[from.unwrap_or(0)..].to_vec())
                }
                "POST" if query.contains_key("uploads") => {
                    s.parts.insert("up&1".into(), BTreeMap::new());
                    ok("<R><UploadId>up&amp;1</UploadId></R>".into())
                }
                "POST" => {
                    let parts = s.parts.remove(&query["uploadId"]).unwrap();
                    let listed = String::from_utf8_lossy(body).matches("<PartNumber>").count();
                    assert_eq!(listed, parts.len());
                    s.objects.insert(key, parts.into_values().flatten().collect());
                    ok("<CompleteMultipartUploadResult/>".into())
                }
                "PUT" if header("x-amz-copy-source-range").is_some() => {
                    let from = decode(header("x-amz-copy-source").unwrap().strip_prefix("/box/").unwrap());
                    let data = s.objects[&from].clone();
                    if header("x-amz-copy-source-if-match").is_some_and(|t| t != Self::tag(&data)) {
                        return error(412, "PreconditionFailed");
                    }
                    let range = header("x-amz-copy-source-range").unwrap();
                    let (a, b) = range.strip_prefix("bytes=").unwrap().split_once('-').unwrap();
                    let (a, b): (usize, usize) = (a.parse().unwrap(), b.parse().unwrap());
                    let part: u32 = query["partNumber"].parse().unwrap();
                    let parts = s.parts.get_mut(&query["uploadId"]).unwrap();
                    parts.insert(part, data[a..=b].to_vec());
                    let copied = parts.len();
                    if let Some((after, name)) = s.change_after_parts
                        && copied == after
                    {
                        let size = s.objects[name].len();
                        s.objects.insert(name.into(), vec![b'!'; size]);
                    }
                    ok(format!("<CopyPartResult><ETag>\"p{part}\"</ETag></CopyPartResult>"))
                }
                "PUT" if query.contains_key("uploadId") => {
                    let part = query["partNumber"].parse().unwrap();
                    s.parts.get_mut(&query["uploadId"]).unwrap().insert(part, body.to_vec());
                    (200, format!("ETag: \"p{part}\"\r\n"), Vec::new())
                }
                "PUT" => match header("x-amz-copy-source") {
                    Some(from) => {
                        let from = decode(from.strip_prefix("/box/").unwrap());
                        let data = s.objects[&from].clone();
                        s.objects.insert(key, data);
                        ok("<CopyObjectResult/>".into())
                    }
                    None => {
                        s.objects.insert(key, body.to_vec());
                        ok(String::new())
                    }
                },
                "DELETE" if query.contains_key("uploadId") => {
                    s.parts.remove(&query["uploadId"]);
                    (204, String::new(), Vec::new())
                }
                "DELETE" => {
                    s.objects.remove(&key);
                    (204, String::new(), Vec::new())
                }
                _ => error(405, "MethodNotAllowed"),
            }
        }
    }

    fn names(list: &[Entry]) -> Vec<(&str, bool)> {
        list.iter().map(|e| (e.name.as_str(), e.kind == EntryKind::Folder)).collect()
    }

    #[tokio::test]
    async fn buckets_prefixes_and_pages_look_like_folders() {
        let server = Server::start().await;
        for key in ["a b/x", "a b/y", "c&d.txt", "e+f", "z"] {
            server.put(key, b"12345");
        }
        let fs = server.client();
        assert_eq!(names(&fs.list("/").await.unwrap()), [("box", true)]);
        let root = fs.list("/box").await.unwrap();
        assert_eq!(names(&root), [("a b", true), ("c&d.txt", false), ("e+f", false), ("z", false)]);
        assert_eq!((root[1].size, root[1].modified), (5, Some(1_709_115_300)));
        assert_eq!(names(&fs.list("/box/a b/").await.unwrap()), [("x", false), ("y", false)]);
        let file = fs.stat("/box/a b/x").await.unwrap();
        assert_eq!((file.kind, file.size, file.modified), (EntryKind::File, 5, Some(1_709_115_300)));
        assert_eq!(fs.stat("/box/a b").await.unwrap().kind, EntryKind::Folder);
        assert!(matches!(fs.stat("/box/nope").await, Err(Error::NotFound(_))));
        assert!(matches!(fs.list("/other").await, Err(Error::NotFound(_))));
    }

    #[tokio::test]
    async fn a_listing_that_stops_half_way_is_an_error() {
        let server = Server::start().await;
        for key in ["d/1", "d/2", "d/3", "d/4", "d/5"] {
            server.put(key, b"1");
        }
        let fs = server.client();
        for token in ["", "0"] {
            lock(&server.store).token = Some(token);
            assert!(matches!(fs.list("/box/d").await, Err(Error::Protocol(_))), "{token:?}");
            // Nothing is removed on the strength of part of a list.
            assert!(fs.remove("/box/d", true).await.is_err());
            assert_eq!(lock(&server.store).objects.len(), 5);
        }
    }

    #[tokio::test]
    async fn reading_streams_one_request_and_can_start_in_the_middle() {
        let server = Server::start().await;
        let data: Vec<u8> = (0..300_000u32).map(|i| i as u8).collect();
        server.put("f", &data);
        let fs = server.client();
        let mut got = Vec::new();
        loop {
            let more = fs.read("/box/f", got.len() as u64, 100_000).await.unwrap();
            if more.is_empty() {
                break;
            }
            got.extend(more);
        }
        assert_eq!(got, data);
        assert_eq!(server.log().iter().filter(|l| *l == "GET /box/f").count(), 1, "{:?}", server.log());
        assert_eq!(fs.read("/box/f", 299_998, 10).await.unwrap(), &data[299_998..]);
        assert!(fs.read("/box/f", 300_000, 10).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn small_files_use_one_request_and_large_ones_use_parts() {
        let server = Server::start().await;
        let fs = server.client();
        fs.write("/box/small", 0, b"abc").await.unwrap();
        fs.finish("/box/small").await.unwrap();
        assert_eq!(server.log(), ["PUT /box/small"]);
        for (i, part) in [b"0123456789ab", b"cdefghijklmn", b"opqrstuvwxyz"].iter().enumerate() {
            fs.write("/box/large", i as u64 * 12, &part[..]).await.unwrap();
        }
        fs.write("/box/large", 36, b"!").await.unwrap();
        fs.finish("/box/large").await.unwrap();
        assert_eq!(lock(&server.store).objects["large"], b"0123456789abcdefghijklmnopqrstuvwxyz!");
        assert!(server.log().contains(&"PUT /box/large?partNumber=4&uploadId=up%261".to_string()));
        assert!(matches!(fs.write("/box/new", 5, b"x").await, Err(Error::Unsupported(_))));
        // Dropping an unfinished upload frees it on the server.
        fs.write("/box/gone", 0, b"0123456789ab").await.unwrap();
        fs.remove("/box/.gone.shellglow-part", false).await.unwrap();
        assert!(lock(&server.store).parts.is_empty());
    }

    #[tokio::test]
    async fn a_large_copy_is_all_of_one_version_or_not_there() {
        let server = Server::start().await;
        let fs = server.client();
        server.put("big", b"0123456789ab");
        let copy = || fs.copy_parts(("box", "big"), ("box", "copy"), 12, 5);
        copy().await.unwrap();
        assert_eq!(lock(&server.store).objects["copy"], b"0123456789ab");
        lock(&server.store).objects.remove("copy");
        // Written over by someone, at the same size, while it is copied.
        lock(&server.store).change_after_parts = Some((1, "big"));
        let mixed = copy().await;
        assert!(matches!(&mixed, Err(Error::Invalid(m)) if m.contains("changed")), "{mixed:?}");
        let store = lock(&server.store);
        assert!(!store.objects.contains_key("copy"));
        assert!(store.parts.is_empty(), "the parts are given up on the server too");
    }

    #[tokio::test]
    async fn folders_buckets_and_the_root_have_a_version_too() {
        let server = Server::start().await;
        server.put("dir/f", b"123");
        let fs = server.client();
        for path in ["/", "/box", "/box/dir"] {
            let version = fs.version(path).await.unwrap();
            assert_eq!(
                (version.kind, version.tag, version.strength),
                (EntryKind::Folder, None, Strength::None)
            );
        }
        let file = fs.version("/box/dir/f").await.unwrap();
        assert_eq!((file.kind, file.size, file.strength), (EntryKind::File, 3, Strength::Strong));
        assert!(matches!(fs.version("/box/no").await, Err(Error::NotFound(_))));
        assert_eq!(fs.real_path("/box/dir/f").await.unwrap(), "/box/dir/f");
    }

    #[tokio::test]
    async fn an_upload_given_up_by_someone_is_not_called_finished() {
        let server = Server::start().await;
        server.put("f", b"old");
        let fs = server.client();
        fs.write("/box/f", 0, b"new").await.unwrap();
        fs.remove("/box/.f.shellglow-part", false).await.unwrap();
        assert!(fs.finish("/box/f").await.is_err());
        assert_eq!(lock(&server.store).objects["f"], b"old");
    }

    #[tokio::test]
    async fn folders_can_be_made_renamed_and_removed() {
        let server = Server::start().await;
        let fs = server.client();
        fs.mkdir("/box/new").await.unwrap();
        assert_eq!(fs.stat("/box/new").await.unwrap().kind, EntryKind::Folder);
        assert!(fs.list("/box/new").await.unwrap().is_empty());
        for key in ["new/1", "new/deep/2", "new/deep/3"] {
            server.put(key, key.as_bytes());
        }
        assert!(fs.rename("/box/new", "/box/new/inside").await.is_err());
        fs.rename("/box/new", "/box/old").await.unwrap();
        fs.rename("/box/old/1", "/box/one").await.unwrap();
        let keys: Vec<String> = lock(&server.store).objects.keys().cloned().collect();
        assert_eq!(keys, ["old/", "old/deep/2", "old/deep/3", "one"]);
        fs.remove("/box/old", true).await.unwrap();
        fs.remove("/box/one", false).await.unwrap();
        assert!(lock(&server.store).objects.is_empty());
        assert!(matches!(fs.chmod("/box/x", 0o644).await, Err(Error::Unsupported(_))));
    }

    #[tokio::test]
    async fn errors_are_explained_and_busy_servers_are_retried() {
        let server = Server::start().await;
        let error = server.client_with("WRONG", 10).list("/").await.unwrap_err();
        assert_eq!(error.to_string(), "sign-in failed: InvalidAccessKeyId & more");
        lock(&server.store).busy = 2;
        assert_eq!(server.client().list("/").await.unwrap().len(), 1);
        assert!(!format!("{:?}", server.client().config).contains("secret\""));
    }
}
