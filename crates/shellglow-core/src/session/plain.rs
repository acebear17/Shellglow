// SPDX-License-Identifier: GPL-3.0-only
//! Telnet and rlogin: old, unencrypted protocols some devices still need.

use super::net::AnyStream;
use super::{FromRemote, Link, LinkEnd, ToRemote, link};
use crate::{Error, Result};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const IAC: u8 = 255;
const DONT: u8 = 254;
const DO: u8 = 253;
const WONT: u8 = 252;
const WILL: u8 = 251;
const SB: u8 = 250;
const SE: u8 = 240;
const ECHO: u8 = 1;
const SGA: u8 = 3;
const TTYPE: u8 = 24;
const NAWS: u8 = 31;

/// The telnet conversation: takes raw bytes, gives text for the screen and answers for the server.
pub struct Telnet {
    term: String,
    state: u8,
    command: u8,
    sub: Vec<u8>,
    size: (u16, u16),
    naws: bool,
    agreed: Vec<(u8, u8)>,
}

impl Telnet {
    pub fn new(term: &str, cols: u16, rows: u16) -> Self {
        Self {
            term: term.into(),
            state: 0,
            command: 0,
            sub: Vec::new(),
            size: (cols, rows),
            naws: false,
            agreed: Vec::new(),
        }
    }

    /// Read server bytes: (text to show, bytes to answer).
    pub fn read(&mut self, bytes: &[u8]) -> (Vec<u8>, Vec<u8>) {
        let mut out = Vec::with_capacity(bytes.len());
        let mut reply = Vec::new();
        for &b in bytes {
            match (self.state, b) {
                (0, IAC) => self.state = 1,
                (0, _) => out.push(b),
                (1, IAC) => {
                    out.push(IAC);
                    self.state = 0;
                }
                (1, WILL | WONT | DO | DONT) => {
                    self.command = b;
                    self.state = 2;
                }
                (1, SB) => {
                    self.sub.clear();
                    self.state = 3;
                }
                (1, _) => self.state = 0,
                (2, opt) => {
                    self.state = 0;
                    self.negotiate(opt, &mut reply);
                }
                (3, IAC) => self.state = 4,
                (3, _) if self.sub.len() < 256 => self.sub.push(b),
                (3, _) => {}
                (_, SE) => {
                    self.state = 0;
                    if self.sub == [TTYPE, 1] {
                        reply.extend_from_slice(&[IAC, SB, TTYPE, 0]);
                        reply.extend_from_slice(self.term.as_bytes());
                        reply.extend_from_slice(&[IAC, SE]);
                    }
                }
                (_, _) => self.state = 3,
            }
        }
        (out, reply)
    }

    fn negotiate(&mut self, opt: u8, reply: &mut Vec<u8>) {
        let answer = match (self.command, opt) {
            (DO, TTYPE | NAWS | SGA) => WILL,
            (DO, _) => WONT,
            (WILL, ECHO | SGA) => DO,
            (WILL, _) => DONT,
            (DONT, _) => WONT,
            _ => DONT,
        };
        // Answering the same thing twice would loop for ever.
        if !self.agreed.contains(&(answer, opt)) {
            self.agreed.push((answer, opt));
            reply.extend_from_slice(&[IAC, answer, opt]);
        }
        if self.command == DO && opt == NAWS {
            self.naws = true;
            reply.extend(self.window());
        }
    }

    fn window(&self) -> Vec<u8> {
        let mut v = vec![IAC, SB, NAWS];
        for b in self.size.0.to_be_bytes().into_iter().chain(self.size.1.to_be_bytes()) {
            v.push(b);
            if b == IAC {
                v.push(IAC);
            }
        }
        v.extend_from_slice(&[IAC, SE]);
        v
    }

    /// The bytes that tell the server about a new size.
    pub fn resize(&mut self, cols: u16, rows: u16) -> Vec<u8> {
        self.size = (cols, rows);
        if self.naws { self.window() } else { Vec::new() }
    }

