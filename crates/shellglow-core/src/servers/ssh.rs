// SPDX-License-Identifier: GPL-3.0-only
//! SSH server: password sign-in, SFTP inside the root folder, and a shell when one was injected.
//! The host key is made fresh at every start and never stored. Forwarding is always refused.

use super::root::combine;
use super::{Ctx, LOGIN_DELAY, ShellIo, ShellRequest};
use crate::{Error, Result};
use russh::keys::ssh_key::private::Ed25519Keypair;
use russh::keys::{HashAlg, PrivateKey};
use russh::server::{Auth, ChannelOpenHandle, Config, Msg, Session};
use russh::{Channel, ChannelId, ChannelMsg, ChannelReadHalf, ChannelWriteHalf, MethodKind, MethodSet, Pty};
use russh_sftp::protocol::{
    Attrs, Data, File as SftpFile, FileAttributes, Handle, Name, OpenFlags, SftpHandle, SftpString, Status,
    StatusCode,
};
use std::collections::{HashMap, HashSet};
use std::io::ErrorKind;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::task::{Context, Poll};
use std::time::{Duration, SystemTime};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncSeekExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::net::TcpStream;

const SIGN_IN_TIME: Duration = Duration::from_secs(60);
const MAX_CHANNELS: usize = 16;
const MAX_HANDLES: usize = 256;
const MAX_READ: usize = 256 * 1024;
/// How much of a client's requests are kept while it has yet to make room for an answer.
const MAX_AHEAD: usize = 16 * 1024 * 1024;

/// The server's identity for this run.
#[derive(Clone)]
pub(super) struct Host {
    config: Arc<Config>,
    fingerprint: String,
}

impl Host {
    pub fn new() -> Result<Self> {
        let mut seed = zeroize::Zeroizing::new([0u8; 32]);
        getrandom::fill(seed.as_mut()).map_err(|e| Error::Io(std::io::Error::other(e.to_string())))?;
        let key = PrivateKey::from(Ed25519Keypair::from_seed(&seed));
        let fingerprint = key.public_key().fingerprint(HashAlg::Sha256).to_string();
        let config = Config {
            methods: MethodSet::from([MethodKind::Password].as_slice()),
            auth_rejection_time: LOGIN_DELAY,
            auth_rejection_time_initial: Some(Duration::ZERO),
            max_auth_attempts: 6,
            keys: vec![key],
            nodelay: true,
            ..Config::default()
        };
        Ok(Self { config: Arc::new(config), fingerprint })
    }

    pub fn fingerprint(&self) -> String {
        self.fingerprint.clone()
    }
}

pub(super) async fn client(host: Host, stream: TcpStream, peer: SocketAddr, ctx: Ctx) -> Result<()> {
    let signed_in = Arc::new(AtomicBool::new(false));
    let handler = Client {
        ctx,
        peer,
        signed_in: signed_in.clone(),
        channels: HashMap::new(),
        open: HashSet::new(),
        handles: Budget::default(),
    };
    // The SSH session runs in tasks of its own. Feeding it through this pipe, owned by our task,
    // makes sure it ends when our task does.
    let (near, far) = tokio::io::duplex(128 * 1024);
    let late = async {
        tokio::time::sleep(SIGN_IN_TIME).await;
        if signed_in.load(Ordering::SeqCst) {
            std::future::pending::<()>().await;
        }
    };
    let session = async {
        let session = russh::server::run_stream(host.config.clone(), far, handler).await?;
        session.await
    };
    let carry = async {
        let (mut tcp_read, mut tcp_write) = stream.into_split();
        let (mut near_read, mut near_write) = tokio::io::split(near);
        let incoming = async {
            let copied = tokio::io::copy(&mut tcp_read, &mut near_write).await;
            near_write.shutdown().await?;
            copied
        };
        let outgoing = tokio::io::copy(&mut near_read, &mut tcp_write);
        // Once nothing more can be sent the connection is over.
        tokio::pin!(incoming, outgoing);
        tokio::select! {
            sent = &mut outgoing => sent.map(drop),
            received = &mut incoming => match received {
                Ok(_) => outgoing.await.map(drop),
                Err(e) => Err(e),
            },
        }
    };
    tokio::pin!(carry);
    tokio::select! {
        () = late => Err(Error::Connect("took too long to sign in".into())),
        _ = &mut carry => Ok(()),
        ended = session => {
            // Let what the session sent last, such as an exit status, reach the client.
            let _ = tokio::time::timeout(Duration::from_secs(2), carry).await;
            match ended {
                Ok(()) | Err(russh::Error::Disconnect | russh::Error::HUP | russh::Error::IO(_)) => Ok(()),
                Err(e) => Err(e.into()),
            }
        }
    }
}

