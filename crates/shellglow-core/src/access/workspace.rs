// SPDX-License-Identifier: GPL-3.0-only
//! What the AI gate needs from the running app. Nothing here carries passwords, keys or references to them.

use super::guard::Pause;
use super::place::{Candidate, Control, Holder, Remembered};
use crate::Result;
use crate::fs::BoxFuture;
use crate::model::Id;
use serde::Serialize;
use std::path::Path;
use std::time::Duration;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct HostInfo {
    pub id: Id,
    pub label: String,
    pub address: String,
    pub protocol: String,
    /// Detected system (`ubuntu`, `windows`...); empty when not known.
    pub os: String,
    pub tags: Vec<String>,
    /// The group it is in, that group's parent, and so on.
    #[serde(skip)]
    pub groups: Vec<Id>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct SessionInfo {
    pub id: Id,
    pub title: String,
    /// None for a session that belongs to no saved host, such as a local shell.
    pub host: Option<Id>,
    pub protocol: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct CommandOutput {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: Option<i32>,
    /// There was more than could be kept.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub cut: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct FileInfo {
    pub name: String,
    /// `folder`, `file` or `link`.
    pub kind: String,
    pub size: u64,
    pub modified: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ForwardInfo {
    pub id: Id,
    pub label: String,
    pub host: Id,
    /// `local`, `remote` or `dynamic`.
    pub kind: String,
    /// Such as `127.0.0.1:8080 -> db:5432`.
    pub summary: String,
    pub running: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct SnippetInfo {
    pub id: Id,
    pub label: String,
    pub script: String,
    /// The hosts it is meant for; empty when it is for any host. Only shown to those who may reach one.
    #[serde(skip)]
    pub targets: Vec<Id>,
}

/// The running app, as the AI gate sees it. Dropping a returned future must stop the work.
pub trait Workspace: Send + Sync {
    fn list_hosts(&self) -> BoxFuture<'_, Result<Vec<HostInfo>>>;
    fn list_sessions(&self) -> BoxFuture<'_, Result<Vec<SessionInfo>>>;
    /// The last `lines` lines as plain text. Lines the terminal wrapped must be joined again, so a secret
    /// can't hide by being split in two.
    fn read_terminal<'a>(&'a self, session: &'a str, lines: usize) -> BoxFuture<'a, Result<String>>;
    fn run_command<'a>(
        &'a self,
        host: &'a str,
        command: &'a str,
        timeout: Duration,
    ) -> BoxFuture<'a, Result<CommandOutput>>;
    fn send_input<'a>(&'a self, session: &'a str, text: &'a str) -> BoxFuture<'a, Result<()>>;
    /// Everything was stopped because an assistant tried to find out a secret.
    fn stopped(&self);
    /// Whether the app is locked: nothing may be reached until the person is back.
    fn locked(&self) -> bool;
    /// Whether the session is asking for a password, so that what is typed there must not be kept.
    fn asks_secret(&self, session: &str) -> bool;
    /// The absolute path with `~` and every link followed. For a file that doesn't exist yet, follow its
    /// folder and add the name.
    fn resolve_path<'a>(&'a self, host: &'a str, path: &'a str) -> BoxFuture<'a, Result<String>>;
    fn list_files<'a>(&'a self, host: &'a str, path: &'a str) -> BoxFuture<'a, Result<Vec<FileInfo>>>;
    /// Up to `max` bytes from the start.
    fn read_file<'a>(&'a self, host: &'a str, path: &'a str, max: usize) -> BoxFuture<'a, Result<Vec<u8>>>;
    fn write_file<'a>(&'a self, host: &'a str, path: &'a str, data: &'a [u8]) -> BoxFuture<'a, Result<()>>;
    fn list_forwards(&self) -> BoxFuture<'_, Result<Vec<ForwardInfo>>>;
    fn start_forward<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<()>>;
    fn stop_forward<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<()>>;
    /// Snippets are run by the gate through `run_command`, with the same checks as any other command.
    fn list_snippets(&self) -> BoxFuture<'_, Result<Vec<SnippetInfo>>>;
    /// Opens a session to a saved host, shown as a tab like one the person opened. Returns its id.
    fn open_session<'a>(&'a self, host: &'a str) -> BoxFuture<'a, Result<Id>>;
    /// Closes a session and its tab.
    fn close_session<'a>(&'a self, session: &'a str) -> BoxFuture<'a, Result<()>>;
    /// [`close_session`](Self::close_session) for a terminal the program holds, which nobody was asked about:
    /// looked at and closed in one step, so one the person took back a moment before stays open.
    fn close_own_session<'a>(
        &'a self,
        session: &'a str,
        _program: Option<&'a str>,
    ) -> BoxFuture<'a, Result<()>> {
        self.close_session(session)
    }
    /// [`close_session`](Self::close_session) for a person-owned terminal that the person approved closing:
    /// refuses atomically if another AI program now holds that terminal.
    fn close_approved_session<'a>(
        &'a self,
        session: &'a str,
        _program: Option<&'a str>,
    ) -> BoxFuture<'a, Result<()>> {
        self.close_session(session)
    }
    /// Sends a file of this computer (already checked: inside a shared folder) to a server. Returns its size.
    fn upload_file<'a>(
        &'a self,
        host: &'a str,
        local: &'a Path,
        remote: &'a str,
    ) -> BoxFuture<'a, Result<u64>>;
    /// Fetches a file of a server into a new file of this computer (already checked). Returns its size.
    fn download_file<'a>(
        &'a self,
        host: &'a str,
        remote: &'a str,
        local: &'a Path,
    ) -> BoxFuture<'a, Result<u64>>;
    /// Removes one file (never a folder) on a server.
    fn delete_file<'a>(&'a self, host: &'a str, path: &'a str) -> BoxFuture<'a, Result<()>>;
    /// An AI program used this session: its tab shows that until it closes (ADR 0003 #4). `program` is the
    /// name people see; empty when it isn't known.
    fn used_by(&self, _session: &str, _program: &str) {}

    // What follows is about where a program works and who a terminal listens to (ADR 0021 R14 and R15). Each
    // has a body, so something that keeps no track of terminals behaves as before there was any of it.

    /// Who this terminal listens to.
    fn control(&self, _session: &str) -> Control {
        Control::Untracked
    }
    /// The turn this terminal is held for: it moves with every change of hands, and a terminal changes hands
    /// only with nothing unsent on its line. Always the same where no track is kept.
    fn turn(&self, _session: &str) -> u64 {
        0
    }
    /// The terminals a person has open on this host that could be shared with a program right now.
    fn shareable(&self, _host: &str) -> Vec<Candidate> {
        Vec::new()
    }
    /// A person said yes to sharing this terminal: from now on only that program types there. Refused when it
    /// can't be handed over any more (someone else has it, or it changed meanwhile).
    fn hand_over(&self, _session: &str, _to: &Holder) -> Result<()> {
        Ok(())
    }
    /// [`send_input`](Self::send_input) for a program: only into a terminal that listens to it, and only in
    /// the turn ([`turn`](Self::turn)) the text was judged for. An error means that nothing was typed.
    fn send_input_as<'a>(
        &'a self,
        session: &'a str,
        text: &'a str,
        _program: Option<&'a str>,
        _turn: u64,
    ) -> BoxFuture<'a, Result<()>> {
        self.send_input(session, text)
    }
    /// [`open_session`](Self::open_session) for a program: the terminal listens to it from the start. One it
    /// opened on that host before and still has may be handed back instead of a new one.
    fn open_session_for<'a>(&'a self, host: &'a str, _to: &'a Holder) -> BoxFuture<'a, Result<Id>> {
        self.open_session(host)
    }
    /// [`run_command`](Self::run_command), run the same way and once, with what it prints shown as it arrives in
    /// the program's own view of that host. Where nothing can show it, it isn't run.
    fn run_shown<'a>(
        &'a self,
        _host: &'a str,
        _command: &'a str,
        _timeout: Duration,
        _by: &'a Holder,
    ) -> BoxFuture<'a, Result<CommandOutput>> {
        Box::pin(async { Err(crate::Error::Unsupported("commands can't be shown here".into())) })
    }
    /// Undo a hand-over: this terminal is the person's again, and stays theirs until they share it anew.
    fn take_back(&self, _session: &str) {}
    /// Take back the terminals programs hold: every program's (`None`), or one's (`Some`, where `Some(None)` is
    /// those without a key); on one host, or everywhere. How many were taken back.
    fn let_go(&self, _program: Option<Option<&str>>, _host: Option<&str>) -> usize {
        0
    }
    /// The programs that are paused changed: they are saved, so a pause outlasts a restart.
    fn pauses_changed(&self, _all: &[(Option<String>, Pause)]) {}
    /// What the person said to do for a program on a host, when asked where it should work, changed: saved too.
    fn places_changed(&self, _all: &[Remembered]) {}
}
