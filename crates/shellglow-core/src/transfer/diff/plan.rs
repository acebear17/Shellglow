// SPDX-License-Identifier: GPL-3.0-only
//! What a person may choose to copy after comparing two folders: a dry run, never carried out by itself, and
//! never a removal.

use super::{ComparedEntry, Status};
use crate::fs::{Entry, EntryKind, FileSystem, VersionToken, join};
use crate::transfer::queue::{ConflictPolicy, JobOptions, TransferRequest};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Which way files go.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Direction {
    /// The left side is the one to copy from.
    #[default]
    LeftToRight,
    RightToLeft,
    /// Each file goes from the side where it is newer; what is on one side only goes to the other.
    NewerWins,
}

/// When a file that is on both sides is replaced.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReplaceRule {
    /// Only what is missing is copied.
    Never,
    /// Only by a newer file.
    #[default]
    IfNewer,
    /// Whenever the two differ, whichever is newer.
    IfDifferent,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlanRules {
    pub direction: Direction,
    pub replace: ReplaceRule,
    /// Copy over files whose sameness could not be established ([`Status::Unverified`]), with
    /// [`ReplaceRule::IfDifferent`].
    pub include_unverified: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// A file, or a folder with everything in it, from the left to the right.
    CopyToRight,
    CopyToLeft,
    /// An empty folder that is on the left only.
    MakeFolderRight,
    MakeFolderLeft,
}

impl Action {
    fn to_right(self) -> bool {
        matches!(self, Action::CopyToRight | Action::MakeFolderRight)
    }
}

/// One step of a plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedOperation {
    pub id: usize,
    /// Below the compared folders.
    pub path: String,
    pub action: Action,
    /// The size of the file copied; 0 for a folder, whose contents were not walked.
    pub bytes: u64,
    /// A folder copied with everything in it: its size is not known before it is copied.
    pub folder: bool,
    /// It takes the place of a file there.
    pub replaces: bool,
    /// The file it replaces, as it was when compared: to check that it has not changed since.
    pub expected_destination: Option<VersionToken>,
}

/// Why a name is left for the person to decide.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    TypeMismatch,
    ComparisonError(String),
    /// Both differ, and the dates can't say which is newer.
    CannotTellNewer,
    CaseCollision,
    /// The rule says not to replace, yet the files differ.
    NotReplaced,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanConflict {
    pub path: String,
    pub problem: Problem,
    pub left: Option<Entry>,
    pub right: Option<Entry>,
}

/// A plan: what would be copied, what can't be decided, and how much it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub operations: Vec<PlannedOperation>,
    pub conflicts: Vec<PlanConflict>,
    /// Bytes of the files to copy; folders copied whole are not in it ([`Plan::unsized_folders`]).
    pub total_bytes: u64,
    /// Files and folders to copy.
    pub file_count: usize,
    pub replace_count: usize,
}

/// A plan in numbers, for a look before anything is done.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Preview {
    pub copies_to_right: usize,
    pub copies_to_left: usize,
    pub bytes_to_right: u64,
    pub bytes_to_left: u64,
    pub folders_to_make: usize,
    /// Folders copied with everything in them, whose size is not in the byte counts.
    pub unsized_folders: usize,
    pub replaces: usize,
    pub conflicts: usize,
}

/// One copy for the transfer queue, and the step it carries out.
#[derive(Clone)]
pub struct PlannedTransfer {
    pub op_id: usize,
    pub request: TransferRequest,
    pub expected_destination: Option<VersionToken>,
}

impl PlannedTransfer {
    /// What the queue needs with the request: `base`, and that only the file seen when comparing is replaced.
    pub fn options(&self, base: JobOptions) -> JobOptions {
        JobOptions { expected_destination: self.expected_destination.clone(), ..base }
    }
}

/// What came of one step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpOutcome {
    Done,
    Skipped,
    Failed(String),
    NotRun,
}

/// What came of carrying out (some of) a plan, by step.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExecutionReport {
    pub outcomes: BTreeMap<usize, OpOutcome>,
}

