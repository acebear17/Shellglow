// SPDX-License-Identifier: GPL-3.0-only
//! TFTP (RFC 1350) with the blksize, timeout and tsize options (RFC 2347-2349).
//! TFTP has no passwords at all.

use super::root::Upload;
use super::{Ctx, MAX_CLIENTS};
use crate::{Error, Result};
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::net::UdpSocket;
use tokio::task::JoinSet;

const RRQ: u16 = 1;
const WRQ: u16 = 2;
const DATA: u16 = 3;
const ACK: u16 = 4;
const ERROR: u16 = 5;
const OACK: u16 = 6;

const TRIES: u32 = 3;
/// The longest a client may make us wait for each answer.
const MAX_WAIT: u64 = 10;
/// How many transfers one address may have.
const PER_PEER: usize = 8;
const MAX_BLOCK: usize = 16 * 1024;
/// Anyone can ask in someone else's name, so until a client has answered once, what is sent to it is
/// sent only so often, and to only so many at a time: never a flood aimed at someone who didn't ask.
const UNCONFIRMED_TRIES: u32 = 2;
const UNCONFIRMED_WAIT: Duration = Duration::from_secs(2);
const UNCONFIRMED: usize = 16;
/// Requests one address may make each second, and at once.
const PER_SECOND: u64 = 5;
const AT_ONCE: u64 = 10;

pub(super) async fn serve(socket: UdpSocket, ctx: Ctx) {
    let mut transfers = JoinSet::new();
    let busy: std::sync::Arc<std::sync::Mutex<HashMap<IpAddr, usize>>> = std::sync::Arc::default();
    let unconfirmed = std::sync::Arc::new(tokio::sync::Semaphore::new(UNCONFIRMED));
    let rate = super::Rate::new(PER_SECOND, AT_ONCE);
    let mut buffer = vec![0u8; 2048];
    loop {
        let received = tokio::select! {
            received = socket.recv_from(&mut buffer) => received,
            Some(_) = transfers.join_next() => continue,
        };
        // An unreachable client shows up as an error on the shared socket; the others go on.
        let Ok((n, peer)) = received else { continue };
        let Some(request) = buffer.get(..n).and_then(Request::parse) else { continue };
        if !rate.allow(peer.ip(), std::time::Instant::now()) {
            continue;
        }
        if transfers.len() >= MAX_CLIENTS {
            ctx.warn(format!("turned {peer} away: too many transfers"));
            continue;
        }
        let Ok(waiting) = unconfirmed.clone().try_acquire_owned() else {
            ctx.warn(format!("turned {peer} away: too many clients that haven't answered yet"));
            continue;
        };
        let Some(turn) = Turn::take(&busy, peer.ip()) else { continue };
        let ctx = ctx.clone();
        transfers.spawn(async move {
            let _turn = turn;
            let what = format!("{} {}", if request.write { "put" } else { "get" }, request.name);
            match transfer(request, peer, &ctx, waiting).await {
                Ok(()) => ctx.client(peer, what),
                Err(e) => ctx.client(peer, format!("{what}: {e}")),
            }
        });
    }
}

/// One of the transfers an address has going; given back when it ends.
struct Turn(std::sync::Arc<std::sync::Mutex<HashMap<IpAddr, usize>>>, IpAddr);
impl Turn {
    fn take(busy: &std::sync::Arc<std::sync::Mutex<HashMap<IpAddr, usize>>>, ip: IpAddr) -> Option<Self> {
        let mut all = busy.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let n = all.entry(ip).or_insert(0);
        if *n >= PER_PEER {
            return None;
        }
        *n += 1;
        Some(Self(busy.clone(), ip))
    }
}
impl Drop for Turn {
    fn drop(&mut self) {
        let mut all = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(n) = all.get_mut(&self.1) {
            *n -= 1;
            if *n == 0 {
                all.remove(&self.1);
            }
        }
    }
}

struct Request {
    write: bool,
    name: String,
    netascii: bool,
    options: Vec<(String, String)>,
}

impl Request {
    fn parse(packet: &[u8]) -> Option<Self> {
        let write = match opcode(packet)? {
            RRQ => false,
            WRQ => true,
            _ => return None,
        };
        let text = std::str::from_utf8(packet.get(2..)?).ok()?.strip_suffix('\0')?;
        let mut fields = text.split('\0');
        let name = fields.next()?.to_string();
        let mode = fields.next()?.to_ascii_lowercase();
        let mut options = Vec::new();
        while let (Some(key), Some(value)) = (fields.next(), fields.next()) {
            options.push((key.to_ascii_lowercase(), value.to_string()));
        }
        // Mail mode is long gone.
        matches!(mode.as_str(), "octet" | "netascii").then(|| Self {
            write,
            name,
            netascii: mode == "netascii",
            options,
        })
    }
}

