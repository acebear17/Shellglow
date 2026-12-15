// SPDX-License-Identifier: GPL-3.0-only
//! FTP and FTPS. Passive mode only; with TLS, both the commands and the files are encrypted.

mod conn;
mod listing;
#[cfg(test)]
mod tests;

use super::local::{partial_path, unfinished_name};
use super::net::{BoxStream, Clock, Dial, Tls, in_time};
use crate::fs::{BoxFuture, Capabilities, Capability, Entry, FileSystem, join, parent};
use crate::secret::Secret;
use crate::{Error, Result};
use conn::{Conn, Slot, read_some};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use time::OffsetDateTime;
use tokio::io::AsyncWriteExt;
use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FtpSecurity {
    /// Nothing is encrypted, the password included.
    Plain,
    /// Starts in plain text and switches to TLS before signing in. Fails if the server cannot.
    ExplicitTls,
    /// TLS from the first byte (usually port 990).
    ImplicitTls,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TransferMode {
    #[default]
    Binary,
    /// Line endings are converted to this computer's.
    Ascii,
}

#[derive(Clone, Debug)]
pub struct FtpConfig {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub password: Secret,
    pub security: FtpSecurity,
    pub mode: TransferMode,
    /// Each file being transferred uses a connection of its own, up to this many.
    pub max_connections: usize,
    pub timeout: Duration,
}

impl FtpConfig {
    pub fn new(host: &str, port: u16, user: &str, password: Secret, security: FtpSecurity) -> Self {
        Self {
            host: host.into(),
            port,
            user: user.into(),
            password,
            security,
            mode: TransferMode::Binary,
            max_connections: 4,
            timeout: Duration::from_secs(30),
        }
    }
}

/// Whether the connection itself failed, so that a new one may help.
fn lost(e: &Error) -> bool {
    matches!(e, Error::Io(_))
}

struct Transfer {
    path: String,
    /// The name it has on the server: an upload is written beside the file it replaces until it is whole.
    place: String,
    upload: bool,
    /// Where the next read or write continues.
    offset: u64,
    /// `None` once a download has reached the end.
    live: Option<(Conn, BoxStream)>,
    /// The last byte seen was a carriage return (ASCII mode only).
    carriage: bool,
}

#[derive(Default)]
struct Pool {
    idle: Vec<Conn>,
    parked: Vec<Transfer>,
    /// Uploads whose last part may not have arrived.
    broken: HashSet<String>,
    /// Uploads written under another name, which they get when they are finished.
    staged: HashMap<String, String>,
    /// Uploads that go into the file itself, where the folder allows no other name. Remembered until they are
    /// finished or given up, also while their connection does something else.
    direct: HashSet<String>,
}

/// An FTP server as a file system.
pub struct FtpFs {
    config: Arc<FtpConfig>,
    dial: Dial,
    tls: Tls,
    clock: Clock,
    latin1: Arc<AtomicBool>,
    pool: Mutex<Pool>,
    slots: Arc<Semaphore>,
    freed: Arc<Notify>,
}

impl FtpFs {
    /// Connects and signs in.
    pub async fn connect(config: FtpConfig, dial: Dial, tls: Tls, clock: Clock) -> Result<Self> {
        if config.host.is_empty() || config.host.contains(['\r', '\n', '/', ' ']) {
            return Err(Error::Invalid("the server's name is not valid".into()));
        }
        let slots = Arc::new(Semaphore::new(config.max_connections.clamp(1, 32)));
        let fs = Self {
            config: Arc::new(config),
            dial,
            tls,
            clock,
            latin1: Arc::default(),
            pool: Mutex::default(),
            slots,
            freed: Arc::default(),
        };
        let conn = fs.acquire().await?;
        fs.release(conn);
        Ok(fs)
    }

    fn pool(&self) -> MutexGuard<'_, Pool> {
        self.pool.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn open(&self, permit: OwnedSemaphorePermit) -> Result<Conn> {
        let slot = Slot::new(permit, self.freed.clone());
        Conn::open(self.config.clone(), self.dial.clone(), self.tls.clone(), self.latin1.clone(), slot).await
    }

    /// A connection to use: an idle one, a new one, or one taken from a transfer that is waiting.
    async fn acquire(&self) -> Result<Conn> {
        loop {
            let freed = self.freed.notified();
            tokio::pin!(freed);
            freed.as_mut().enable();
            let idle = self.pool().idle.pop();
            if let Some(conn) = idle {
                return Ok(conn);
            }
            if let Ok(permit) = self.slots.clone().try_acquire_owned() {
                return self.open(permit).await;
            }
            let waiting = {
                let mut pool = self.pool();
                let at = pool.parked.iter().position(|t| t.live.is_some());
                at.map(|i| pool.parked.remove(i))
            };
            match waiting {
                // It is reopened where it stopped when it is needed again.
                Some(t) if t.upload => {
                    let path = t.path.clone();
                    match self.end_upload(t).await {
                        Ok(conn) => return Ok(conn),
                        // Its owner hears about it with its next piece.
                        Err(_) => {
                            self.pool().broken.insert(path);
                        }
                    }
                }
                Some(t) => drop(t),
                None => freed.await,
            }
        }
    }

    fn release(&self, conn: Conn) {
        if conn.idle {
            self.pool().idle.push(conn);
            self.freed.notify_waiters();
        }
    }

    fn park(&self, transfer: Transfer) {
        let forgotten = {
            let mut pool = self.pool();
            pool.parked.push(transfer);
            // Downloads that reached their end only need to be remembered for a moment.
            let ended = pool.parked.iter().filter(|t| t.live.is_none()).count();
            let first = pool.parked.iter().position(|t| t.live.is_none()).filter(|_| ended > 64);
            first.map(|i| pool.parked.remove(i))
        };
        drop(forgotten);
        self.freed.notify_waiters();
    }

    fn unpark(&self, path: &str, upload: bool) -> Option<Transfer> {
        let mut pool = self.pool();
        let at = pool.parked.iter().position(|t| t.upload == upload && t.path == path)?;
        Some(pool.parked.remove(at))
    }

    /// Runs an operation, connecting again once if the connection was lost.
    async fn run<T>(&self, f: impl for<'c> Fn(&'c mut Conn) -> BoxFuture<'c, Result<T>>) -> Result<T> {
        let mut again = false;
        loop {
            let mut conn = match self.acquire().await {
                Err(e) if lost(&e) && !again => {
                    again = true;
                    continue;
                }
                other => other?,
            };
            match f(&mut conn).await {
                Err(e) if lost(&e) && !again => {
                    again = true;
                    self.discard(conn);
                }
                other => {
                    self.release(conn);
                    return other;
                }
            }
        }
    }

    /// Drops a broken connection, and the idle ones, which are most likely gone too.
    fn discard(&self, conn: Conn) {
        let stale = std::mem::take(&mut self.pool().idle);
        drop((conn, stale));
    }

    async fn simple(&self, line: String) -> Result<()> {
        self.run(move |c| {
            let line = line.clone();
            Box::pin(async move { c.do_ok(&line).await.map(|_| ()) })
        })
        .await
    }

    async fn size(&self, path: &str) -> Result<u64> {
        let path = path.to_string();
        self.run(move |c| {
            let path = path.clone();
            Box::pin(async move { c.size(&path).await })
        })
        .await
    }

    async fn start(&self, path: &str, place: &str, offset: u64, upload: bool) -> Result<Transfer> {
        if place.contains(['\r', '\n', '\0']) {
            return Err(Error::Invalid("the name has a character that is not allowed".into()));
        }
        let mode = self.config.mode;
        if offset > 0 && mode == TransferMode::Ascii {
            return Err(Error::Unsupported("text transfers cannot be continued from the middle".into()));
        }
        let mut again = false;
        loop {
            let mut conn = self.acquire().await?;
            let line = format!("{} {place}", if upload { "STOR" } else { "RETR" });
            let opened = match conn.set_mode(mode).await {
                Ok(()) => conn.open_data(&line, offset).await,
                Err(e) => Err(e),
            };
            match opened {
                Ok(data) => {
                    let live = Some((conn, data));
                    let (path, place) = (path.into(), place.into());
                    return Ok(Transfer { path, place, upload, offset, live, carriage: false });
                }
                Err(e) if lost(&e) && !again => {
                    again = true;
                    self.discard(conn);
                }
                Err(e) => {
                    self.release(conn);
                    return Err(e);
                }
            }
        }
    }

    async fn read_at(&self, path: &str, offset: u64, len: usize) -> Result<Vec<u8>> {
        let mut transfer = match self.unpark(path, false).filter(|t| t.offset == offset) {
            Some(t) if t.live.is_none() => return Ok(Vec::new()),
            Some(t) => t,
            None => match self.start(path, path, offset, false).await {
                Ok(t) => t,
                Err(e) => return self.at_end(path, offset, e).await,
            },
        };
        let mut out = Vec::with_capacity(len.min(1 << 20));
        let mut again = false;
        while out.len() < len {
            match self.fill(&mut transfer, &mut out, len).await {
                Ok(true) => {}
                Ok(false) => break,
                Err(e) if lost(&e) && !again && self.config.mode == TransferMode::Binary => {
                    again = true;
                    let at = transfer.offset;
                    drop(transfer);
                    transfer = match self.start(path, path, at, false).await {
                        Ok(t) => t,
                        Err(e) => {
                            self.at_end(path, at, e).await?;
                            return Ok(out);
                        }
                    };
                }
                Err(e) => return Err(e),
            }
        }
        // An empty result is the caller's end: nothing needs to be remembered after it.
        if transfer.live.is_some() || !out.is_empty() {
            self.park(transfer);
        }
        Ok(out)
    }

    /// Servers refuse to start reading at the very end of a file: that is an empty read, not an error.
    async fn at_end(&self, path: &str, offset: u64, error: Error) -> Result<Vec<u8>> {
        if offset > 0 && !lost(&error) && self.size(path).await.is_ok_and(|size| size <= offset) {
            return Ok(Vec::new());
        }
        Err(error)
    }

    /// Adds one read to `out`; false at the end of the file.
    async fn fill(&self, t: &mut Transfer, out: &mut Vec<u8>, len: usize) -> Result<bool> {
        let Some((_, data)) = &mut t.live else { return Ok(false) };
        let mut part = Vec::new();
        let most = len.saturating_sub(out.len()).clamp(1, 256 * 1024);
        let (got, clean) = read_some(data, &mut part, most, self.config.timeout).await?;
        let before = out.len();
        if got == 0 {
            if let Some((mut conn, data)) = t.live.take() {
                drop(data);
                conn.end_data().await?;
                self.release(conn);
            }
            // Someone in between may have cut it short: then the server has more than what came.
            let whole = clean || self.config.mode != TransferMode::Binary;
            if !whole && self.size(&t.path).await.is_ok_and(|size| size > t.offset) {
                return Err(Error::Connect("the connection was lost during the download".into()));
            }
            if t.carriage {
                out.push(b'\r');
                t.offset += 1;
                t.carriage = false;
            }
            return Ok(false);
        }
        if self.config.mode == TransferMode::Ascii && !cfg!(windows) {
            for b in part {
                if t.carriage && b != b'\n' {
                    out.push(b'\r');
                }
                t.carriage = b == b'\r';
                if b != b'\r' {
                    out.push(b);
                }
            }
        } else {
            out.append(&mut part);
        }
        t.offset += out.len().saturating_sub(before) as u64;
        Ok(true)
    }

    /// Fails once if an earlier piece of this upload was lost.
    fn check_whole(&self, path: &str) -> Result<()> {
        if self.pool().broken.remove(path) {
            return Err(Error::Connect("the connection was lost during the upload".into()));
        }
        Ok(())
    }
    /// Go on with an upload, only where the server's copy ends. A new one is written beside the file, so a
    /// cancel or a lost connection never leaves half a file where a whole one was.
    async fn go_on(&self, path: &str, offset: u64) -> Result<Transfer> {
        let beside = partial_path(path);
        let place = if offset == 0 {
            // Always a new file beside it: one someone else put there, or a link, is never written through.
            let _ = self.simple(format!("DELE {beside}")).await;
            match self.start(path, &beside, 0, true).await {
                Ok(t) => {
                    let mut pool = self.pool();
                    pool.direct.remove(path);
                    pool.staged.insert(path.into(), beside);
                    return Ok(t);
                }
                Err(e) if lost(&e) => return Err(e),
                // Where no such name may be made, the file itself is written.
                Err(_) => path.to_string(),
            }
        } else if self.size(&beside).await.is_ok_and(|size| size == offset) {
            beside
        } else {
            path.to_string()
        };
        if offset > 0 && self.size(&place).await.is_ok_and(|size| size != offset) {
            return Err(Error::Connect("the server has a different part of the file".into()));
        }
        let t = self.start(path, &place, offset, true).await?;
        let mut pool = self.pool();
        if place == path {
            pool.staged.remove(path);
            pool.direct.insert(path.into());
        } else {
            pool.direct.remove(path);
            pool.staged.insert(path.into(), place);
        }
        Ok(t)
    }

    async fn write_at(&self, path: &str, offset: u64, data: &[u8]) -> Result<()> {
        if offset == 0 {
            self.pool().broken.remove(path);
        }
        self.check_whole(path)?;
        let mut transfer = match self.unpark(path, true) {
            Some(t) if t.offset == offset && offset > 0 => t,
            Some(t) => {
                // A different place in the same file: end that upload before starting this one.
                if let Ok(conn) = self.end_upload(t).await {
                    self.release(conn);
                }
                self.go_on(path, offset).await?
            }
            None => self.go_on(path, offset).await?,
        };
        if let Err(e) = self.send_data(&mut transfer, data).await {
            let place = std::mem::take(&mut transfer.place);
            drop(transfer);
            // Try again only if the server has exactly what was sent before this piece.
            let same = offset == 0 || self.size(&place).await.is_ok_and(|size| size == offset);
            if !lost(&e) || self.config.mode == TransferMode::Ascii || !same {
                return Err(e);
            }
            transfer = self.start(path, &place, offset, true).await?;
            self.send_data(&mut transfer, data).await?;
        }
        transfer.offset = offset + data.len() as u64;
        self.park(transfer);
        Ok(())
    }

    async fn send_data(&self, t: &mut Transfer, data: &[u8]) -> Result<()> {
        let Some((_, stream)) = &mut t.live else { return Err(Error::Cancelled) };
        let limit = self.config.timeout;
        let mut converted = Vec::new();
        let mut bytes = data;
        if self.config.mode == TransferMode::Ascii {
            for b in data {
                if *b == b'\n' && !t.carriage {
                    converted.push(b'\r');
                }
                converted.push(*b);
                t.carriage = *b == b'\r';
            }
            bytes = &converted;
        }
        for part in bytes.chunks(64 * 1024) {
            in_time(limit, "sending", async { Ok(stream.write_all(part).await?) }).await?;
        }
        in_time(limit, "sending", async { Ok(stream.flush().await?) }).await
    }

    async fn end_upload(&self, t: Transfer) -> Result<Conn> {
        let Some((mut conn, mut data)) = t.live else { return Err(Error::Cancelled) };
        in_time(self.config.timeout, "the data", async { Ok(data.shutdown().await?) }).await?;
        drop(data);
        conn.end_data().await?;
        Ok(conn)
    }

    /// Ends the upload of a file, so that all of it has arrived.
    async fn end_writing(&self, path: &str) -> Result<()> {
        self.check_whole(path)?;
        if let Some(t) = self.unpark(path, true) {
            let conn = self.end_upload(t).await?;
            self.release(conn);
        }
        Ok(())
    }

    async fn finish_upload(&self, path: &str) -> Result<()> {
        self.end_writing(path).await?;
        let (staged, direct) = {
            let pool = self.pool();
            (pool.staged.get(path).cloned(), pool.direct.contains(path))
        };
        if let Some(place) = staged {
            self.put_in_place(&place, path).await?;
            self.pool().staged.remove(path);
        } else if direct {
            self.pool().direct.remove(path);
        } else {
            // Written before this connection: what waits beside it still has to be put in place.
            let beside = partial_path(path);
            match self.size(&beside).await {
                Ok(_) => self.put_in_place(&beside, path).await?,
                Err(e) if lost(&e) => return Err(e),
                Err(_) => return self.size(path).await.map(|_| ()),
            }
        }
        Ok(())
    }

    async fn move_file(&self, from: &str, to: &str) -> Result<()> {
        let (from, to) = (format!("RNFR {from}"), format!("RNTO {to}"));
        self.run(move |c| {
            let (from, to) = (from.clone(), to.clone());
            Box::pin(async move {
                c.do_ok(&from).await?;
                c.do_ok(&to).await.map(|_| ())
            })
        })
        .await
    }

    /// Moves a file to a name nothing has. An answer lost on the way is no failure when the file is there.
    async fn move_to_free(&self, from: &str, to: &str) -> Result<()> {
        match self.move_file(from, to).await {
            Err(e) => {
                let gone = matches!(self.size(from).await, Err(Error::NotFound(_)));
                if gone && self.size(to).await.is_ok() { Ok(()) } else { Err(e) }
            }
            done => done,
        }
    }

    /// Put a finished upload in the place of the file it replaces.
    async fn put_in_place(&self, place: &str, path: &str) -> Result<()> {
        let refused = match self.move_file(place, path).await {
            Ok(()) => return Ok(()),
            Err(e) if lost(&e) => return Err(e),
            Err(e) => e,
        };
        // With nothing to put there, the old one stays where it is.
        match self.size(place).await {
            Ok(_) => {}
            Err(Error::NotFound(_)) => return Err(crate::fs::vanished(path)),
            Err(_) => return Err(refused),
        }
        if self.size(path).await.is_err() {
            return Err(refused);
        }
        // Servers that never replace a file by renaming: the old one steps aside, and comes back when something goes
        // wrong. At every moment one whole file is there, under one name or the other.
        let aside = format!("{place}-old");
        let _ = self.simple(format!("DELE {aside}")).await;
        self.move_to_free(path, &aside).await?;
        if let Err(e) = self.move_to_free(place, path).await {
            return Err(match self.move_to_free(&aside, path).await {
                Ok(()) => e,
                Err(back) => Error::Invalid(crate::words::fill(
                    "the file could not be replaced ({}), and the old one is now called {} ({})",
                    &[&crate::words::plain(&e), &aside, &crate::words::plain(&back)],
                )),
            });
        }
        let _ = self.simple(format!("DELE {aside}")).await;
        Ok(())
    }
}

