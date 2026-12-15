// SPDX-License-Identifier: GPL-3.0-only
//! A small HTTP/1.1 client: enough for object storage, with streamed answers and reused connections.

use super::net::{BoxStream, Dial, Tls, in_time};
use crate::{Error, Result};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use zeroize::Zeroizing;

const MAX_HEAD: usize = 64 * 1024;
const MAX_IDLE: usize = 8;

/// Where a server is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub https: bool,
    pub host: String,
    pub port: u16,
}

impl Endpoint {
    /// Reads `https://host[:port]`. Without a scheme, https is used.
    pub fn parse(url: &str) -> Result<Self> {
        let bad = || Error::Invalid(format!("{url} is not a web address"));
        let (https, rest) = match url.trim().split_once("://") {
            Some(("https", rest)) => (true, rest),
            Some(("http", rest)) => (false, rest),
            Some(_) => return Err(bad()),
            None => (true, url.trim()),
        };
        let rest = rest.trim_end_matches('/');
        if rest.contains(['/', '?', '#', '@']) || rest.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(bad());
        }
        let default = if https { 443 } else { 80 };
        let (host, port) = match rest.rsplit_once(':') {
            Some((host, port)) if !rest.ends_with(']') => (host, port.parse().map_err(|_| bad())?),
            _ => (rest, default),
        };
        let host = host.trim_start_matches('[').trim_end_matches(']');
        if host.is_empty() {
            return Err(bad());
        }
        Ok(Self { https, host: host.into(), port })
    }
    /// The value of the Host header.
    pub fn authority(&self) -> String {
        let host = if self.host.contains(':') { format!("[{}]", self.host) } else { self.host.clone() };
        if self.port == if self.https { 443 } else { 80 } { host } else { format!("{host}:{}", self.port) }
    }
}

pub struct Request<'a> {
    pub method: &'a str,
    /// Path and query, already encoded.
    pub target: &'a str,
    /// Sent as they are; Host and Content-Length are added.
    pub headers: &'a [(String, String)],
    pub body: &'a [u8],
}

pub struct Response {
    pub status: u16,
    /// May hold a session cookie: wiped when dropped, on every path.
    headers: Zeroizing<Vec<(String, String)>>,
    pub body: Body,
}

impl Response {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }

    /// Every header, as sent, taken out (Set-Cookie comes once per cookie); `header` finds none after.
    pub fn take_headers(&mut self) -> Vec<(String, String)> {
        std::mem::take(&mut *self.headers)
    }
}

type Idle = Arc<Mutex<Vec<(Endpoint, Conn)>>>;
type Conn = BufReader<BoxStream>;

enum Left {
    Length(u64),
    /// Bytes left in the current chunk; `None` before the first one.
    Chunked(Option<u64>),
    UntilClose,
    Nothing,
}

/// The rest of an answer. Dropping it before the end closes the connection.
pub struct Body {
    conn: Option<Conn>,
    left: Left,
    keep: bool,
    idle: Idle,
    endpoint: Endpoint,
    timeout: Duration,
}

impl Body {
    /// Up to `max` more bytes; empty at the end.
    pub async fn chunk(&mut self, max: usize) -> Result<Vec<u8>> {
        let timeout = self.timeout;
        in_time(timeout, "the server's answer", self.chunk_now(max)).await
    }

    async fn chunk_now(&mut self, max: usize) -> Result<Vec<u8>> {
        // Taken out so that a failure, or giving up half-way, closes the connection.
        let Some(mut conn) = self.conn.take() else { return Ok(Vec::new()) };
        let allowed = match &mut self.left {
            Left::Nothing | Left::Length(0) => return Ok(self.end(conn)),
            Left::Length(n) => *n,
            Left::UntilClose => u64::MAX,
            Left::Chunked(n) => {
                if matches!(n, None | Some(0)) {
                    if n.is_some() {
                        line(&mut conn).await?;
                    }
                    let size = line(&mut conn).await?;
                    let size = size.split(';').next().unwrap_or_default().trim();
                    let size = u64::from_str_radix(size, 16)
                        .map_err(|_| Error::Protocol("the server sent a broken answer".into()))?;
                    if size == 0 {
                        for _ in 0..100 {
                            if line(&mut conn).await?.is_empty() {
                                return Ok(self.end(conn));
                            }
                        }
                        return Err(Error::Protocol("the server sent too many trailers".into()));
                    }
                    *n = Some(size);
                }
                n.unwrap_or(0)
            }
        };
        let take = usize::try_from(allowed).unwrap_or(usize::MAX).min(max.max(1)).min(1 << 20);
        // Read straight into new room: nothing is zeroed first.
        let mut out = Vec::with_capacity(take);
        let got = (&mut conn).take(take as u64).read_buf(&mut out).await?;
        match &mut self.left {
            Left::UntilClose if got == 0 => return Ok(Vec::new()),
            _ if got == 0 => {
                return Err(Error::Protocol("the server closed the connection too early".into()));
            }
            Left::Length(n) | Left::Chunked(Some(n)) => *n -= got as u64,
            _ => {}
        }
        self.conn = Some(conn);
        Ok(out)
    }