fn opcode(packet: &[u8]) -> Option<u16> {
    number(packet, 0)
}

fn number(packet: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*packet.get(at)?, *packet.get(at + 1)?]))
}

fn packet(opcode: u16, block: u16, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 4);
    out.extend(opcode.to_be_bytes());
    out.extend(block.to_be_bytes());
    out.extend(data);
    out
}

async fn transfer(
    request: Request,
    peer: SocketAddr,
    ctx: &Ctx,
    waiting: tokio::sync::OwnedSemaphorePermit,
) -> Result<()> {
    let socket = UdpSocket::bind(SocketAddr::new(ctx.config.bind, 0)).await?;
    socket.connect(peer).await?;
    let mut link = Link { socket, block_size: 512, timeout: Duration::from_secs(1), waiting: Some(waiting) };
    let outcome = match request.write {
        true => receive(&request, &mut link, ctx).await,
        false => send(&request, &mut link, ctx).await,
    };
    if let Err(e) = &outcome {
        let (code, text) = match e {
            Error::NotFound(_) => (1, "file not found"),
            Error::Denied(_) => (2, "access violation"),
            Error::Io(_) => (3, "file error"),
            Error::Invalid(_) => (4, "not possible"),
            // The client is gone or gave up by itself.
            _ => return outcome,
        };
        let mut message = packet(ERROR, code, text.as_bytes());
        message.push(0);
        let _ = link.socket.send(&message).await;
    }
    outcome
}

struct Link {
    socket: UdpSocket,
    block_size: usize,
    timeout: Duration,
    /// Held until the client first answers.
    waiting: Option<tokio::sync::OwnedSemaphorePermit>,
}

impl Link {
    /// Take on the options we know; the answer lists only those.
    fn agree(&mut self, request: &Request, size: Option<u64>) -> Option<Vec<u8>> {
        let mut reply = OACK.to_be_bytes().to_vec();
        let mut add = |key: &str, value: String| {
            reply.extend(key.as_bytes());
            reply.push(0);
            reply.extend(value.as_bytes());
            reply.push(0);
        };
        for (key, value) in &request.options {
            match (key.as_str(), value.parse::<u64>()) {
                ("blksize", Ok(wanted @ 8..=65464)) => {
                    self.block_size = usize::try_from(wanted).unwrap_or(MAX_BLOCK).min(MAX_BLOCK);
                    add(key, self.block_size.to_string());
                }
                ("timeout", Ok(seconds @ 1..=255)) => {
                    let seconds = seconds.min(MAX_WAIT);
                    self.timeout = Duration::from_secs(seconds);
                    add(key, seconds.to_string());
                }
                ("tsize", Ok(theirs)) if request.write => add(key, theirs.to_string()),
                ("tsize", Ok(_)) => {
                    if let Some(size) = size {
                        add(key, size.to_string());
                    }
                }
                _ => {}
            }
        }
        (reply.len() > 2).then_some(reply)
    }

    /// Send, then wait for a packet `wanted` accepts, sending again whenever nothing comes.
    async fn exchange<T>(&mut self, message: &[u8], wanted: impl Fn(&[u8]) -> Option<T>) -> Result<T> {
        let mut buffer = vec![0u8; self.block_size + 64];
        let (tries, wait) = match self.waiting {
            Some(_) => (UNCONFIRMED_TRIES, self.timeout.min(UNCONFIRMED_WAIT)),
            None => (TRIES, self.timeout),
        };
        for _ in 0..tries {
            self.socket.send(message).await.map_err(gone)?;
            let deadline = tokio::time::Instant::now() + wait;
            // Anything unexpected (an old duplicate, say) is ignored and must not cause a resend.
            while let Ok(received) = tokio::time::timeout_at(deadline, self.socket.recv(&mut buffer)).await {
                let data = buffer.get(..received.map_err(gone)?).unwrap_or_default();
                if opcode(data) == Some(ERROR) {
                    return Err(Error::Cancelled);
                }
                if let Some(answer) = wanted(data) {
                    // It answered: it did ask.
                    self.waiting = None;
                    return Ok(answer);
                }
            }
        }
        Err(Error::Connect("the client stopped answering".into()))
    }
}