struct Client {
    ctx: Ctx,
    peer: SocketAddr,
    signed_in: Arc<AtomicBool>,
    /// Channels nothing runs on yet.
    channels: HashMap<ChannelId, Waiting>,
    /// Every channel that is open, whatever runs on it.
    open: HashSet<ChannelId>,
    /// Files and folders its SFTP sessions have open, all together.
    handles: Budget,
}

/// How many files and folders one connection may have open, across every SFTP session it starts.
#[derive(Clone, Default)]
struct Budget(Arc<AtomicUsize>);

impl Budget {
    fn take(&self) -> bool {
        self.0.try_update(Ordering::SeqCst, Ordering::SeqCst, |n| (n < MAX_HANDLES).then_some(n + 1)).is_ok()
    }
    fn give_back(&self, n: usize) {
        let _ = self.0.try_update(Ordering::SeqCst, Ordering::SeqCst, |m| Some(m.saturating_sub(n)));
    }
}

struct Waiting {
    channel: Channel<Msg>,
    terminal: Option<(u16, u16)>,
    term: String,
}

fn cells(n: u32) -> u16 {
    u16::try_from(n).unwrap_or(u16::MAX)
}

impl Client {
    /// Start the shell, or a command, on a channel.
    async fn run(&mut self, id: ChannelId, command: Option<String>, session: &mut Session) -> Ssh<()> {
        let (Some(shell), Some(waiting)) = (self.ctx.config.shell.clone(), self.channels.remove(&id)) else {
            self.ctx.client(self.peer, "asked for a shell, which is turned off");
            session.channel_failure(id)?;
            return session.close(id);
        };
        self.ctx
            .client(self.peer, command.as_deref().map_or("opened a shell".into(), |c| format!("ran {c}")));
        let request = ShellRequest {
            command,
            terminal: waiting.terminal,
            term: waiting.term,
            folder: self.ctx.root.path().to_path_buf(),
        };
        match super::shell::start(shell, request).await {
            Ok(io) => {
                session.channel_success(id)?;
                let (read, write) = waiting.channel.split();
                tokio::spawn(bridge(read, write, io));
                Ok(())
            }
            Err(e) => {
                self.ctx.emit(super::ServerEvent::Error(format!("could not start the shell: {e}")));
                session.channel_failure(id)?;
                session.close(id)
            }
        }
    }
}

/// Connect a channel to a shell until either ends.
async fn bridge(mut read: ChannelReadHalf, write: ChannelWriteHalf<Msg>, io: ShellIo) {
    let ShellIo { input, mut output, resize, exit, keep } = io;
    let incoming = async {
        let mut input = Some(input);
        while let Some(message) = read.wait().await {
            match message {
                ChannelMsg::Data { data } => {
                    if let Some(open) = &input
                        && open.send(data.to_vec()).await.is_err()
                    {
                        input = None;
                    }
                }
                ChannelMsg::Eof => input = None,
                ChannelMsg::WindowChange { col_width, row_height, .. } => {
                    resize(cells(col_width), cells(row_height));
                }
                ChannelMsg::Close => break,
                _ => {}
            }
        }
    };
    let outgoing = async {
        while let Some(data) = output.recv().await {
            if write.data_bytes(data).await.is_err() {
                return;
            }
        }
        // Errors below mean the client is gone already.
        let _ = write.exit_status(exit.await.unwrap_or(1)).await;
        let _ = write.eof().await;
        let _ = write.close().await;
    };
    tokio::select! {
        () = incoming => {}
        () = outgoing => {}
    }
    drop(keep);
}

impl russh::server::Handler for Client {
    type Error = russh::Error;

    async fn auth_password(&mut self, user: &str, password: &str) -> Ssh<Auth> {
        // Starting without a password is refused, so this can't be an open door.
        if self.ctx.config.password.is_some() && self.ctx.login_ok(self.peer, user, password) {
            self.signed_in.store(true, Ordering::SeqCst);
            self.ctx.client(self.peer, format!("signed in as {user}"));
            return Ok(Auth::Accept);
        }
        self.ctx.client(self.peer, "wrong user name or password");
        // Like other servers, let the person try again (up to max_auth_attempts).
        let again = MethodSet::from([MethodKind::Password].as_slice());
        Ok(Auth::Reject { proceed_with_methods: Some(again), partial_success: false })
    }

