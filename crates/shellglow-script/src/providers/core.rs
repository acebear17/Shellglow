// SPDX-License-Identifier: GPL-3.0-only
//! The real app: providers over `shellglow-core`. Sign-in, host keys, jump hosts, proxies and the vault stay
//! entirely inside core; a script only ever names a host.

use super::{
    BoxFuture, Channel, Connect, Environment, Inventory, PResult, RemoteFiles, ScriptOrigin, Sessions,
    Terminals, secret_asked,
};
use crate::error::{ScriptError, code, lock};
use crate::protocol::{CommandResult, FileEntry, GroupView, HostView, TerminalView};
use shellglow_core::engine::Core;
use shellglow_core::fs::{EntryKind, FileSystem};
use shellglow_core::live::State;
use shellglow_core::model::Protocol;
use shellglow_core::session::ssh::Ssh;
use shellglow_core::transfer::sftp::Sftp;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::task::JoinSet;
use zeroize::Zeroizing;

/// A core error, as scripts see it. Core's messages are written for people and hold no secrets.
pub fn from_core(e: shellglow_core::Error) -> ScriptError {
    use shellglow_core::Error as E;
    let c = match &e {
        E::NotFound(_) => code::NOT_FOUND,
        E::Connect(_) | E::Auth(_) | E::HostKey(_) | E::Protocol(_) | E::Io(_) => code::CONNECTION_FAILED,
        E::Denied(_) => code::PERMISSION_DENIED,
        E::Invalid(_) => code::INVALID_ARGUMENT,
        E::Unsupported(_) => code::UNSUPPORTED,
        E::Cancelled => code::CANCELLED,
        E::Vault(_) => code::VAULT_LOCKED,
        _ => code::INTERNAL,
    };
    // Cancellation inside core isn't the script's own cancellation; it is an ordinary failure here.
    let c = if c == code::CANCELLED { code::CONNECTION_FAILED } else { c };
    ScriptError::new(c, e.to_string())
}

/// An error about something on the server. A refusal there is the server's, not one of Shellglow's permissions.
fn from_server(e: shellglow_core::Error, refused: &str) -> ScriptError {
    match e {
        shellglow_core::Error::Denied(m) => ScriptError::new(refused, m),
        e => from_core(e),
    }
}

fn from_files(e: shellglow_core::Error) -> ScriptError {
    from_server(e, code::FILE_FAILED)
}

/// Providers over a running `Core`.
#[derive(Clone)]
pub struct CoreProviders {
    core: Arc<Core>,
}

impl CoreProviders {
    pub fn new(core: Arc<Core>) -> Self {
        Self { core }
    }

    /// All providers from core. Questions go to `interact` (the UI); transfers to the transfer engine when given.
    pub fn providers(
        &self,
        interact: Arc<dyn super::Interact>,
        transfers: Option<Arc<dyn super::FileTransfers>>,
    ) -> super::Providers {
        let me = Arc::new(self.clone());
        super::Providers {
            inventory: me.clone(),
            sessions: me.clone(),
            terminals: me.clone(),
            transfers,
            interact,
            environment: me,
        }
    }
}

impl Inventory for CoreProviders {
    fn hosts(&self) -> PResult<Vec<HostView>> {
        let groups = self.core.groups();
        let open: Vec<(Option<String>, State)> =
            self.core.sessions().iter().map(|s| (s.host.clone(), s.state())).collect();
        Ok(self
            .core
            .hosts()
            .into_iter()
            .map(|h| {
                let mut chain = shellglow_core::hosts::ancestors(h.group.as_deref(), &groups);
                chain.reverse();
                HostView {
                    connected: open
                        .iter()
                        .any(|(id, st)| id.as_deref() == Some(h.id.as_str()) && *st == State::Ready),
                    groups: chain.iter().map(|g| g.name.clone()).collect(),
                    group_ids: chain.iter().map(|g| g.id.clone()).collect(),
                    id: h.id,
                    name: h.label,
                    address: h.address,
                    protocol: h.protocol.id().to_string(),
                    tags: h.tags,
                    os: h.os,
                    favorite: h.favorite,
                }
            })
            .collect())
    }
    fn groups(&self) -> PResult<Vec<GroupView>> {
        let groups = self.core.groups();
        Ok(groups
            .iter()
            .map(|g| GroupView {
                id: g.id.clone(),
                name: g.name.clone(),
                path: shellglow_core::hosts::path(Some(&g.id), &groups),
                parent: g.parent.clone(),
            })
            .collect())
    }
}

