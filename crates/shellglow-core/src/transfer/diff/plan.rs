// SPDX-License-Identifier: GPL-3.0-only
//! What a person may choose to copy after comparing two folders: a dry run, never carried out by itself, and
//! never a removal.

use super::{ComparedEntry, Status};
use crate::fs::{Entry, EntryKind, FileSystem, VersionToken, join};
use crate::transfer::queue::{ConflictPolicy, JobOptions, TransferRequest};
use crate::transfer::version::Strength;
use std::collections::{BTreeMap, HashSet};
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
    /// A folder that is on the left only: an empty one, or one whose contents are steps of their own.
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
    /// Below the compared folders, as the left side spells it.
    pub path: String,
    /// The same as the right side spells it.
    pub right_path: String,
    pub action: Action,
    /// The size of the file copied; 0 for a folder, whose contents were not walked.
    pub bytes: u64,
    /// A folder copied with everything in it: its size is not known before it is copied.
    pub folder: bool,
    /// It takes the place of a file there.
    pub replaces: bool,
    /// The file it replaces, as it was when compared: to check that it has not changed since.
    pub expected_destination: Option<VersionToken>,
    /// The file that replaces it, as it was when compared.
    pub expected_source: Option<VersionToken>,
    /// The place can't show for sure that the file to replace is still the one compared (it tells only size and
    /// date to the second, or less), so the queue asks the person before replacing it.
    pub asks: bool,
}

/// Why a name is left for the person to decide.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    TypeMismatch,
    ComparisonError(String),
    /// Both differ, and the dates can't say which is newer.
    CannotTellNewer,
    CaseCollision,
    /// A link: copying would copy what it leads to, not the link.
    LinkNotCopied,
    /// Two folders that were not gone into.
    NotCompared,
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
    /// Those of them the person is asked about again ([`PlannedOperation::asks`]).
    pub asks: usize,
    pub conflicts: usize,
}

/// One copy for the transfer queue, and the step it carries out.
#[derive(Clone)]
pub struct PlannedTransfer {
    pub op_id: usize,
    pub request: TransferRequest,
    pub expected_destination: Option<VersionToken>,
    pub expected_source: Option<VersionToken>,
}

impl PlannedTransfer {
    /// What the queue needs with the request: `base`, that only the file seen when comparing is replaced and only
    /// by the one seen, and that the source stays: a plan only copies.
    pub fn options(&self, base: JobOptions) -> JobOptions {
        JobOptions {
            expected_destination: self.expected_destination.clone(),
            expected_source: self.expected_source.clone(),
            move_source: false,
            ..base
        }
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
                if source.kind == EntryKind::Link {
                    out.conflicts.push(conflict(Problem::LinkNotCopied));
                    continue;
                }
                let folder = source.kind == EntryKind::Folder;
                let action = match (left, folder && (e.split || e.contents == Some(0))) {
                    (true, true) => Action::MakeFolderRight,
                    (false, true) => Action::MakeFolderLeft,
                    (true, false) => Action::CopyToRight,
                    (false, false) => Action::CopyToLeft,
                };
                out.push(e, action, folder, None, None);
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
            Status::DifferentContent if any(e, EntryKind::Link) => {
                out.conflicts.push(conflict(Problem::LinkNotCopied));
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
                // Only a file on both sides can be replaced by a file.
                if any(e, EntryKind::Folder) {
                    out.conflicts.push(conflict(Problem::NotCompared));
                    continue;
                }
                if any(e, EntryKind::Link) || e.left.is_none() || e.right.is_none() {
                    out.conflicts.push(conflict(Problem::LinkNotCopied));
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

/// Whether a change soon after the comparison could go unseen: a date to the second, or none. A finer date is
/// enough, also on Windows, where the file's own number isn't available: it misses only a change of the same size
/// within the same few milliseconds as the one before.
fn coarse(v: &VersionToken) -> bool {
    v.strength < Strength::Moderate && v.nanos.is_none()
}

/// Whether either side of this is such an entry.
fn any(e: &ComparedEntry, kind: EntryKind) -> bool {
    [&e.left, &e.right].into_iter().flatten().any(|x| x.kind == kind)
}

impl Plan {
    fn push(
        &mut self,
        e: &ComparedEntry,
        action: Action,
        folder: bool,
        expected: Option<VersionToken>,
        source: Option<VersionToken>,
    ) {
        let from = if action.to_right() { &e.left } else { &e.right };
        let bytes = from.as_ref().filter(|f| f.kind != EntryKind::Folder).map_or(0, |f| f.size);
        let replaces = expected.is_some();
        self.operations.push(PlannedOperation {
            id: self.operations.len(),
            path: e.path.clone(),
            right_path: e.right_path.clone(),
            action,
            bytes,
            folder,
            replaces,
            asks: expected.as_ref().is_some_and(coarse),
            expected_destination: expected,
            expected_source: source,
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
        let seen = |version: &Option<VersionToken>, entry: &Option<Entry>| {
            version.clone().or_else(|| entry.as_ref().map(VersionToken::from_entry))
        };
        let (left, right) = (seen(&e.left_version, &e.left), seen(&e.right_version, &e.right));
        let (source, expected) = if from_left { (left, right) } else { (right, left) };
        let action = if from_left { Action::CopyToRight } else { Action::CopyToLeft };
        self.push(e, action, false, expected, source);
    }

    /// The plan in numbers.
    pub fn preview(&self) -> Preview {
        let mut p =
            Preview { conflicts: self.conflicts.len(), replaces: self.replace_count, ..Preview::default() };
        for o in &self.operations {
            p.asks += usize::from(o.asks);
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
        let ids: HashSet<usize> = ids.iter().copied().collect();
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

    /// The folders to make before anything is copied, each after the one it is in: (step, made on the right, path
    /// below that side's root).
    pub fn folders_to_make(&self) -> Vec<(usize, bool, String)> {
        let mut found: Vec<(usize, bool, String)> = self
            .operations
            .iter()
            .filter(|o| matches!(o.action, Action::MakeFolderRight | Action::MakeFolderLeft))
            .map(|o| {
                let right = o.action == Action::MakeFolderRight;
                (o.id, right, if right { o.right_path.clone() } else { o.path.clone() })
            })
            .collect();
        found.sort_by(|a, b| a.2.split('/').count().cmp(&b.2.split('/').count()).then(a.2.cmp(&b.2)));
        found
    }

    /// The copies, as requests for the transfer queue. A copy that replaces overwrites what is there, or asks
    /// first where the place can't show that it is still the file compared; any other skips a file that turned up
    /// meanwhile. The folders a copy goes into are on both sides already, or are in [`Plan::folders_to_make`].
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
                let (l, r) = ((&left, at(left_root, &o.path)), (&right, at(right_root, &o.right_path)));
                let ((from, from_path), (to, to_path)) = match o.action {
                    Action::CopyToRight => (l, r),
                    Action::CopyToLeft => (r, l),
                    Action::MakeFolderRight | Action::MakeFolderLeft => return None,
                };
                let request = TransferRequest {
                    from: from.clone(),
                    from_path,
                    to: to.clone(),
                    to_path,
                    policy: match (o.replaces, o.asks) {
                        (true, true) => ConflictPolicy::Ask,
                        (true, false) => ConflictPolicy::Overwrite,
                        (false, _) => ConflictPolicy::Skip,
                    },
                    preserve_dates,
                };
                Some(PlannedTransfer {
                    op_id: o.id,
                    request,
                    expected_destination: o.expected_destination.clone(),
                    expected_source: o.expected_source.clone(),
                })
            })
            .collect()
    }
}