impl ExecutionReport {
    /// Every step of `plan`, none run yet.
    pub fn for_plan(plan: &Plan) -> Self {
        Self { outcomes: plan.operations.iter().map(|o| (o.id, OpOutcome::NotRun)).collect() }
    }
    pub fn record(&mut self, id: usize, outcome: OpOutcome) {
        self.outcomes.insert(id, outcome);
    }
    /// How many steps ended each way: done, skipped, failed, not run.
    pub fn counts(&self) -> (usize, usize, usize, usize) {
        let mut c = (0, 0, 0, 0);
        for o in self.outcomes.values() {
            match o {
                OpOutcome::Done => c.0 += 1,
                OpOutcome::Skipped => c.1 += 1,
                OpOutcome::Failed(_) => c.2 += 1,
                OpOutcome::NotRun => c.3 += 1,
            }
        }
        c
    }
}

/// Makes the plan for these results. Nothing is done; nothing is ever removed.
pub fn plan(results: &[ComparedEntry], rules: &PlanRules) -> Plan {
    let mut out = Plan::default();
    for e in results {
        let conflict = |problem| PlanConflict {
            path: e.path.clone(),
            problem,
            left: e.left.clone(),
            right: e.right.clone(),
        };
        let to_right = match rules.direction {
            Direction::LeftToRight => Some(true),
            Direction::RightToLeft => Some(false),
            Direction::NewerWins => None,
        };
        match e.status {
            Status::Identical => {}
            Status::TypeMismatch => out.conflicts.push(conflict(Problem::TypeMismatch)),
            Status::ComparisonError if e.case_collision => {
                out.conflicts.push(conflict(Problem::CaseCollision))
            }
            Status::ComparisonError => {
                out.conflicts.push(conflict(Problem::ComparisonError(e.detail.clone().unwrap_or_default())));
            }
            Status::LeftOnly | Status::RightOnly => {
                let left = e.status == Status::LeftOnly;
                // What is on one side only goes to the other, unless the direction is the other way.
                if to_right.is_some_and(|r| r != left) {
                    continue;
                }
                let Some(source) = (if left { &e.left } else { &e.right }) else { continue };
                let folder = source.kind == EntryKind::Folder;
                let action = match (left, folder && e.contents == Some(0)) {
                    (true, true) => Action::MakeFolderRight,
                    (false, true) => Action::MakeFolderLeft,
                    (true, false) => Action::CopyToRight,
                    (false, false) => Action::CopyToLeft,
                };
                out.push(e, action, folder, None);
            }
            Status::LeftNewer | Status::RightNewer => {
                let left_newer = e.status == Status::LeftNewer;
                let from_left = to_right.unwrap_or(left_newer);
                let allowed = match rules.replace {
                    ReplaceRule::Never => false,
                    ReplaceRule::IfNewer => from_left == left_newer,
                    ReplaceRule::IfDifferent => true,
                };
                if allowed {
                    out.replace(e, from_left);
                } else if rules.replace == ReplaceRule::Never || to_right.is_none() {
                    out.conflicts.push(conflict(Problem::NotReplaced));
                }
            }
            Status::DifferentContent => match (to_right, rules.replace) {
                (_, ReplaceRule::Never) => out.conflicts.push(conflict(Problem::NotReplaced)),
                (Some(from_left), ReplaceRule::IfDifferent) => out.replace(e, from_left),
                _ => out.conflicts.push(conflict(Problem::CannotTellNewer)),
            },
            Status::Unverified => {
                if !rules.include_unverified {
                    continue;
                }
                match (to_right, rules.replace) {
                    (Some(from_left), ReplaceRule::IfDifferent) => out.replace(e, from_left),
                    (None, _) => out.conflicts.push(conflict(Problem::CannotTellNewer)),
                    _ => {}
                }
            }
        }
    }
    out
}

impl Plan {
    fn push(&mut self, e: &ComparedEntry, action: Action, folder: bool, expected: Option<VersionToken>) {
        let from = if action.to_right() { &e.left } else { &e.right };
        let bytes = from.as_ref().filter(|f| f.kind != EntryKind::Folder).map_or(0, |f| f.size);
        let replaces = expected.is_some();
        self.operations.push(PlannedOperation {
            id: self.operations.len(),
            path: e.path.clone(),
            action,
            bytes,
            folder,
            replaces,
            expected_destination: expected,
        });
        self.total_bytes = self.total_bytes.saturating_add(bytes);
        if matches!(action, Action::CopyToRight | Action::CopyToLeft) {
            self.file_count += 1;
        }
        if replaces {
            self.replace_count += 1;
        }
    }

