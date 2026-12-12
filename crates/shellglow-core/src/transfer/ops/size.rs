// SPDX-License-Identifier: GPL-3.0-only
//! How much a folder holds, everything below it included.

use super::{Problems, Walker};
use crate::Result;
use crate::fs::{EntryKind, FileSystem};
use crate::tools::Cancel;

/// What a folder holds. Links are counted, never followed, and their size is not added.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FolderSize {
    pub bytes: u64,
    pub files: u64,
    /// Folders below the root, the root not counted.
    pub folders: u64,
    pub links: u64,
    /// Folders that could not be read, whose contents are missing from the totals.
    pub problems: Problems,
    /// Every folder was read: the totals are the whole.
    pub complete: bool,
}

/// Adds up everything below `root`, hidden files included. A `root` that is itself a link is counted as one and
/// not followed either. `progress` hears the totals so far after each folder.
pub async fn folder_size(
    fs: &dyn FileSystem,
    root: &str,
    cancel: &Cancel,
    progress: &mut (dyn FnMut(&FolderSize) + Send),
) -> Result<FolderSize> {
    cancel.check()?;
    if fs.stat_link(root).await?.kind == EntryKind::Link {
        let size = FolderSize { links: 1, complete: true, ..FolderSize::default() };
        progress(&size);
        return Ok(size);
    }
    let mut walk = Walker::new(fs, root, None, cancel);
    let mut size = FolderSize::default();
    while let Some(listing) = walk.next().await? {
        for entry in &listing.entries {
            match entry.kind {
                EntryKind::File => {
                    size.files += 1;
                    size.bytes = size.bytes.saturating_add(entry.size);
                }
                EntryKind::Link => size.links += 1,
                EntryKind::Folder => {
                    size.folders += 1;
                    walk.enter(&listing, entry);
                }
            }
        }
        size.problems = walk.problems.clone();
        progress(&size);
    }
    size.problems = walk.problems;
    size.complete = size.problems.is_empty();
    Ok(size)
}
