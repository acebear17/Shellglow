// SPDX-License-Identifier: GPL-3.0-only
//! The messages between a running Lua VM and the trusted broker. The VM holds no capability of its own: every
//! `shellglow.*` call that reaches outside the VM is one `Request`, checked and carried out by the broker.
//! The same messages cross the pipe to a worker process, so both isolation modes behave the same.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A host as scripts see it. Never a password, key, secret reference, username or note.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HostView {
    pub id: String,
    pub name: String,
    pub address: String,
    pub protocol: String,
    /// Group names from the top down ("Company", "Production").
    pub groups: Vec<String>,
    pub group_ids: Vec<String>,
    pub tags: Vec<String>,
    pub os: String,
    pub favorite: bool,
    /// Whether a terminal to it is open now.
    pub connected: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GroupView {
    pub id: String,
    pub name: String,
    pub path: String,
    pub parent: Option<String>,
}

/// `shellglow.hosts.find` filters; every given field must match.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HostFilter {
    /// Words found in the name or address (case ignored).
    pub name: Option<String>,
    /// A group name or id; hosts in groups inside it count.
    pub group: Option<String>,
    /// All of these tags.
    pub tags: Vec<String>,
    pub protocol: Option<String>,
    /// `connected` or `disconnected`.
    pub state: Option<String>,
    pub favorite: Option<bool>,
    /// Only hosts the person selected for this run.
    pub selected: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CommandResult {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: Option<i64>,
    pub duration_ms: u64,
    /// More was printed than could be kept.
    pub truncated: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FileEntry {
    pub name: String,
    pub path: String,
    /// `file`, `folder` or `link`.
    pub kind: String,
    pub size: u64,
    pub modified: Option<i64>,
    pub mode: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalView {
    pub id: String,
    pub title: String,
    pub host: Option<String>,
    pub protocol: String,
}

/// What a script asks the person.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Interaction {
    Text { prompt: String, default: Option<String> },
    Number { prompt: String, default: Option<f64>, min: Option<f64>, max: Option<f64> },
    Select { prompt: String, options: Vec<String>, default: Option<String> },
    MultiSelect { prompt: String, options: Vec<String>, default: Vec<String> },
    Checkbox { prompt: String, default: bool },
    Confirm { prompt: String },
    OpenFile { prompt: String },
    SaveFile { prompt: String, suggested: String },
    Directory { prompt: String },
}

/// What the person answered. `None` means they dismissed the question.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Answer {
    Text(String),
    Number(f64),
    Choice(String),
    Choices(Vec<String>),
    Bool(bool),
    Path(String),
    Dismissed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Debug,
    Info,
    Warn,
    Error,
}

/// Rows with named columns; values are already plain text, numbers or booleans.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReportData {
    pub title: String,
    pub columns: Vec<String>,
    pub rows: Vec<serde_json::Map<String, Value>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReportFormat {
    Csv,
    Json,
    Markdown,
    Html,
}

impl ReportFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Json => "json",
            Self::Markdown => "md",
            Self::Html => "html",
        }
    }
}

/// One call from a script to the broker. Handles (`session`, `terminal`) are numbers the broker gave this
/// execution; a handle from another execution means nothing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Request {
    HostsList,
    HostsFind { filter: HostFilter },
    HostsGet { name: String },
    HostsSelected,
    GroupsList,
    Connect { host: String, reuse: bool, timeout_ms: u64 },
    Execute { session: u64, command: String, timeout_ms: u64 },
    SessionStatus { session: u64 },
    Disconnect { session: u64 },
    TerminalsList,
    TerminalAttach { id: String },
    TerminalSend { terminal: u64, text: String },
    TerminalRead { terminal: u64, lines: usize },
    TerminalWait { terminal: u64, needle: String, regex: bool, timeout_ms: u64 },
    TerminalRelease { terminal: u64 },
    FilesList { session: u64, path: String },
    FilesStat { session: u64, path: String },
    FilesRead { session: u64, path: String, max: usize },
    FilesWrite { session: u64, path: String, text: String, overwrite: bool },
    FilesMkdir { session: u64, path: String },
    FilesRename { session: u64, from: String, to: String },
    FilesChecksum { session: u64, path: String },
    Download { session: u64, remote: String, local: String, overwrite: bool },
    Upload { session: u64, local: String, remote: String, overwrite: bool },
    LocalList { path: String },
    LocalRead { path: String, max: usize },
    LocalWrite { path: String, text: String, overwrite: bool },
    Ask { interaction: Interaction },
    Notify { message: String },
    ShowReport { report: ReportData },
    ExportReport { report: ReportData, format: ReportFormat, path: Option<String> },
}

impl Request {
    /// The name used in audit and usage counts.
    pub fn name(&self) -> &'static str {
        match self {
            Self::HostsList => "hosts.list",
            Self::HostsFind { .. } => "hosts.find",
            Self::HostsGet { .. } => "hosts.get",
            Self::HostsSelected => "hosts.selected",
            Self::GroupsList => "groups.list",
            Self::Connect { .. } => "sessions.connect",
            Self::Execute { .. } => "session.execute",
            Self::SessionStatus { .. } => "session.status",
            Self::Disconnect { .. } => "session.disconnect",
            Self::TerminalsList => "terminal.list",
            Self::TerminalAttach { .. } => "terminal.attach",
            Self::TerminalSend { .. } => "terminal.send",
            Self::TerminalRead { .. } => "terminal.read",
            Self::TerminalWait { .. } => "terminal.wait_for",
            Self::TerminalRelease { .. } => "terminal.release",
            Self::FilesList { .. } => "files.list",
            Self::FilesStat { .. } => "files.stat",
            Self::FilesRead { .. } => "files.read_text",
            Self::FilesWrite { .. } => "files.write_text",
            Self::FilesMkdir { .. } => "files.mkdir",
            Self::FilesRename { .. } => "files.rename",
            Self::FilesChecksum { .. } => "files.checksum",
            Self::Download { .. } => "files.download",
            Self::Upload { .. } => "files.upload",
            Self::LocalList { .. } => "fs.list",
            Self::LocalRead { .. } => "fs.read_text",
            Self::LocalWrite { .. } => "fs.write_text",
            Self::Ask { .. } => "ui.ask",
            Self::Notify { .. } => "ui.notify",
            Self::ShowReport { .. } => "report.show",
            Self::ExportReport { .. } => "report.export",
        }
    }
}

/// Output a script makes, carried to the engine without an answer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum VmEvent {
    Log { level: Level, message: String, host: Option<String>, fields: Option<Value> },
    Progress { done: u64, total: Option<u64>, message: Option<String> },
}

/// How a VM run ended, before the engine names the final status.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum VmOutcome {
    Completed { result: Value },
    Failed { error: crate::error::ScriptError },
    Cancelled,
    TimedOut,
}

/// What a VM used.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VmUsage {
    pub instructions: u64,
    pub peak_memory_bytes: u64,
    pub calls: u64,
}