    fn end(&mut self, conn: Conn) -> Vec<u8> {
        if self.keep {
            let mut idle = self.idle.lock().unwrap_or_else(PoisonError::into_inner);
            if idle.len() < MAX_IDLE {
                idle.push((self.endpoint.clone(), conn));
            }
        }
        self.left = Left::Nothing;
        Vec::new()
    }

    /// Everything that is left, refusing more than `limit` bytes.
    pub async fn all(&mut self, limit: usize) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        loop {
            let more = self.chunk(64 * 1024).await?;
            if more.is_empty() {
                return Ok(out);
            }
            if out.len() + more.len() > limit {
                return Err(Error::Protocol("the server's answer is too large".into()));
            }
            out.extend_from_slice(&more);
        }
    }
}

/// Sends requests, reusing connections.
pub struct HttpClient {
    dial: Dial,
    tls: Tls,
    idle: Idle,
    timeout: Duration,
}

impl HttpClient {
    pub fn new(dial: Dial, tls: Tls, timeout: Duration) -> Self {
        Self { dial, tls, idle: Idle::default(), timeout }
    }

    async fn connect(&self, to: &Endpoint) -> Result<Conn> {
        in_time(self.timeout, "connecting", async {
            let stream = (self.dial)(to.host.clone(), to.port).await?;
            let stream = if to.https { self.tls.connect(&to.host, stream).await? } else { stream };
            Ok(BufReader::with_capacity(64 * 1024, stream))
        })
        .await
    }

    /// Lets go of every connection kept for later: their buffers hold the last answers.
    pub fn let_go_idle(&self) {
        self.idle.lock().unwrap_or_else(PoisonError::into_inner).clear();
    }

    /// Sends a request and reads the answer's headers.
    pub async fn send(&self, to: &Endpoint, request: &Request<'_>) -> Result<Response> {
        allowed(request)?;
        let reused = {
            let mut idle = self.idle.lock().unwrap_or_else(PoisonError::into_inner);
            let at = idle.iter().position(|(e, _)| e == to);
            at.map(|i| idle.swap_remove(i).1)
        };
        // One the server closed meanwhile is let go before it is used.
        if let Some(conn) = reused.and_then(|mut c| open(&mut c).then_some(c)) {
            // Closed just as it was used: a fresh connection is tried, if sending again can't do anything
            // twice. A request that timed out is never sent again.
            let mut whole = false;
            match self.exchange(conn, to, request, &mut whole).await {
                Err(e) if stale(&e) && (!whole || idempotent(request.method)) => {}
                done => return done,
            }
        }
        let conn = self.connect(to).await?;
        self.exchange(conn, to, request, &mut false).await
    }

    /// Starts a request whose body is sent in pieces as they come, for an upload whose size isn't known
    /// beforehand (chunked transfer encoding). `request.body` is not sent. It always has a connection of its own:
    /// a body sent from pieces can't be sent again on another one.
    pub async fn begin(&self, to: &Endpoint, request: &Request<'_>) -> Result<Outgoing> {
        allowed(request)?;
        let mut conn = self.connect(to).await?;
        let sent = write_head(&mut conn, to, request, None, self.timeout).await;
        Ok(Outgoing {
            conn: Some(conn),
            endpoint: to.clone(),
            method: request.method.to_string(),
            idle: self.idle.clone(),
            timeout: self.timeout,
            sent,
        })
    }

    /// `whole` says whether the whole request was sent.
    async fn exchange(
        &self,
        mut conn: Conn,
        to: &Endpoint,
        request: &Request<'_>,
        whole: &mut bool,
    ) -> Result<Response> {
        let mut sent = write_head(&mut conn, to, request, Some(request.body.len()), self.timeout).await;
        for part in request.body.chunks(256 * 1024) {
            if sent.is_err() {
                break;
            }
            sent = in_time(self.timeout, "sending", async { Ok(conn.write_all(part).await?) }).await;
        }
        if sent.is_ok() {
            sent = in_time(self.timeout, "sending", async { Ok(conn.flush().await?) }).await;
        }
        *whole = sent.is_ok();
        answer(conn, to, request.method, sent, &self.idle, self.timeout).await
    }
}

