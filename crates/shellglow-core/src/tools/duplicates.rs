// SPDX-License-Identifier: GPL-3.0-only
//! Find files with the same content: first by size, then by their start, then by everything.

use super::{Cancel, blocking};
use crate::{Error, Result};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::hash::Hash;
use std::io::Read;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct DuplicateOptions {
    /// Ignore files smaller than this many bytes.
    pub smallest: u64,
    /// Also report empty files.
    pub empty: bool,
    /// Folder names to leave out.
    pub skip: Vec<String>,
}

impl Default for DuplicateOptions {
    fn default() -> Self {
        Self { smallest: 1, empty: false, skip: vec![".git".into()] }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DuplicateSet {
    pub size: u64,
    /// Sorted by name.
    pub files: Vec<PathBuf>,
}

impl DuplicateSet {
    /// Bytes that would be freed by keeping one copy.
    pub fn wasted(&self) -> u64 {
        self.size.saturating_mul((self.files.len() as u64).saturating_sub(1))
    }
}

/// Sets of identical files under `roots`, most wasteful first. Links are not followed; unreadable files are
/// left out.
pub async fn find(
    roots: Vec<PathBuf>,
    options: DuplicateOptions,
    cancel: Cancel,
) -> Result<Vec<DuplicateSet>> {
    blocking(move || find_now(&roots, &options, &cancel)).await
}

fn find_now(roots: &[PathBuf], options: &DuplicateOptions, cancel: &Cancel) -> Result<Vec<DuplicateSet>> {
    let mut by_size: BTreeMap<u64, Vec<PathBuf>> = BTreeMap::new();
    for root in roots {
        // A folder asked for twice, or inside another, must not count twice.
        let root = std::fs::canonicalize(root)?;
        walk(&root, &options.skip, cancel, &mut |path, size| {
            if size >= options.smallest || (options.empty && size == 0) {
                by_size.entry(size).or_default().push(path);
            }
        })?;
    }
    let mut sets = Vec::new();
    for (size, mut files) in by_size {
        files.sort();
        files.dedup();
        if files.len() < 2 {
            continue;
        }
        for group in split(files, cancel, |f| digest(f, 4096, cancel))? {
            let full = if size <= 4096 {
                vec![group]
            } else {
                split(group, cancel, |f| digest(f, u64::MAX, cancel))?
            };
            sets.extend(full.into_iter().map(|files| DuplicateSet { size, files }));
        }
    }
    sets.sort_by(|a, b| b.wasted().cmp(&a.wasted()).then_with(|| a.files.cmp(&b.files)));
    Ok(sets)
}

/// Group by key, keeping groups of two or more.
fn split<K: Hash + Eq + Ord>(
    files: Vec<PathBuf>,
    cancel: &Cancel,
    key: impl Fn(&Path) -> Result<K>,
) -> Result<Vec<Vec<PathBuf>>> {
    let mut groups: BTreeMap<K, Vec<PathBuf>> = BTreeMap::new();
    for file in files {
        match key(&file) {
            Ok(k) => groups.entry(k).or_default().push(file),
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            Err(_) => {}
        }
        cancel.check()?;
    }
    Ok(groups.into_values().filter(|g| g.len() > 1).collect())
}

fn digest(path: &Path, most: u64, cancel: &Cancel) -> Result<[u8; 32]> {
    let mut file = std::fs::File::open(path)?.take(most);
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 64 * 1024];
    loop {
        cancel.check()?;
        let size = file.read(&mut buffer)?;
        let Some(part) = buffer.get(..size).filter(|p| !p.is_empty()) else { break };
        hash.update(part);
    }
    Ok(hash.finalize().into())
}

/// Visit every regular file under `folder`, not following links. Unreadable folders are skipped.
pub(crate) fn walk(
    folder: &Path,
    skip: &[String],
    cancel: &Cancel,
    visit: &mut dyn FnMut(PathBuf, u64),
) -> Result<()> {
    let mut todo = vec![folder.to_path_buf()];
    let mut first = true;
    while let Some(folder) = todo.pop() {
        cancel.check()?;
        let entries = match std::fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(e) if first => return Err(e.into()),
            Err(_) => continue,
        };
        first = false;
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(std::fs::DirEntry::file_name);
        let mut folders = Vec::new();
        for entry in entries {
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                let name = entry.file_name();
                if !skip.iter().any(|s| name == s.as_str()) {
                    folders.push(entry.path());
                }
            } else if meta.is_file() {
                visit(entry.path(), meta.len());
            }
        }
        todo.extend(folders.into_iter().rev());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::testing::Folder;
    use super::*;

    fn names(set: &DuplicateSet) -> Vec<String> {
        set.files.iter().map(|f| f.file_name().unwrap().to_string_lossy().into_owned()).collect()
    }

    #[tokio::test]
    async fn identical_files_are_grouped() {
        let folder = Folder::new();
        let mut long = vec![7u8; 9000];
        folder.write("a.bin", &long);
        folder.write("sub/b.bin", &long);
        long[8999] = 8;
        folder.write("c.bin", &long); // same size and start, different end
        folder.write("x.txt", "same");
        folder.write("y.txt", "same");
        folder.write("z.txt", "diff");
        folder.write("e1", "");
        folder.write("e2", "");
        folder.write(".git/x.txt", "same");
        let root = folder.path().to_path_buf();
        // Asking for a folder inside another one changes nothing.
        let roots = vec![root.clone(), root.join("sub")];
        let sets = find(roots, DuplicateOptions::default(), Cancel::new()).await.unwrap();
        assert_eq!(sets.len(), 2);
        assert_eq!((names(&sets[0]), sets[0].wasted()), (vec!["a.bin".into(), "b.bin".into()], 9000));
        assert_eq!((names(&sets[1]), sets[1].wasted()), (vec!["x.txt".into(), "y.txt".into()], 4));
        let options = DuplicateOptions { empty: true, ..DuplicateOptions::default() };
        let sets = find(vec![root], options, Cancel::new()).await.unwrap();
        assert_eq!(names(sets.last().unwrap()), ["e1", "e2"]);
    }

    #[test]
    fn waste_too_big_to_count_stays_at_the_most() {
        let set = DuplicateSet { size: u64::MAX / 2 + 1, files: vec![PathBuf::new(); 3] };
        assert_eq!(set.wasted(), u64::MAX);
    }

    #[tokio::test]
    async fn missing_folders_and_cancelling_are_errors() {
        let folder = Folder::new();
        let missing = vec![folder.path().join("no")];
        assert!(find(missing, DuplicateOptions::default(), Cancel::new()).await.is_err());
        let cancel = Cancel::new();
        cancel.cancel();
        let here = vec![folder.path().to_path_buf()];
        assert!(matches!(find(here, DuplicateOptions::default(), cancel).await, Err(Error::Cancelled)));
    }
}
