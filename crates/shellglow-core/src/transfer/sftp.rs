// SPDX-License-Identifier: GPL-3.0-only
//! Files on an SSH server.

use crate::fs::{BoxFuture, Capabilities, Capability, Entry, EntryKind, FileSystem, Space, Support};
use crate::session::net::Proxy;
use crate::session::ssh::{Ssh, Target};
use crate::transfer::local::{partial_path as partial, unfinished_name};
use crate::transfer::tree::{Tree, remove_tree};
use crate::{Error, Result};
use russh_sftp::client::error::Error as SftpError;
use russh_sftp::client::fs::{File, Metadata};
use russh_sftp::client::{Config, SftpSession};
use russh_sftp::protocol::{OpenFlags, StatusCode};
use std::collections::HashMap;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, AtomicUsize, Ordering};
use std::task::{Context, Poll};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncSeekExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::sync::{Mutex, Notify};

pub struct Sftp {
    label: String,
    /// The server's host key, the same by whatever way it is reached and whatever it is called here.
    server: String,
    /// The way to the server and its address, which a replaced host key does not change.
    route: Option<String>,
    session: SftpSession,
    /// Files kept open between chunks, for speed.
    reading: Mutex<HashMap<String, (File, u64)>>,
    writing: Mutex<HashMap<String, Writing>>,
    /// The name each file waits under that was written whole here and isn't in place yet. Should it be gone by
    /// then, the file it was to replace is not taken for it.
    waiting: Mutex<HashMap<String, String>>,
    /// Bytes that came in, and those of them that were parts of files.
    received: Arc<Arrivals>,
    given: AtomicU64,
    /// Whether the server puts a finished file in place in one step, and whether it tells free space: found
    /// out the first time each is tried ([`UNKNOWN`], [`YES`] or [`NO`]).
    atomic: AtomicU8,
    statvfs: AtomicU8,
}

/// Parts of 32 KiB sent before the first is confirmed: 2 MiB, about what SSH servers take in at once. With fewer,
/// a far server waits for this one most of the time.
const WRITES_AHEAD: usize = 64;

/// The most bytes a folder may take to list.
const MAX_LISTING: u64 = 64 << 20;

/// A folder being removed, one name at a time.
struct Emptying<'a>(&'a Sftp);

impl Tree for Emptying<'_> {
    async fn children(&mut self, folder: &str) -> Result<Vec<(String, bool)>> {
        let found = self.0.read_folder(folder).await?;
        Ok(found.into_iter().map(|(name, m)| (name, m.is_dir())).collect())
    }
    async fn remove_file(&mut self, path: &str) -> Result<()> {
        self.0.session.remove_file(path).await.map_err(oops)
    }
    async fn remove_folder(&mut self, path: &str) -> Result<()> {
        self.0.session.remove_dir(path).await.map_err(oops)
    }
}

/// How much came in, and a bell that rings when more does while a folder is being listed.
#[derive(Default)]
struct Arrivals {
    bytes: AtomicU64,
    listing: AtomicUsize,
    more: Notify,
    /// Nothing comes in or goes out any more: the connection is gone.
    ended: AtomicBool,
}

impl Arrivals {
    /// Waits until at least `most` more bytes than `counted` says came in.
    async fn beyond(&self, counted: impl Fn() -> u64, most: u64) {
        self.listing.fetch_add(1, Ordering::SeqCst);
        let _done = Done(&self.listing);
        let before = counted();
        loop {
            let more = self.more.notified();
            tokio::pin!(more);
            more.as_mut().enable();
            if counted().saturating_sub(before) >= most {
                return;
            }
            more.await;
        }
    }
}

/// Takes one away when dropped.
struct Done<'a>(&'a AtomicUsize);
impl Drop for Done<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Counts what comes in, and notes when the connection is gone.
struct Counted {
    stream: crate::session::net::AnyStream,
    read: Arc<Arrivals>,
}
impl Drop for Counted {
    /// Nobody reads or writes any more, whichever of the two ended first: after a write that failed, the end of
    /// what comes in is never read.
    fn drop(&mut self) {
        self.read.ended.store(true, Ordering::SeqCst);
    }
}
impl AsyncRead for Counted {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let before = buf.filled().len();
        let done = Pin::new(&mut self.stream).poll_read(cx, buf);
        let n = buf.filled().len().saturating_sub(before) as u64;
        if n == 0 && done.is_ready() && buf.remaining() > 0 {
            self.read.ended.store(true, Ordering::SeqCst);
        }
        if n > 0 {
            self.read.bytes.fetch_add(n, Ordering::Relaxed);
            if self.read.listing.load(Ordering::SeqCst) > 0 {
                self.read.more.notify_waiters();
            }
        }
        done
    }
}
impl AsyncWrite for Counted {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        let done = Pin::new(&mut self.stream).poll_write(cx, buf);
        if matches!(done, Poll::Ready(Err(_))) {
            self.read.ended.store(true, Ordering::SeqCst);
        }
        done
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}