    async fn channel_open_session(
        &mut self,
        channel: Channel<Msg>,
        reply: ChannelOpenHandle,
        _session: &mut Session,
    ) -> Ssh<()> {
        if self.open.len() < MAX_CHANNELS {
            let waiting = Waiting { terminal: None, term: "xterm-256color".into(), channel };
            self.open.insert(waiting.channel.id());
            self.channels.insert(waiting.channel.id(), waiting);
            reply.accept().await;
        }
        // Otherwise the dropped reply turns it down.
        Ok(())
    }

    async fn channel_close(&mut self, id: ChannelId, _session: &mut Session) -> Ssh<()> {
        self.channels.remove(&id);
        self.open.remove(&id);
        Ok(())
    }

    async fn pty_request(
        &mut self,
        id: ChannelId,
        term: &str,
        columns: u32,
        rows: u32,
        _pixel_width: u32,
        _pixel_height: u32,
        _modes: &[(Pty, u32)],
        session: &mut Session,
    ) -> Ssh<()> {
        match self.channels.get_mut(&id) {
            Some(waiting) if self.ctx.config.shell.is_some() => {
                waiting.terminal = Some((cells(columns), cells(rows)));
                if !term.is_empty() && term.chars().all(|c| c.is_ascii_graphic()) {
                    waiting.term = term.to_string();
                }
                session.channel_success(id)
            }
            _ => session.channel_failure(id),
        }
    }

    async fn env_request(
        &mut self,
        id: ChannelId,
        _name: &str,
        _value: &str,
        session: &mut Session,
    ) -> Ssh<()> {
        session.channel_failure(id)
    }

    async fn shell_request(&mut self, id: ChannelId, session: &mut Session) -> Ssh<()> {
        self.run(id, None, session).await
    }

    async fn exec_request(&mut self, id: ChannelId, command: &[u8], session: &mut Session) -> Ssh<()> {
        self.run(id, Some(String::from_utf8_lossy(command).into_owned()), session).await
    }

    async fn subsystem_request(&mut self, id: ChannelId, name: &str, session: &mut Session) -> Ssh<()> {
        if name != "sftp" {
            return session.channel_failure(id);
        }
        let Some(waiting) = self.channels.remove(&id) else {
            return session.channel_failure(id);
        };
        self.ctx.client(self.peer, "opened SFTP");
        session.channel_success(id)?;
        let files = Files {
            ctx: self.ctx.clone(),
            peer: self.peer,
            open: HashMap::new(),
            next: 0,
            budget: self.handles.clone(),
        };
        russh_sftp::server::run(ReadAhead::new(waiting.channel.into_stream()), files).await;
        Ok(())
    }
}

/// A stream that goes on taking in what arrives while something waits to be sent.
///
/// The SFTP loop answers one request before it reads the next. The SSH session hands over what arrives through a
/// queue, and waits when it is full: it then never gets to the client's word that there is room for the answer,
/// and both sides wait for good. Past [`MAX_AHEAD`] this stops taking in, so only a client asking for more than
/// that at once, which harms only itself, is left waiting.
struct ReadAhead<S> {
    inner: S,
    /// What has arrived and hasn't been read, from `at` on.
    ahead: Vec<u8>,
    at: usize,
}

impl<S: AsyncRead + Unpin> ReadAhead<S> {
    fn new(inner: S) -> Self {
        Self { inner, ahead: Vec::new(), at: 0 }
    }

    /// Takes in everything that is there now, and has the task woken when more arrives. An end or an error is
    /// left for the next read or write to find.
    fn take_in(&mut self, cx: &mut Context<'_>) {
        let mut piece = [0u8; 4096];
        while self.ahead.len() - self.at < MAX_AHEAD {
            let mut buf = ReadBuf::new(&mut piece);
            match Pin::new(&mut self.inner).poll_read(cx, &mut buf) {
                Poll::Ready(Ok(())) if !buf.filled().is_empty() => self.ahead.extend_from_slice(buf.filled()),
                _ => break,
            }
        }
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for ReadAhead<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let this = &mut *self;
        let Some(waiting) = this.ahead.get(this.at..).filter(|w| !w.is_empty()) else {
            return Pin::new(&mut this.inner).poll_read(cx, buf);
        };
        let n = waiting.len().min(buf.remaining());
        buf.put_slice(waiting.get(..n).unwrap_or_default());
        this.at += n;
        if this.at == this.ahead.len() {
            this.ahead = Vec::new();
            this.at = 0;
        } else if this.at > MAX_READ && this.at * 2 > this.ahead.len() {
            // What was read is let go now and then, for a client that always stays ahead.
            this.ahead.drain(..this.at);
            this.at = 0;
        }
        Poll::Ready(Ok(()))
    }
}

