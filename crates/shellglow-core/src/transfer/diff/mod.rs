// SPDX-License-Identifier: GPL-3.0-only
//! Comparing two folders, on any two places, and planning what a person may choose to copy between them.
//!
//! Comparing only looks: nothing is ever written, moved or removed. The walk goes one folder at a time and hands
//! each result to the caller as it is found, so only one pair of listings is held at once. What was really
//! compared is said for every entry ([`Basis`]): two files are called [`Status::Identical`] only when their
//! contents, or their size and date, were compared; a match of size alone is [`Status::Unverified`].
//!
//! [`plan`] turns results into a [`Plan`] of copies: a dry run to show, pick from and hand to the queue. A plan
//! never removes anything.

mod plan;
#[cfg(test)]
mod tests;

pub use plan::{
    Action, Direction, ExecutionReport, OpOutcome, Plan, PlanConflict, PlanRules, PlannedOperation,
    PlannedTransfer, Preview, Problem, ReplaceRule, plan,
};

use crate::fs::{Entry, EntryKind, FileSystem, join};
use crate::tools::Cancel;
use crate::transfer::pattern::Filter;
use crate::transfer::queue::CHUNK;
use crate::transfer::version::{Sameness, VersionToken};
use crate::{Error, Result};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};

/// What is compared between two files that are on both sides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Criteria {
    pub size: bool,
    /// Modification dates, within [`CompareOptions::timestamp_tolerance`].
    pub timestamp: bool,
    /// A SHA-256 of each side, read in full from both places.
    pub checksum: bool,
    /// The bytes of both sides, side by side; stops at the first difference.
    pub content: bool,
}

impl Default for Criteria {
    fn default() -> Self {
        Self { size: true, timestamp: true, checksum: false, content: false }
    }
}

/// What is done with symbolic links.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SymlinkPolicy {
    /// Left out, as if they were not there.
    #[default]
    Skip,
    /// Compared as links: by where they point, where the place can tell.
    AsLinks,
    /// A link to a file is compared as that file. A link to a folder is never followed, and is reported.
    FollowFiles,
}

/// Whether names that differ only in capital letters are one name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CaseMode {
    Sensitive,
    Insensitive,
    /// Insensitive when either place ignores case.
    #[default]
    Auto,
}

#[derive(Clone, Debug)]
pub struct CompareOptions {
    /// Go into folders that are on both sides.
    pub recursive: bool,
    pub criteria: Criteria,
    pub filter: Filter,
    /// Seconds two dates may differ by and still be one date; places round them.
    pub timestamp_tolerance: i64,
    /// Include names that start with `.`.
    pub include_hidden: bool,
    pub symlinks: SymlinkPolicy,
    pub case: CaseMode,
    /// Report folders on one side that hold nothing; otherwise they are left out.
    pub empty_folders: bool,
    /// List what a folder on one side only holds, to say whether it may be copied whole. Without it, such a folder
    /// is one result that always counts as [`ComparedEntry::split`], and [`Self::empty_folders`] isn't looked at.
    pub look_into_one_sided: bool,
    /// The most entries both sides may hold together.
    pub max_entries: usize,
    /// How deep folders are gone into.
    pub max_depth: usize,
}

impl Default for CompareOptions {
    fn default() -> Self {
        Self {
            recursive: true,
            criteria: Criteria::default(),
            filter: Filter::default(),
            timestamp_tolerance: 2,
            include_hidden: true,
            symlinks: SymlinkPolicy::default(),
            case: CaseMode::default(),
            empty_folders: true,
            look_into_one_sided: true,
            max_entries: 1_000_000,
            max_depth: 128,
        }
    }
}

/// How one name compares.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Status {
    Identical,
    LeftOnly,
    RightOnly,
    LeftNewer,
    RightNewer,
    /// The contents differ and the dates don't say which is newer.
    DifferentContent,
    /// A folder on one side, a file (or link) on the other.
    TypeMismatch,
    /// It could not be compared: see [`ComparedEntry::detail`].
    ComparisonError,
    /// Nothing that proves them the same, or different, could be compared.
    Unverified,
}

