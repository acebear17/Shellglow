// SPDX-License-Identifier: GPL-3.0-only
//! Recorded sessions. A recorder at the transport seam keeps what crossed a terminal's
//! link, or a stream such as SFTP or a forwarded port, as JSON lines; a player then stands in for the
//! server. The encrypted connection itself is never recorded: its keys are new every time, so it can't be
//! played back. What a recording holds is what the terminal and the file client saw.
//!
//! The player answers only once the client has sent what it sent when recorded, and notes every
//! difference, so a replay that drifts from the live run says where.

use super::net::{AnyStream, Dialer};
use super::{FromRemote, Link, LinkEnd, ToRemote, link};
use crate::access::redact;
use crate::fs::BoxFuture;
use crate::secret::Secret;
use crate::{Error, Result};
use base64::Engine as _;
use serde_json::{Value, json};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};

/// One thing that happened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Sent to the server.
    Out(Vec<u8>),
    /// Received from it.
    In(Vec<u8>),
    Resize {
        cols: u16,
        rows: u16,
    },
    /// The server ended it, with the exit code when there was one.
    Closed(Option<i32>),
    /// What came of it at the time (a screen, a listing, a question asked): a replay must come to the same.
    Seen(String),
    /// Said for whoever reads the file; never compared.
    Note(String),
}

/// A step, with when it happened (milliseconds from the start) and whether a secret was hidden in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub ms: u64,
    pub step: Step,
    /// Its bytes were changed to hide a secret, so they are not what was sent and aren't compared.
    pub redacted: bool,
}

/// Keeps what crosses the links and streams it is given. Cheap to clone; the clones share one recording.
#[derive(Clone)]
pub struct Recorder {
    start: Instant,
    steps: Arc<Mutex<Vec<Entry>>>,
    /// Hidden wherever they appear, besides what the redactor finds on its own.
    secrets: Arc<Vec<Secret>>,
}

impl Recorder {
    /// `secrets` are the passwords and keys of the session, hidden before anything is kept.
    pub fn new(secrets: Vec<Secret>) -> Self {
        Self { start: Instant::now(), steps: Arc::default(), secrets: Arc::new(secrets) }
    }

    fn push(&self, step: Step) {
        let ms = u64::try_from(self.start.elapsed().as_millis()).unwrap_or(u64::MAX);
        // Hidden before it is kept, so no copy of a secret stays in the recording.
        let (step, redacted) = match step {
            Step::Out(b) => {
                let (b, hid) = self.scrub(b);
                (Step::Out(b), hid)
            }
            Step::In(b) => {
                let (b, hid) = self.scrub(b);
                (Step::In(b), hid)
            }
            Step::Seen(t) => {
                let (b, hid) = self.scrub(t.into_bytes());
                (Step::Seen(String::from_utf8_lossy(&b).into_owned()), hid)
            }
            Step::Note(t) => {
                let (b, hid) = self.scrub(t.into_bytes());
                (Step::Note(String::from_utf8_lossy(&b).into_owned()), hid)
            }
            other => (other, false),
        };
        if let Ok(mut s) = self.steps.lock() {
            s.push(Entry { ms, step, redacted });
        }
    }

    /// Hide the session's own secrets, then whatever the redactor recognises.
    fn scrub(&self, data: Vec<u8>) -> (Vec<u8>, bool) {
        let mut out = data;
        let mut hid = false;
        for s in self.secrets.iter() {
            let (next, found) = replace_all(&out, s.expose().as_bytes(), redact::HIDDEN.as_bytes());
            if found {
                out = next;
                hid = true;
            }
        }
        if let Ok(text) = std::str::from_utf8(&out) {
            // The redactor drops control characters, so only a real find replaces the bytes.
            let hidden = redact::redact(text);
            if hidden != redact::plain(text) {
                return (hidden.into_bytes(), true);
            }
        }
        (out, hid)
    }

    /// What came of the session, for the replay to come to as well.
    pub fn seen(&self, text: impl Into<String>) {
        self.push(Step::Seen(text.into()));
    }

    /// A line for whoever reads the file.
    pub fn note(&self, text: impl Into<String>) {
        self.push(Step::Note(text.into()));
    }

    /// Everything kept so far.
    pub fn entries(&self) -> Vec<Entry> {
        self.steps.lock().map(|s| s.clone()).unwrap_or_default()
    }