    /// Get typed bytes ready: 255 is doubled.
    pub fn write(data: &[u8]) -> Vec<u8> {
        let mut v = Vec::with_capacity(data.len());
        for &b in data {
            v.push(b);
            if b == IAC {
                v.push(IAC);
            }
        }
        v
    }
}

pub fn telnet(stream: AnyStream, term: &str, cols: u16, rows: u16) -> Link {
    let (l, end) = link();
    let mut t = Telnet::new(term, cols, rows);
    tokio::spawn(async move {
        pump(stream, end, move |m| match m {
            In::Read(b) => t.read(&b),
            In::Typed(b) => (Vec::new(), Telnet::write(&b)),
            In::Size(c, r) => (Vec::new(), t.resize(c, r)),
        })
        .await;
    });
    l
}

/// Start an rlogin session: names first, then plain bytes with a window-size message. `size`, the columns and rows,
/// is read once the server has agreed.
pub async fn rlogin(
    mut stream: AnyStream,
    local_user: &str,
    user: &str,
    term: &str,
    size: impl Fn() -> (u16, u16),
) -> Result<Link> {
    let hello = format!("\0{local_user}\0{user}\0{term}/38400\0");
    stream.write_all(hello.as_bytes()).await?;
    if stream.read_u8().await? != 0 {
        return Err(Error::Connect("the rlogin server refused".into()));
    }
    let window = |(c, r): (u16, u16)| {
        let mut v = vec![0xff, 0xff, b's', b's'];
        for n in [r, c, 0, 0] {
            v.extend_from_slice(&n.to_be_bytes());
        }
        v
    };
    stream.write_all(&window(size())).await?;
    let (l, end) = link();
    tokio::spawn(async move {
        pump(stream, end, move |m| match m {
            In::Read(b) => (b, Vec::new()),
            In::Typed(b) => (Vec::new(), b),
            In::Size(c, r) => (Vec::new(), window((c, r))),
        })
        .await;
    });
    Ok(l)
}

/// Plain bytes both ways (raw TCP).
pub fn raw(stream: AnyStream) -> Link {
    let (l, end) = link();
    tokio::spawn(async move {
        pump(stream, end, |m| match m {
            In::Read(b) => (b, Vec::new()),
            In::Typed(b) => (Vec::new(), b),
            In::Size(..) => (Vec::new(), Vec::new()),
        })
        .await;
    });
    l
}

enum In {
    Read(Vec<u8>),
    Typed(Vec<u8>),
    Size(u16, u16),
}

/// Hand what the terminal sent to the protocol; `None` once it closes.
fn typed(m: Option<ToRemote>, f: &mut impl FnMut(In) -> (Vec<u8>, Vec<u8>)) -> Option<(Vec<u8>, Vec<u8>)> {
    match m {
        Some(ToRemote::Data(b)) => Some(f(In::Typed(b))),
        Some(ToRemote::Resize { cols, rows }) => Some(f(In::Size(cols, rows))),
        Some(ToRemote::Close) | None => None,
    }
}

/// What the terminal sent while a write was waiting, kept for afterwards; past this, it waits its turn in
/// the link itself.
const MAX_QUEUED: usize = 256;