struct CoreChannel {
    core: Arc<Core>,
    label: String,
    ssh: Ssh,
    /// Nobody else uses the connection, so it ends with the channel.
    own: bool,
    tidying: Tidying,
}

/// Work to finish before the connection goes: a file being put in place, or a half-written one being removed.
type Tidying = Arc<Mutex<JoinSet<()>>>;
/// How long closing waits for it.
const TIDY: Duration = Duration::from_secs(3);

impl Sessions for CoreProviders {
    fn connect<'a>(&'a self, host: &'a str, how: Connect) -> BoxFuture<'a, PResult<Arc<dyn Channel>>> {
        Box::pin(async move {
            let h = self
                .core
                .host(host)
                .ok_or_else(|| ScriptError::new(code::NOT_FOUND, "that host isn't saved"))?;
            if !matches!(h.protocol, Protocol::Ssh | Protocol::Sftp) {
                return Err(ScriptError::new(
                    code::UNSUPPORTED,
                    format!("scripts reach hosts over SSH; '{}' uses {}", h.label, h.protocol.id()),
                ));
            }
            self.core.allowed(Protocol::Ssh).map_err(from_core)?;
            let ready = if how.reuse { self.core.ssh_ready(host) } else { None };
            let own = ready.is_none();
            let ssh = match ready {
                Some(c) => c,
                None => tokio::time::timeout(how.timeout, self.core.ssh_own(host, how.attended))
                    .await
                    .map_err(|_| {
                        ScriptError::new(code::TIMEOUT, format!("{} took too long to answer", h.label))
                    })?
                    .map_err(from_core)?,
            };
            let tidying = Tidying::default();
            Ok(Arc::new(CoreChannel { core: self.core.clone(), label: h.label, ssh, own, tidying })
                as Arc<dyn Channel>)
        })
    }
}

impl Channel for CoreChannel {
    fn execute<'a>(
        &'a self,
        command: &'a str,
        timeout: Duration,
        limit: usize,
    ) -> BoxFuture<'a, PResult<CommandResult>> {
        Box::pin(async move {
            let started = Instant::now();
            // The time is kept here, with core's own a little behind: core reports a late command as a lost connection.
            let work = self.ssh.exec(command, None, limit, timeout.saturating_add(Duration::from_secs(5)));
            let o = match tokio::time::timeout(timeout, work).await {
                Err(_) => return Err(ScriptError::new(code::TIMEOUT, "the command took too long")),
                Ok(Err(e)) => return Err(from_server(e, code::COMMAND_FAILED)),
                Ok(Ok(o)) => o,
            };
            // What a server printed may hold a secret: the raw bytes are wiped once read.
            let (out, err) = (Zeroizing::new(o.stdout), Zeroizing::new(o.stderr));
            Ok(CommandResult {
                stdout: String::from_utf8_lossy(&out).into_owned(),
                stderr: String::from_utf8_lossy(&err).into_owned(),
                exit_code: o.code.map(i64::from),
                duration_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
                truncated: o.truncated,
            })
        })
    }
    fn is_open(&self) -> bool {
        !self.ssh.is_closed()
    }
    fn files(&self) -> BoxFuture<'_, PResult<Arc<dyn RemoteFiles>>> {
        Box::pin(async move {
            self.core.allowed(Protocol::Sftp).map_err(from_core)?;
            let fs = Sftp::open(&self.ssh, &self.label).await.map_err(from_core)?;
            Ok(Arc::new(CoreFiles { fs: Arc::new(fs), tidying: self.tidying.clone() })
                as Arc<dyn RemoteFiles>)
        })
    }
    fn close(&self) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            let mut rest = std::mem::take(&mut *lock(&self.tidying));
            let done = tokio::time::timeout(TIDY, async { while rest.join_next().await.is_some() {} }).await;
            if done.is_err() {
                rest.detach_all();
            }
            if self.own {
                self.ssh.close().await;
            }
        })
    }
}

