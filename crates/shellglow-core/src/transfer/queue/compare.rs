// SPDX-License-Identifier: GPL-3.0-only
//! What differs between two folders, for a look before synchronising them.

use crate::fs::{Entry, EntryKind, FileSystem, join};
use crate::{Error, Result};
use std::collections::BTreeMap;

/// The most entries two folders may hold together, and how deep they may go, to be compared.
pub(crate) const MAX_ENTRIES: usize = 1_000_000;
pub(crate) const MAX_DEPTH: usize = 128;
/// Places that round dates differ by up to this many seconds.
const TOLERANCE: i64 = 2;

/// One name in two folders, and what each side has under it.
pub(crate) type Pairs = BTreeMap<String, (Option<Entry>, Option<Entry>)>;

/// Counts what two folders being walked side by side hold, and refuses too much or too deep.
#[derive(Default)]
pub(crate) struct Walk {
    seen: usize,
}

impl Walk {
    /// Lines up the entries of one folder on each side, by name, after checking the limits.
    pub(crate) fn pair(&mut self, depth: usize, a: Vec<Entry>, b: Vec<Entry>) -> Result<Pairs> {
        if depth > MAX_DEPTH {
            return Err(Error::Invalid("the folders go too deep".into()));
        }
        self.seen = self.seen.saturating_add(a.len()).saturating_add(b.len());
        if self.seen > MAX_ENTRIES {
            return Err(Error::Invalid("there are too many files to compare".into()));
        }
        let mut both = Pairs::new();
        for e in a {
            both.insert(e.name.clone(), (Some(e), None));
        }
        for e in b {
            let name = e.name.clone();
            both.entry(name).or_default().1 = Some(e);
        }
        Ok(both)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    OnlyLeft,
    OnlyRight,
    LeftNewer,
    RightNewer,
    /// Different sizes, and the dates do not tell which is newer.
    Different,
    /// A folder on one side and a file on the other.
    KindDiffers,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Difference {
    /// The path below the compared folders, without a leading `/`.
    pub path: String,
    pub change: Change,
    pub left: Option<Entry>,
    pub right: Option<Entry>,
}

/// Compares two folders and everything in them. Equal files are left out, and a folder that exists
/// on one side only is one entry.
pub async fn compare_folders(
    left: &dyn FileSystem,
    left_path: &str,
    right: &dyn FileSystem,
    right_path: &str,
) -> Result<Vec<Difference>> {
    let mut out = Vec::new();
    let mut todo = vec![(String::new(), 0)];
    let mut walk = Walk::default();
    while let Some((below, depth)) = todo.pop() {
        let at = |root: &str| if below.is_empty() { root.to_string() } else { join(root, &below) };
        let (left_folder, right_folder) = (at(left_path), at(right_path));
        let (a, b) = tokio::try_join!(left.list(&left_folder), right.list(&right_folder))?;
        for (name, (l, r)) in walk.pair(depth, a, b)? {
            let path = if below.is_empty() { name } else { join(&below, &name) };
            let change = match (&l, &r) {
                (Some(l), Some(r)) if l.kind == EntryKind::Folder && r.kind == EntryKind::Folder => {
                    todo.push((path, depth + 1));
                    continue;
                }
                (Some(l), Some(r)) => compare(l, r),
                (Some(_), None) => Some(Change::OnlyLeft),
                (None, _) => Some(Change::OnlyRight),
            };
            if let Some(change) = change {
                out.push(Difference { path, change, left: l, right: r });
            }
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

fn compare(l: &Entry, r: &Entry) -> Option<Change> {
    if (l.kind == EntryKind::Folder) != (r.kind == EntryKind::Folder) {
        return Some(Change::KindDiffers);
    }
    match (l.modified, r.modified) {
        (Some(a), Some(b)) if a > b.saturating_add(TOLERANCE) => Some(Change::LeftNewer),
        (Some(a), Some(b)) if b > a.saturating_add(TOLERANCE) => Some(Change::RightNewer),
        _ if l.size != r.size => Some(Change::Different),
        _ => None,
    }
}