/// A file being written: the open file, how far it is, and the name it has until it is whole.
struct Writing {
    file: File,
    at: u64,
    place: String,
}

fn oops(e: SftpError) -> Error {
    match e {
        SftpError::Status(s) => match s.status_code {
            StatusCode::NoSuchFile => Error::NotFound("there is no such file or folder".into()),
            StatusCode::PermissionDenied => Error::Denied("the server doesn't let you do that".into()),
            StatusCode::NoConnection | StatusCode::ConnectionLost => Error::Connect(LOST.into()),
            StatusCode::OpUnsupported => Error::Unsupported("the server can't do that".into()),
            _ => said(&s.error_message),
        },
        SftpError::Timeout => Error::Connect("the server took too long to answer".into()),
        SftpError::IO(_) => Error::Connect(LOST.into()),
        e => Error::Protocol(crate::words::fill(
            "the server's answer could not be used: {}",
            &[&e.to_string()],
        )),
    }
}

const LOST: &str = "the connection was lost";

/// An open file's errors come as the system's kind, with only the server's words or the library's error in them.
fn file_oops(e: std::io::Error) -> Error {
    if e.kind() == std::io::ErrorKind::TimedOut {
        return Error::Connect("the server took too long to answer".into());
    }
    match e.get_ref() {
        Some(inner) => match inner.downcast_ref::<SftpError>() {
            Some(known) => oops(known.clone()),
            None => said(&inner.to_string()),
        },
        None => Error::Io(e),
    }
}

/// What a server said of a failure it has no number for. Most say only "Failure".
fn said(words: &str) -> Error {
    let plain = words.trim().trim_end_matches('.').to_lowercase();
    match plain.as_str() {
        "" | "failure" | "error" | "unknown error" => {
            Error::Protocol("the server couldn't do that, and didn't say why".into())
        }
        "permission denied" => Error::Denied("the server doesn't let you do that".into()),
        "no such file" | "no such file or directory" => {
            Error::NotFound("there is no such file or folder".into())
        }
        _ => Error::Protocol(crate::words::fill("the server said: {}", &[words.trim()])),
    }
}

fn entry(name: String, m: &Metadata) -> Entry {
    Entry {
        name,
        kind: if m.is_dir() {
            EntryKind::Folder
        } else if m.is_symlink() {
            EntryKind::Link
        } else {
            EntryKind::File
        },
        size: m.size.unwrap_or(0),
        modified: m.mtime.map(i64::from),
        mode: m.permissions.map(|p| p & 0o7777),
        owner: m.user.clone().or_else(|| m.uid.map(|u| u.to_string())),
    }
}

/// Every server gone through and the one reached, each with the proxy before it: one address behind
/// two jump hosts or two proxies is two servers. Nothing secret goes in.
fn way_to(to: &Target) -> String {
    let one = |t: &Target| {
        let proxy = match &t.proxy {
            None => String::new(),
            Some(Proxy::Socks5 { host, port, .. }) => format!("socks5 {}|", place(host, *port)),
            Some(Proxy::Http { host, port, .. }) => format!("http {}|", place(host, *port)),
            Some(Proxy::Command { command }) => format!("command {command}|"),
        };
        // Port 0 is dialled as 22.
        format!("{proxy}{}", place(&t.host, if t.port == 0 { 22 } else { t.port }))
    };
    to.jump.iter().map(one).chain([one(to)]).collect::<Vec<_>>().join(">")
}

/// A host as the dialler takes it: brackets off, case folded, and an address in its one written form.
fn place(host: &str, port: u16) -> String {
    let host = host.trim_matches(['[', ']']);
    let host = host.parse::<std::net::IpAddr>().map_or_else(|_| host.to_lowercase(), |ip| ip.to_string());
    format!("{host}:{port}")
}