impl<S: AsyncRead + AsyncWrite + Unpin> AsyncWrite for ReadAhead<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        let sent = Pin::new(&mut self.inner).poll_write(cx, data);
        if sent.is_pending() {
            self.take_in(cx);
        }
        sent
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

/// One SFTP session.
struct Files {
    ctx: Ctx,
    peer: SocketAddr,
    open: HashMap<Vec<u8>, Open>,
    next: u64,
    /// Shared with the connection's other sessions.
    budget: Budget,
}

impl Drop for Files {
    fn drop(&mut self) {
        self.budget.give_back(self.open.len());
    }
}

/// How many names a folder's listing gives at a time.
const PAGE: usize = 100;

enum Open {
    File {
        file: tokio::fs::File,
        append: bool,
    },
    /// Read a page at a time, as the client asks for it.
    Folder(Box<super::root::Listing>),
}

type Ssh<T> = std::result::Result<T, russh::Error>;
type Answer<T> = std::result::Result<T, StatusCode>;

fn status(e: Error) -> StatusCode {
    match e {
        Error::NotFound(_) => StatusCode::NoSuchFile,
        Error::Denied(_) => StatusCode::PermissionDenied,
        Error::Io(e) => io_status(e),
        Error::Unsupported(_) => StatusCode::OpUnsupported,
        _ => StatusCode::Failure,
    }
}

fn io_status(e: std::io::Error) -> StatusCode {
    match e.kind() {
        ErrorKind::NotFound => StatusCode::NoSuchFile,
        ErrorKind::PermissionDenied => StatusCode::PermissionDenied,
        _ => StatusCode::Failure,
    }
}

fn ok(id: u32) -> Answer<Status> {
    Ok(Status { id, status_code: StatusCode::Ok, error_message: "Ok".into(), language_tag: "en-US".into() })
}

fn clean(path: &str) -> Answer<String> {
    combine("/", path).map_err(status)
}

impl Files {
    fn writable(&self) -> Answer<()> {
        self.ctx.writable().map_err(status)
    }

    fn keep(&mut self, id: u32, open: Open) -> Answer<Handle> {
        if !self.budget.take() {
            return Err(StatusCode::Failure);
        }
        self.next += 1;
        let handle = self.next.to_string();
        self.open.insert(handle.clone().into_bytes(), open);
        Ok(Handle { id, handle: handle.into() })
    }

    fn file(&mut self, handle: &SftpHandle) -> Answer<(&mut tokio::fs::File, bool)> {
        match self.open.get_mut(handle.as_bytes()) {
            Some(Open::File { file, append }) => Ok((file, *append)),
            _ => Err(StatusCode::Failure),
        }
    }

    fn report(&self, what: &str, path: &str) {
        self.ctx.client(self.peer, format!("{what} {path}"));
    }

    async fn attributes(&self, path: &str) -> Answer<FileAttributes> {
        let meta = self.ctx.root.metadata(&clean(path)?).await.map_err(status)?;
        Ok(FileAttributes::from(&meta))
    }
}

/// Apply the attributes that mean something here; ownership is left alone.
async fn apply(file: tokio::fs::File, attrs: &FileAttributes) -> Answer<tokio::fs::File> {
    if let Some(size) = attrs.size {
        if !super::root::fits(size, 0) {
            return Err(StatusCode::Failure);
        }
        file.set_len(size).await.map_err(io_status)?;
    }
    if let Some(mode) = attrs.permissions {
        set_mode(&file, mode).await?;
    }
    let Some(mtime) = attrs.mtime else { return Ok(file) };
    let time = |seconds: u32| SystemTime::UNIX_EPOCH + Duration::from_secs(seconds.into());
    let mut times = std::fs::FileTimes::new().set_modified(time(mtime));
    if let Some(atime) = attrs.atime {
        times = times.set_accessed(time(atime));
    }
    let file = file.into_std().await;
    let (file, outcome) = tokio::task::spawn_blocking(move || {
        let outcome = file.set_times(times);
        (file, outcome)
    })
    .await
    .map_err(|_| StatusCode::Failure)?;
    outcome.map_err(io_status)?;
    Ok(tokio::fs::File::from_std(file))
}

