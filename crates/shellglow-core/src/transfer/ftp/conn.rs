// SPDX-License-Identifier: GPL-3.0-only
//! One FTP control connection and the commands sent over it.

use super::listing::{parse_facts, parse_list, parse_mlsd};
use super::{FtpConfig, FtpSecurity, TransferMode};
use crate::fs::{Entry, EntryKind, parent};
use crate::transfer::net::{BoxStream, Dial, Tls, in_time};
use crate::transfer::tree::{Tree, remove_tree};
use crate::{Error, Result};
use std::io::ErrorKind;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::sync::{Notify, OwnedSemaphorePermit};
use zeroize::Zeroizing;

const MAX_LINE: u64 = 16 * 1024;
/// The most one answer may hold, all its lines together.
const MAX_REPLY: usize = 256 * 1024;
const MAX_LIST: usize = 64 * 1024 * 1024;

pub(super) struct Reply {
    code: u16,
    lines: Vec<String>,
}

impl Reply {
    fn text(&self) -> &str {
        self.lines.last().map_or("", |l| l.get(4..).unwrap_or_default())
    }
    fn ok(self) -> Result<Self> {
        if self.code < 400 { Ok(self) } else { Err(self.error()) }
    }
    fn error(&self) -> Error {
        let text = self.text().to_string();
        let lower = text.to_lowercase();
        match self.code {
            421 | 426 => Error::Io(std::io::Error::new(ErrorKind::ConnectionAborted, text)),
            332 | 430 | 530 | 532 => Error::Auth(text),
            500 | 501 | 502 | 504 => Error::Unsupported(text),
            550 | 553 if lower.contains("denied") || lower.contains("permission") => Error::Denied(text),
            550 if lower.contains("exists") => Error::Invalid(text),
            450 | 550 => Error::NotFound(text),
            _ => Error::Protocol(crate::words::fill(
                "the server said: {}",
                &[&format!("{} {text}", self.code)],
            )),
        }
    }
}

/// One of the allowed connections. Giving it back wakes whoever waits for one.
pub(super) struct Slot {
    permit: Option<OwnedSemaphorePermit>,
    freed: Arc<Notify>,
}

impl Slot {
    pub fn new(permit: OwnedSemaphorePermit, freed: Arc<Notify>) -> Self {
        Self { permit: Some(permit), freed }
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.permit = None;
        self.freed.notify_waiters();
    }
}

pub(super) struct Conn {
    control: BufReader<BoxStream>,
    config: Arc<FtpConfig>,
    dial: Dial,
    tls: Tls,
    latin1: Arc<AtomicBool>,
    utf8: bool,
    mlst: bool,
    unix: bool,
    epsv: bool,
    pub home: String,
    mode: Option<TransferMode>,
    /// Whether the server is waiting for a command, so the connection can be used again.
    pub idle: bool,
    _slot: Slot,
}

impl Conn {
    pub async fn open(
        config: Arc<FtpConfig>,
        dial: Dial,
        tls: Tls,
        latin1: Arc<AtomicBool>,
        slot: Slot,
    ) -> Result<Self> {
        let limit = config.timeout;
        in_time(limit, "connecting", async move {
            let stream = dial(config.host.clone(), config.port).await?;
            let implicit = config.security == FtpSecurity::ImplicitTls;
            let stream = if implicit { tls.connect(&config.host, stream).await? } else { stream };
            let mut c = Self {
                control: BufReader::new(stream),
                config,
                dial,
                tls,
                latin1,
                utf8: false,
                mlst: false,
                unix: true,
                epsv: true,
                home: "/".into(),
                mode: None,
                idle: true,
                _slot: slot,
            };
            while c.reply().await?.ok()?.code < 200 {}
            if c.config.security == FtpSecurity::ExplicitTls {
                c.start_tls().await?;
            }
            c.sign_in().await?;
            Ok(c)
        })
        .await
    }