impl Status {
    pub const ALL: [Status; 9] = [
        Status::Identical,
        Status::LeftOnly,
        Status::RightOnly,
        Status::LeftNewer,
        Status::RightNewer,
        Status::DifferentContent,
        Status::TypeMismatch,
        Status::ComparisonError,
        Status::Unverified,
    ];
}

/// What was really compared for one entry.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Basis {
    pub size: bool,
    pub timestamp: bool,
    pub checksum: bool,
    pub content: bool,
    /// Where two links point.
    pub link_target: bool,
}

impl Basis {
    /// Whether anything at all was compared.
    pub fn any(&self) -> bool {
        self.size || self.timestamp || self.checksum || self.content || self.link_target
    }
}

/// One name, on one side or both, and how it compares.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComparedEntry {
    /// Below the compared folders, `/` between names, no leading `/`, as the left side spells it (or would).
    pub path: String,
    /// The same on the right side, which may spell it with other capital letters.
    pub right_path: String,
    pub status: Status,
    pub left: Option<Entry>,
    pub right: Option<Entry>,
    pub basis: Basis,
    /// Why it could not be compared, or what else is worth knowing.
    pub detail: Option<String>,
    /// For a folder on one side only: how many entries it holds directly.
    pub contents: Option<usize>,
    /// For a folder on one side only: something in it is left out by the options, or can't be copied as it is, so
    /// what it holds is reported entry by entry and the folder must not be copied whole.
    pub split: bool,
    /// The versions that were compared, for two files that are not the same.
    pub left_version: Option<VersionToken>,
    pub right_version: Option<VersionToken>,
    /// Two names on one side that become one when capital letters don't count.
    pub case_collision: bool,
}

/// What a comparison found, in numbers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    counts: BTreeMap<Status, usize>,
    /// Bytes in the files seen on each side.
    pub left_bytes: u64,
    pub right_bytes: u64,
    /// Entries listed on both sides together.
    pub entries: usize,
    /// Folder pairs gone into.
    pub folders: usize,
    /// It was stopped before the end; what was found so far was reported.
    pub cancelled: bool,
}

impl Summary {
    pub fn count(&self, status: Status) -> usize {
        self.counts.get(&status).copied().unwrap_or(0)
    }
    /// Entries that are not [`Status::Identical`].
    pub fn differences(&self) -> usize {
        self.counts.iter().filter(|(s, _)| **s != Status::Identical).map(|(_, n)| n).sum()
    }
    fn add(&mut self, status: Status) {
        *self.counts.entry(status).or_default() += 1;
    }
}

