// SPDX-License-Identifier: GPL-3.0-only
//! The script audit record: who ran what, where, with which permissions, and how it ended. One JSON object per
//! line, kept through core's [`AuditSink`] in a file of its own (`scripts/audit.jsonl`), apart from the AI
//! access record (ADR 0013).
//!
//! It never holds parameters, commands, output, results or anything a server said. An execution that can't be
//! recorded doesn't start.

use crate::error::{Error, Result};
use crate::execution::Status;
use crate::permissions::{Capability, Decision};
use serde::{Deserialize, Serialize};
use shellglow_core::access::AuditSink;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum AuditEvent {
    /// Policy refused the execution. `reason` is Shellglow's own words.
    PolicyDenied {
        reason: String,
    },
    /// A person decided before the run, or a kept approval was used (`kept`).
    Permission {
        decision: Decision,
        capabilities: Vec<Capability>,
        kept: bool,
    },
    /// A person decided during the run.
    RuntimePermission {
        decision: Decision,
        capability: Capability,
        /// Which host, or that it was a file here. Never the path: a script may have put anything in it.
        resource: String,
    },
    Started {
        capabilities: Vec<Capability>,
        scheduled: bool,
        isolated: bool,
    },
    CancelRequested,
    Finished {
        status: Status,
        duration_ms: u64,
        error: Option<String>,
    },
    /// A schedule came due and wasn't run.
    ScheduleSkipped {
        schedule: String,
        reason: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditRecord {
    /// Milliseconds since 1970.
    pub at_ms: i64,
    pub execution_id: String,
    pub script_id: String,
    pub script_version: String,
    pub content_hash: String,
    /// Host ids.
    pub targets: Vec<String>,
    #[serde(flatten)]
    pub event: AuditEvent,
}

#[derive(Clone)]
pub struct ScriptAudit(Arc<dyn AuditSink>);

impl ScriptAudit {
    pub fn new(sink: Arc<dyn AuditSink>) -> Self {
        Self(sink)
    }
    /// Stored before this returns.
    pub fn write(&self, r: &AuditRecord) -> Result<()> {
        self.0.append(&serde_json::to_string(r)?).map_err(|e| Error::Store(e.to_string()))
    }
    /// Every record, oldest first. A line that can't be read is left out.
    pub fn read(&self) -> Result<Vec<AuditRecord>> {
        let lines = self.0.lines().map_err(|e| Error::Store(e.to_string()))?;
        Ok(lines.iter().filter_map(|l| serde_json::from_str(l).ok()).collect())
    }
}