struct CoreFiles {
    fs: Arc<Sftp>,
    tidying: Tidying,
}

/// A file being written under a name of its own. Dropped before it is put in place, it is removed.
struct Staged {
    fs: Arc<Sftp>,
    tidying: Tidying,
    place: Option<String>,
}

impl Drop for Staged {
    fn drop(&mut self) {
        let Some(place) = self.place.take() else { return };
        let Ok(rt) = tokio::runtime::Handle::try_current() else { return };
        let fs = self.fs.clone();
        let remove = async move {
            // Not finished, what was sent waits beside that name; finished, it has the name.
            let _ = fs.discard_unfinished(&place).await;
            let _ = fs.remove(&place, false).await;
        };
        lock(&self.tidying).spawn_on(remove, &rt);
    }
}

fn view(path: &str, e: shellglow_core::fs::Entry) -> FileEntry {
    FileEntry {
        kind: match e.kind {
            EntryKind::File => "file",
            EntryKind::Folder => "folder",
            EntryKind::Link => "link",
        }
        .into(),
        path: path.to_string(),
        name: e.name,
        size: e.size,
        modified: e.modified,
        mode: e.mode,
    }
}

impl RemoteFiles for CoreFiles {
    fn list<'a>(&'a self, path: &'a str) -> BoxFuture<'a, PResult<Vec<FileEntry>>> {
        Box::pin(async move {
            let all = self.fs.list(path).await.map_err(from_files)?;
            Ok(all
                .into_iter()
                .map(|e| {
                    let p = shellglow_core::fs::join(path, &e.name);
                    view(&p, e)
                })
                .collect())
        })
    }
    fn stat<'a>(&'a self, path: &'a str) -> BoxFuture<'a, PResult<FileEntry>> {
        Box::pin(async move { self.fs.stat(path).await.map(|e| view(path, e)).map_err(from_files) })
    }
    fn read<'a>(&'a self, path: &'a str, max: usize) -> BoxFuture<'a, PResult<Vec<u8>>> {
        Box::pin(async move {
            let mut out = Vec::new();
            while out.len() < max {
                let part = self
                    .fs
                    .read(path, out.len() as u64, (max - out.len()).min(256 * 1024))
                    .await
                    .map_err(from_files)?;
                if part.is_empty() {
                    break;
                }
                out.extend_from_slice(&part);
            }
            Ok(out)
        })
    }
    fn write<'a>(&'a self, path: &'a str, data: &'a [u8], overwrite: bool) -> BoxFuture<'a, PResult<()>> {
        Box::pin(async move {
            let exists = || ScriptError::new(code::FILE_EXISTS, format!("{path} exists already"));
            let there = match self.fs.stat(path).await {
                Ok(e) if e.kind == EntryKind::Folder => {
                    return Err(ScriptError::new(code::FILE_FAILED, format!("{path} is a folder")));
                }
                Ok(_) if !overwrite => return Err(exists()),
                Ok(_) => true,
                Err(shellglow_core::Error::NotFound(_)) => false,
                Err(e) => return Err(from_files(e)),
            };
            // What a link points to is replaced, not the link.
            let dest = if there { self.fs.real_path(path).await.map_err(from_files)? } else { path.into() };
            // Written whole under a name nobody else uses, then put in place in one step. Two writers never
            // mix, and one that fails or is stopped halfway leaves what was there.
            let id =
                crate::registry::random_id().map_err(|e| ScriptError::new(code::INTERNAL, e.to_string()))?;
            let name = shellglow_core::transfer::local::partial_name(&id);
            let place = shellglow_core::fs::join(&shellglow_core::fs::parent(&dest), &name);
            let mut staged =
                Staged { fs: self.fs.clone(), tidying: self.tidying.clone(), place: Some(place.clone()) };
            let mut off = 0usize;
            for chunk in data.chunks(256 * 1024) {
                self.fs.write(&place, off as u64, chunk).await.map_err(from_files)?;
                off += chunk.len();
            }
            if data.is_empty() {
                self.fs.write(&place, 0, &[]).await.map_err(from_files)?;
            }
            // One that replaces another gets that one's permissions as it takes its place.
            if there {
                self.fs.finish(&place).await.map_err(from_files)?;
            } else {
                self.fs.finish_new(&place, None).await.map_err(from_files)?;
            }
            // Once begun, this goes on to the end, even if the script is cancelled.
            staged.place = None;
            let (fs, (tx, rx)) = (self.fs.clone(), tokio::sync::oneshot::channel());
            let commit = async move {
                // SFTP's plain rename never replaces: the server refuses a name that was taken meanwhile.
                let done = match overwrite {
                    true => fs.put_in_place(&place, &dest).await,
                    false => fs.rename(&place, &dest).await,
                };
                let taken = done.is_err() && !overwrite && fs.stat(&dest).await.is_ok();
                if done.is_err() {
                    let _ = fs.remove(&place, false).await;
                }
                let _ = tx.send((done, taken));
            };
            lock(&self.tidying).spawn(commit);
            match rx.await {
                Ok((Ok(()), _)) => Ok(()),
                Ok((Err(_), true)) => Err(exists()),
                Ok((Err(e), false)) => Err(from_files(e)),
                Err(_) => Err(ScriptError::new(code::FILE_FAILED, "the connection is ending")),
            }
        })
    }
    fn mkdir<'a>(&'a self, path: &'a str) -> BoxFuture<'a, PResult<()>> {
        Box::pin(async move { self.fs.mkdir(path).await.map_err(from_files) })
    }
    fn rename<'a>(&'a self, from: &'a str, to: &'a str) -> BoxFuture<'a, PResult<()>> {
        Box::pin(async move { self.fs.rename(from, to).await.map_err(from_files) })
    }
}