    /// Put a recorder between a terminal and its link.
    pub fn link(&self, inner: Link) -> Link {
        let (outer, end) = link();
        let LinkEnd { tx: to_terminal, rx: mut from_terminal } = end;
        let Link { tx: to_server, rx: mut from_server } = inner;
        let r = self.clone();
        tokio::spawn(async move {
            while let Some(m) = from_terminal.recv().await {
                match &m {
                    ToRemote::Data(b) => r.push(Step::Out(b.clone())),
                    ToRemote::Resize { cols, rows } => r.push(Step::Resize { cols: *cols, rows: *rows }),
                    ToRemote::Close => {}
                }
                let close = m == ToRemote::Close;
                if to_server.send(m).await.is_err() || close {
                    break;
                }
            }
        });
        let r = self.clone();
        tokio::spawn(async move {
            while let Some(m) = from_server.recv().await {
                match &m {
                    FromRemote::Data(b) => r.push(Step::In(b.clone())),
                    FromRemote::Closed { code, .. } => r.push(Step::Closed(*code)),
                }
                if to_terminal.send(m).await.is_err() {
                    break;
                }
            }
        });
        outer
    }

    /// Put a recorder on a stream (SFTP, a forwarded port).
    pub fn stream(&self, inner: AnyStream) -> AnyStream {
        Box::new(Taped { io: inner, rec: self.clone() })
    }

    /// A dialer that records the connections it makes to `host`:`port`, and only those.
    pub fn dialer(&self, inner: Arc<dyn Dialer>, host: &str, port: u16) -> Arc<dyn Dialer> {
        Arc::new(TapedDialer { inner, rec: self.clone(), host: host.to_string(), port })
    }

    /// The recording as JSON lines.
    pub fn to_jsonl(&self) -> String {
        to_jsonl(&self.entries())
    }
}

/// Every `needle` in `hay` replaced, in one pass (the replacement may itself contain the needle).
fn replace_all(hay: &[u8], needle: &[u8], with: &[u8]) -> (Vec<u8>, bool) {
    if needle.is_empty() || needle.len() > hay.len() {
        return (hay.to_vec(), false);
    }
    let mut out = Vec::with_capacity(hay.len());
    let mut found = false;
    let mut i = 0;
    while i < hay.len() {
        if hay.get(i..i + needle.len()) == Some(needle) {
            out.extend_from_slice(with);
            i += needle.len();
            found = true;
        } else {
            out.extend_from_slice(hay.get(i..=i).unwrap_or_default());
            i += 1;
        }
    }
    (out, found)
}

struct Taped {
    io: AnyStream,
    rec: Recorder,
}

impl AsyncRead for Taped {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let before = buf.filled().len();
        let polled = Pin::new(&mut self.io).poll_read(cx, buf);
        if let Poll::Ready(Ok(())) = &polled {
            let got = buf.filled().get(before..).unwrap_or_default();
            if !got.is_empty() {
                self.rec.push(Step::In(got.to_vec()));
            }
        }
        polled
    }
}

impl AsyncWrite for Taped {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        let polled = Pin::new(&mut self.io).poll_write(cx, buf);
        if let Poll::Ready(Ok(n)) = &polled {
            self.rec.push(Step::Out(buf.get(..*n).unwrap_or_default().to_vec()));
        }
        polled
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.io).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.io).poll_shutdown(cx)
    }
}

struct TapedDialer {
    inner: Arc<dyn Dialer>,
    rec: Recorder,
    host: String,
    port: u16,
}

impl Dialer for TapedDialer {
    fn dial<'a>(&'a self, host: &'a str, port: u16) -> BoxFuture<'a, Result<AnyStream>> {
        Box::pin(async move {
            let s = self.inner.dial(host, port).await?;
            Ok(if host == self.host && port == self.port { self.rec.stream(s) } else { s })
        })
    }
}