/// A request whose body is being sent in pieces ([`HttpClient::begin`]).
pub struct Outgoing {
    conn: Option<Conn>,
    endpoint: Endpoint,
    method: String,
    idle: Idle,
    timeout: Duration,
    /// The first failure to send, kept: a server that refuses may say why and stop listening.
    sent: Result<()>,
}

impl Outgoing {
    /// Sends the next piece. An empty one is skipped, as it would end the body.
    pub async fn send(&mut self, data: &[u8]) -> Result<()> {
        if let Err(e) = &self.sent {
            return Err(Error::Protocol(e.to_string()));
        }
        let Some(conn) = self.conn.as_mut() else { return Err(Error::Protocol(CLOSED.into())) };
        if data.is_empty() {
            return Ok(());
        }
        let size = format!("{:x}\r\n", data.len());
        let sent = in_time(self.timeout, "sending", async {
            conn.write_all(size.as_bytes()).await?;
            for part in data.chunks(256 * 1024) {
                conn.write_all(part).await?;
            }
            conn.write_all(b"\r\n").await?;
            Ok(())
        })
        .await;
        if let Err(e) = sent {
            let said = e.to_string();
            self.sent = Err(e);
            return Err(Error::Protocol(said));
        }
        Ok(())
    }

    /// Ends the body and reads the answer. After a piece failed to go, the answer the server gave before it
    /// stopped listening is still read, when there is one.
    pub async fn end(mut self) -> Result<Response> {
        let Some(mut conn) = self.conn.take() else { return Err(Error::Protocol(CLOSED.into())) };
        if self.sent.is_ok() {
            self.sent = in_time(self.timeout, "sending", async {
                conn.write_all(b"0\r\n\r\n").await?;
                conn.flush().await?;
                Ok(())
            })
            .await;
        }
        let sent = std::mem::replace(&mut self.sent, Ok(()));
        answer(conn, &self.endpoint, &self.method, sent, &self.idle, self.timeout).await
    }
}

/// Refuses a request that would let a name or value end a line, or the head, early.
fn allowed(request: &Request<'_>) -> Result<()> {
    let bad = |s: &str, more: &[char]| s.contains(['\r', '\n', '\0']) || s.contains(more);
    if bad(request.target, &[' ']) || request.headers.iter().any(|(n, v)| bad(n, &[':']) || bad(v, &[])) {
        return Err(Error::Invalid("a name has a character that is not allowed".into()));
    }
    Ok(())
}

/// Sends the request line and headers. `length` None means the body follows in chunks.
async fn write_head(
    conn: &mut Conn,
    to: &Endpoint,
    request: &Request<'_>,
    length: Option<usize>,
    timeout: Duration,
) -> Result<()> {
    // May hold a session token: made at its full size at once, so that growing leaves no copy behind.
    let host = to.authority();
    let length = length.map(|l| l.to_string());
    let first = [request.method, " ", request.target, " HTTP/1.1\r\nHost: ", host.as_str(), "\r\n"];
    let last = match &length {
        Some(l) => ["Content-Length: ", l.as_str(), "\r\n\r\n"],
        None => ["Transfer-Encoding: chunked", "", "\r\n\r\n"],
    };
    let size = first.iter().chain(&last).map(|p| p.len()).sum::<usize>()
        + request.headers.iter().map(|(n, v)| n.len() + v.len() + 4).sum::<usize>();
    let mut head = zeroize::Zeroizing::new(String::with_capacity(size));
    first.iter().for_each(|p| head.push_str(p));
    for (name, value) in request.headers {
        for p in [name.as_str(), ": ", value.as_str(), "\r\n"] {
            head.push_str(p);
        }
    }
    last.iter().for_each(|p| head.push_str(p));
    in_time(timeout, "sending", async {
        conn.write_all(head.as_bytes()).await?;
        conn.flush().await?;
        Ok(())
    })
    .await
}