#[cfg(unix)]
async fn set_mode(file: &tokio::fs::File, mode: u32) -> Answer<()> {
    use std::os::unix::fs::PermissionsExt;
    // No set-user-id and friends from a client.
    let permissions = std::fs::Permissions::from_mode(mode & 0o777);
    file.set_permissions(permissions).await.map_err(io_status)
}

#[cfg(not(unix))]
async fn set_mode(_file: &tokio::fs::File, _mode: u32) -> Answer<()> {
    Ok(())
}

impl russh_sftp::server::Handler for Files {
    type Error = StatusCode;

    fn unimplemented(&self) -> StatusCode {
        StatusCode::OpUnsupported
    }

    async fn open(
        &mut self,
        id: u32,
        filename: SftpString,
        flags: OpenFlags,
        attrs: FileAttributes,
    ) -> Answer<Handle> {
        let path = clean(&filename)?;
        let changes = OpenFlags::WRITE | OpenFlags::APPEND | OpenFlags::CREATE | OpenFlags::TRUNCATE;
        let write = flags.intersects(changes);
        let append = flags.contains(OpenFlags::APPEND);
        let mut options = tokio::fs::OpenOptions::new();
        options.read(flags.contains(OpenFlags::READ));
        let full = match write {
            false => self.ctx.root.file(&path).await.map_err(status)?.0,
            true => {
                self.writable()?;
                let create = flags.contains(OpenFlags::CREATE);
                options
                    .write(true)
                    .create(create)
                    .create_new(create && flags.contains(OpenFlags::EXCLUDE))
                    .truncate(flags.contains(OpenFlags::TRUNCATE));
                self.ctx.root.target(&path).await.map_err(status)?
            }
        };
        #[cfg(unix)]
        if let Some(mode) = attrs.permissions {
            options.mode(mode & 0o777);
        }
        #[cfg(not(unix))]
        drop(attrs);
        let file = options.open(full).await.map_err(io_status)?;
        self.report(if write { "write" } else { "read" }, &path);
        self.keep(id, Open::File { file, append })
    }

    async fn close(&mut self, id: u32, handle: SftpHandle) -> Answer<Status> {
        let open = self.open.remove(handle.as_bytes()).ok_or(StatusCode::Failure)?;
        self.budget.give_back(1);
        if let Open::File { mut file, .. } = open {
            file.flush().await.map_err(io_status)?;
        }
        ok(id)
    }

    async fn read(&mut self, id: u32, handle: SftpHandle, offset: u64, len: u32) -> Answer<Data> {
        let (file, _) = self.file(&handle)?;
        file.seek(std::io::SeekFrom::Start(offset)).await.map_err(io_status)?;
        let limit = usize::try_from(len).unwrap_or(MAX_READ).min(MAX_READ);
        let mut data = Vec::new();
        file.take(limit as u64).read_to_end(&mut data).await.map_err(io_status)?;
        match data.is_empty() && limit > 0 {
            true => Err(StatusCode::Eof),
            false => Ok(Data { id, data }),
        }
    }

    async fn write(&mut self, id: u32, handle: SftpHandle, offset: u64, data: Vec<u8>) -> Answer<Status> {
        let (file, append) = self.file(&handle)?;
        let to = if append { std::io::SeekFrom::End(0) } else { std::io::SeekFrom::Start(offset) };
        let at = file.seek(to).await.map_err(io_status)?;
        // One file may only grow so large, whichever way it is written.
        if !super::root::fits(at, data.len() as u64) {
            return Err(StatusCode::Failure);
        }
        file.write_all(&data).await.map_err(io_status)?;
        file.flush().await.map_err(io_status)?;
        ok(id)
    }

    async fn stat(&mut self, id: u32, path: SftpString) -> Answer<Attrs> {
        Ok(Attrs { id, attrs: self.attributes(&path).await? })
    }

    async fn lstat(&mut self, id: u32, path: SftpString) -> Answer<Attrs> {
        // Links are shown as what they lead to, like in listings.
        Ok(Attrs { id, attrs: self.attributes(&path).await? })
    }