impl Sftp {
    /// Open the file to write. It is written beside its place first, so a lost connection never leaves half a
    /// file where a whole one was, nor half a new one under a name that says it is whole.
    async fn open_to_write(&self, path: &str, offset: u64) -> Result<Writing> {
        let beside = partial(path);
        // A new file is made private; it gets its own permissions once it is whole.
        let private = || Metadata { permissions: Some(0o600), ..Metadata::empty() };
        let plain = |m: &Metadata| !m.is_dir() && !m.is_symlink();
        if offset > 0 {
            // Only a plain file waiting beside it is continued: a link someone else put there never is.
            let waiting = self.session.symlink_metadata(beside.as_str()).await.ok().filter(plain);
            let place = match waiting.and_then(|m| m.size) {
                Some(size) if size == offset => beside,
                // Part of what was sent before did not arrive. Whoever goes on with it has to look first.
                Some(_) => {
                    return Err(Error::Connect("the unfinished file is not as long as it should be".into()));
                }
                None => path.to_string(),
            };
            let flags = OpenFlags::CREATE | OpenFlags::WRITE;
            let mut file = self
                .session
                .open_with_flags_and_attributes(place.as_str(), flags, private())
                .await
                .map_err(oops)?;
            file.seek(std::io::SeekFrom::Start(offset)).await.map_err(file_oops)?;
            return Ok(Writing { file, at: offset, place });
        }
        // Always a new file beside it: one someone else put there, or a link, is never written through. Asked
        // together with what is there now: over a far connection every answer waited for counts.
        let flags = OpenFlags::CREATE | OpenFlags::EXCLUDE | OpenFlags::WRITE;
        let make = || self.session.open_with_flags_and_attributes(beside.as_str(), flags, private());
        let (there, made) = tokio::join!(self.session.symlink_metadata(path), make());
        // A link, or something that is no file, is written through as it always was.
        if there.map_or(true, |m| plain(&m)) {
            let made = match made {
                Ok(file) => Ok(file),
                Err(_) if self.session.remove_file(beside.as_str()).await.is_ok() => make().await,
                Err(e) => Err(e),
            };
            if let Ok(file) = made {
                return Ok(Writing { file, at: 0, place: beside });
            }
            // Where no such name may be made, the file itself is written.
        } else if let Ok(file) = made {
            let _ = file.close().await;
            let _ = self.session.remove_file(beside.as_str()).await;
        }
        let flags = OpenFlags::CREATE | OpenFlags::WRITE | OpenFlags::TRUNCATE;
        let file = self.session.open_with_flags_and_attributes(path, flags, private()).await.map_err(oops)?;
        Ok(Writing { file, at: 0, place: path.into() })
    }
    /// Ends the writing of a file: everything sent has arrived. Returns the name it has until it is in place.
    async fn written(&self, path: &str) -> Result<String> {
        // Taken out first: the lock is not held while the server answers, or other files would wait for this one.
        let kept = self.writing.lock().await.remove(path);
        if let Some(w) = kept {
            // Waits for what is still on its way, too.
            w.file.close().await.map_err(file_oops)?;
            self.waiting.lock().await.insert(path.to_string(), w.place.clone());
            return Ok(w.place);
        }
        if let Some(place) = self.waiting.lock().await.get(path) {
            return Ok(place.clone());
        }
        // Written by an earlier connection: what waits beside it still has to be put in place.
        let beside = partial(path);
        let waits = self.session.symlink_metadata(beside.as_str()).await;
        Ok(if waits.is_ok_and(|m| !m.is_dir() && !m.is_symlink()) { beside } else { path.to_string() })
    }
    /// Put a finished file in the place of the one it replaces.
    pub async fn put_in_place(&self, place: &str, path: &str) -> Result<()> {
        let Ok(old) = self.session.metadata(path).await else {
            return self.session.rename(place, path).await.map_err(oops);
        };
        // It keeps the old one's permissions.
        let m = Metadata { permissions: old.permissions.map(|p| p & 0o7777), ..Metadata::empty() };
        let _ = self.session.set_metadata(place, m).await;
        match self.session.posix_rename(place, path).await {
            Ok(true) => {
                self.atomic.store(YES, Ordering::Relaxed);
                return Ok(());
            }
            // The server has no posix-rename@openssh.com.
            Ok(false) => self.atomic.store(NO, Ordering::Relaxed),
            Err(_) => {}
        }
        // With nothing to put there, the old one stays where it is.
        if let Err(e) = self.session.symlink_metadata(place).await {
            let e = oops(e);
            return Err(if matches!(e, Error::NotFound(_)) { crate::fs::vanished(path) } else { e });
        }
        // Servers that can't swap: the old one steps aside, and comes back when something goes wrong.
        let aside = format!("{place}-old");
        let _ = self.session.remove_file(aside.as_str()).await;
        self.session.rename(path, aside.as_str()).await.map_err(oops)?;
        if let Err(e) = self.session.rename(place, path).await {
            let _ = self.session.rename(aside.as_str(), path).await;
            return Err(oops(e));
        }
        let _ = self.session.remove_file(aside).await;
        Ok(())
    }
    /// What is in a folder. A server that never stops sending is cut off.
    async fn read_folder(&self, path: &str) -> Result<Vec<(String, Metadata)>> {
        let other =
            || self.received.bytes.load(Ordering::Relaxed).saturating_sub(self.given.load(Ordering::Relaxed));
        let too_much = self.received.beyond(other, MAX_LISTING);
        tokio::select! {
            found = self.session.read_dir(path) => {
                let found = found.map_err(oops)?;
                Ok(found.map(|e| (e.file_name().to_string(), e.metadata())).collect())
            }
            () = too_much => Err(Error::Protocol("the folder is too large to list".into())),
        }
    }
    /// Remove a folder and everything in it; links are removed as links.
    async fn remove_folder(&self, path: &str) -> Result<()> {
        remove_tree(&mut Emptying(self), path).await
    }
    pub async fn open(ssh: &Ssh, label: &str) -> Result<Self> {
        let mut files = Self::over(ssh.subsystem("sftp").await?, label).await?;
        // One way to a server is one place whoever signs in: two logins there may well write the same file,
        // and nothing tells from here whether they do. The key is the same place only for the same login,
        // because servers reached two ways that share a key may show each login other files.
        //
        // So one case is not held: two logins that come by different ways (another address or other jump
        // hosts) to one server and write the same file there. Their ways differ, and so do their logins under
        // the key. Nothing SFTP gives tells that case from two servers sharing a key that keep each login's
        // files apart: the real path is as the login sees it (inside its own root, if it has one), a file's
        // attributes carry no identity of the file (no device, no inode), and `statvfs@openssh.com` names the
        // file system, which two roots on one disk share and two cloned servers may too.
        files.route = Some(way_to(ssh.target()));
        if let Some(key) = ssh.host_key() {
            files.server = format!("sftp {key} {}", ssh.target().user);
        }
        Ok(files)
    }
    /// SFTP over any stream.
    pub async fn over(stream: crate::session::net::AnyStream, label: &str) -> Result<Self> {
        let received = Arc::new(Arrivals::default());
        let stream = Counted { stream, read: received.clone() };
        let config =
            Config { max_concurrent_writes: WRITES_AHEAD, request_timeout_secs: 30, ..Config::default() };
        let session = SftpSession::new_with_config(stream, config).await.map_err(oops)?;
        Ok(Self {
            label: label.into(),
            server: label.into(),
            route: None,
            session,
            reading: Mutex::default(),
            writing: Mutex::default(),
            waiting: Mutex::default(),
            received,
            given: AtomicU64::new(0),
            atomic: AtomicU8::new(UNKNOWN),
            statvfs: AtomicU8::new(UNKNOWN),
        })
    }
}

