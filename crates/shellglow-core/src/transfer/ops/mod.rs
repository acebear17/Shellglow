// SPDX-License-Identifier: GPL-3.0-only
//! File operations over any place files live: metadata, links, bounded reads and writes, searching, renaming in
//! bulk, changing permissions across folders and adding up their size.
//!
//! These are primitives. They do what they are asked on the [`FileSystem`] they are given and check nothing
//! else: enterprise policy, AI access rules and the audit record are the caller's to apply before calling them.
//! Whatever walks folders does it one folder at a time, keeping only the folders still to visit, so a tree is
//! never held in memory whole. Each walk can be stopped with a [`Cancel`] between folders and between items, and
//! goes no deeper than [`MAX_DEPTH`] nor further than [`MAX_ENTRIES`].

pub mod info;
pub mod permissions;
pub mod rename;
pub mod search;
pub mod size;
#[cfg(test)]
mod tests;

pub use info::{
    FileInfo, LinkInfo, link_info, list, make_folders, metadata, read_bounded, space, version, write_whole,
};
pub use permissions::{
    ModeChange, PermissionChange, PermissionPreview, PermissionReport, apply_permissions, preview_permissions,
};
pub use rename::{
    CaseChange, ExtensionChange, NumberPosition, RenameIssue, RenameOptions, RenamePreview, RenameResult,
    RenameRule, apply, preview,
};
pub use search::{Found, NameMatch, SearchQuery, SearchSummary, search};
pub use size::{FolderSize, folder_size};

use crate::fs::{Entry, EntryKind, FileSystem, join};
use crate::tools::Cancel;
use crate::{Error, Result};

/// The deepest any walk goes below where it starts.
pub const MAX_DEPTH: usize = 128;
/// The most entries one walk looks at.
pub const MAX_ENTRIES: usize = 10_000_000;
/// The most problems kept for a report; the rest are only counted.
pub const MAX_PROBLEMS: usize = 100;

/// Problems met on the way: the first [`MAX_PROBLEMS`] with their reason, and how many there were in all.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Problems {
    pub first: Vec<(String, String)>,
    pub total: usize,
}

impl Problems {
    pub fn add(&mut self, path: &str, why: impl ToString) {
        self.total = self.total.saturating_add(1);
        if self.first.len() < MAX_PROBLEMS {
            self.first.push((path.to_string(), why.to_string()));
        }
    }
    pub fn is_empty(&self) -> bool {
        self.total == 0
    }
}

/// One folder's entries, sorted by name, and how deep the folder is (the starting folder is 0).
pub(crate) struct Listing {
    pub folder: String,
    pub depth: usize,
    pub entries: Vec<Entry>,
}

/// Visits folders one at a time, depth first. The caller says which folders to go into with [`Walker::enter`].
pub(crate) struct Walker<'a> {
    fs: &'a dyn FileSystem,
    cancel: &'a Cancel,
    todo: Vec<(String, usize)>,
    max_depth: usize,
    seen: usize,
    started: bool,
    pub problems: Problems,
    pub folders: usize,
}

impl<'a> Walker<'a> {
    /// Starts at `root`; entries more than `max_depth` folders below it are not listed (0: only `root`'s own).
    pub fn new(fs: &'a dyn FileSystem, root: &str, max_depth: Option<usize>, cancel: &'a Cancel) -> Self {
        Self {
            fs,
            cancel,
            todo: vec![(root.to_string(), 0)],
            max_depth: max_depth.unwrap_or(MAX_DEPTH).min(MAX_DEPTH),
            seen: 0,
            started: false,
            problems: Problems::default(),
            folders: 0,
        }
    }

    /// The next folder's entries. A starting folder that can't be listed is an error; any other is a problem
    /// noted, and the walk goes on.
    pub async fn next(&mut self) -> Result<Option<Listing>> {
        loop {
            self.cancel.check()?;
            let Some((folder, depth)) = self.todo.pop() else { return Ok(None) };
            let first = !self.started;
            self.started = true;
            let listed = self.cancel.guard(self.fs.list(&folder)).await?;
            let mut entries = match listed {
                Ok(entries) => entries,
                Err(e) if first => return Err(e),
                Err(e) => {
                    self.problems.add(&folder, e);
                    continue;
                }
            };
            self.seen = self.seen.saturating_add(entries.len());
            if self.seen > MAX_ENTRIES {
                return Err(Error::Invalid("there are too many files to go through".into()));
            }
            self.folders = self.folders.saturating_add(1);
            entries.sort_by(|a, b| a.name.cmp(&b.name));
            return Ok(Some(Listing { folder, depth, entries }));
        }
    }

    /// Goes into the folder `entry` of the listing `at` later. Links are never followed, and nothing is entered
    /// below the deepest allowed.
    pub fn enter(&mut self, at: &Listing, entry: &Entry) {
        if entry.kind != EntryKind::Folder || !is_plain(&entry.name) {
            return;
        }
        let path = join(&at.folder, &entry.name);
        if at.depth.saturating_add(1) > self.max_depth {
            if self.max_depth == MAX_DEPTH {
                self.problems.add(&path, "the folders go too deep");
            }
            return;
        }
        self.todo.push((path, at.depth + 1));
    }
}

/// A name a server sent must be one plain name: anything else could lead outside the folder.
pub(crate) fn is_plain(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\0'])
}

/// Where `path` is below `root`, without a leading `/`.
pub(crate) fn below(root: &str, path: &str) -> String {
    let root = root.trim_end_matches('/');
    path.strip_prefix(root).unwrap_or(path).trim_start_matches('/').to_string()
}