/// A recording as JSON lines: `ms`, `dir` (out, in, resize, closed, seen, note) and the step's own fields.
pub fn to_jsonl(entries: &[Entry]) -> String {
    let b64 = base64::engine::general_purpose::STANDARD;
    let mut out = String::new();
    for e in entries {
        let mut v = match &e.step {
            Step::Out(b) => json!({"ms": e.ms, "dir": "out", "b64": b64.encode(b)}),
            Step::In(b) => json!({"ms": e.ms, "dir": "in", "b64": b64.encode(b)}),
            Step::Resize { cols, rows } => json!({"ms": e.ms, "dir": "resize", "cols": cols, "rows": rows}),
            Step::Closed(code) => json!({"ms": e.ms, "dir": "closed", "code": code}),
            Step::Seen(t) => json!({"ms": e.ms, "dir": "seen", "text": t}),
            Step::Note(t) => json!({"ms": e.ms, "dir": "note", "text": t}),
        };
        if e.redacted
            && let Some(m) = v.as_object_mut()
        {
            m.insert("redacted".into(), Value::Bool(true));
        }
        out.push_str(&v.to_string());
        out.push('\n');
    }
    out
}

/// Read a recording written by [`to_jsonl`]. Blank lines are skipped; anything else unreadable is an error.
pub fn parse(text: &str) -> Result<Vec<Entry>> {
    let b64 = base64::engine::general_purpose::STANDARD;
    let bad = |n: usize, why: &str| Error::Invalid(format!("recording line {}: {why}", n + 1));
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let v: Value = serde_json::from_str(line).map_err(|e| bad(n, &e.to_string()))?;
        let ms = v.get("ms").and_then(Value::as_u64).ok_or_else(|| bad(n, "no time"))?;
        let bytes = || {
            v.get("b64")
                .and_then(Value::as_str)
                .and_then(|s| b64.decode(s).ok())
                .ok_or_else(|| bad(n, "no bytes"))
        };
        let text =
            || v.get("text").and_then(Value::as_str).map(str::to_string).ok_or_else(|| bad(n, "no text"));
        let small = |k: &str| {
            v.get(k)
                .and_then(Value::as_u64)
                .and_then(|x| u16::try_from(x).ok())
                .ok_or_else(|| bad(n, "no size"))
        };
        let step = match v.get("dir").and_then(Value::as_str) {
            Some("out") => Step::Out(bytes()?),
            Some("in") => Step::In(bytes()?),
            Some("resize") => Step::Resize { cols: small("cols")?, rows: small("rows")? },
            Some("closed") => {
                Step::Closed(v.get("code").and_then(Value::as_i64).and_then(|c| i32::try_from(c).ok()))
            }
            Some("seen") => Step::Seen(text()?),
            Some("note") => Step::Note(text()?),
            _ => return Err(bad(n, "unknown direction")),
        };
        let redacted = v.get("redacted").and_then(Value::as_bool).unwrap_or(false);
        out.push(Entry { ms, step, redacted });
    }
    Ok(out)
}

/// What a recording came to at the time.
pub fn seen(entries: &[Entry]) -> Vec<String> {
    entries
        .iter()
        .filter_map(|e| match &e.step {
            Step::Seen(t) => Some(t.clone()),
            _ => None,
        })
        .collect()
}

/// Where a replay went another way than the recording. Shared with the task playing it.
#[derive(Clone, Default)]
pub struct Differences(Arc<Mutex<Vec<String>>>);
impl Differences {
    fn add(&self, what: String) {
        if let Ok(mut d) = self.0.lock() {
            d.push(what);
        }
    }
    pub fn list(&self) -> Vec<String> {
        self.0.lock().map(|d| d.clone()).unwrap_or_default()
    }
}

/// How long the player waits for the client to send what it sent when recorded.
const WAIT: Duration = Duration::from_secs(10);

fn shown(b: &[u8]) -> String {
    format!("{:?}", String::from_utf8_lossy(b))
}

fn compare(e: &Entry, got: &[u8], want: &[u8], differences: &Differences) {
    if !e.redacted && got != want {
        differences.add(format!("at {} ms: sent {}, recorded {}", e.ms, shown(got), shown(want)));
    }
}

