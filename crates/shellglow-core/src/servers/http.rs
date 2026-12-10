// SPDX-License-Identifier: GPL-3.0-only
//! HTTP/1.1 file server: GET and HEAD with ranges and folder listings, PUT when changes are allowed.

use super::{Ctx, LOGIN_DELAY, is_loopback, root, within};
use crate::{Error, Result};
use base64::Engine;
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;
use time::OffsetDateTime;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncSeekExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use zeroize::Zeroizing;

const MAX_HEAD: usize = 16 * 1024;
const MAX_HEADERS: usize = 100;
/// How long a client may take to send a request, or sit idle between requests.
const PATIENCE: Duration = Duration::from_secs(30);
/// The slowest a file may go either way, in bytes a second: a client that sends or takes a byte now
/// and then must not hold its place for ever.
const SLOWEST: u64 = 8 * 1024;

/// How long `bytes` may take to go through, at the very slowest.
pub(super) fn allowed(bytes: u64) -> Duration {
    PATIENCE.saturating_add(Duration::from_secs(bytes / SLOWEST))
}

/// Do `work`, but within `limit` in all.
pub(super) async fn in_all<T>(limit: Duration, work: impl Future<Output = Result<T>>) -> Result<T> {
    match tokio::time::timeout(limit, work).await {
        Ok(done) => done,
        Err(_) => Err(Error::Connect("too slow: it was given up".into())),
    }
}

type Stream = BufReader<TcpStream>;

pub(super) async fn client(stream: TcpStream, peer: SocketAddr, ctx: Ctx) -> Result<()> {
    let mut stream = BufReader::new(stream);
    loop {
        let head = match tokio::time::timeout(PATIENCE, read_head(&mut stream)).await {
            Ok(Ok(Some(head))) => head,
            // The client is done, or never came back.
            Ok(Ok(None)) | Err(_) => return Ok(()),
            Ok(Err(refusal)) => {
                refusal.send(&mut stream, false, false).await?;
                return Ok(());
            }
        };
        let request = match Request::parse(&head) {
            Ok(request) => request,
            Err(refusal) => {
                refusal.send(&mut stream, false, false).await?;
                return Ok(());
            }
        };
        let outcome = answer(&mut stream, &request, peer, &ctx).await;
        let (keep, status) = match outcome {
            Ok((keep, status)) => (keep, status),
            Err(Failure::Refused(refusal)) => {
                let keep = request.keep_alive && request.body == 0;
                refusal.send(&mut stream, request.method == "HEAD", keep).await?;
                (keep, refusal.status)
            }
            Err(Failure::Broken(e)) => return Err(e),
        };
        ctx.client(peer, format!("{} {} {status}", request.method, request.path));
        if !keep {
            let _ = stream.shutdown().await;
            return Ok(());
        }
    }
}

/// An answer that is only a status and a sentence.
struct Refusal {
    status: u16,
    text: &'static str,
    header: String,
}

enum Failure {
    Refused(Refusal),
    /// The connection can't be used any more.
    Broken(Error),
}

impl From<Error> for Failure {
    fn from(e: Error) -> Self {
        match e {
            Error::NotFound(_) => refuse(404, "Not found").into(),
            Error::Denied(_) => refuse(403, "Not allowed").into(),
            Error::Invalid(_) => refuse(409, "Conflict").into(),
            e => Self::Broken(e),
        }
    }
}
impl From<std::io::Error> for Failure {
    fn from(e: std::io::Error) -> Self {
        Self::Broken(e.into())
    }
}
impl From<Refusal> for Failure {
    fn from(refusal: Refusal) -> Self {
        Self::Refused(refusal)
    }
}

fn refuse(status: u16, text: &'static str) -> Refusal {
    Refusal { status, text, header: String::new() }
}

impl Refusal {
    async fn send(&self, stream: &mut Stream, head_only: bool, keep: bool) -> Result<()> {
        let connection = if keep { "keep-alive" } else { "close" };
        let body = if head_only { String::new() } else { format!("{}\n", self.text) };
        let text = format!(
            "HTTP/1.1 {} {}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: {connection}\r\n{}\r\n{body}",
            self.status,
            self.text,
            self.text.len() + 1,
            self.header,
        );
        within(PATIENCE, stream.write_all(text.as_bytes())).await
    }
}