/// Compares two folders and hands each result to `sink` as it is found. Folders are walked one at a time; files
/// are read only when the criteria ask for checksums or contents. Cancelling ends the walk at the next entry, or
/// in the middle of a listing or a read, with [`Summary::cancelled`] set.
pub async fn compare_tree(
    left: &dyn FileSystem,
    left_path: &str,
    right: &dyn FileSystem,
    right_path: &str,
    opts: &CompareOptions,
    cancel: &Cancel,
    sink: &mut (dyn FnMut(ComparedEntry) + Send),
) -> Result<Summary> {
    for (fs, path) in [(left, left_path), (right, right_path)] {
        // A place that can't see through a link, as some FTP servers, says so when the folder is listed.
        if fs.stat(path).await?.kind == EntryKind::File {
            return Err(Error::Invalid(format!("{path} is not a folder")));
        }
    }
    let ignore_case = match opts.case {
        CaseMode::Sensitive => false,
        CaseMode::Insensitive => true,
        CaseMode::Auto => left.ignores_case() || right.ignores_case(),
    };
    let walker =
        Walker { left, right, left_root: left_path, right_root: right_path, opts, cancel, ignore_case };
    let mut summary = Summary::default();
    let mut emit = |summary: &mut Summary, e: ComparedEntry| {
        summary.add(e.status);
        sink(e);
    };
    let mut todo: Vec<(At, usize)> = vec![(At::default(), 0)];
    while let Some((below, depth)) = todo.pop() {
        let (la, ra) = (walker.at(true, &below), walker.at(false, &below));
        let listed = cancel.guard(async { tokio::try_join!(left.list(&la), right.list(&ra)) }).await;
        let (a, b) = match listed {
            Err(_) => {
                summary.cancelled = true;
                return Ok(summary);
            }
            Ok(Ok(both)) => both,
            Ok(Err(e)) if below.left.is_empty() => return Err(e),
            Ok(Err(e)) => {
                emit(&mut summary, error_entry(&below, None, None, &e.to_string()));
                continue;
            }
        };
        summary.folders += 1;
        summary.entries = summary.entries.saturating_add(a.len()).saturating_add(b.len());
        if summary.entries > opts.max_entries {
            return Err(too_many());
        }
        let mut deeper = Vec::new();
        for item in walker.pair(&below, a, b) {
            if cancel.is_cancelled() {
                summary.cancelled = true;
                return Ok(summary);
            }
            let found = match item {
                Paired::Collision(e) => vec![*e],
                Paired::Both(at, l, r) => {
                    match walker.judge(&at, l, r, depth, &mut deeper, &mut summary.entries).await {
                        Ok(found) => found,
                        Err(Error::Cancelled) => {
                            summary.cancelled = true;
                            return Ok(summary);
                        }
                        Err(e) => return Err(e),
                    }
                }
            };
            for e in found {
                if cancel.is_cancelled() {
                    summary.cancelled = true;
                    return Ok(summary);
                }
                if !e.case_collision {
                    if let Some(l) = e.left.as_ref().filter(|l| l.kind != EntryKind::Folder) {
                        summary.left_bytes = summary.left_bytes.saturating_add(l.size);
                    }
                    if let Some(r) = e.right.as_ref().filter(|r| r.kind != EntryKind::Folder) {
                        summary.right_bytes = summary.right_bytes.saturating_add(r.size);
                    }
                }
                emit(&mut summary, e);
            }
        }
        // Walked in name order: the first one is taken next.
        todo.extend(deeper.into_iter().rev());
    }
    summary.cancelled = cancel.is_cancelled();
    Ok(summary)
}

fn too_many() -> Error {
    Error::Invalid("there are too many files to compare".into())
}

/// [`compare_tree`], with every result gathered and sorted by path.
pub async fn compare(
    left: &dyn FileSystem,
    left_path: &str,
    right: &dyn FileSystem,
    right_path: &str,
    opts: &CompareOptions,
    cancel: &Cancel,
) -> Result<(Vec<ComparedEntry>, Summary)> {
    let mut found = Vec::new();
    let summary =
        compare_tree(left, left_path, right, right_path, opts, cancel, &mut |e| found.push(e)).await?;
    found.sort_by(|a, b| a.path.cmp(&b.path));
    Ok((found, summary))
}

/// Where something is below the compared folders, as each side spells it.
#[derive(Clone, Debug, Default)]
struct At {
    left: String,
    right: String,
}

impl At {
    fn child(&self, left: &str, right: &str) -> At {
        At { left: below_join(&self.left, left), right: below_join(&self.right, right) }
    }
}

fn entry(at: &At, status: Status, left: Option<Entry>, right: Option<Entry>) -> ComparedEntry {
    ComparedEntry {
        path: at.left.clone(),
        right_path: at.right.clone(),
        status,
        left,
        right,
        basis: Basis::default(),
        detail: None,
        contents: None,
        split: false,
        left_version: None,
        right_version: None,
        case_collision: false,
    }
}