async fn pump(stream: AnyStream, mut end: LinkEnd, mut f: impl FnMut(In) -> (Vec<u8>, Vec<u8>) + Send) {
    let (mut r, mut w) = tokio::io::split(stream);
    let mut buf = vec![0u8; 32_768];
    let mut queued: std::collections::VecDeque<ToRemote> = std::collections::VecDeque::new();
    let reason = loop {
        let (show, send) = match queued.pop_front() {
            Some(m) => match typed(Some(m), &mut f) {
                Some(out) => out,
                None => break "closed".to_string(),
            },
            None => tokio::select! {
                n = r.read(&mut buf) => match n {
                    Ok(0) => break "the server closed the connection".to_string(),
                    Ok(n) => f(In::Read(buf.get(..n).unwrap_or_default().to_vec())),
                    Err(e) => break e.to_string(),
                },
                m = end.rx.recv() => match typed(m, &mut f) {
                    Some(out) => out,
                    None => break "closed".to_string(),
                },
            },
        };
        if !send.is_empty() {
            // A server that reads nothing must not keep the person from closing.
            let writing = w.write_all(&send);
            tokio::pin!(writing);
            let written = loop {
                tokio::select! {
                    done = &mut writing => break done.map_err(|_| "the connection was lost"),
                    () = end.tx.closed() => break Err("closed"),
                    m = end.rx.recv(), if queued.len() < MAX_QUEUED => match m {
                        Some(ToRemote::Close) | None => break Err("closed"),
                        Some(other) => queued.push_back(other),
                    },
                }
            };
            if let Err(why) = written {
                break why.to_string();
            }
        }
        if !show.is_empty() && end.tx.send(FromRemote::Data(show)).await.is_err() {
            return;
        }
    };
    let _ = end.tx.send(FromRemote::Closed { code: None, reason }).await;
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn telnet_negotiates_once_and_reports_size() {
        let mut t = Telnet::new("xterm", 80, 24);
        let (out, reply) = t.read(&[b'a', IAC, DO, NAWS, IAC, WILL, ECHO, IAC, DO, 99, IAC, IAC]);
        assert_eq!(out, [b'a', IAC]);
        assert_eq!(
            reply,
            [IAC, WILL, NAWS, IAC, SB, NAWS, 0, 80, 0, 24, IAC, SE, IAC, DO, ECHO, IAC, WONT, 99]
        );
        assert!(t.read(&[IAC, WILL, ECHO]).1.is_empty());
        assert_eq!(t.resize(255, 24), [IAC, SB, NAWS, 0, 255, 255, 0, 24, IAC, SE]);
    }
    #[test]
    fn telnet_names_its_terminal_even_across_reads() {
        let mut t = Telnet::new("vt100", 80, 24);
        assert!(t.read(&[IAC, SB, TTYPE]).1.is_empty());
        let (_, r) = t.read(&[1, IAC, SE]);
        assert_eq!(r, [&[IAC, SB, TTYPE, 0][..], b"vt100", &[IAC, SE]].concat());
    }
    #[tokio::test]
    async fn closing_is_heard_while_the_server_reads_nothing() {
        // The far end never reads, so sending what was typed waits for ever.
        let (a, b) = tokio::io::duplex(64);
        let mut l = raw(Box::new(a));
        l.tx.send(ToRemote::Data(vec![b'x'; 10_000])).await.unwrap();
        l.tx.send(ToRemote::Resize { cols: 1, rows: 1 }).await.unwrap();
        l.tx.send(ToRemote::Close).await.unwrap();
        let end = tokio::time::timeout(std::time::Duration::from_secs(5), l.rx.recv()).await;
        assert!(matches!(end, Ok(Some(FromRemote::Closed { .. }))), "{end:?}");
        drop(b);
    }
    #[tokio::test]
    async fn typing_while_a_write_waits_is_kept_in_order() {
        let (a, mut b) = tokio::io::duplex(64);
        let l = raw(Box::new(a));
        l.tx.send(ToRemote::Data(vec![b'x'; 1000])).await.unwrap();
        l.tx.send(ToRemote::Data(b"yz".to_vec())).await.unwrap();
        let mut got = vec![0; 1002];
        b.read_exact(&mut got).await.unwrap();
        assert_eq!(&got[1000..], b"yz");
    }
    #[tokio::test]
    async fn rlogin_introduces_itself() {
        let (a, mut b) = tokio::io::duplex(256);
        let job = tokio::spawn(async move { rlogin(Box::new(a), "me", "root", "xterm", || (80, 24)).await });
        let mut hello = [0u8; 21];
        b.read_exact(&mut hello).await.unwrap();
        assert_eq!(&hello, b" me root xterm/38400 ");
        b.write_all(&[0]).await.unwrap();
        let mut l = job.await.unwrap().unwrap();
        b.write_all(b"hi").await.unwrap();
        assert_eq!(l.rx.recv().await, Some(FromRemote::Data(b"hi".to_vec())));
    }
}