/// Reads the answer's head. A server that refuses may answer and stop listening, so it is looked for even
/// when sending failed (`sent`), whose error is given only when there is no answer.
async fn answer(
    mut conn: Conn,
    to: &Endpoint,
    method: &str,
    sent: Result<()>,
    idle: &Idle,
    timeout: Duration,
) -> Result<Response> {
    let (status, headers) = match in_time(timeout, "the server's answer", read_head(&mut conn)).await {
        Ok(head) => head,
        Err(e) => return Err(sent.err().unwrap_or(e)),
    };
    let find =
        |name: &str| headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str());
    let chunked = find("transfer-encoding").is_some_and(|v| v.to_ascii_lowercase().contains("chunked"));
    let left = if method == "HEAD" || matches!(status, 204 | 304) {
        Left::Nothing
    } else if chunked {
        Left::Chunked(None)
    } else {
        match find("content-length").map(|v| v.trim().parse::<u64>()) {
            Some(Ok(n)) => Left::Length(n),
            Some(Err(_)) => return Err(Error::Protocol("the server sent a broken answer".into())),
            None => Left::UntilClose,
        }
    };
    let keep = sent.is_ok()
        && !matches!(left, Left::UntilClose)
        && !find("connection").is_some_and(|v| v.eq_ignore_ascii_case("close"));
    let mut body = Body { conn: Some(conn), left, keep, idle: idle.clone(), endpoint: to.clone(), timeout };
    if matches!(body.left, Left::Nothing | Left::Length(0)) {
        body.chunk(1).await?;
    }
    Ok(Response { status, headers, body })
}

/// What reading from a connection the server had already closed says.
const CLOSED: &str = "the server closed the connection";

/// Whether an error is what a kept connection the server closed meanwhile gives.
fn stale(error: &Error) -> bool {
    use std::io::ErrorKind::{BrokenPipe, ConnectionAborted, ConnectionReset, UnexpectedEof};
    match error {
        Error::Protocol(said) => said == CLOSED,
        Error::Io(e) => matches!(e.kind(), BrokenPipe | ConnectionAborted | ConnectionReset | UnexpectedEof),
        _ => false,
    }
}

/// Whether a request can be sent twice without doing anything twice.
fn idempotent(method: &str) -> bool {
    matches!(method, "GET" | "HEAD" | "PUT" | "DELETE" | "OPTIONS")
}

/// Whether a kept connection is still open: nothing to read yet, and not closed by the server. Asked once,
/// without waiting; the next real read asks again with its own waker.
fn open(conn: &mut Conn) -> bool {
    use std::task::{Context, Poll, Waker};
    use tokio::io::AsyncBufRead;
    let mut cx = Context::from_waker(Waker::noop());
    matches!(std::pin::Pin::new(conn).poll_fill_buf(&mut cx), Poll::Pending)
}

/// One line of the answer's head, without its line ending. It may hold a session cookie, so every buffer
/// it passes through is wiped.
async fn line(conn: &mut Conn) -> Result<Zeroizing<String>> {
    let mut out = Zeroizing::new(Vec::with_capacity(128));
    loop {
        let buf = conn.fill_buf().await?;
        if buf.is_empty() {
            let said = if out.is_empty() { CLOSED } else { "the server closed the connection too early" };
            return Err(Error::Protocol(said.into()));
        }
        let end = buf.iter().position(|&b| b == b'\n');
        let take = end.map_or(buf.len(), |i| i + 1);
        let part = buf.get(..take).unwrap_or_default();
        let size = out.len() + part.len();
        if size > MAX_HEAD {
            return Err(Error::Protocol("the server sent a line that is too long".into()));
        }
        if size > out.capacity() {
            // Grown by hand: the old room is wiped as it is let go.
            let room = (out.capacity() * 2).max(size).min(MAX_HEAD);
            let mut bigger = Zeroizing::new(Vec::with_capacity(room));
            bigger.extend_from_slice(&out);
            out = bigger;
        }
        out.extend_from_slice(part);
        conn.consume(take);
        if end.is_some() {
            break;
        }
    }
    out.pop();
    if out.last() == Some(&b'\r') {
        out.pop();
    }
    // A byte that isn't text becomes '?' where it is: the line may hold a cookie, so no copy is made.
    let mut at = 0;
    while let Some(rest) = out.get(at..) {
        let Err(e) = std::str::from_utf8(rest) else { break };
        let (good, left) = (e.valid_up_to(), rest.len());
        let bad = e.error_len().unwrap_or(left - good);
        out.iter_mut().skip(at + good).take(bad).for_each(|b| *b = b'?');
        at += good + bad;
    }
    Ok(Zeroizing::new(String::from_utf8(std::mem::take(&mut *out)).unwrap_or_else(|e| {
        drop(Zeroizing::new(e.into_bytes()));
        String::new()
    })))
}