/// Read up to the blank line. `None` when the client closed instead of asking again. It may carry a
/// password (Authorization), so every copy of it is wiped.
async fn read_head(stream: &mut Stream) -> std::result::Result<Option<Zeroizing<String>>, Refusal> {
    // Room for all of it from the start, so growing never leaves a copy behind.
    let mut head = Zeroizing::new(Vec::with_capacity(MAX_HEAD + 1));
    loop {
        let before = head.len();
        let limit = (MAX_HEAD + 1).saturating_sub(before) as u64;
        match (&mut *stream).take(limit).read_until(b'\n', &mut head).await {
            Ok(0) | Err(_) if head.is_empty() => return Ok(None),
            Ok(0) | Err(_) => return Err(refuse(400, "Incomplete request")),
            Ok(_) => {}
        }
        if head.len() > MAX_HEAD {
            return Err(refuse(431, "Request header too large"));
        }
        if !head.ends_with(b"\n") {
            return Err(refuse(400, "Incomplete request"));
        }
        match head.get(before..) {
            Some(b"\r\n" | b"\n") if before > 0 => break,
            // A stray blank line before a request is harmless.
            Some(b"\r\n" | b"\n") => head.clear(),
            _ => {}
        }
    }
    match std::str::from_utf8(&head) {
        Ok(text) => Ok(Some(Zeroizing::new(text.to_string()))),
        Err(_) => Err(refuse(400, "Request header is not text")),
    }
}

struct Request {
    method: String,
    /// Decoded, starting with `/`.
    path: String,
    headers: Vec<(String, String)>,
    keep_alive: bool,
    body: u64,
}

/// One of the headers may be a password.
impl Drop for Request {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        for (_, value) in &mut self.headers {
            value.zeroize();
        }
    }
}

impl Request {
    fn parse(head: &str) -> std::result::Result<Self, Refusal> {
        let bad = || refuse(400, "Bad request");
        let mut lines = head.lines();
        let mut first = lines.next().unwrap_or_default().split(' ');
        let (Some(method), Some(target), Some(version), None) =
            (first.next(), first.next(), first.next(), first.next())
        else {
            return Err(bad());
        };
        if !matches!(version, "HTTP/1.1" | "HTTP/1.0") {
            return Err(refuse(505, "HTTP version not supported"));
        }
        let mut headers = Vec::new();
        for line in lines.filter(|line| !line.is_empty()) {
            let (name, value) = line.split_once(':').ok_or_else(bad)?;
            if name.is_empty() || name.contains(|c: char| c.is_whitespace() || c.is_control()) {
                return Err(bad());
            }
            headers.push((name.to_ascii_lowercase(), value.trim().to_string()));
            if headers.len() > MAX_HEADERS {
                return Err(refuse(431, "Too many header lines"));
            }
        }
        let path = target.split(['?', '#']).next().unwrap_or_default();
        if !path.starts_with('/') {
            return Err(bad());
        }
        let path = decode(path).ok_or_else(bad)?;
        let mut request = Self { method: method.into(), path, headers, keep_alive: false, body: 0 };
        let connection = request.header("connection").unwrap_or_default().to_ascii_lowercase();
        request.keep_alive = match version {
            "HTTP/1.1" => !connection.contains("close"),
            _ => connection.contains("keep-alive"),
        };
        if request.header("transfer-encoding").is_some() {
            return Err(refuse(411, "Length required"));
        }
        let mut lengths = request.headers.iter().filter(|(name, _)| name == "content-length");
        if let Some((_, length)) = lengths.next() {
            if lengths.next().is_some() || !length.bytes().all(|b| b.is_ascii_digit()) {
                return Err(bad());
            }
            request.body = length.parse().map_err(|_| bad())?;
        }
        let hosts = request.headers.iter().filter(|(name, _)| name == "host").count();
        if hosts > 1 || (hosts == 0 && version == "HTTP/1.1") {
            return Err(bad());
        }
        Ok(request)
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n == name).map(|(_, value)| value.as_str())
    }
}