    async fn fstat(&mut self, id: u32, handle: SftpHandle) -> Answer<Attrs> {
        let (file, _) = self.file(&handle)?;
        let meta = file.metadata().await.map_err(io_status)?;
        Ok(Attrs { id, attrs: FileAttributes::from(&meta) })
    }

    async fn setstat(&mut self, id: u32, path: SftpString, attrs: FileAttributes) -> Answer<Status> {
        self.writable()?;
        let path = clean(&path)?;
        // Clients like to set a folder's time or mode after creating it; that isn't kept here.
        if self.ctx.root.metadata(&path).await.map_err(status)?.is_dir() {
            return ok(id);
        }
        let (full, _) = self.ctx.root.file(&path).await.map_err(status)?;
        let file = tokio::fs::OpenOptions::new().write(true).open(full).await.map_err(io_status)?;
        apply(file, &attrs).await?;
        ok(id)
    }

    async fn fsetstat(&mut self, id: u32, handle: SftpHandle, attrs: FileAttributes) -> Answer<Status> {
        self.writable()?;
        match self.open.remove(handle.as_bytes()) {
            Some(Open::File { file, append }) => {
                let copy = file.try_clone().await.map_err(io_status);
                self.open.insert(handle.into_bytes(), Open::File { file, append });
                apply(copy?, &attrs).await?;
                ok(id)
            }
            Some(other) => {
                self.open.insert(handle.into_bytes(), other);
                ok(id)
            }
            None => Err(StatusCode::Failure),
        }
    }

    async fn opendir(&mut self, id: u32, path: SftpString) -> Answer<Handle> {
        let path = clean(&path)?;
        // Opened now, so a missing folder says so here; read only as the client asks.
        let listing = self.ctx.root.listing(&path).await.map_err(status)?;
        self.report("list", &path);
        self.keep(id, Open::Folder(Box::new(listing)))
    }

    async fn readdir(&mut self, id: u32, handle: SftpHandle) -> Answer<Name> {
        let Some(Open::Folder(listing)) = self.open.get_mut(handle.as_bytes()) else {
            return Err(StatusCode::Failure);
        };
        let page = listing.next(PAGE).await.map_err(status)?;
        if page.is_empty() {
            return Err(StatusCode::Eof);
        }
        let files =
            page.iter().map(|item| SftpFile::new(&item.name, FileAttributes::from(&item.meta))).collect();
        Ok(Name { id, files })
    }

    async fn remove(&mut self, id: u32, filename: SftpString) -> Answer<Status> {
        self.writable()?;
        let path = clean(&filename)?;
        let entry = self.ctx.root.entry(&path).await.map_err(status)?;
        tokio::fs::remove_file(entry).await.map_err(io_status)?;
        self.report("remove", &path);
        ok(id)
    }

    async fn mkdir(&mut self, id: u32, path: SftpString, _attrs: FileAttributes) -> Answer<Status> {
        self.writable()?;
        let path = clean(&path)?;
        let entry = self.ctx.root.entry(&path).await.map_err(status)?;
        tokio::fs::create_dir(entry).await.map_err(io_status)?;
        self.report("create folder", &path);
        ok(id)
    }

    async fn rmdir(&mut self, id: u32, path: SftpString) -> Answer<Status> {
        self.writable()?;
        let path = clean(&path)?;
        let entry = self.ctx.root.entry(&path).await.map_err(status)?;
        tokio::fs::remove_dir(entry).await.map_err(io_status)?;
        self.report("remove folder", &path);
        ok(id)
    }

    async fn realpath(&mut self, id: u32, path: SftpString) -> Answer<Name> {
        let path = clean(&path)?;
        Ok(Name { id, files: vec![SftpFile::dummy(&path)] })
    }

    async fn rename(&mut self, id: u32, oldpath: SftpString, newpath: SftpString) -> Answer<Status> {
        self.writable()?;
        let (from, to) = (clean(&oldpath)?, clean(&newpath)?);
        let from_entry = self.ctx.root.entry(&from).await.map_err(status)?;
        let to_entry = self.ctx.root.entry(&to).await.map_err(status)?;
        // SFTP version 3 never replaces a file by renaming.
        if tokio::fs::symlink_metadata(&to_entry).await.is_ok() {
            return Err(StatusCode::Failure);
        }
        tokio::fs::rename(from_entry, to_entry).await.map_err(io_status)?;
        self.report("rename", &format!("{from} to {to}"));
        ok(id)
    }
}