impl Terminals for CoreProviders {
    fn list(&self) -> PResult<Vec<TerminalView>> {
        Ok(self
            .core
            .sessions()
            .iter()
            .map(|s| TerminalView {
                id: s.id.clone(),
                title: s.title(),
                host: s.host.clone(),
                protocol: s.protocol.id().into(),
            })
            .collect())
    }
    fn read(&self, id: &str, lines: usize) -> PResult<String> {
        let s = self
            .core
            .session(id)
            .ok_or_else(|| ScriptError::new(code::NOT_FOUND, "that terminal isn't open"))?;
        // Lines the terminal wrapped are joined again, so a secret can't hide by being split in two.
        s.tail_unless_secret(lines).ok_or_else(secret_asked)
    }
    fn send(&self, id: &str, text: &str) -> PResult<()> {
        let s = self
            .core
            .session(id)
            .ok_or_else(|| ScriptError::new(code::NOT_FOUND, "that terminal isn't open"))?;
        match s.send_unless_secret(text.as_bytes()) {
            Some(true) => Ok(()),
            // Kept back like anything else typed there while an AI program holds the terminal.
            Some(false) if s.held().is_some() => {
                Err(ScriptError::new(code::PERMISSION_DENIED, "an AI program is using that terminal"))
            }
            Some(false) => Err(ScriptError::new(code::CONNECTION_FAILED, "the terminal isn't connected")),
            None => Err(secret_asked()),
        }
    }
    fn controlled(&self, _id: &str, _by: Option<&ScriptOrigin>) {
        // The UI shows this from the engine's TerminalControl events (see docs/scripting/integration.md).
    }
}

impl Environment for CoreProviders {
    fn vault_locked(&self) -> bool {
        self.core.secrets.is_locked()
    }
}
