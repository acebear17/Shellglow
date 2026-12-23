// SPDX-License-Identifier: GPL-3.0-only
//! Finished executions, kept for as long as policy says (`scripts.history_days`). A summary only: output,
//! results and parameter values stay with the execution in memory and are never written here.
//!
//! The file has one JSON object per line. An execution adds a line; those that left the list stay in the file
//! until writing it anew is worth it, so a script that runs every minute doesn't rewrite thousands of lines
//! each time.

use crate::error::{Result, ScriptError, lock};
use crate::execution::{ResourceUsage, Status, Trigger};
use crate::permissions::Capability;
use crate::registry::write_atomic;
use serde::{Deserialize, Serialize};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The most executions kept, whatever their age.
const MAX_KEPT: usize = 5000;
/// How many lines the file may hold beyond the list.
const MAX_SPARE: usize = 1000;
const DAY_MS: i64 = 86_400_000;
/// A line this long past its time is taken out when the next execution is added.
const MAX_LATE_MS: i64 = DAY_MS;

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

/// The list, oldest first, and what is known of its file.
struct Kept {
    entries: Vec<HistoryEntry>,
    /// Lines in the file, those no longer listed included.
    lines: usize,
    /// When the oldest of them finished.
    oldest_line: i64,
    /// Whether the file has every line it should, each one whole. If not, it is written anew at the next change.
    intact: bool,
}

pub struct History {
    path: Option<PathBuf>,
    kept: Mutex<Kept>,
}

impl History {
    pub fn memory() -> Self {
        Self { path: None, kept: Mutex::new(Kept::new(Vec::new(), true)) }
    }

    /// Damaged lines are set aside, but for one a crash cut short, and the others kept. A file that is there but
    /// can't be read is an error, since starting empty would replace it.
    pub fn open(path: PathBuf) -> Result<Self> {
        let (entries, intact) = read_lines(&path)?;
        let mut kept = Kept::new(entries, intact);
        // The file may hold more than the list does. How old they may be is up to `prune`.
        let extra = kept.entries.len().saturating_sub(MAX_KEPT);
        kept.entries.drain(..extra);
        Ok(Self { path: Some(path), kept: Mutex::new(kept) })
    }

    /// Adds one and drops what is older than `days`; 0 days keeps nothing.
    pub fn add(&self, e: HistoryEntry, days: u64) -> Result<()> {
        let (line, finished_at) = (to_lines(std::slice::from_ref(&e))?, e.finished_at);
        let mut kept = lock(&self.kept);
        // It has just finished, so that is now. The newest one's finish may lie ahead, if the clock was set back.
        let since = oldest_kept(days, finished_at);
        // In the order they finished, whoever gets here first.
        let at = kept.entries.partition_point(|x| x.finished_at <= finished_at);
        kept.entries.insert(at, e);
        let dropped = kept.trim(since);
        let Some(path) = &self.path else { return Ok(()) };
        if kept.is_worth_writing_anew(since) {
            return kept.write_all(path);
        }
        if at < dropped {
            return Ok(());
        }
        kept.write_one(&line, finished_at, path)
    }

    /// Applies the retention period, for instance at start. Nothing past it stays in the file either.
    pub fn prune(&self, days: u64, now_ms: i64) -> Result<()> {
        let mut kept = lock(&self.kept);
        kept.trim(oldest_kept(days, now_ms));
        match &self.path {
            Some(path) if !kept.intact || kept.lines != kept.entries.len() => kept.write_all(path),
            _ => Ok(()),
        }
    }

