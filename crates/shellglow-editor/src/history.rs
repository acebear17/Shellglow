// SPDX-License-Identifier: GPL-3.0-only
//! Undo and redo. Each entry is one thing the person did (a burst of typing, a paste, a replace-all), made of the
//! change sets it applied and the cursors before and after. Undoing an entry applies its inverses in reverse.
//!
//! Every state of the text has an id, so a document knows it is back to what was saved even after undo and redo.

use crate::change::ChangeSet;
use crate::selection::Selection;
use std::time::{Duration, Instant};

/// What kind of edit an entry is: typing and deleting merge into one entry while they go on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditKind {
    Typing,
    Deleting,
    Other,
}

/// Typing pauses longer than this start a new entry.
pub const MERGE_WINDOW: Duration = Duration::from_millis(1200);

#[derive(Clone, Debug)]
struct Step {
    redo: ChangeSet,
    undo: ChangeSet,
}

#[derive(Clone, Debug)]
struct Entry {
    steps: Vec<Step>,
    before: Selection,
    after: Selection,
    kind: EditKind,
    at: Instant,
    /// The id of the text's state after this entry.
    state: u64,
    weight: usize,
}

/// Limits on what undo keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HistoryLimits {
    pub max_entries: usize,
    /// Bytes of text kept across all entries; the oldest go first.
    pub max_bytes: usize,
}

impl Default for HistoryLimits {
    fn default() -> Self {
        Self { max_entries: 10_000, max_bytes: 256 * 1024 * 1024 }
    }
}

/// Changes to apply for an undo or a redo, in order, and the cursors to restore after.
#[derive(Clone, Debug)]
pub struct Replay {
    pub changes: Vec<ChangeSet>,
    pub selection: Selection,
}

#[derive(Clone, Debug)]
pub struct History {
    entries: Vec<Entry>,
    /// Entries below this are done; at and above, undone.
    cursor: usize,
    next_state: u64,
    sealed: bool,
    limits: HistoryLimits,
    weight: usize,
    /// The state the text had before the oldest kept entry.
    base_state: u64,
}

impl Default for History {
    fn default() -> Self {
        Self::new(HistoryLimits::default())
    }
}

impl History {
    pub fn new(limits: HistoryLimits) -> Self {
        Self { entries: Vec::new(), cursor: 0, next_state: 1, sealed: true, limits, weight: 0, base_state: 0 }
    }

    /// The id of the text's current state.
    pub fn state(&self) -> u64 {
        match self.cursor.checked_sub(1).and_then(|i| self.entries.get(i)) {
            Some(e) => e.state,
            None => self.base_state,
        }
    }

    /// Ends the current entry: the next edit starts a new one (after a cursor move, a save, a pause).
    pub fn seal(&mut self) {
        self.sealed = true;
    }

    pub fn can_undo(&self) -> bool {
        self.cursor > 0
    }

    pub fn can_redo(&self) -> bool {
        self.cursor < self.entries.len()
    }

    /// Records an applied change. Typing or deleting right after the same kind, within the merge window and
    /// without a seal, joins the last entry.
    pub fn record(
        &mut self,
        redo: ChangeSet,
        undo: ChangeSet,
        before: Selection,
        after: Selection,
        kind: EditKind,
    ) {
        let now = Instant::now();
        // Whatever was undone can no longer be redone.
        for e in self.entries.drain(self.cursor..) {
            self.weight = self.weight.saturating_sub(e.weight);
        }
        let weight = redo.weight() + undo.weight();
        let state = self.next_state;
        self.next_state += 1;
        let merge = !self.sealed
            && kind != EditKind::Other
            && self.entries.last().is_some_and(|e| {
                e.kind == kind
                    && e.weight + weight <= self.limits.max_bytes
                    && now.duration_since(e.at) <= MERGE_WINDOW
            });
        match self.entries.last_mut() {
            Some(last) if merge => {
                last.steps.push(Step { redo, undo });
                last.after = after;
                last.at = now;
                last.state = state;
                last.weight += weight;
            }
            _ => self.entries.push(Entry {
                steps: vec![Step { redo, undo }],
                before,
                after,
                kind,
                at: now,
                state,
                weight,
            }),
        }
        self.weight += weight;
        self.cursor = self.entries.len();
        self.sealed = kind == EditKind::Other;
        self.trim();
    }

    /// Uses other limits from now on.
    pub fn set_limits(&mut self, limits: HistoryLimits) {
        self.limits = limits;
        self.trim();
    }

    /// Says where the cursors ended up after the change just recorded, for redo.
    pub fn set_after(&mut self, after: Selection) {
        if self.cursor == self.entries.len()
            && let Some(e) = self.entries.last_mut()
        {
            e.after = after;
        }
    }

    /// Forgets the oldest entries past the limits. The newest always stays, whole, whatever its size: it holds at
    /// most what one edit took out and put in.
    fn trim(&mut self) {
        while self.cursor > 0
            && self.entries.len() > 1
            && (self.entries.len() > self.limits.max_entries || self.weight > self.limits.max_bytes)
        {
            let first = self.entries.remove(0);
            self.weight = self.weight.saturating_sub(first.weight);
            self.base_state = first.state;
            self.cursor = self.cursor.saturating_sub(1);
        }
    }

    /// What to apply to undo the last entry. The history moves back one entry.
    pub fn undo(&mut self) -> Option<Replay> {
        let i = self.cursor.checked_sub(1)?;
        let e = self.entries.get(i)?;
        let replay = Replay {
            changes: e.steps.iter().rev().map(|s| s.undo.clone()).collect(),
            selection: e.before.clone(),
        };
        self.cursor = i;
        self.sealed = true;
        Some(replay)
    }

    /// What to apply to redo the next entry.
    pub fn redo(&mut self) -> Option<Replay> {
        let e = self.entries.get(self.cursor)?;
        let replay =
            Replay { changes: e.steps.iter().map(|s| s.redo.clone()).collect(), selection: e.after.clone() };
        self.cursor += 1;
        self.sealed = true;
        Some(replay)
    }

    /// Forgets everything, wiping the text entries held (for sensitive documents and reloads).
    pub fn clear(&mut self) {
        let state = self.state();
        for mut e in self.entries.drain(..) {
            for s in &mut e.steps {
                s.redo.wipe();
                s.undo.wipe();
            }
        }
        self.cursor = 0;
        self.weight = 0;
        self.base_state = state;
        self.sealed = true;
    }

    /// A fresh state id that no entry has: for text replaced outside the history (a reload).
    pub fn reset_to_new_state(&mut self) -> u64 {
        self.clear();
        self.base_state = self.next_state;
        self.next_state += 1;
        self.base_state
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}