/// Play a terminal's recording: the link answers as the server did, once the terminal has sent what it sent
/// then. Not paced: it goes as fast as the terminal does.
pub fn play(entries: Vec<Entry>) -> (Link, Differences) {
    let (l, end) = link();
    let differences = Differences::default();
    let d = differences.clone();
    tokio::spawn(async move {
        let LinkEnd { tx, mut rx } = end;
        let mut pending: Vec<u8> = Vec::new();
        let mut resizes: std::collections::VecDeque<(u16, u16)> = std::collections::VecDeque::new();
        let mut closed = false;
        // Waits for one more message from the terminal; false once it is gone or too slow.
        async fn more(
            rx: &mut tokio::sync::mpsc::Receiver<ToRemote>,
            pending: &mut Vec<u8>,
            resizes: &mut std::collections::VecDeque<(u16, u16)>,
        ) -> bool {
            match tokio::time::timeout(WAIT, rx.recv()).await {
                Ok(Some(ToRemote::Data(b))) => {
                    pending.extend_from_slice(&b);
                    true
                }
                Ok(Some(ToRemote::Resize { cols, rows })) => {
                    resizes.push_back((cols, rows));
                    true
                }
                Ok(Some(ToRemote::Close) | None) | Err(_) => false,
            }
        }
        'steps: for e in &entries {
            match &e.step {
                Step::Out(want) => {
                    while pending.len() < want.len() {
                        if !more(&mut rx, &mut pending, &mut resizes).await {
                            d.add(format!("at {} ms: the terminal never sent {}", e.ms, shown(want)));
                            break 'steps;
                        }
                    }
                    let got: Vec<u8> = pending.drain(..want.len()).collect();
                    compare(e, &got, want, &d);
                }
                Step::Resize { cols, rows } => {
                    while resizes.is_empty() {
                        if !more(&mut rx, &mut pending, &mut resizes).await {
                            d.add(format!("at {} ms: the terminal never resized to {cols}x{rows}", e.ms));
                            break 'steps;
                        }
                    }
                    if resizes.pop_front() != Some((*cols, *rows)) {
                        d.add(format!("at {} ms: resized otherwise than to {cols}x{rows}", e.ms));
                    }
                }
                Step::In(b) => {
                    if tx.send(FromRemote::Data(b.clone())).await.is_err() {
                        d.add(format!("at {} ms: the terminal stopped listening", e.ms));
                        break;
                    }
                }
                Step::Closed(code) => {
                    let _ =
                        tx.send(FromRemote::Closed { code: *code, reason: "end of recording".into() }).await;
                    closed = true;
                    break;
                }
                Step::Seen(_) | Step::Note(_) => {}
            }
        }
        if !closed {
            let _ = tx.send(FromRemote::Closed { code: None, reason: "end of recording".into() }).await;
        }
        // What is typed after the end goes nowhere, but must not look like a lost connection.
        while rx.recv().await.is_some() {}
    });
    (l, differences)
}

