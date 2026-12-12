// SPDX-License-Identifier: GPL-3.0-only
//! Finding files below a folder by name, extension, size, date and kind, one folder at a time.

use super::{MAX_DEPTH, Problems, Walker, below};
use crate::Result;
use crate::fs::{Entry, EntryKind, FileSystem, join};
use crate::tools::Cancel;
use crate::transfer::local::is_hidden;
use crate::transfer::pattern::{Filter, Pattern};
use regex::Regex;

/// How a name is matched.
#[derive(Clone, Debug)]
pub enum NameMatch {
    /// Shell wildcards (see [`Pattern`]), matched against the name, or the path below the root if it has a `/`.
    Wildcard(Pattern),
    /// A regular expression, matched against the name.
    Regex(Regex),
    /// Plain text anywhere in the name.
    Contains { text: String, ignore_case: bool },
}

impl NameMatch {
    fn matches(&self, name: &str, path_below: &str) -> bool {
        match self {
            NameMatch::Wildcard(p) => p.matches(path_below),
            NameMatch::Regex(r) => r.is_match(name),
            NameMatch::Contains { text, ignore_case: true } => {
                name.to_lowercase().contains(&text.to_lowercase())
            }
            NameMatch::Contains { text, ignore_case: false } => name.contains(text.as_str()),
        }
    }
}

/// What to look for. Every condition given must hold; one left empty or `None` holds for everything.
#[derive(Clone, Debug, Default)]
pub struct SearchQuery {
    pub name: Option<NameMatch>,
    /// Endings without the dot, compared without regard to case: `["jpg", "png"]`.
    pub extensions: Vec<String>,
    pub min_size: Option<u64>,
    pub max_size: Option<u64>,
    /// Seconds since 1970, both inclusive. An entry without a date never matches a date condition.
    pub modified_after: Option<i64>,
    pub modified_before: Option<i64>,
    /// The kinds to find; empty finds all.
    pub kinds: Vec<EntryKind>,
    /// Names hidden by the `.` convention are found, and gone into, only with this.
    pub include_hidden: bool,
    /// How many folders below the root to go: 0 looks at the root's own entries only. At most [`MAX_DEPTH`].
    pub max_depth: Option<usize>,
    /// Stop after this many finds; 0 looks for nothing.
    pub max_results: Option<usize>,
    /// Entries left out; a folder left out is not gone into.
    pub exclude: Option<Filter>,
}

/// One entry found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub path: String,
    pub entry: Entry,
}

/// How a search went.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchSummary {
    pub found: usize,
    pub folders_walked: usize,
    /// Folders that could not be read; the search went on without them.
    pub problems: Problems,
    /// Ended early: by the most finds asked for, or by the sink.
    pub stopped: bool,
}

/// The ending of a name without its dot: `gz` for `a.tar.gz`; none for `.bashrc` or `README`.
pub fn extension(name: &str) -> Option<&str> {
    match name.rfind('.') {
        Some(i) if i > 0 => name.get(i + 1..).filter(|e| !e.is_empty()),
        _ => None,
    }
}

impl SearchQuery {
    fn matches(&self, entry: &Entry, path_below: &str) -> bool {
        if !self.kinds.is_empty() && !self.kinds.contains(&entry.kind) {
            return false;
        }
        if let Some(name) = &self.name
            && !name.matches(&entry.name, path_below)
        {
            return false;
        }
        if !self.extensions.is_empty() {
            let Some(ext) = extension(&entry.name) else { return false };
            if !self.extensions.iter().any(|e| e.trim_start_matches('.').eq_ignore_ascii_case(ext)) {
                return false;
            }
        }
        let sized = entry.kind != EntryKind::Folder;
        if self.min_size.is_some_and(|min| !sized || entry.size < min) {
            return false;
        }
        if self.max_size.is_some_and(|max| !sized || entry.size > max) {
            return false;
        }
        if let Some(after) = self.modified_after
            && entry.modified.is_none_or(|m| m < after)
        {
            return false;
        }
        if let Some(before) = self.modified_before
            && entry.modified.is_none_or(|m| m > before)
        {
            return false;
        }
        // The filter's include patterns, when it has any, must match too.
        self.exclude.as_ref().is_none_or(|f| f.takes_file(path_below))
    }
}

/// Looks below `root` for what `query` describes, handing each find to `sink` as it is found; `sink` returns
/// false to stop. Folders that can't be read are noted in the summary and left out. Links to folders are never
/// followed.
pub async fn search(
    fs: &dyn FileSystem,
    root: &str,
    query: &SearchQuery,
    cancel: &Cancel,
    sink: &mut (dyn FnMut(Found) -> bool + Send),
) -> Result<SearchSummary> {
    let mut walk = Walker::new(fs, root, Some(query.max_depth.unwrap_or(MAX_DEPTH)), cancel);
    let mut summary = SearchSummary::default();
    if query.max_results == Some(0) {
        summary.stopped = true;
        return Ok(summary);
    }
    'walk: while let Some(listing) = walk.next().await? {
        for entry in &listing.entries {
            // One folder can hold very many.
            cancel.check()?;
            if !query.include_hidden && is_hidden(&entry.name) {
                continue;
            }
            let path = join(&listing.folder, &entry.name);
            let path_below = below(root, &path);
            if query.exclude.as_ref().is_some_and(|f| f.excludes(&path_below)) {
                continue;
            }
            walk.enter(&listing, entry);
            if !query.matches(entry, &path_below) {
                continue;
            }
            summary.found += 1;
            if !sink(Found { path, entry: entry.clone() })
                || query.max_results.is_some_and(|most| summary.found >= most)
            {
                summary.stopped = true;
                break 'walk;
            }
        }
    }
    summary.folders_walked = walk.folders;
    summary.problems = walk.problems;
    Ok(summary)
}