/// Most interim (1xx) answers before the real one: servers send one at most.
const MOST_INTERIM: usize = 8;

async fn read_head(conn: &mut Conn) -> Result<(u16, Zeroizing<Vec<(String, String)>>)> {
    for _ in 0..=MOST_INTERIM {
        let first = line(conn).await?;
        let status = first
            .strip_prefix("HTTP/1.")
            .and_then(|rest| rest.split(' ').nth(1))
            .and_then(|s| s.parse::<u16>().ok())
            .ok_or_else(|| Error::Protocol("that server does not speak HTTP".into()))?;
        let mut headers = Zeroizing::new(Vec::new());
        let mut size = first.len();
        loop {
            let l = line(conn).await?;
            if l.is_empty() {
                break;
            }
            size += l.len();
            if size > MAX_HEAD {
                return Err(Error::Protocol("the server's headers are too large".into()));
            }
            if let Some((name, value)) = l.split_once(':') {
                headers.push((name.trim().to_string(), value.trim().to_string()));
            }
        }
        if status >= 200 {
            return Ok((status, headers));
        }
    }
    Err(Error::Protocol("the server never gave its answer".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn requests_and_answers_go_through_whole() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let (mut s, _) = listener.accept().await.unwrap();
            let mut got = Vec::new();
            while !got.ends_with(b"\r\n\r\nbody") {
                let mut b = [0; 256];
                let n = s.read(&mut b).await.unwrap();
                got.extend_from_slice(&b[..n]);
            }
            s.write_all(b"HTTP/1.1 200 OK\r\nX-Name: caf\xe9\r\nContent-Length: 5\r\n\r\nhello")
                .await
                .unwrap();
            String::from_utf8(got).unwrap()
        });
        let client = HttpClient::new(
            super::super::net::direct_dial(),
            Tls::new(None).unwrap(),
            Duration::from_secs(5),
        );
        let to = Endpoint::parse(&format!("http://127.0.0.1:{port}")).unwrap();
        let headers = [("X-Token".to_string(), "t0k3n".to_string())];
        let request = Request { method: "PUT", target: "/a?b=c", headers: &headers, body: b"body" };
        let mut answer = client.send(&to, &request).await.unwrap();
        // A byte that isn't text is shown as one, where it was.
        assert!(answer.take_headers().iter().any(|(n, v)| n == "X-Name" && v == "caf?"));
        assert_eq!(answer.body.chunk(2).await.unwrap(), b"he");
        assert_eq!(answer.body.all(100).await.unwrap(), b"llo");
        let sent = server.await.unwrap();
        assert_eq!(
            sent,
            format!(
                "PUT /a?b=c HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nX-Token: t0k3n\r\nContent-Length: 4\r\n\r\nbody"
            )
        );
        let bad = [("X\r\nY".to_string(), "v".to_string())];
        let request = Request { method: "GET", target: "/", headers: &bad, body: b"" };
        assert!(matches!(client.send(&to, &request).await, Err(Error::Invalid(_))));
        for target in ["/a b", "/a\r\nX: y", "/a\0"] {
            let request = Request { method: "GET", target, headers: &[], body: b"" };
            assert!(matches!(client.send(&to, &request).await, Err(Error::Invalid(_))), "{target:?}");
        }
    }

    #[tokio::test]
    async fn a_server_that_never_answers_for_real_is_left() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut s, _) = listener.accept().await.unwrap();
            request(&mut s).await;
            for _ in 0..=MOST_INTERIM {
                s.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").await.unwrap();
            }
            s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n").await.unwrap();
        });
        let client = HttpClient::new(
            super::super::net::direct_dial(),
            Tls::new(None).unwrap(),
            Duration::from_secs(5),
        );
        let to = Endpoint::parse(&format!("http://127.0.0.1:{port}")).unwrap();
        let request = Request { method: "GET", target: "/", headers: &[], body: b"" };
        assert!(matches!(client.send(&to, &request).await, Err(Error::Protocol(_))));
    }

    /// Reads one request without a body, up to its blank line.
    async fn request(s: &mut tokio::net::TcpStream) {
        let mut got = Vec::new();
        while !got.ends_with(b"\r\n\r\n") {
            let mut b = [0; 256];
            let n = s.read(&mut b).await.unwrap();
            assert!(n > 0);
            got.extend_from_slice(&b[..n]);
        }
    }

    #[tokio::test]
    async fn only_a_connection_the_server_closed_is_tried_again() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let accepted = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = accepted.clone();
        tokio::spawn(async move {
            // First connection: one answer, then closed. Second: one answer, then never another.
            loop {
                let (mut s, _) = listener.accept().await.unwrap();
                let n = count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                tokio::spawn(async move {
                    request(&mut s).await;
                    s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok").await.unwrap();
                    if n == 1 {
                        request(&mut s).await;
                        tokio::time::sleep(Duration::from_secs(5)).await;
                    }
                });
            }
        });
        let client = HttpClient::new(
            super::super::net::direct_dial(),
            Tls::new(None).unwrap(),
            Duration::from_millis(400),
        );
        let to = Endpoint::parse(&format!("http://127.0.0.1:{port}")).unwrap();
        let request = Request { method: "POST", target: "/", headers: &[], body: b"" };
        let send = async || {
            let mut answer = client.send(&to, &request).await?;
            answer.body.all(10).await
        };
        assert_eq!(send().await.unwrap(), b"ok");
        tokio::time::sleep(Duration::from_millis(100)).await;
        // Closed by the server meanwhile: sent again on a fresh connection.
        assert_eq!(send().await.unwrap(), b"ok");
        assert_eq!(accepted.load(std::sync::atomic::Ordering::SeqCst), 2);
        // Reached the server and timed out: not sent twice.
        assert!(send().await.is_err());
        assert_eq!(accepted.load(std::sync::atomic::Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn a_body_of_unknown_size_goes_in_chunks_on_a_connection_of_its_own() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let (mut s, _) = listener.accept().await.unwrap();
            let mut got = Vec::new();
            while !got.ends_with(b"\r\n0\r\n\r\n") {
                let mut b = [0; 256];
                let n = s.read(&mut b).await.unwrap();
                assert!(n > 0);
                got.extend_from_slice(&b[..n]);
            }
            s.write_all(b"HTTP/1.1 201 Created\r\nContent-Length: 0\r\n\r\n").await.unwrap();
            // Refuses before reading a byte of the body, as a server that needs the size does.
            let (mut s, _) = listener.accept().await.unwrap();
            request(&mut s).await;
            s.write_all(b"HTTP/1.1 411 Length Required\r\nConnection: close\r\nContent-Length: 0\r\n\r\n")
                .await
                .unwrap();
            // Closed only once the client stops sending, as servers do, or the answer is lost.
            let mut rest = [0; 64 * 1024];
            while let Ok(Ok(n)) = tokio::time::timeout(Duration::from_secs(2), s.read(&mut rest)).await {
                if n == 0 {
                    break;
                }
            }
            String::from_utf8(got).unwrap()
        });
        let client = HttpClient::new(
            super::super::net::direct_dial(),
            Tls::new(None).unwrap(),
            Duration::from_secs(5),
        );
        let to = Endpoint::parse(&format!("http://127.0.0.1:{port}")).unwrap();
        let request = Request { method: "PUT", target: "/f", headers: &[], body: b"" };
        let mut out = client.begin(&to, &request).await.unwrap();
        out.send(b"hello ").await.unwrap();
        out.send(b"").await.unwrap();
        out.send(b"world").await.unwrap();
        assert_eq!(out.end().await.unwrap().status, 201);
        let mut out = client.begin(&to, &request).await.unwrap();
        // Whether a piece goes out before the refusal arrives depends on timing; the answer is found either way.
        for _ in 0..64 {
            if out.send(&[0; 64 * 1024]).await.is_err() {
                break;
            }
        }
        assert_eq!(out.end().await.unwrap().status, 411);
        assert_eq!(
            server.await.unwrap(),
            format!(
                "PUT /f HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nTransfer-Encoding: chunked\r\n\r\n6\r\nhello \r\n5\r\nworld\r\n0\r\n\r\n"
            )
        );
    }

    #[test]
    fn addresses() {
        let e = Endpoint::parse("http://localhost:9000/").unwrap();
        assert_eq!((e.https, e.host.as_str(), e.port), (false, "localhost", 9000));
        assert_eq!(e.authority(), "localhost:9000");
        assert_eq!(Endpoint::parse("s3.example.com").unwrap().authority(), "s3.example.com");
        assert_eq!(Endpoint::parse("https://[::1]:8443").unwrap().authority(), "[::1]:8443");
        for bad in ["ftp://x", "https://", "http://a b", "http://u:p@h", "http://h:99999"] {
            assert!(Endpoint::parse(bad).is_err(), "{bad}");
        }
    }
}