impl FileSystem for Sftp {
    fn label(&self) -> String {
        self.label.clone()
    }
    fn is_closed(&self) -> bool {
        self.received.ended.load(Ordering::SeqCst)
    }
    fn protocol(&self) -> &'static str {
        "sftp"
    }
    fn identity(&self) -> String {
        self.server.clone()
    }
    fn other_identities(&self) -> Vec<String> {
        self.route.iter().cloned().collect()
    }
    fn home(&self) -> BoxFuture<'_, Result<String>> {
        Box::pin(async { Ok(self.session.canonicalize(".").await.map_err(oops)?.to_string()) })
    }
    fn real_path<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            let found = self.session.canonicalize(path).await.map_err(oops)?.to_string();
            // Some servers only tidy the text. Then a link is still in there, and it leads who knows where.
            let mut at = String::new();
            let parts: Vec<&str> = found.split('/').filter(|p| !p.is_empty()).collect();
            for (i, part) in parts.iter().enumerate() {
                at = format!("{at}/{part}");
                match self.session.symlink_metadata(at.as_str()).await {
                    Ok(m) if m.is_symlink() => {
                        return Err(Error::Denied("it isn't certain where that path leads".into()));
                    }
                    Ok(_) => {}
                    Err(e) if i + 1 == parts.len() => {
                        // Not there yet: fine for a new file.
                        if !matches!(oops(e), Error::NotFound(_)) {
                            return Err(Error::Denied("it isn't certain where that path leads".into()));
                        }
                    }
                    // Drives of Windows can't always be looked at.
                    Err(_) if i == 0 && part.ends_with(':') => {}
                    Err(e) => return Err(oops(e)),
                }
            }
            Ok(found)
        })
    }
    fn list<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Vec<Entry>>> {
        Box::pin(async move {
            // Links stay links: followed blindly, one that points up would go round for ever.
            let found = self.read_folder(path).await?;
            // Files still being written are not there yet.
            Ok(found
                .into_iter()
                .filter(|(name, _)| unfinished_name(name).is_none())
                .map(|(name, m)| entry(name, &m))
                .collect())
        })
    }
    fn stat<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Entry>> {
        Box::pin(async move {
            let m = self.session.metadata(path).await.map_err(oops)?;
            let name = path.trim_end_matches('/').rsplit('/').next().unwrap_or("").to_string();
            Ok(entry(name, &m))
        })
    }
    fn stat_link<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Entry>> {
        Box::pin(async move {
            // With a `/` at its end, the server would follow the link.
            let bare = match path.trim_end_matches('/') {
                "" => "/",
                bare => bare,
            };
            let m = self.session.symlink_metadata(bare).await.map_err(oops)?;
            Ok(entry(bare.rsplit('/').next().unwrap_or("").to_string(), &m))
        })
    }
    fn read<'a>(&'a self, path: &'a str, offset: u64, len: usize) -> BoxFuture<'a, Result<Vec<u8>>> {
        Box::pin(async move {
            let kept = self.reading.lock().await.remove(path);
            let mut f = match kept {
                Some((f, at)) if at == offset => f,
                _ => {
                    let mut f = self.session.open(path).await.map_err(oops)?;
                    if offset > 0 {
                        f.seek(std::io::SeekFrom::Start(offset)).await.map_err(file_oops)?;
                    }
                    f
                }
            };
            let mut buf = vec![0u8; len];
            let mut n = 0;
            while n < len {
                let Some(space) = buf.get_mut(n..) else { break };
                match f.read(space).await.map_err(file_oops)? {
                    0 => break,
                    k => n += k,
                }
            }
            buf.truncate(n);
            self.given.fetch_add(n as u64, Ordering::Relaxed);
            if n == len {
                self.reading.lock().await.insert(path.to_string(), (f, offset + n as u64));
            } else {
                let _ = f.close().await;
            }
            Ok(buf)
        })
    }
    fn done_reading<'a>(&'a self, path: &'a str) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            let kept = self.reading.lock().await.remove(path);
            if let Some((file, _)) = kept {
                let _ = file.close().await;
            }
        })
    }
    fn write<'a>(&'a self, path: &'a str, offset: u64, data: &'a [u8]) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let kept = self.writing.lock().await.remove(path);
            self.waiting.lock().await.remove(path);
            let mut w = match kept {
                Some(w) if w.at == offset && offset > 0 => w,
                _ => self.open_to_write(path, offset).await?,
            };
            w.file.write_all(data).await.map_err(file_oops)?;
            w.at += data.len() as u64;
            self.writing.lock().await.insert(path.to_string(), w);
            Ok(())
        })
    }
    fn writes_in_place<'a>(&'a self, path: &'a str) -> BoxFuture<'a, bool> {
        Box::pin(async move { self.writing.lock().await.get(path).is_some_and(|w| w.place == path) })
    }
    fn staged<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Option<String>>> {
        Box::pin(async move { Ok(Some(self.written(path).await?).filter(|place| place != path)) })
    }
    fn finish<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let place = self.written(path).await?;
            if place == path {
                self.session.symlink_metadata(path).await.map_err(oops)?;
            } else {
                self.put_in_place(&place, path).await?;
            }
            self.waiting.lock().await.remove(path);
            Ok(())
        })
    }
    fn finish_new<'a>(&'a self, path: &'a str, mode: Option<u32>) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let place = self.written(path).await?;
            // It was made private; servers usually give new files 644.
            let mode = mode.unwrap_or(0o644);
            if place == path {
                self.session.symlink_metadata(path).await.map_err(oops)?;
                let _ = self.chmod(path, mode).await;
                self.waiting.lock().await.remove(path);
                return Ok(());
            }
            // Asked together, as every answer waited for counts over a far connection.
            let (opened, moved) = tokio::join!(self.chmod(&place, mode), self.session.rename(&place, path));
            if let Err(e) = moved {
                // Renaming never replaces anything, so a file that came there meanwhile is still whole.
                return Err(match self.session.symlink_metadata(path).await {
                    Ok(_) => Error::Invalid(
                        "the file there was made by someone else meanwhile, so it was left as it is".into(),
                    ),
                    Err(_) => oops(e),
                });
            }
            self.waiting.lock().await.remove(path);
            if opened.is_err() {
                // A server that does both at once may have moved it first.
                let _ = self.chmod(path, mode).await;
            }
            Ok(())
        })
    }
    fn mkdir<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move { self.session.create_dir(path).await.map_err(oops) })
    }
    fn rename<'a>(&'a self, from: &'a str, to: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move { self.session.rename(from, to).await.map_err(oops) })
    }
    fn remove<'a>(&'a self, path: &'a str, is_folder: bool) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            // Nothing is left open on what goes away, nor on what was being written beside it.
            let name = path.rsplit('/').next().unwrap_or_default();
            let real = unfinished_name(name).map(|n| crate::fs::join(&crate::fs::parent(path), n));
            for p in std::iter::once(path).chain(real.as_deref()) {
                let (r, w) = (self.reading.lock().await.remove(p), self.writing.lock().await.remove(p));
                drop((r, w));
                self.waiting.lock().await.remove(p);
            }
            if !is_folder {
                return self.session.remove_file(path).await.map_err(oops);
            }
            // A link to a folder is removed as a link: what it points to stays.
            if self.session.symlink_metadata(path).await.is_ok_and(|m| m.is_symlink()) {
                return self.session.remove_file(path).await.map_err(oops);
            }
            self.remove_folder(path).await
        })
    }
    fn chmod<'a>(&'a self, path: &'a str, mode: u32) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let m = Metadata { permissions: Some(mode & 0o7777), ..Metadata::empty() };
            self.session.set_metadata(path, m).await.map_err(oops)
        })
    }
    fn set_modified<'a>(&'a self, path: &'a str, seconds: i64) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let t = u32::try_from(seconds).map_err(|_| Error::Invalid("that date is out of range".into()))?;
            let m = Metadata { atime: Some(t), mtime: Some(t), ..Metadata::empty() };
            self.session.set_metadata(path, m).await.map_err(oops)
        })
    }
    fn capabilities(&self) -> Capabilities {
        // SFTP version 3 has no copy, no checksum and no conditional write; the extensions for them
        // (copy-data, check-file) are not used, so none of the three is claimed.
        Capabilities::basic()
            .with([
                Capability::Resume,
                Capability::RandomAccess,
                Capability::Permissions,
                Capability::Ownership,
                Capability::PreserveTimestamps,
                Capability::SymbolicLinks,
            ])
            // The protocol says a rename never replaces, and each server does as it likes.
            .maybe([Capability::ExclusiveRename])
            .set(Capability::AtomicReplace, support(&self.atomic))
            .set(Capability::AvailableSpace, support(&self.statvfs))
    }
    fn read_link<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move { Ok(self.session.read_link(path).await.map_err(oops)?.to_string()) })
    }
    fn space<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Space>> {
        Box::pin(async move {
            match self.session.fs_info(path).await.map_err(oops)? {
                Some(s) => {
                    self.statvfs.store(YES, Ordering::Relaxed);
                    let unit = if s.fragment_size > 0 { s.fragment_size } else { s.block_size };
                    Ok(Space {
                        total: s.blocks.saturating_mul(unit),
                        available: s.blocks_avail.saturating_mul(unit),
                    })
                }
                None => {
                    self.statvfs.store(NO, Ordering::Relaxed);
                    Err(self.unavailable(Capability::AvailableSpace))
                }
            }
        })
    }
}

