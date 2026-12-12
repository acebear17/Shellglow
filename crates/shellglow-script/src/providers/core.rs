// SPDX-License-Identifier: GPL-3.0-only
//! The real app: providers over `shellglow-core`. Sign-in, host keys, jump hosts, proxies and the vault stay
//! entirely inside core; a script only ever names a host.

use super::{
    BoxFuture, Channel, Environment, Inventory, PResult, RemoteFiles, ScriptOrigin, Sessions, Terminals,
};
use crate::error::{ScriptError, code};
use crate::protocol::{CommandResult, FileEntry, GroupView, HostView, TerminalView};
use shellglow_core::engine::Core;
use shellglow_core::fs::{EntryKind, FileSystem};
use shellglow_core::live::State;
use shellglow_core::model::Protocol;
use shellglow_core::session::ssh::Ssh;
use std::sync::Arc;
use std::time::{Duration, Instant};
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
    host: String,
    ssh: Ssh,
}

impl Sessions for CoreProviders {
    fn connect<'a>(
        &'a self,
        host: &'a str,
        reuse: bool,
        timeout: Duration,
    ) -> BoxFuture<'a, PResult<Arc<dyn Channel>>> {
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
            let work =
                async { if reuse { self.core.ssh(host).await } else { self.core.ssh_apart(host).await } };
            let ssh = tokio::time::timeout(timeout, work)
                .await
                .map_err(|_| ScriptError::new(code::TIMEOUT, format!("{} took too long to answer", h.label)))?
                .map_err(from_core)?;
            Ok(Arc::new(CoreChannel { core: self.core.clone(), host: host.to_string(), ssh })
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
            let fs = self.core.files(&self.host).await.map_err(from_core)?;
            Ok(Arc::new(CoreFiles(fs)) as Arc<dyn RemoteFiles>)
        })
    }
    fn close(&self) -> BoxFuture<'_, ()> {
        // Core shares connections between users of a host; dropping our handle lets go of our part only.
        Box::pin(async {})
    }
}

struct CoreFiles(Arc<dyn FileSystem>);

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
            let all = self.0.list(path).await.map_err(from_files)?;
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
        Box::pin(async move { self.0.stat(path).await.map(|e| view(path, e)).map_err(from_files) })
    }
    fn read<'a>(&'a self, path: &'a str, max: usize) -> BoxFuture<'a, PResult<Vec<u8>>> {
        Box::pin(async move {
            let mut out = Vec::new();
            while out.len() < max {
                let part = self
                    .0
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
    fn write<'a>(&'a self, path: &'a str, data: &'a [u8]) -> BoxFuture<'a, PResult<()>> {
        Box::pin(async move {
            let mut off = 0usize;
            for chunk in data.chunks(256 * 1024) {
                self.0.write(path, off as u64, chunk).await.map_err(from_files)?;
                off += chunk.len();
            }
            if data.is_empty() {
                self.0.write(path, 0, &[]).await.map_err(from_files)?;
            }
            // Once begun, putting the file in place goes on to the end, even if the script is cancelled.
            shellglow_core::fs::finish_whole(&self.0, path, ()).await.map_err(from_files)
        })
    }
    fn mkdir<'a>(&'a self, path: &'a str) -> BoxFuture<'a, PResult<()>> {
        Box::pin(async move { self.0.mkdir(path).await.map_err(from_files) })
    }
    fn rename<'a>(&'a self, from: &'a str, to: &'a str) -> BoxFuture<'a, PResult<()>> {
        Box::pin(async move { self.0.rename(from, to).await.map_err(from_files) })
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
        Ok(s.with(|t| t.tail_text(lines)))
    }
    fn send(&self, id: &str, text: &str) -> PResult<()> {
        let s = self
            .core
            .session(id)
            .ok_or_else(|| ScriptError::new(code::NOT_FOUND, "that terminal isn't open"))?;
        if s.send(text.as_bytes().to_vec()) {
            Ok(())
        } else {
            Err(ScriptError::new(code::CONNECTION_FAILED, "the terminal isn't connected"))
        }
    }
    fn asks_secret(&self, id: &str) -> bool {
        // When in doubt, it is.
        self.core.session(id).is_none_or(|s| s.asks_secret())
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
