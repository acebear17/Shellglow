// SPDX-License-Identifier: GPL-3.0-only
//! What an execution tells whoever watches it: structured, timestamped, and already scrubbed of secrets.

use crate::permissions::{Capability, Decision, PermissionRequest};
use crate::protocol::{Level, ReportData};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One line of output.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LogEntry {
    /// Counts up from 1 within the execution.
    pub seq: u64,
    /// Milliseconds since 1970.
    pub at_ms: i64,
    pub level: Level,
    pub message: String,
    /// The host the line is about, when the script said so.
    pub host: Option<String>,
    pub fields: Option<Value>,
}

/// Searching and filtering output, live or from history.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LogFilter {
    pub min_level: Option<Level>,
    pub host: Option<String>,
    /// Case is ignored.
    pub text: Option<String>,
}

impl LogFilter {
    pub fn matches(&self, e: &LogEntry) -> bool {
        self.min_level.is_none_or(|l| e.level >= l)
            && self.host.as_ref().is_none_or(|h| e.host.as_deref() == Some(h.as_str()))
            && self.text.as_ref().is_none_or(|t| {
                let t = t.to_lowercase();
                e.message.to_lowercase().contains(&t)
                    || e.fields.as_ref().is_some_and(|f| f.to_string().to_lowercase().contains(&t))
            })
    }
}

/// Output as plain text, one line per entry.
pub fn export_log(entries: &[LogEntry]) -> String {
    let mut out = String::new();
    for e in entries {
        let when = time::OffsetDateTime::from_unix_timestamp_nanos(i128::from(e.at_ms) * 1_000_000)
            .ok()
            .and_then(|d| d.format(&time::format_description::well_known::Rfc3339).ok())
            .unwrap_or_default();
        let level = format!("{:?}", e.level).to_uppercase();
        // On one line, whatever the script called the host.
        let host = e.host.as_ref().map(|h| format!(" [{}]", h.replace('\n', "\\n").replace('\r', "\\r")));
        let host = host.unwrap_or_default();
        let message = e.message.replace('\n', "\n    ");
        out.push_str(&format!("{when} {level:<5}{host} {message}\n"));
    }
    out
}

/// What happened.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EventKind {
    Status {
        status: crate::execution::Status,
    },
    Log(LogEntry),
    Progress {
        done: u64,
        total: Option<u64>,
        message: Option<String>,
    },
    Report {
        report: ReportData,
    },
    Notification {
        message: String,
    },
    /// The execution waits for a person to decide (see `ScriptEngine::decide`).
    PermissionRequired {
        request: Box<PermissionRequest>,
    },
    /// A permission decision made during the run.
    Permission {
        capability: Capability,
        /// Which host, or that it was a file here; the question itself named the path.
        resource: String,
        decision: Decision,
    },
    /// A script started (`active`) or stopped controlling a person's terminal: show it on the tab.
    TerminalControl {
        terminal: String,
        active: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExecutionEvent {
    pub execution_id: String,
    pub at_ms: i64,
    #[serde(flatten)]
    pub kind: EventKind,
}

pub(crate) fn now_ms() -> i64 {
    i64::try_from(time::OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000).unwrap_or(i64::MAX)
}