const UNKNOWN: u8 = 0;
const YES: u8 = 1;
const NO: u8 = 2;

fn support(found: &AtomicU8) -> Support {
    match found.load(Ordering::Relaxed) {
        YES => Support::Yes,
        NO => Support::No,
        _ => Support::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_listing_is_cut_off_as_soon_as_too_much_has_come_in() {
        let (near, mut far) = tokio::io::duplex(64);
        let arrivals = Arc::new(Arrivals::default());
        let mut counted = Counted { stream: Box::new(near), read: arrivals.clone() };
        let reading = tokio::spawn(async move {
            let mut sink = [0u8; 16];
            while counted.read(&mut sink).await.is_ok_and(|n| n > 0) {}
        });
        let waiting = {
            let arrivals = arrivals.clone();
            tokio::spawn(async move {
                let counted = || arrivals.bytes.load(Ordering::Relaxed);
                arrivals.beyond(counted, 40).await;
            })
        };
        tokio::task::yield_now().await;
        far.write_all(&[1; 20]).await.unwrap();
        tokio::task::yield_now().await;
        assert!(!waiting.is_finished(), "not enough yet");
        far.write_all(&[2; 20]).await.unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(5), waiting).await.unwrap().unwrap();
        assert_eq!(arrivals.listing.load(Ordering::SeqCst), 0, "nobody waits any more");
        drop(far);
        reading.await.unwrap();
    }

    /// A connection on which nothing can be sent any more once it is cut, and nothing comes in to say so.
    struct OneWay {
        stream: tokio::io::DuplexStream,
        cut: Arc<AtomicBool>,
    }
    impl AsyncRead for OneWay {
        fn poll_read(
            mut self: Pin<&mut Self>,
            cx: &mut Context<'_>,
            buf: &mut ReadBuf<'_>,
        ) -> Poll<std::io::Result<()>> {
            Pin::new(&mut self.stream).poll_read(cx, buf)
        }
    }
    impl AsyncWrite for OneWay {
        fn poll_write(
            mut self: Pin<&mut Self>,
            cx: &mut Context<'_>,
            buf: &[u8],
        ) -> Poll<std::io::Result<usize>> {
            if self.cut.load(Ordering::SeqCst) {
                return Poll::Ready(Err(std::io::ErrorKind::BrokenPipe.into()));
            }
            Pin::new(&mut self.stream).poll_write(cx, buf)
        }
        fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
            Pin::new(&mut self.stream).poll_flush(cx)
        }
        fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
            Pin::new(&mut self.stream).poll_shutdown(cx)
        }
    }

    /// Otherwise it would be taken for a working one, and every try of a transfer would go over it again.
    #[tokio::test]
    async fn a_connection_that_can_not_be_written_to_is_closed() {
        // Held to the end: the other side never hangs up.
        let (near, mut far) = tokio::io::duplex(1024);
        let cut = Arc::new(AtomicBool::new(false));
        // The server's greeting: version 3, without extensions.
        far.write_all(&[0, 0, 0, 5, 2, 0, 0, 0, 3]).await.unwrap();
        let sftp = Sftp::over(Box::new(OneWay { stream: near, cut: cut.clone() }), "test").await.unwrap();
        assert!(!sftp.is_closed());
        cut.store(true, Ordering::SeqCst);
        assert!(sftp.stat("/f").await.is_err());
        assert!(sftp.is_closed());
        drop(far);
    }
}