/// Undo percent-encoding; `None` when the result isn't text.
fn decode(text: &str) -> Option<String> {
    let mut out = Vec::with_capacity(text.len());
    let mut bytes = text.bytes();
    while let Some(byte) = bytes.next() {
        if byte != b'%' {
            out.push(byte);
            continue;
        }
        let digit = |b: Option<u8>| b.and_then(|b| char::from(b).to_digit(16));
        let (high, low) = (digit(bytes.next())?, digit(bytes.next())?);
        out.push(u8::try_from(high * 16 + low).ok()?);
    }
    String::from_utf8(out).ok()
}

fn encode(text: &str) -> String {
    use std::fmt::Write;
    text.bytes().fold(String::new(), |mut out, byte| {
        if byte.is_ascii_alphanumeric() || b"-_.~/".contains(&byte) {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
        out
    })
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// While only this computer may connect, a web page elsewhere must not get in by pointing its own
/// name at 127.0.0.1: accept addresses and `localhost`, not names.
fn host_allowed(request: &Request, ctx: &Ctx) -> bool {
    let Some(host) = request.header("host") else { return true };
    if !is_loopback(ctx.config.bind) {
        return true;
    }
    let name = match host.strip_prefix('[') {
        Some(rest) => rest.split(']').next().unwrap_or_default(),
        None => host.split(':').next().unwrap_or_default(),
    };
    name.eq_ignore_ascii_case("localhost") || name.parse::<IpAddr>().is_ok()
}

async fn answer(
    stream: &mut Stream,
    request: &Request,
    peer: SocketAddr,
    ctx: &Ctx,
) -> std::result::Result<(bool, u16), Failure> {
    if !host_allowed(request, ctx) {
        return Err(refuse(421, "Unknown host name").into());
    }
    // A user name alone is asked for too, as FTP does.
    if (ctx.config.password.is_some() || ctx.config.user.is_some()) && !signed_in(request, peer, ctx) {
        tokio::time::sleep(LOGIN_DELAY).await;
        let header = "WWW-Authenticate: Basic realm=\"Shellglow\", charset=\"UTF-8\"\r\n".into();
        return Err(Refusal { header, ..refuse(401, "Sign-in required") }.into());
    }
    match request.method.as_str() {
        "GET" | "HEAD" => get(stream, request, ctx).await,
        "PUT" => put(stream, request, ctx).await,
        _ => {
            let allow = if ctx.config.read_only { "GET, HEAD" } else { "GET, HEAD, PUT" };
            let header = format!("Allow: {allow}\r\n");
            Err(Refusal { header, ..refuse(405, "Method not allowed") }.into())
        }
    }
}

fn signed_in(request: &Request, peer: SocketAddr, ctx: &Ctx) -> bool {
    let credentials = request
        .header("authorization")
        .and_then(|value| value.split_once(' '))
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("basic"))
        .and_then(|(_, data)| base64::engine::general_purpose::STANDARD.decode(data.trim()).ok())
        .map(zeroize::Zeroizing::new);
    let credentials = credentials.as_ref().and_then(|data| std::str::from_utf8(data).ok());
    match credentials.and_then(|text| text.split_once(':')) {
        Some((user, password)) => ctx.login_ok(peer, user, password),
        None => false,
    }
}

async fn get(stream: &mut Stream, request: &Request, ctx: &Ctx) -> std::result::Result<(bool, u16), Failure> {
    let keep = request.keep_alive && request.body == 0;
    let mut path = request.path.clone();
    let meta = ctx.root.metadata(&path).await?;
    if meta.is_dir() {
        if !path.ends_with('/') {
            let header = format!("Location: {}/\r\n", encode(&path));
            return Err(Refusal { header, ..refuse(301, "Moved") }.into());
        }
        let index = format!("{path}index.html");
        if ctx.root.file(&index).await.is_err() {
            return listing(stream, request, ctx, keep).await;
        }
        path = index;
    }
    let (full, meta) = ctx.root.file(&path).await?;
    let mut file = tokio::fs::File::open(full).await.map_err(|e| root::friendly(e.into()))?;
    let (size, modified) = (meta.len(), http_date(root::modified(&meta)));
    let wanted = match request.header("if-range") {
        Some(validator) if validator != modified => None,
        _ => request.header("range"),
    };
    let (status, start, length, range) = match wanted.map_or(Range::Whole, |text| parse_range(text, size)) {
        Range::Whole => ("200 OK", 0, size, String::new()),
        Range::Part(first, last) => (
            "206 Partial Content",
            first,
            last - first + 1,
            format!("Content-Range: bytes {first}-{last}/{size}\r\n"),
        ),
        Range::Outside => {
            let header = format!("Content-Range: bytes */{size}\r\n");
            return Err(Refusal { header, ..refuse(416, "Range not satisfiable") }.into());
        }
    };
    let connection = if keep { "keep-alive" } else { "close" };
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {}\r\nContent-Length: {length}\r\n{range}Accept-Ranges: bytes\r\nLast-Modified: {modified}\r\nX-Content-Type-Options: nosniff\r\nConnection: {connection}\r\n\r\n",
        mime(&path),
    );
    within(PATIENCE, stream.write_all(head.as_bytes())).await?;
    if request.method == "GET" {
        file.seek(std::io::SeekFrom::Start(start)).await?;
        send(stream, &mut file, length).await?;
    }
    Ok((keep, if range.is_empty() { 200 } else { 206 }))
}