    async fn start_tls(&mut self) -> Result<()> {
        let reply = self.command("AUTH TLS").await?;
        if reply.code != 234 {
            return Err(Error::Connect(format!("the server does not offer TLS: {}", reply.text())));
        }
        // Anything sent before the handshake could have been slipped in by someone in between.
        if !self.control.buffer().is_empty() {
            return Err(Error::Protocol("the server sent data before TLS started".into()));
        }
        let nothing: BoxStream = Box::new(tokio::io::duplex(1).0);
        let plain = std::mem::replace(&mut self.control, BufReader::new(nothing));
        let stream = self.tls.connect(&self.config.host, plain.into_inner()).await?;
        self.control = BufReader::new(stream);
        Ok(())
    }

    async fn sign_in(&mut self) -> Result<()> {
        let mut reply = self.command(&format!("USER {}", self.config.user.clone())).await?;
        if reply.code == 331 {
            // Sized at once, so no copy of the password is left behind while it grows.
            let password = self.config.password.expose();
            let mut line = Zeroizing::new(String::with_capacity("PASS ".len() + password.len()));
            line.extend(["PASS ", password]);
            reply = self.command(&line).await?;
        }
        if !matches!(reply.code, 202 | 230 | 232) {
            return Err(Error::Auth(reply.text().to_string()));
        }
        if self.config.security != FtpSecurity::Plain {
            self.do_ok("PBSZ 0").await?;
            if self.command("PROT P").await?.code >= 400 {
                return Err(Error::Connect("the server does not encrypt files".into()));
            }
        }
        let features = self.command("FEAT").await?;
        if features.code < 300 {
            for line in &features.lines {
                let name = line.trim().to_ascii_uppercase();
                self.utf8 |= name.starts_with("UTF8");
                self.mlst |= name.starts_with("MLST");
            }
        }
        if self.utf8 {
            // Some servers refuse this and use UTF-8 anyway.
            self.command("OPTS UTF8 ON").await?;
        }
        let system = self.command("SYST").await?;
        self.unix = !system.text().to_ascii_lowercase().contains("windows");
        let pwd = self.command("PWD").await?;
        if let Some((_, rest)) = pwd.text().split_once('"')
            && let Some((path, _)) = rest.rsplit_once('"')
            && path.starts_with('/')
        {
            self.home = path.replace("\"\"", "\"");
        }
        Ok(())
    }

    async fn reply(&mut self) -> Result<Reply> {
        let limit = self.config.timeout;
        in_time(limit, "the server's answer", async {
            let mut lines = vec![self.line().await?];
            let first = lines.first().map(String::as_str).unwrap_or_default();
            let code = first.get(..3).unwrap_or_default().to_string();
            let mut more = first.get(3..4) == Some("-");
            let number: u16 =
                code.parse().map_err(|_| Error::Protocol("that server does not speak FTP".into()))?;
            let end = format!("{code} ");
            let mut size = first.len();
            while more {
                let line = self.line().await?;
                more = !line.starts_with(&end) && line != code;
                size = size.saturating_add(line.len());
                lines.push(line);
                if lines.len() > 10_000 || size > MAX_REPLY {
                    return Err(Error::Protocol("the server's answer is too long".into()));
                }
            }
            Ok(Reply { code: number, lines })
        })
        .await
    }

    async fn line(&mut self) -> Result<String> {
        let mut out = Vec::new();
        let got = (&mut self.control).take(MAX_LINE).read_until(b'\n', &mut out).await?;
        if got == 0 {
            return Err(std::io::Error::from(ErrorKind::UnexpectedEof).into());
        }
        if out.last() != Some(&b'\n') {
            return Err(Error::Protocol("the server sent a line that is too long".into()));
        }
        while matches!(out.last(), Some(b'\n' | b'\r')) {
            out.pop();
        }
        Ok(self.decode(out))
    }

    /// Names are UTF-8; servers that use older encodings are read and answered as Latin-1.
    fn decode(&self, bytes: Vec<u8>) -> String {
        String::from_utf8(bytes).unwrap_or_else(|e| {
            self.latin1.store(true, Ordering::Relaxed);
            e.as_bytes().iter().copied().map(char::from).collect()
        })
    }