#[cfg(test)]
mod identity {
    use super::*;
    use crate::secret::Secret;
    use crate::session::ssh::{Env, HostKeyPolicy, connect};

    struct Quiet;
    impl crate::session::Prompter for Quiet {
        fn ask(&self, _: crate::session::Question) -> BoxFuture<'_, crate::session::Answer> {
            Box::pin(async { crate::session::Answer::Cancel })
        }
        fn log(&self, _: String) {}
    }

    /// An SSH server with an SFTP subsystem that serves nothing.
    #[derive(Default)]
    struct Server(Option<russh::Channel<russh::server::Msg>>);
    impl russh::server::Handler for Server {
        type Error = russh::Error;
        async fn auth_password(
            &mut self,
            _: &str,
            _: &str,
        ) -> std::result::Result<russh::server::Auth, Self::Error> {
            Ok(russh::server::Auth::Accept)
        }
        async fn channel_open_session(
            &mut self,
            channel: russh::Channel<russh::server::Msg>,
            reply: russh::server::ChannelOpenHandle,
            _: &mut russh::server::Session,
        ) -> std::result::Result<(), Self::Error> {
            self.0 = Some(channel);
            reply.accept().await;
            Ok(())
        }
        async fn subsystem_request(
            &mut self,
            id: russh::ChannelId,
            _: &str,
            session: &mut russh::server::Session,
        ) -> std::result::Result<(), Self::Error> {
            if let Some(channel) = self.0.take() {
                session.channel_success(id)?;
                russh_sftp::server::run(channel.into_stream(), Nothing).await;
            }
            Ok(())
        }
    }
    struct Nothing;
    impl russh_sftp::server::Handler for Nothing {
        type Error = StatusCode;
        fn unimplemented(&self) -> StatusCode {
            StatusCode::OpUnsupported
        }
    }

    /// A way in whose server has a new host key with each connection, as one that was replaced meanwhile.
    async fn changing_key() -> u16 {
        use russh::keys::ssh_key::private::Ed25519Keypair;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let mut seed = 100u8;
            while let Ok((socket, _)) = listener.accept().await {
                seed += 1;
                let config = Arc::new(russh::server::Config {
                    keys: vec![russh::keys::PrivateKey::from(Ed25519Keypair::from_seed(&[seed; 32]))],
                    ..Default::default()
                });
                tokio::spawn(async move {
                    if let Ok(session) = russh::server::run_stream(config, socket, Server::default()).await {
                        let _ = session.await;
                    }
                });
            }
        });
        port
    }

    /// One more way in to the server with the host key made from seed.
    async fn way_in(seed: u8) -> u16 {
        use russh::keys::ssh_key::private::Ed25519Keypair;
        let config = Arc::new(russh::server::Config {
            keys: vec![russh::keys::PrivateKey::from(Ed25519Keypair::from_seed(&[seed; 32]))],
            ..Default::default()
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                let config = config.clone();
                tokio::spawn(async move {
                    if let Ok(session) = russh::server::run_stream(config, socket, Server::default()).await {
                        let _ = session.await;
                    }
                });
            }
        });
        port
    }

    async fn files(port: u16, user: &str) -> Sftp {
        let target = Target {
            host: "127.0.0.1".into(),
            port,
            user: user.into(),
            password: Some(Secret::new("password")),
            host_keys: HostKeyPolicy::AcceptNew,
            ..Target::default()
        };
        let env = Env {
            dialer: Arc::new(crate::session::net::Tcp::default()),
            known: Arc::new(crate::session::MemoryKnownHosts::default()),
            prompter: Arc::new(Quiet),
            x11: Arc::new(crate::session::x11::ThisComputer),
        };
        let ssh = connect(&target, &env).await.unwrap();
        Sftp::open(&ssh, user).await.unwrap()
    }
    async fn identity(port: u16, user: &str) -> String {
        files(port, user).await.identity()
    }

    #[tokio::test]
    async fn two_ways_to_one_server_are_one_place() {
        let (one, two, other) = (way_in(1).await, way_in(1).await, way_in(2).await);
        let first = identity(one, "ana").await;
        assert_eq!(identity(two, "ana").await, first);
        // Another login may see other files, so it is not the same place by its key alone.
        assert_ne!(identity(two, "bo").await, first);
        assert_ne!(identity(other, "ana").await, first);
    }

    #[tokio::test]
    async fn a_replaced_host_key_leaves_the_way_to_the_server_the_same() {
        let port = changing_key().await;
        let (old, new) = (files(port, "ana").await, files(port, "ana").await);
        assert_ne!(old.identity(), new.identity());
        let shared = |a: &Sftp, b: &Sftp| {
            let all = |f: &Sftp| [vec![f.identity()], f.other_identities()].concat();
            all(a).iter().any(|x| all(b).contains(x))
        };
        assert!(shared(&old, &new));
        let elsewhere = files(way_in(1).await, "ana").await;
        assert!(!shared(&old, &elsewhere));
    }

    #[tokio::test]
    async fn another_login_shares_the_way_to_a_server_but_not_its_key() {
        let (one, two) = (way_in(1).await, way_in(1).await);
        let all = |f: &Sftp| [vec![f.identity()], f.other_identities()].concat();
        let shared = |a: &Sftp, b: &Sftp| all(a).iter().any(|x| all(b).contains(x));
        let ana = files(one, "ana").await;
        // The same way in: both may write one file, so one holds it against the other.
        assert!(shared(&ana, &files(one, "bo").await));
        // Another way to the same key may show another login other files, so it holds nothing of this one.
        assert!(!shared(&ana, &files(two, "bo").await));
        assert!(shared(&ana, &files(two, "ana").await));
    }

    /// Serves one file of twelve bytes under every name, and counts the handles on it that are open.
    struct OneFile(Arc<AtomicUsize>);
    impl russh_sftp::server::Handler for OneFile {
        type Error = StatusCode;
        fn unimplemented(&self) -> StatusCode {
            StatusCode::OpUnsupported
        }
        async fn open(
            &mut self,
            id: u32,
            _: russh_sftp::protocol::SftpString,
            _: OpenFlags,
            _: russh_sftp::protocol::FileAttributes,
        ) -> std::result::Result<russh_sftp::protocol::Handle, StatusCode> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(russh_sftp::protocol::Handle { id, handle: String::from("file").into() })
        }
        async fn read(
            &mut self,
            id: u32,
            _: russh_sftp::protocol::SftpHandle,
            offset: u64,
            len: u32,
        ) -> std::result::Result<russh_sftp::protocol::Data, StatusCode> {
            let all = b"twelve bytes";
            let from = usize::try_from(offset).unwrap_or(usize::MAX).min(all.len());
            let to = from.saturating_add(len as usize).min(all.len());
            match all.get(from..to) {
                Some(data) if !data.is_empty() => Ok(russh_sftp::protocol::Data { id, data: data.to_vec() }),
                _ => Err(StatusCode::Eof),
            }
        }
        async fn close(
            &mut self,
            id: u32,
            _: russh_sftp::protocol::SftpHandle,
        ) -> std::result::Result<russh_sftp::protocol::Status, StatusCode> {
            self.0.fetch_sub(1, Ordering::SeqCst);
            Ok(russh_sftp::protocol::Status {
                id,
                status_code: StatusCode::Ok,
                error_message: "Ok".into(),
                language_tag: "en-US".into(),
            })
        }
    }

    #[tokio::test]
    async fn a_reader_kept_for_the_next_piece_is_closed_when_reading_is_done() {
        let (near, far) = tokio::io::duplex(1 << 16);
        let open = Arc::new(AtomicUsize::new(0));
        russh_sftp::server::run(far, OneFile(open.clone())).await;
        let files = Sftp::over(Box::new(near), "web-01").await.unwrap();
        // All that was asked for came, so the file stays open on the server for the next piece.
        assert_eq!(files.read("/file", 0, 6).await.unwrap(), b"twelve");
        assert_eq!(open.load(Ordering::SeqCst), 1);
        files.done_reading("/file").await;
        assert_eq!(open.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn one_address_behind_two_jump_hosts_is_two_servers() {
        let at = |host: &str| Target { host: host.into(), port: 22, ..Target::default() };
        let behind = |jump: &str| Target { jump: vec![at(jump)], ..at("10.0.0.1") };
        assert_ne!(way_to(&behind("bastion-1")), way_to(&behind("bastion-2")));
        // What it is called, and who signs in, don't change which files they are.
        let other = Target { label: "a terminal".into(), user: "bob".into(), ..behind("Bastion-1") };
        assert_eq!(way_to(&other), way_to(&behind("bastion-1")));
        assert_eq!(way_to(&behind("[2001:db8::1]")), way_to(&behind("2001:DB8::1")));
        assert_ne!(way_to(&behind("[2001:db8::1]")), way_to(&behind("[2001:db8::2]")));
        assert_eq!(way_to(&behind("2001:0db8:0:0:0:0:0:1")), way_to(&behind("2001:db8::1")));
        assert_eq!(way_to(&Target { port: 0, ..at("web-01") }), way_to(&at("web-01")));
        let through = |host: &str, password: &str| Target {
            proxy: Some(Proxy::Socks5 {
                host: host.into(),
                port: 1080,
                user: None,
                password: Some(crate::secret::Secret::new(password)),
            }),
            ..at("10.0.0.1")
        };
        assert_ne!(way_to(&through("proxy-1", "a")), way_to(&through("proxy-2", "a")));
        assert_ne!(way_to(&through("proxy-1", "a")), way_to(&at("10.0.0.1")));
        assert_eq!(way_to(&through("proxy-1", "a")), way_to(&through("proxy-1", "b")));
        assert!(!way_to(&through("proxy-1", "s3cret")).contains("s3cret"));
    }
}
