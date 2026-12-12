// SPDX-License-Identifier: GPL-3.0-only
//! Finished executions, kept for as long as policy says (`scripts.history_days`). A summary only: output,
//! results and parameter values stay with the execution in memory and are never written here.

use crate::error::{Result, ScriptError, lock};
use crate::execution::{ResourceUsage, Status, Trigger};
use crate::permissions::Capability;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;

/// The most executions kept, whatever their age.
const MAX_KEPT: usize = 5000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub execution_id: String,
    pub script_id: String,
    pub script_name: String,
    pub script_version: String,
    pub content_hash: String,
    pub status: Status,
    pub trigger: Trigger,
    /// Milliseconds since 1970; `None` when it never started.
    pub started_at: Option<i64>,
    pub finished_at: i64,
    pub elapsed_ms: u64,
    pub targets: Vec<String>,
    pub capabilities: Vec<Capability>,
    pub usage: ResourceUsage,
    /// Only the engine's own errors keep their message: a script's error may quote what a server said.
    pub error: Option<ScriptError>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HistoryQuery {
    pub script_id: Option<String>,
    pub schedule_id: Option<String>,
    pub status: Option<Status>,
    /// Finished at or after this (milliseconds since 1970).
    pub since: Option<i64>,
    /// 0 is no limit.
    pub limit: usize,
}

pub struct History {
    path: Option<PathBuf>,
    entries: Mutex<Vec<HistoryEntry>>,
}

impl History {
    pub fn memory() -> Self {
        Self { path: None, entries: Mutex::new(Vec::new()) }
    }

    /// A damaged file is set aside, never written over. One that is there but can't be read is an error, since
    /// starting empty would replace it.
    pub fn open(path: PathBuf) -> Result<Self> {
        let mut entries: Vec<HistoryEntry> = crate::registry::read_store(&path)?;
        entries.sort_by_key(|e| e.finished_at);
        Ok(Self { path: Some(path), entries: Mutex::new(entries) })
    }

    /// Adds one and drops what is older than `days`; 0 days keeps nothing.
    pub fn add(&self, e: HistoryEntry, days: u64) -> Result<()> {
        let mut all = lock(&self.entries);
        // In the order they finished, whoever gets here first.
        let at = all.partition_point(|x| x.finished_at <= e.finished_at);
        all.insert(at, e);
        let now = all.last().map_or(0, |e| e.finished_at);
        self.trim(&mut all, days, now)
    }

    /// Applies the retention period, for instance at start.
    pub fn prune(&self, days: u64, now_ms: i64) -> Result<()> {
        self.trim(&mut lock(&self.entries), days, now_ms)
    }

    fn trim(&self, all: &mut Vec<HistoryEntry>, days: u64, now_ms: i64) -> Result<()> {
        if days == 0 {
            all.clear();
        } else {
            let age = i64::try_from(days).unwrap_or(i64::MAX).saturating_mul(86_400_000);
            let oldest = now_ms.saturating_sub(age);
            all.retain(|e| e.finished_at >= oldest);
            let extra = all.len().saturating_sub(MAX_KEPT);
            all.drain(..extra);
        }
        let Some(path) = &self.path else { return Ok(()) };
        crate::registry::write_atomic(path, &serde_json::to_vec(all)?)
    }

    /// Newest first.
    pub fn query(&self, q: &HistoryQuery) -> Vec<HistoryEntry> {
        let limit = if q.limit == 0 { usize::MAX } else { q.limit };
        let of_schedule = |e: &HistoryEntry, id: &str| matches!(&e.trigger, Trigger::Scheduled { schedule } if schedule == id);
        lock(&self.entries)
            .iter()
            .rev()
            .filter(|e| {
                q.script_id.as_ref().is_none_or(|s| *s == e.script_id)
                    && q.schedule_id.as_ref().is_none_or(|s| of_schedule(e, s))
                    && q.status.is_none_or(|s| s == e.status)
                    && q.since.is_none_or(|s| e.finished_at >= s)
            })
            .take(limit)
            .cloned()
            .collect()
    }

    pub fn clear(&self) -> Result<()> {
        self.prune(0, 0)
    }
}