    async fn send(&mut self, line: &str) -> Result<()> {
        if line.contains(['\r', '\n', '\0']) {
            return Err(Error::Invalid("the name has a character that is not allowed".into()));
        }
        let latin1 = !self.utf8 && self.latin1.load(Ordering::Relaxed);
        let mut bytes = Zeroizing::new(Vec::with_capacity(line.len() + 2));
        if latin1 {
            bytes.extend(line.chars().map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?')));
        } else {
            bytes.extend_from_slice(line.as_bytes());
        }
        bytes.extend_from_slice(b"\r\n");
        let limit = self.config.timeout;
        in_time(limit, "sending", async {
            self.control.write_all(&bytes).await?;
            Ok(self.control.flush().await?)
        })
        .await
    }

    async fn command(&mut self, line: &str) -> Result<Reply> {
        self.idle = false;
        if let Err(e) = self.send(line).await {
            self.idle = matches!(e, Error::Invalid(_));
            return Err(e);
        }
        let reply = self.reply().await?;
        self.idle = true;
        Ok(reply)
    }

    pub async fn do_ok(&mut self, line: &str) -> Result<Reply> {
        self.command(line).await?.ok()
    }

    pub async fn set_mode(&mut self, mode: TransferMode) -> Result<()> {
        if self.mode != Some(mode) {
            self.do_ok(if mode == TransferMode::Ascii { "TYPE A" } else { "TYPE I" }).await?;
            self.mode = Some(mode);
        }
        Ok(())
    }

    async fn passive_port(&mut self) -> Result<u16> {
        let bad = || Error::Protocol("the server's answer could not be read".into());
        if self.epsv {
            let reply = self.command("EPSV").await?;
            if reply.code == 229 {
                let inside = reply.text().rsplit_once('(').ok_or_else(bad)?.1;
                let mark = inside.chars().next().ok_or_else(bad)?;
                return inside.split(mark).nth(3).and_then(|p| p.parse().ok()).ok_or_else(bad);
            }
            self.epsv = false;
        }
        let reply = self.command("PASV").await?;
        if reply.code != 227 {
            return Err(reply.error());
        }
        // Only the port is used: the address could point at somebody else's computer.
        let digits = reply.text().split(|c: char| !c.is_ascii_digit()).filter(|p| !p.is_empty());
        let numbers: Vec<u16> = digits.filter_map(|p| p.parse().ok()).collect();
        match numbers.get(numbers.len().saturating_sub(6)..) {
            Some([_, _, _, _, high @ 0..=255, low @ 0..=255]) => Ok(high * 256 + low),
            _ => Err(bad()),
        }
    }

    /// Opens the data connection and starts a command on it.
    pub async fn open_data(&mut self, line: &str, offset: u64) -> Result<BoxStream> {
        let port = self.passive_port().await?;
        let limit = self.config.timeout;
        let dialled = (self.dial)(self.config.host.clone(), port);
        let stream = in_time(limit, "the data connection", dialled).await?;
        if offset > 0 {
            self.do_ok(&format!("REST {offset}")).await?;
        }
        let reply = self.command(line).await?;
        if reply.code >= 200 {
            return Err(reply.error());
        }
        self.idle = false;
        if self.config.security == FtpSecurity::Plain {
            return Ok(stream);
        }
        in_time(limit, "the data connection", self.tls.connect(&self.config.host, stream)).await
    }

    /// The answer after a transfer, which says whether it was complete.
    pub async fn end_data(&mut self) -> Result<()> {
        let reply = self.reply().await?;
        self.idle = true;
        reply.ok().map(|_| ())
    }

    /// A listing. Over TLS, one that ended without TLS's goodbye may have been cut short by someone in between:
    /// it is read a second time, and has to come out the same.
    async fn read_listing(&mut self, line: &str) -> Result<Vec<String>> {
        let (mut out, clean) = self.read_listing_once(line).await?;
        if !clean && self.config.security != FtpSecurity::Plain {
            let (again, _) = self.read_listing_once(line).await?;
            if again != out {
                return Err(Error::Protocol("the folder's listing was cut short".into()));
            }
            out = again;
        }
        let lines = out.split(|b| *b == b'\n').map(|l| l.strip_suffix(b"\r").unwrap_or(l));
        Ok(lines.map(|l| self.decode(l.to_vec())).collect())
    }

    async fn read_listing_once(&mut self, line: &str) -> Result<(Vec<u8>, bool)> {
        let mut data = self.open_data(line, 0).await?;
        let mut out = Vec::new();
        let clean = loop {
            let (got, clean) = read_some(&mut data, &mut out, 64 * 1024, self.config.timeout).await?;
            if got == 0 {
                break clean;
            }
            if out.len() > MAX_LIST {
                return Err(Error::Protocol("the folder is too large to list".into()));
            }
        };
        drop(data);
        self.end_data().await?;
        Ok((out, clean))
    }

    pub async fn list(&mut self, path: &str, now: i64) -> Result<Vec<Entry>> {
        self.set_mode(TransferMode::Binary).await?;
        if self.mlst {
            match self.read_listing(&format!("MLSD {path}")).await {
                Err(Error::Unsupported(_)) => self.mlst = false,
                other => return Ok(other?.iter().filter_map(|l| parse_mlsd(l)).collect()),
            }
        }
        // Going there first avoids servers that trip over spaces in LIST's arguments.
        self.do_ok(&format!("CWD {path}")).await?;
        match self.read_listing(if self.unix { "LIST -a" } else { "LIST" }).await {
            Ok(lines) => Ok(lines.iter().filter_map(|l| parse_list(l, now)).collect()),
            // How some servers say that a folder is empty.
            Err(Error::NotFound(_)) => Ok(Vec::new()),
            Err(e) => Err(e),
        }
    }

    pub async fn stat(&mut self, path: &str, now: i64) -> Result<Entry> {
        let name = path.trim_end_matches('/').rsplit('/').next().unwrap_or_default().to_string();
        if name.is_empty() {
            return Ok(Entry {
                name: "/".into(),
                kind: EntryKind::Folder,
                size: 0,
                modified: None,
                mode: None,
                owner: None,
            });
        }
        if self.mlst {
            let reply = self.command(&format!("MLST {path}")).await?;
            if reply.code < 300 {
                let facts = reply.lines.iter().find_map(|l| parse_facts(l.trim_start(), &name));
                return facts.ok_or_else(|| Error::Protocol("the server's answer could not be read".into()));
            }
            if !matches!(reply.code, 500 | 502 | 504) {
                return Err(reply.error());
            }
        }
        let all = self.list(&parent(path), now).await?;
        all.into_iter().find(|e| e.name == name).ok_or_else(|| Error::NotFound(path.into()))
    }

    pub async fn size(&mut self, path: &str) -> Result<u64> {
        self.set_mode(TransferMode::Binary).await?;
        let reply = self.do_ok(&format!("SIZE {path}")).await?;
        reply.text().trim().parse().map_err(|_| Error::Protocol("the server sent a broken size".into()))
    }

    pub async fn remove(&mut self, path: &str, is_folder: bool, now: i64) -> Result<()> {
        if !is_folder {
            return self.do_ok(&format!("DELE {path}")).await.map(|_| ());
        }
        remove_tree(&mut Emptying { conn: self, now }, path).await
    }
}

/// A connection removing a folder, with the time its listings are read at.
struct Emptying<'a> {
    conn: &'a mut Conn,
    now: i64,
}

impl Tree for Emptying<'_> {
    async fn children(&mut self, folder: &str) -> Result<Vec<(String, bool)>> {
        let found = self.conn.list(folder, self.now).await?;
        Ok(found.into_iter().map(|e| (e.name, e.kind == EntryKind::Folder)).collect())
    }
    async fn remove_file(&mut self, path: &str) -> Result<()> {
        self.conn.do_ok(&format!("DELE {path}")).await.map(drop)
    }
    async fn remove_folder(&mut self, path: &str) -> Result<()> {
        self.conn.do_ok(&format!("RMD {path}")).await.map(drop)
    }
}

/// Adds up to most bytes from a data connection to into: how many, and whether it ended as it should. Many
/// servers leave out the goodbye, so a TLS close without one is an end too, but one that has to be checked.
pub(super) async fn read_some(
    data: &mut BoxStream,
    into: &mut Vec<u8>,
    most: usize,
    limit: Duration,
) -> Result<(usize, bool)> {
    into.reserve(most);
    in_time(limit, "the data", async {
        match (&mut *data).take(most as u64).read_buf(into).await {
            Err(e) if e.kind() == ErrorKind::UnexpectedEof => Ok((0, false)),
            other => Ok((other?, true)),
        }
    })
    .await
}