impl FileSystem for FtpFs {
    fn label(&self) -> String {
        format!("{}@{}", self.config.user, self.config.host)
    }
    fn protocol(&self) -> &'static str {
        if self.config.security == FtpSecurity::Plain { "ftp" } else { "ftps" }
    }
    /// The server's port is part of it: one host may run two.
    fn identity(&self) -> String {
        let c = &self.config;
        format!("ftp {}@{}:{}", c.user, c.host.trim_matches(['[', ']']).to_lowercase(), c.port)
    }
    fn home(&self) -> BoxFuture<'_, Result<String>> {
        Box::pin(self.run(|c| Box::pin(async move { Ok(c.home.clone()) })))
    }
    fn list<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Vec<Entry>>> {
        let (path, now) = (path.to_string(), (self.clock)());
        Box::pin(async move {
            let all = self
                .run(move |c| {
                    let path = path.clone();
                    Box::pin(async move { c.list(&path, now).await })
                })
                .await?;
            // Files still being written are not there yet.
            Ok(all.into_iter().filter(|e| unfinished_name(&e.name).is_none()).collect())
        })
    }
    fn stat<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Entry>> {
        let (path, now) = (path.to_string(), (self.clock)());
        Box::pin(self.run(move |c| {
            let path = path.clone();
            Box::pin(async move { c.stat(&path, now).await })
        }))
    }
    fn read<'a>(&'a self, path: &'a str, offset: u64, len: usize) -> BoxFuture<'a, Result<Vec<u8>>> {
        Box::pin(self.read_at(path, offset, len))
    }
    fn done_reading<'a>(&'a self, path: &'a str) -> BoxFuture<'a, ()> {
        // The download waiting for its next piece is ended with its connection, as before a file is removed.
        Box::pin(async move { drop(self.unpark(path, false)) })
    }
    fn write<'a>(&'a self, path: &'a str, offset: u64, data: &'a [u8]) -> BoxFuture<'a, Result<()>> {
        Box::pin(self.write_at(path, offset, data))
    }
    fn writes_in_place<'a>(&'a self, path: &'a str) -> BoxFuture<'a, bool> {
        Box::pin(async move { self.pool().direct.contains(path) })
    }
    fn staged<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Option<String>>> {
        Box::pin(async move {
            self.end_writing(path).await?;
            Ok(self.pool().staged.get(path).cloned())
        })
    }
    fn finish<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(self.finish_upload(path))
    }
    fn mkdir<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(self.simple(format!("MKD {path}")))
    }
    fn rename<'a>(&'a self, from: &'a str, to: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(self.move_file(from, to))
    }
    fn remove<'a>(&'a self, path: &'a str, is_folder: bool) -> BoxFuture<'a, Result<()>> {
        let name = path.rsplit('/').next().unwrap_or_default();
        let unfinished = unfinished_name(name).map(|n| join(&parent(path), n));
        let (path, now) = (path.to_string(), (self.clock)());
        Box::pin(async move {
            if let Some(real) = &unfinished {
                // An abandoned upload is ended first, so that the server lets go of what arrived.
                if let Some(upload) = self.unpark(real, true)
                    && let Ok(conn) = self.end_upload(upload).await
                {
                    self.release(conn);
                }
                let mut pool = self.pool();
                pool.staged.remove(real);
                pool.direct.remove(real);
                pool.broken.remove(real);
            }
            self.pool().direct.remove(&path);
            drop((self.unpark(&path, true), self.unpark(&path, false)));
            let removed = self
                .run(move |c| {
                    let path = path.clone();
                    Box::pin(async move { c.remove(&path, is_folder, now).await })
                })
                .await;
            match removed {
                // Nothing was left over.
                Err(Error::NotFound(_)) if unfinished.is_some() => Ok(()),
                other => other,
            }
        })
    }
    fn chmod<'a>(&'a self, path: &'a str, mode: u32) -> BoxFuture<'a, Result<()>> {
        Box::pin(self.simple(format!("SITE CHMOD {:o} {path}", mode & 0o7777)))
    }
    fn set_modified<'a>(&'a self, path: &'a str, seconds: i64) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let t = OffsetDateTime::from_unix_timestamp(seconds)
                .map_err(|_| Error::Invalid("that date is out of range".into()))?;
            let day = format!("{:04}{:02}{:02}", t.year(), u8::from(t.month()), t.day());
            let time = format!("{:02}{:02}{:02}", t.hour(), t.minute(), t.second());
            self.simple(format!("MFMT {day}{time} {path}")).await
        })
    }
    fn capabilities(&self) -> Capabilities {
        // REST continues an upload or a download where the server's copy ends. Renaming over a file is up to each
        // server, so replacing is never claimed to be atomic. MFMT and SITE CHMOD are extensions that only
        // trying shows; the owner is in some listings and not in others.
        let caps = Capabilities::basic().maybe([
            Capability::PreserveTimestamps,
            Capability::Permissions,
            Capability::Ownership,
        ]);
        match self.config.mode {
            TransferMode::Binary => caps.with([Capability::Resume, Capability::RandomAccess]),
            // Line endings change on the way, so a place in the one file is no place in the other.
            TransferMode::Ascii => caps,
        }
    }
}