async fn send(stream: &mut Stream, file: &mut tokio::fs::File, mut left: u64) -> Result<()> {
    let mut buffer = vec![0u8; 64 * 1024];
    let sending = async move {
        while left > 0 {
            let want = usize::try_from(left).unwrap_or(usize::MAX).min(buffer.len());
            let n = file.read(buffer.get_mut(..want).unwrap_or_default()).await?;
            if n == 0 {
                return Err(Error::Protocol("the file got shorter while it was being sent".into()));
            }
            within(PATIENCE, stream.write_all(buffer.get(..n).unwrap_or_default())).await?;
            left -= n as u64;
        }
        Ok(())
    };
    in_all(allowed(left), sending).await
}

enum Range {
    Whole,
    /// First and last byte, both included.
    Part(u64, u64),
    Outside,
}

/// One byte range; several at once, or anything unclear, means the whole file.
fn parse_range(text: &str, size: u64) -> Range {
    let Some((first, last)) = text.strip_prefix("bytes=").and_then(|r| r.trim().split_once('-')) else {
        return Range::Whole;
    };
    let last_byte = size.saturating_sub(1);
    match (first.parse::<u64>(), last.parse::<u64>()) {
        (Ok(first), Ok(last)) if first > last => Range::Whole,
        (Ok(first), _) if first >= size => Range::Outside,
        (Ok(first), Ok(last)) => Range::Part(first, last.min(last_byte)),
        (Ok(first), Err(_)) if last.is_empty() => Range::Part(first, last_byte),
        (Err(_), Ok(count)) if first.is_empty() => match count == 0 || size == 0 {
            true => Range::Outside,
            false => Range::Part(size.saturating_sub(count), last_byte),
        },
        _ => Range::Whole,
    }
}

async fn listing(
    stream: &mut Stream,
    request: &Request,
    ctx: &Ctx,
    keep: bool,
) -> std::result::Result<(bool, u16), Failure> {
    let mut items = ctx.root.list(&request.path).await?;
    items.sort_by_key(|item| !item.meta.is_dir());
    let title = escape(&request.path);
    let mut body = format!(
        "<!doctype html>\n<html><head><meta charset=\"utf-8\"><title>{title}</title>\
         <style>body{{font-family:sans-serif;margin:2em}}td{{padding:.1em 1em .1em 0}}</style></head>\
         <body><h1>{title}</h1><table>\n"
    );
    if request.path != "/" {
        body.push_str("<tr><td><a href=\"../\">../</a></td><td></td></tr>\n");
    }
    for item in items {
        let slash = if item.meta.is_dir() { "/" } else { "" };
        let size = if item.meta.is_dir() { String::new() } else { item.meta.len().to_string() };
        body.push_str(&format!(
            "<tr><td><a href=\"./{}{slash}\">{}{slash}</a></td><td>{size}</td></tr>\n",
            encode(&item.name),
            escape(&item.name),
        ));
    }
    body.push_str("</table></body></html>\n");
    let connection = if keep { "keep-alive" } else { "close" };
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'\r\nX-Content-Type-Options: nosniff\r\nConnection: {connection}\r\n\r\n",
        body.len(),
    );
    within(PATIENCE, stream.write_all(head.as_bytes())).await?;
    if request.method == "GET" {
        within(PATIENCE, stream.write_all(body.as_bytes())).await?;
    }
    Ok((keep, 200))
}