/// Play a stream's recording (SFTP, a forwarded port) the same way.
pub fn play_stream(entries: Vec<Entry>) -> (AnyStream, Differences) {
    let (client, mut server) = tokio::io::duplex(256 * 1024);
    let differences = Differences::default();
    let d = differences.clone();
    tokio::spawn(async move {
        for e in &entries {
            match &e.step {
                Step::Out(want) => {
                    let mut got = vec![0; want.len()];
                    match tokio::time::timeout(WAIT, server.read_exact(&mut got)).await {
                        Ok(Ok(_)) => compare(e, &got, want, &d),
                        _ => {
                            d.add(format!("at {} ms: the client never sent {}", e.ms, shown(want)));
                            return;
                        }
                    }
                }
                Step::In(b) => {
                    if server.write_all(b).await.is_err() {
                        d.add(format!("at {} ms: the client stopped listening", e.ms));
                        return;
                    }
                }
                Step::Closed(_) => break,
                Step::Resize { .. } | Step::Seen(_) | Step::Note(_) => {}
            }
        }
        let _ = server.shutdown().await;
    });
    (Box::new(client), differences)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recording_reads_back_as_it_was_written() {
        let entries = vec![
            Entry { ms: 0, step: Step::In(vec![0, 27, b'[', b'm', 255]), redacted: false },
            Entry { ms: 3, step: Step::Out(b"ls\r".to_vec()), redacted: false },
            Entry { ms: 4, step: Step::Resize { cols: 100, rows: 30 }, redacted: false },
            Entry { ms: 9, step: Step::Seen("a screen".into()), redacted: false },
            Entry { ms: 9, step: Step::Note("said".into()), redacted: true },
            Entry { ms: 10, step: Step::Closed(Some(0)), redacted: false },
            Entry { ms: 11, step: Step::Closed(None), redacted: false },
        ];
        assert_eq!(parse(&to_jsonl(&entries)).unwrap(), entries);
        assert!(parse("{\"ms\":1,\"dir\":\"sideways\"}").is_err());
        assert!(parse("not json").is_err());
    }

    #[tokio::test]
    async fn a_password_or_a_key_never_reaches_the_recording() {
        let rec = Recorder::new(vec![Secret::new("hunter2-but-longer")]);
        let (inner, mut server) = link();
        let mut l = rec.link(inner);
        l.tx.send(ToRemote::Data(b"sudo -S true\rhunter2-but-longer\r".to_vec())).await.unwrap();
        server.rx.recv().await.unwrap();
        let key = "-----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaC1rZXktdjEAAAAABG5vbmUAAAAEbm9uZQAAAAAAAAABAAAAMwAAAAtzc2gtZW\n-----END OPENSSH PRIVATE KEY-----\n";
        server.tx.send(FromRemote::Data(format!("\x1b[1m{key}").into_bytes())).await.unwrap();
        l.rx.recv().await.unwrap();
        rec.seen("the password was hunter2-but-longer");
        let file = rec.to_jsonl();
        let back = parse(&file).unwrap();
        let all: String = back
            .iter()
            .map(|e| match &e.step {
                Step::Out(b) | Step::In(b) => String::from_utf8_lossy(b).into_owned(),
                Step::Seen(t) | Step::Note(t) => t.clone(),
                _ => String::new(),
            })
            .collect();
        assert!(!all.contains("hunter2") && !all.contains("b3BlbnNzaC1rZXkt"), "{all}");
        assert!(all.contains(redact::HIDDEN));
        assert!(back.iter().all(|e| e.redacted), "{back:?}");
        // Ordinary output, escapes and all, is kept as it was.
        let rec = Recorder::new(Vec::new());
        rec.push(Step::In(b"\x1b[31mred\x1b[0m\r\n".to_vec()));
        assert_eq!(
            rec.entries().first().map(|e| (&e.step, e.redacted)),
            Some((&Step::In(b"\x1b[31mred\x1b[0m\r\n".to_vec()), false))
        );
    }

    #[test]
    fn a_secret_inside_its_own_replacement_is_replaced_once() {
        assert_eq!(replace_all(b"a-x-a", b"a", b"[a]"), (b"[a]-x-[a]".to_vec(), true));
        assert_eq!(replace_all(b"abc", b"", b"z"), (b"abc".to_vec(), false));
        assert_eq!(replace_all(b"ab", b"abc", b"z"), (b"ab".to_vec(), false));
    }

    #[tokio::test]
    async fn the_player_answers_in_order_and_names_what_drifted() {
        let entries = vec![
            Entry { ms: 0, step: Step::In(b"$ ".to_vec()), redacted: false },
            Entry { ms: 1, step: Step::Out(b"ls\r".to_vec()), redacted: false },
            Entry { ms: 2, step: Step::In(b"a b\r\n$ ".to_vec()), redacted: false },
            Entry { ms: 3, step: Step::Out(b"exit\r".to_vec()), redacted: false },
            Entry { ms: 4, step: Step::Closed(Some(0)), redacted: false },
        ];
        let (mut l, d) = play(entries.clone());
        assert_eq!(l.rx.recv().await, Some(FromRemote::Data(b"$ ".to_vec())));
        // Sent in other pieces than when recorded: the same bytes all the same.
        l.tx.send(ToRemote::Data(b"l".to_vec())).await.unwrap();
        l.tx.send(ToRemote::Data(b"s\r".to_vec())).await.unwrap();
        assert_eq!(l.rx.recv().await, Some(FromRemote::Data(b"a b\r\n$ ".to_vec())));
        l.tx.send(ToRemote::Data(b"quit\r".to_vec())).await.unwrap();
        assert!(matches!(l.rx.recv().await, Some(FromRemote::Closed { code: Some(0), .. })));
        let found = d.list();
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found.first().is_some_and(|f| f.contains("quit")), "{found:?}");
        // The same through a stream.
        let (mut s, d) = play_stream(entries);
        let mut first = [0; 2];
        s.read_exact(&mut first).await.unwrap();
        assert_eq!(&first, b"$ ");
        s.write_all(b"ls\r").await.unwrap();
        let mut next = [0; 7];
        s.read_exact(&mut next).await.unwrap();
        assert_eq!(&next, b"a b\r\n$ ");
        s.write_all(b"exit\r").await.unwrap();
        let mut rest = Vec::new();
        s.read_to_end(&mut rest).await.unwrap();
        assert!(rest.is_empty() && d.list().is_empty(), "{:?}", d.list());
    }
}