    /// Newest first.
    pub fn query(&self, q: &HistoryQuery) -> Vec<HistoryEntry> {
        let limit = if q.limit == 0 { usize::MAX } else { q.limit };
        let of_schedule = |e: &HistoryEntry, id: &str| matches!(&e.trigger, Trigger::Scheduled { schedule } if schedule == id);
        lock(&self.kept)
            .entries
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

impl Kept {
    /// `entries` as they were read from the file, in any order.
    fn new(mut entries: Vec<HistoryEntry>, intact: bool) -> Self {
        entries.sort_by_key(|e| e.finished_at);
        Self { lines: entries.len(), oldest_line: first_finish(&entries), entries, intact }
    }

    /// Drops what finished before `since` (everything without one) and what is too much. Returns how many.
    fn trim(&mut self, since: Option<i64>) -> usize {
        let all = self.entries.len();
        let old = since.map_or(all, |since| self.entries.partition_point(|e| e.finished_at < since));
        let dropped = old.max(all.saturating_sub(MAX_KEPT));
        self.entries.drain(..dropped);
        dropped
    }

    fn is_worth_writing_anew(&self, since: Option<i64>) -> bool {
        let stale = match since {
            None => self.lines > 0,
            Some(since) => self.oldest_line < since.saturating_sub(MAX_LATE_MS),
        };
        !self.intact || stale || self.lines >= self.entries.len() + MAX_SPARE
    }

    /// Adds the line of an entry that is listed already.
    fn write_one(&mut self, line: &[u8], finished_at: i64, path: &Path) -> Result<()> {
        if append(path, line).is_err() {
            // There is no file yet, or half a line may have got in. Writing all of it puts either right.
            return self.write_all(path);
        }
        self.lines += 1;
        self.oldest_line = self.oldest_line.min(finished_at);
        Ok(())
    }

    /// Replaces the file by what is listed.
    fn write_all(&mut self, path: &Path) -> Result<()> {
        self.intact = false;
        write_atomic(path, &to_lines(&self.entries)?)?;
        self.intact = true;
        self.lines = self.entries.len();
        self.oldest_line = first_finish(&self.entries);
        Ok(())
    }
}

/// The earliest finish that is kept; `None` when nothing is.
fn oldest_kept(days: u64, now_ms: i64) -> Option<i64> {
    let age = i64::try_from(days).unwrap_or(i64::MAX).saturating_mul(DAY_MS);
    (days > 0).then(|| now_ms.saturating_sub(age))
}

/// When the first of `entries`, which are in order, finished. Without any, a time that is never too old.
fn first_finish(entries: &[HistoryEntry]) -> i64 {
    entries.first().map_or(i64::MAX, |e| e.finished_at)
}

fn to_lines(entries: &[HistoryEntry]) -> Result<Vec<u8>> {
    let mut lines = Vec::new();
    for e in entries {
        serde_json::to_writer(&mut lines, e)?;
        lines.push(b'\n');
    }
    Ok(lines)
}

/// Adds to a file that is there, and waits until the disk has it.
fn append(path: &Path, line: &[u8]) -> std::io::Result<()> {
    let mut file = std::fs::OpenOptions::new().append(true).open(path)?;
    file.write_all(line)?;
    file.sync_data()
}

/// The executions in a file, and whether that was all it held. Nothing there is an empty one. What can't be read
/// is set aside, but for a last line that was only begun.
fn read_lines(path: &Path) -> Result<(Vec<HistoryEntry>, bool)> {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok((Vec::new(), true)),
        Err(e) => return Err(e.into()),
    };
    let mut lines: Vec<&[u8]> = bytes.split(|b| *b == b'\n').collect();
    // After the last line end comes nothing, or what a crash left of a line.
    let rest = lines.pop().unwrap_or_default();
    let (mut entries, mut unreadable) = (Vec::new(), Vec::new());
    for line in lines {
        match serde_json::from_slice(line) {
            Ok(e) => entries.push(e),
            Err(_) => unreadable.extend([line, b"\n"].concat()),
        }
    }
    match serde_json::from_slice(rest) {
        Ok(e) => entries.push(e),
        Err(_) if rest.starts_with(b"{") => {}
        Err(_) => unreadable.extend(rest),
    }
    if !unreadable.is_empty() {
        write_atomic(&path.with_extension("jsonl.damaged"), &unreadable)?;
    }
    Ok((entries, unreadable.is_empty() && rest.is_empty()))
}