fn gone(e: std::io::Error) -> Error {
    Error::Connect(e.to_string())
}

fn ack_of(block: u16) -> impl Fn(&[u8]) -> Option<()> {
    move |data| (opcode(data) == Some(ACK) && number(data, 2) == Some(block)).then_some(())
}

async fn send(request: &Request, link: &mut Link, ctx: &Ctx) -> Result<()> {
    let (full, meta) = ctx.root.file(&request.name).await?;
    let mut file = tokio::io::BufReader::new(tokio::fs::File::open(full).await?);
    // In netascii the size on the wire isn't known beforehand.
    let size = (!request.netascii).then_some(meta.len());
    if let Some(reply) = link.agree(request, size) {
        link.exchange(&reply, ack_of(0)).await?;
    }
    let mut block: u16 = 0;
    let mut waiting: Vec<u8> = Vec::new();
    loop {
        let mut data = Vec::with_capacity(link.block_size);
        while data.len() < link.block_size {
            if !waiting.is_empty() {
                let take = (link.block_size - data.len()).min(waiting.len());
                data.extend(waiting.drain(..take));
                continue;
            }
            let room = (link.block_size - data.len()) as u64;
            let mut raw = Vec::new();
            if (&mut file).take(room).read_to_end(&mut raw).await? == 0 {
                break;
            }
            match request.netascii {
                true => waiting.extend(raw.iter().flat_map(|byte| match byte {
                    b'\n' => b"\r\n".as_slice(),
                    b'\r' => b"\r\0".as_slice(),
                    other => std::slice::from_ref(other),
                })),
                false => data.extend(raw),
            }
        }
        block = block.wrapping_add(1);
        link.exchange(&packet(DATA, block, &data), ack_of(block)).await?;
        if data.len() < link.block_size {
            return Ok(());
        }
    }
}

async fn receive(request: &Request, link: &mut Link, ctx: &Ctx) -> Result<()> {
    ctx.writable()?;
    let mut upload = ctx.root.upload(&request.name).await?;
    let mut reply = link.agree(request, None).unwrap_or_else(|| packet(ACK, 0, &[]));
    let mut block: u16 = 0;
    let mut text = Netascii::default();
    loop {
        block = block.wrapping_add(1);
        let data = link
            .exchange(&reply, |data| {
                let ours = opcode(data) == Some(DATA) && number(data, 2) == Some(block);
                ours.then(|| data.get(4..).unwrap_or_default().to_vec())
            })
            .await?;
        if data.len() > link.block_size {
            return Err(Error::Invalid("block too large".into()));
        }
        let last = data.len() < link.block_size;
        match request.netascii {
            true => text.write(&data, last, &mut upload).await?,
            false => upload.write(&data).await?,
        }
        reply = packet(ACK, block, &[]);
        if last {
            break;
        }
    }
    upload.commit().await?;
    link.socket.send(&reply).await.map_err(gone)?;
    // If that last answer gets lost the client repeats its block, so stay for a moment: only a few times,
    // and only for that block, or a client could keep the transfer going for ever.
    let mut buffer = vec![0u8; link.block_size + 64];
    for _ in 0..TRIES {
        let Ok(Ok(n)) = tokio::time::timeout(link.timeout, link.socket.recv(&mut buffer)).await else {
            break;
        };
        let packet = buffer.get(..n).unwrap_or_default();
        if opcode(packet) == Some(DATA) && number(packet, 2) == Some(block) {
            link.socket.send(&reply).await.map_err(gone)?;
        }
    }
    Ok(())
}

/// Turns CR LF into LF and CR NUL into CR, also across blocks.
#[derive(Default)]
struct Netascii {
    after_cr: bool,
}

impl Netascii {
    async fn write(&mut self, data: &[u8], last: bool, upload: &mut Upload) -> Result<()> {
        let mut out = Vec::with_capacity(data.len());
        for &byte in data {
            match (std::mem::take(&mut self.after_cr), byte) {
                (true, b'\n') => out.push(b'\n'),
                (true, 0) => out.push(b'\r'),
                (was_cr, byte) => {
                    if was_cr {
                        out.push(b'\r');
                    }
                    match byte {
                        b'\r' => self.after_cr = true,
                        other => out.push(other),
                    }
                }
            }
        }
        if last && self.after_cr {
            out.push(b'\r');
        }
        Ok(upload.write(&out).await?)
    }
}
