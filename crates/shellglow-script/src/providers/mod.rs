// SPDX-License-Identifier: GPL-3.0-only
//! What the engine needs from the running app, as narrow traits. The broker checks permissions before it calls
//! any of these; implementations only carry the work out. None of them hands a script a password, key, token or
//! secret reference: sign-in stays with Shellglow's own authentication.
//!
//! Two implementations ship: [`core::CoreProviders`] over `shellglow-core` (the real app), and
//! [`mock::MockWorld`] (deterministic, for tests and fixtures).

pub mod core;
pub mod mock;

use crate::error::ScriptError;
use crate::protocol::{
    Answer, CommandResult, FileEntry, GroupView, HostView, Interaction, ReportData, TerminalView,
};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

pub type BoxFuture<'a, T> = shellglow_core::fs::BoxFuture<'a, T>;
pub type PResult<T> = Result<T, ScriptError>;

/// Which script a question, notification or terminal indicator comes from. Every interaction request carries it.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ScriptOrigin {
    pub execution_id: String,
    pub script_id: String,
    pub script_name: String,
}

/// Saved hosts and groups, without anything sensitive.
pub trait Inventory: Send + Sync {
    fn hosts(&self) -> PResult<Vec<HostView>>;
    fn groups(&self) -> PResult<Vec<GroupView>>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Connect {
    /// Run over a connection that is already open to the host, a terminal's included, when there is one. Without
    /// it the script always gets a connection of its own. Either way the terminal itself is never touched.
    pub reuse: bool,
    pub timeout: Duration,
    /// A person is there. Without one, an unknown server or a sign-in that needs an answer is refused, never asked.
    pub attended: bool,
}

/// Opens execution channels: connections a script owns, separate from any terminal a person has open.
pub trait Sessions: Send + Sync {
    fn connect<'a>(&'a self, host: &'a str, how: Connect) -> BoxFuture<'a, PResult<Arc<dyn Channel>>>;
}

/// One execution channel. Dropping a returned future stops the work.
pub trait Channel: Send + Sync {
    fn execute<'a>(
        &'a self,
        command: &'a str,
        timeout: Duration,
        limit: usize,
    ) -> BoxFuture<'a, PResult<CommandResult>>;
    fn is_open(&self) -> bool;
    /// The host's files, over this very connection: never another host's, however the saved one was changed since.
    fn files(&self) -> BoxFuture<'_, PResult<Arc<dyn RemoteFiles>>>;
    /// Ends the script's own connection. One it only used along with a terminal stays open.
    fn close(&self) -> BoxFuture<'_, ()>;
}

/// Files on a server. Paths are absolute and use `/`.
pub trait RemoteFiles: Send + Sync {
    fn list<'a>(&'a self, path: &'a str) -> BoxFuture<'a, PResult<Vec<FileEntry>>>;
    /// `not_found` when there is nothing at `path`.
    fn stat<'a>(&'a self, path: &'a str) -> BoxFuture<'a, PResult<FileEntry>>;
    fn read<'a>(&'a self, path: &'a str, max: usize) -> BoxFuture<'a, PResult<Vec<u8>>>;
    /// Puts a whole file at `path`, or leaves what was there as it was. Without `overwrite` it is `file.exists`
    /// when something is there by the time the file is put in place.
    fn write<'a>(&'a self, path: &'a str, data: &'a [u8], overwrite: bool) -> BoxFuture<'a, PResult<()>>;
    fn mkdir<'a>(&'a self, path: &'a str) -> BoxFuture<'a, PResult<()>>;
    fn rename<'a>(&'a self, from: &'a str, to: &'a str) -> BoxFuture<'a, PResult<()>>;
}

/// The narrow seam for the transfer engine. A transfer provider owns resumption, queueing, overwrite
/// protection and its own policy checks; the broker has already checked the script's permissions and scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TransferOptions {
    pub overwrite: bool,
    pub max_bytes: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TransferOutcome {
    pub bytes: u64,
    /// SHA-256 of what was transferred, as lowercase hex.
    pub sha256: String,
}

pub trait FileTransfers: Send + Sync {
    fn upload<'a>(
        &'a self,
        host: &'a str,
        local: &'a Path,
        remote: &'a str,
        o: TransferOptions,
    ) -> BoxFuture<'a, PResult<TransferOutcome>>;
    fn download<'a>(
        &'a self,
        host: &'a str,
        remote: &'a str,
        local: &'a Path,
        o: TransferOptions,
    ) -> BoxFuture<'a, PResult<TransferOutcome>>;
}

/// Terminal sessions a person has open.
pub trait Terminals: Send + Sync {
    fn list(&self) -> PResult<Vec<TerminalView>>;
    /// The last `lines` lines as plain text. While the terminal asks for a password this is
    /// [`secret_asked`]: the check and the reading must be one step, with no output in between.
    fn read(&self, id: &str, lines: usize) -> PResult<String>;
    /// Types text, or [`secret_asked`] in the same way.
    fn send(&self, id: &str, text: &str) -> PResult<()>;
    /// A script started (`Some`) or stopped (`None`) controlling a terminal, so its tab can show that.
    fn controlled(&self, _id: &str, _by: Option<&ScriptOrigin>) {}
}

/// While a terminal asks for a password, a script neither types there nor sees what is typed.
pub fn secret_asked() -> ScriptError {
    ScriptError::new(
        crate::error::code::SECRET_INPUT,
        "the terminal is asking for a password; scripts stay out of that",
    )
}

/// Questions, notifications and tables for the person. Implemented by the UI as structured requests; the engine
/// never opens a dialog itself.
pub trait Interact: Send + Sync {
    /// `Answer::Dismissed` when the person closed the question.
    fn ask<'a>(&'a self, from: &'a ScriptOrigin, q: &'a Interaction) -> BoxFuture<'a, PResult<Answer>>;
    fn notify(&self, from: &ScriptOrigin, message: &str);
    fn show_report(&self, from: &ScriptOrigin, report: &ReportData);
}

/// The app's state that decides whether anything may happen at all.
pub trait Environment: Send + Sync {
    fn vault_locked(&self) -> bool;
}

/// No person to ask: every question is unavailable.
pub struct NoInteraction;

impl Interact for NoInteraction {
    fn ask<'a>(&'a self, _: &'a ScriptOrigin, _: &'a Interaction) -> BoxFuture<'a, PResult<Answer>> {
        Box::pin(async {
            Err(ScriptError::new(crate::error::code::INTERACTION_UNAVAILABLE, "nobody is there to answer"))
        })
    }
    fn notify(&self, _: &ScriptOrigin, _: &str) {}
    fn show_report(&self, _: &ScriptOrigin, _: &ReportData) {}
}

/// Everything the broker uses.
#[derive(Clone)]
pub struct Providers {
    pub inventory: Arc<dyn Inventory>,
    pub sessions: Arc<dyn Sessions>,
    pub terminals: Arc<dyn Terminals>,
    /// `None`: uploads and downloads go through the channel's files, in chunks, by the broker itself.
    pub transfers: Option<Arc<dyn FileTransfers>>,
    pub interact: Arc<dyn Interact>,
    pub environment: Arc<dyn Environment>,
}