fn error_entry(at: &At, left: Option<Entry>, right: Option<Entry>, why: &str) -> ComparedEntry {
    ComparedEntry { detail: Some(why.to_string()), ..entry(at, Status::ComparisonError, left, right) }
}

// Short-lived, and nearly always the larger one.
#[allow(clippy::large_enum_variant)]
enum Paired {
    Both(At, Option<Entry>, Option<Entry>),
    Collision(Box<ComparedEntry>),
}

/// The most names a message about names that fold together holds.
const NAMES_SHOWN: usize = 5;

struct Walker<'a> {
    left: &'a dyn FileSystem,
    right: &'a dyn FileSystem,
    left_root: &'a str,
    right_root: &'a str,
    opts: &'a CompareOptions,
    cancel: &'a Cancel,
    ignore_case: bool,
}

fn below_join(below: &str, name: &str) -> String {
    if below.is_empty() { name.to_string() } else { join(below, name) }
}

impl Walker<'_> {
    /// The full path on one side of something below the compared folders.
    fn at(&self, left: bool, at: &At) -> String {
        let (root, below) = if left { (self.left_root, &at.left) } else { (self.right_root, &at.right) };
        if below.is_empty() { root.to_string() } else { join(root, below) }
    }

    fn fs(&self, left: bool) -> &dyn FileSystem {
        if left { self.left } else { self.right }
    }

    /// Whether an entry is looked at at all.
    fn wanted(&self, below: &At, e: &Entry) -> bool {
        if !self.opts.include_hidden && e.name.starts_with('.') {
            return false;
        }
        if e.kind == EntryKind::Link && self.opts.symlinks == SymlinkPolicy::Skip {
            return false;
        }
        // The patterns see one spelling, the left one, so both sides are judged alike.
        let path = below_join(&below.left, &e.name);
        match e.kind {
            EntryKind::Folder => !self.opts.filter.excludes(&path),
            _ => self.opts.filter.takes_file(&path),
        }
    }

    /// Lines up both listings by name. Names that fold into one on the same side are reported, not merged.
    fn pair(&self, below: &At, a: Vec<Entry>, b: Vec<Entry>) -> Vec<Paired> {
        let key = |name: &str| if self.ignore_case { name.to_lowercase() } else { name.to_string() };
        let mut both: BTreeMap<String, (Vec<Entry>, Vec<Entry>)> = BTreeMap::new();
        for e in a.into_iter().filter(|e| self.wanted(below, e)) {
            both.entry(key(&e.name)).or_default().0.push(e);
        }
        for e in b.into_iter().filter(|e| self.wanted(below, e)) {
            both.entry(key(&e.name)).or_default().1.push(e);
        }
        let mut out = Vec::with_capacity(both.len());
        for (_, (mut l, mut r)) in both {
            if l.len() > 1 || r.len() > 1 {
                for (side, list) in [("left", &l), ("right", &r)] {
                    if list.len() < 2 {
                        continue;
                    }
                    let names: Vec<&str> = list.iter().take(NAMES_SHOWN).map(|e| e.name.as_str()).collect();
                    let more = match list.len().saturating_sub(NAMES_SHOWN) {
                        0 => String::new(),
                        n => format!(" and {n} more"),
                    };
                    let why = format!(
                        "on the {side}, {}{more} differ only in capital letters, which don't count here",
                        names.join(", ")
                    );
                    for e in list {
                        let (left, right) =
                            if side == "left" { (Some(e.clone()), None) } else { (None, Some(e.clone())) };
                        let mut entry = error_entry(&below.child(&e.name, &e.name), left, right, &why);
                        entry.case_collision = true;
                        out.push(Paired::Collision(Box::new(entry)));
                    }
                }
                continue;
            }
            let (l, r) = (l.pop(), r.pop());
            // What is on one side only would have that side's name on the other.
            let at = match (&l, &r) {
                (Some(l), Some(r)) => below.child(&l.name, &r.name),
                (Some(e), None) | (None, Some(e)) => below.child(&e.name, &e.name),
                (None, None) => continue,
            };
            out.push(Paired::Both(at, l, r));
        }
        out
    }

    /// Through a link, by the link policy: the entry to compare, or why it can't be.
    async fn through(&self, left: bool, path: &At, e: Entry) -> std::result::Result<Entry, String> {
        if e.kind != EntryKind::Link || self.opts.symlinks != SymlinkPolicy::FollowFiles {
            return Ok(e);
        }
        match self.fs(left).stat(&self.at(left, path)).await {
            Ok(real) if real.kind == EntryKind::Folder => Err("a link to a folder is not followed".into()),
            Ok(real) => Ok(Entry { name: e.name, kind: EntryKind::File, ..real }),
            Err(error) => Err(format!("the link leads nowhere that can be read: {error}")),
        }
    }

    /// Something that is on one side only, and is no folder. A link followed to a folder is not offered as a file.
    async fn lone(&self, left: bool, at: &At, e: Entry) -> ComparedEntry {
        let status = if left { Status::LeftOnly } else { Status::RightOnly };
        let (status, e, detail) = match self.through(left, at, e.clone()).await {
            Ok(real) => (status, real, None),
            Err(why) => (Status::Unverified, e, Some(why)),
        };
        let (l, r) = if left { (Some(e), None) } else { (None, Some(e)) };
        ComparedEntry { detail, ..entry(at, status, l, r) }
    }

    /// A folder that is on one side only. It is one result when all it holds may be copied with it; otherwise it
    /// and what it holds are results of their own ([`ComparedEntry::split`]).
    async fn lone_folder(
        &self,
        left: bool,
        top: &At,
        e: Entry,
        depth: usize,
        entries: &mut usize,
    ) -> Result<Vec<ComparedEntry>> {
        let status = if left { Status::LeftOnly } else { Status::RightOnly };
        let one = |at: &At, e: Entry| {
            let (l, r) = if left { (Some(e), None) } else { (None, Some(e)) };
            entry(at, status, l, r)
        };
        if !self.opts.look_into_one_sided {
            return Ok(vec![ComparedEntry { split: true, ..one(top, e) }]);
        }
        let (mut files, mut folders) = (Vec::new(), Vec::new());
        let mut split = false;
        let mut todo = vec![(top.clone(), e, depth + 1)];
        while let Some((at, e, depth)) = todo.pop() {
            let mut folder = one(&at, e);
            let path = self.at(left, &at);
            let listed = if depth > self.opts.max_depth {
                Err(Error::Invalid("the folders go too deep".into()))
            } else {
                self.cancel.guard(self.fs(left).list(&path)).await?
            };
            let inside = match listed {
                Ok(inside) => inside,
                Err(error) => {
                    split = true;
                    folder.status = Status::ComparisonError;
                    folder.detail = Some(format!("its contents could not be listed: {error}"));
                    files.push(folder);
                    continue;
                }
            };
            *entries = entries.saturating_add(inside.len());
            if *entries > self.opts.max_entries {
                return Err(too_many());
            }
            folder.contents = Some(inside.len());
            folders.push(folder);
            for e in inside {
                if !self.wanted(&at, &e) {
                    split = true;
                    continue;
                }
                let child = at.child(&e.name, &e.name);
                if e.kind == EntryKind::Folder {
                    todo.push((child, e, depth + 1));
                    continue;
                }
                // A link is judged by the link policy, which copying a whole folder knows nothing of.
                split |= e.kind == EntryKind::Link;
                files.push(self.cancel.guard(self.lone(left, &child, e)).await?);
            }
        }
        if !split {
            let top = folders.into_iter().next();
            return Ok(top
                .filter(|f| f.contents != Some(0) || self.opts.empty_folders)
                .into_iter()
                .collect());
        }
        // Folders that hold nothing wanted are not reported: what they hold was left out, so they are too.
        let empty = |f: &&ComparedEntry| f.contents == Some(0) && self.opts.empty_folders;
        let mut needed: HashSet<String> = HashSet::new();
        for e in files.iter().chain(folders.iter().filter(empty)) {
            if e.contents == Some(0) {
                needed.insert(e.path.clone());
            }
            let mut path = e.path.as_str();
            while let Some((up, _)) = path.rsplit_once('/') {
                if !needed.insert(up.to_string()) {
                    break;
                }
                path = up;
            }
        }
        let mut found: Vec<ComparedEntry> = folders
            .into_iter()
            .filter(|f| needed.contains(&f.path))
            .map(|f| ComparedEntry { split: true, ..f })
            .collect();
        found.append(&mut files);
        found.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(found)
    }

    /// How one name compares; nothing for what is not reported. Folders on both sides are put in `deeper`.
    async fn judge(
        &self,
        at: &At,
        l: Option<Entry>,
        r: Option<Entry>,
        depth: usize,
        deeper: &mut Vec<(At, usize)>,
        entries: &mut usize,
    ) -> Result<Vec<ComparedEntry>> {
        let (l, r) = match (l, r) {
            (Some(l), Some(r)) => (l, r),
            (None, None) => return Ok(Vec::new()),
            (Some(e), None) if e.kind == EntryKind::Folder => {
                return self.lone_folder(true, at, e, depth, entries).await;
            }
            (None, Some(e)) if e.kind == EntryKind::Folder => {
                return self.lone_folder(false, at, e, depth, entries).await;
            }
            (Some(e), None) => return Ok(vec![self.cancel.guard(self.lone(true, at, e)).await?]),
            (None, Some(e)) => return Ok(vec![self.cancel.guard(self.lone(false, at, e)).await?]),
        };
        let folders = (l.kind == EntryKind::Folder, r.kind == EntryKind::Folder);
        if folders == (true, true) {
            if !self.opts.recursive {
                let mut found = entry(at, Status::Unverified, Some(l), Some(r));
                found.detail = Some("folders are not gone into".into());
                return Ok(vec![found]);
            }
            if depth + 1 > self.opts.max_depth {
                return Ok(vec![error_entry(at, Some(l), Some(r), "the folders go too deep")]);
            }
            deeper.push((at.clone(), depth + 1));
            return Ok(Vec::new());
        }
        if folders.0 != folders.1 {
            return Ok(vec![entry(at, Status::TypeMismatch, Some(l), Some(r))]);
        }
        if l.kind == EntryKind::Link
            && r.kind == EntryKind::Link
            && self.opts.symlinks == SymlinkPolicy::AsLinks
        {
            return Ok(vec![self.cancel.guard(self.links(at, l, r)).await?]);
        }
        if (l.kind == EntryKind::Link) != (r.kind == EntryKind::Link)
            && self.opts.symlinks == SymlinkPolicy::AsLinks
        {
            return Ok(vec![entry(at, Status::TypeMismatch, Some(l), Some(r))]);
        }
        let followed =
            async { tokio::join!(self.through(true, at, l.clone()), self.through(false, at, r.clone())) };
        let (lf, rf) = self.cancel.guard(followed).await?;
        let (lf, rf) = match (lf, rf) {
            (Ok(a), Ok(b)) => (a, b),
            (Err(why), _) | (_, Err(why)) => {
                let mut found = entry(at, Status::Unverified, Some(l), Some(r));
                found.detail = Some(why);
                return Ok(vec![found]);
            }
        };
        self.files(at, lf, rf).await.map(|found| vec![found])
    }

    async fn links(&self, at: &At, l: Entry, r: Entry) -> ComparedEntry {
        let (la, ra) = (self.at(true, at), self.at(false, at));
        let (a, b) = tokio::join!(self.left.read_link(&la), self.right.read_link(&ra));
        let mut found = entry(at, Status::Unverified, Some(l), Some(r));
        match (a, b) {
            (Ok(a), Ok(b)) => {
                found.basis.link_target = true;
                found.status = if a == b { Status::Identical } else { Status::DifferentContent };
            }
            (Err(Error::Unsupported(why)), _) | (_, Err(Error::Unsupported(why))) => found.detail = Some(why),
            (Err(e), _) | (_, Err(e)) => {
                found.status = Status::ComparisonError;
                found.detail = Some(e.to_string());
            }
        }
        found
    }

    /// The strongest version a file's place can tell, which has to be the one that was listed.
    async fn version(&self, left: bool, at: &At, listed: &Entry) -> Result<VersionToken> {
        let path = self.at(left, at);
        let listed = VersionToken::from_entry(listed);
        match self.fs(left).version(&path).await {
            Ok(now) if now.compare(&listed) == Sameness::Changed => {
                Err(Error::Invalid(format!("{path} changed while it was compared")))
            }
            Err(Error::Unsupported(_)) => Ok(listed),
            other => other,
        }
    }

    async fn versions(&self, at: &At, l: &Entry, r: &Entry) -> Result<(VersionToken, VersionToken)> {
        let both = async { tokio::try_join!(self.version(true, at, l), self.version(false, at, r)) };
        self.cancel.guard(both).await?
    }

    /// Two files: by size, date, checksum and contents, as asked.
    async fn files(&self, path: &At, l: Entry, r: Entry) -> Result<ComparedEntry> {
        let c = self.opts.criteria;
        let mut basis = Basis::default();
        let mut detail = None;
        let looks_at_bytes = c.checksum || c.content;
        let mut versions = None;
        // A different size means different contents whichever criteria were chosen.
        let mut different = if c.size || looks_at_bytes {
            basis.size = true;
            Some(l.size != r.size)
        } else {
            None
        };
        if looks_at_bytes && different == Some(false) {
            // Taken before the bytes are read: a change while reading then shows when the plan is carried out.
            match self.versions(path, &l, &r).await {
                Ok(both) => versions = Some(both),
                Err(Error::Cancelled) => return Err(Error::Cancelled),
                Err(e) => return Ok(error_entry(path, Some(l), Some(r), &e.to_string())),
            }
            let (lp, rp) = (self.at(true, path), self.at(false, path));
            let found = if c.content {
                basis.content = true;
                same_bytes(self.left, &lp, self.right, &rp, l.size, self.cancel).await
            } else {
                basis.checksum = true;
                let (a, b) = (
                    sha256(self.left, &lp, l.size, self.cancel).await,
                    sha256(self.right, &rp, r.size, self.cancel).await,
                );
                match (a, b) {
                    (Ok(a), Ok(b)) => Ok(a == b),
                    (Err(e), _) | (_, Err(e)) => Err(e),
                }
            };
            match found {
                Ok(same) => different = Some(!same),
                Err(Error::Cancelled) => return Err(Error::Cancelled),
                Err(e) => {
                    return Ok(ComparedEntry {
                        basis,
                        ..error_entry(path, Some(l), Some(r), &e.to_string())
                    });
                }
            }
        }
        let newer = if c.timestamp {
            match (l.modified, r.modified) {
                (Some(a), Some(b)) => {
                    basis.timestamp = true;
                    let tolerance = self.opts.timestamp_tolerance.max(0);
                    if a > b.saturating_add(tolerance) {
                        Some(Status::LeftNewer)
                    } else if b > a.saturating_add(tolerance) {
                        Some(Status::RightNewer)
                    } else {
                        None
                    }
                }
                _ => {
                    detail = Some("a date is missing, so dates were not compared".to_string());
                    None
                }
            }
        } else {
            None
        };
        let status = match (different, newer) {
            // The bytes were compared and are the same: the dates don't change that.
            (Some(false), _) if basis.content || basis.checksum => Status::Identical,
            (Some(true), Some(newer)) => newer,
            (Some(true), None) => Status::DifferentContent,
            (_, Some(newer)) => newer,
            // Same size and a date within the tolerance.
            (Some(false), None) if basis.timestamp => Status::Identical,
            // The same size alone, or nothing compared, proves nothing.
            _ => Status::Unverified,
        };
        if status == Status::Identical {
            return Ok(ComparedEntry { basis, detail, ..entry(path, status, Some(l), Some(r)) });
        }
        let (left, right) = match versions {
            Some(both) => both,
            None => match self.versions(path, &l, &r).await {
                Ok(both) => both,
                Err(Error::Cancelled) => return Err(Error::Cancelled),
                Err(e) => return Ok(error_entry(path, Some(l), Some(r), &e.to_string())),
            },
        };
        Ok(ComparedEntry {
            basis,
            detail,
            left_version: Some(left),
            right_version: Some(right),
            ..entry(path, status, Some(l), Some(r))
        })
    }
}