async fn put(stream: &mut Stream, request: &Request, ctx: &Ctx) -> std::result::Result<(bool, u16), Failure> {
    ctx.writable()?;
    if request.header("content-length").is_none() {
        return Err(refuse(411, "Length required").into());
    }
    if request.body > root::MAX_UPLOAD {
        return Err(refuse(413, "Content too large").into());
    }
    let is_new = ctx.root.metadata(&request.path).await.is_err();
    let mut upload = ctx.root.upload(&request.path).await?;
    if request.header("expect").is_some_and(|e| e.eq_ignore_ascii_case("100-continue")) {
        within(PATIENCE, stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n")).await?;
    }
    let mut left = request.body;
    let mut buffer = vec![0u8; 64 * 1024];
    let receiving = async {
        while left > 0 {
            let want = usize::try_from(left).unwrap_or(usize::MAX).min(buffer.len());
            let n = within(PATIENCE, stream.read(buffer.get_mut(..want).unwrap_or_default())).await?;
            if n == 0 {
                return Err(Error::Protocol("the upload was cut short".into()));
            }
            upload.write(buffer.get(..n).unwrap_or_default()).await?;
            left -= n as u64;
        }
        Ok(())
    };
    // Whatever went wrong, the connection can't be used any more: part of the body may be unread.
    in_all(allowed(request.body), receiving).await.map_err(Failure::Broken)?;
    upload.commit().await?;
    let (status, text) = if is_new { (201, "201 Created") } else { (200, "200 OK") };
    let connection = if request.keep_alive { "keep-alive" } else { "close" };
    let head = format!("HTTP/1.1 {text}\r\nContent-Length: 0\r\nConnection: {connection}\r\n\r\n");
    within(PATIENCE, stream.write_all(head.as_bytes())).await?;
    Ok((request.keep_alive, status))
}

fn http_date(seconds: i64) -> String {
    const FORMAT: &[time::format_description::BorrowedFormatItem<'_>] = time::macros::format_description!(
        "[weekday repr:short], [day] [month repr:short] [year] [hour]:[minute]:[second] GMT"
    );
    OffsetDateTime::from_unix_timestamp(seconds).ok().and_then(|t| t.format(&FORMAT).ok()).unwrap_or_default()
}

fn mime(path: &str) -> &'static str {
    let extension = path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    match extension.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "txt" | "log" | "md" | "conf" | "cfg" | "ini" | "toml" | "yaml" | "yml" | "sh" | "rs" | "c" | "h"
        | "py" => "text/plain; charset=utf-8",
        "csv" => "text/csv; charset=utf-8",
        "json" | "map" => "application/json",
        "xml" => "application/xml",
        "wasm" => "application/wasm",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        "gz" | "tgz" => "application/gzip",
        "tar" => "application/x-tar",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "webp" => "image/webp",
        "ico" => "image/vnd.microsoft.icon",
        "mp3" => "audio/mpeg",
        "ogg" => "audio/ogg",
        "wav" => "audio/wav",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_transfer_may_take_only_so_long_in_all() {
        assert_eq!(allowed(0), PATIENCE);
        assert_eq!(allowed(8 * 1024 * 1024), PATIENCE + Duration::from_secs(1024));
        assert!(allowed(u64::MAX) > Duration::from_secs(1 << 40));
    }

    #[tokio::test]
    async fn a_trickle_is_given_up() {
        // A byte now and then: every single wait is short, the whole never ends.
        let trickle = async {
            for _ in 0..1000 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            Ok(())
        };
        let outcome = in_all(Duration::from_millis(100), trickle).await;
        assert!(matches!(outcome, Err(Error::Connect(_))));
    }
}