    fn replace(&mut self, e: &ComparedEntry, from_left: bool) {
        let there = if from_left { &e.right } else { &e.left };
        let expected = there.as_ref().map(VersionToken::from_entry);
        let action = if from_left { Action::CopyToRight } else { Action::CopyToLeft };
        self.push(e, action, false, expected);
    }

    /// The plan in numbers.
    pub fn preview(&self) -> Preview {
        let mut p =
            Preview { conflicts: self.conflicts.len(), replaces: self.replace_count, ..Preview::default() };
        for o in &self.operations {
            match o.action {
                Action::CopyToRight => {
                    p.copies_to_right += 1;
                    p.bytes_to_right = p.bytes_to_right.saturating_add(o.bytes);
                }
                Action::CopyToLeft => {
                    p.copies_to_left += 1;
                    p.bytes_to_left = p.bytes_to_left.saturating_add(o.bytes);
                }
                Action::MakeFolderRight | Action::MakeFolderLeft => p.folders_to_make += 1,
            }
            if o.folder && matches!(o.action, Action::CopyToRight | Action::CopyToLeft) {
                p.unsized_folders += 1;
            }
        }
        p
    }

    /// Only the steps a person picked; the conflicts stay for them to see. Steps keep their ids.
    pub fn select(&self, ids: &[usize]) -> Plan {
        let mut out = Plan { conflicts: self.conflicts.clone(), ..Plan::default() };
        for o in self.operations.iter().filter(|o| ids.contains(&o.id)) {
            out.total_bytes = out.total_bytes.saturating_add(o.bytes);
            if matches!(o.action, Action::CopyToRight | Action::CopyToLeft) {
                out.file_count += 1;
            }
            if o.replaces {
                out.replace_count += 1;
            }
            out.operations.push(o.clone());
        }
        out
    }

    /// The empty folders to make, each after the one it is in: (step, made on the right, path below the roots).
    pub fn folders_to_make(&self) -> Vec<(usize, bool, String)> {
        let mut found: Vec<(usize, bool, String)> = self
            .operations
            .iter()
            .filter(|o| matches!(o.action, Action::MakeFolderRight | Action::MakeFolderLeft))
            .map(|o| (o.id, o.action == Action::MakeFolderRight, o.path.clone()))
            .collect();
        found.sort_by(|a, b| a.2.split('/').count().cmp(&b.2.split('/').count()).then(a.2.cmp(&b.2)));
        found
    }

    /// The copies, as requests for the transfer queue. A copy that replaces overwrites what is there; any other
    /// skips a file that turned up meanwhile. The folders a copy goes into are on both sides already: the
    /// comparison only went into folders that are.
    pub fn requests(
        &self,
        left: Arc<dyn FileSystem>,
        left_root: &str,
        right: Arc<dyn FileSystem>,
        right_root: &str,
        preserve_dates: bool,
    ) -> Vec<PlannedTransfer> {
        let at = |root: &str, path: &str| if path.is_empty() { root.to_string() } else { join(root, path) };
        self.operations
            .iter()
            .filter_map(|o| {
                let (from, from_root, to, to_root) = match o.action {
                    Action::CopyToRight => (&left, left_root, &right, right_root),
                    Action::CopyToLeft => (&right, right_root, &left, left_root),
                    Action::MakeFolderRight | Action::MakeFolderLeft => return None,
                };
                let request = TransferRequest {
                    from: from.clone(),
                    from_path: at(from_root, &o.path),
                    to: to.clone(),
                    to_path: at(to_root, &o.path),
                    policy: if o.replaces { ConflictPolicy::Overwrite } else { ConflictPolicy::Skip },
                    preserve_dates,
                };
                Some(PlannedTransfer {
                    op_id: o.id,
                    request,
                    expected_destination: o.expected_destination.clone(),
                })
            })
            .collect()
    }
}