/// The most a file may hold beyond its listed size while it is read for comparing.
const GROWTH: u64 = 4 * CHUNK as u64;

/// Reads a piece, or stops waiting for it when cancelled.
async fn piece(fs: &dyn FileSystem, path: &str, at: u64, cancel: &Cancel) -> Result<Vec<u8>> {
    cancel.guard(fs.read(path, at, CHUNK)).await?
}

/// The SHA-256 of a whole file, read in pieces; stops when cancelled.
async fn sha256(fs: &dyn FileSystem, path: &str, size: u64, cancel: &Cancel) -> Result<[u8; 32]> {
    let mut hash = Sha256::new();
    let mut at = 0u64;
    let limit = size.saturating_add(GROWTH);
    loop {
        let data = match piece(fs, path, at, cancel).await {
            Ok(data) => data,
            Err(e) => {
                fs.done_reading(path).await;
                return Err(e);
            }
        };
        if data.is_empty() {
            break;
        }
        at = at.saturating_add(data.len() as u64);
        if at > limit {
            fs.done_reading(path).await;
            return Err(Error::Invalid(format!("{path} keeps growing while it is read")));
        }
        hash.update(&data);
    }
    Ok(hash.finalize().into())
}

/// Whether two files hold the same bytes, read side by side; stops at the first difference.
async fn same_bytes(
    a: &dyn FileSystem,
    ap: &str,
    b: &dyn FileSystem,
    bp: &str,
    size: u64,
    cancel: &Cancel,
) -> Result<bool> {
    let limit = size.saturating_add(GROWTH);
    let (mut abuf, mut bbuf): (Vec<u8>, Vec<u8>) = (Vec::new(), Vec::new());
    let (mut aat, mut bat) = (0u64, 0u64);
    let (mut aend, mut bend) = (false, false);
    let result = loop {
        if abuf.is_empty() && !aend {
            abuf = match piece(a, ap, aat, cancel).await {
                Ok(data) => data,
                Err(e) => break Err(e),
            };
            aat = aat.saturating_add(abuf.len() as u64);
            aend = abuf.is_empty();
        }
        if bbuf.is_empty() && !bend {
            bbuf = match piece(b, bp, bat, cancel).await {
                Ok(data) => data,
                Err(e) => break Err(e),
            };
            bat = bat.saturating_add(bbuf.len() as u64);
            bend = bbuf.is_empty();
        }
        if aat > limit || bat > limit {
            break Err(Error::Invalid("a file keeps growing while it is read".into()));
        }
        match (abuf.is_empty(), bbuf.is_empty()) {
            (true, true) => break Ok(true),
            // One ended before the other.
            (true, false) | (false, true) => break Ok(false),
            _ => {}
        }
        let n = abuf.len().min(bbuf.len());
        if abuf.get(..n) != bbuf.get(..n) {
            break Ok(false);
        }
        abuf.drain(..n);
        bbuf.drain(..n);
    };
    // Whatever was left open for a next piece is let go of.
    if !matches!(result, Ok(true)) {
        a.done_reading(ap).await;
        b.done_reading(bp).await;
    }
    result
}
