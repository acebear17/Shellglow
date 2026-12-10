// SPDX-License-Identifier: GPL-3.0-only
//! Compare two folders, wherever they live: this computer, SFTP, FTP, S3.

use super::Cancel;
use crate::Result;
use crate::fs::{Entry, EntryKind, FileSystem, join};
use crate::transfer::queue::compare::Walk;
use sha2::{Digest, Sha256};
use tokio::sync::mpsc::UnboundedSender;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Same,
    Changed,
    OnlyLeft,
    OnlyRight,
    /// Could not be read or compared (links are never followed).
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// Path below the two folders, with `/`.
    pub path: String,
    pub status: Status,
    pub left: Option<Entry>,
    pub right: Option<Entry>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CompareOptions {
    /// Names to leave out, such as `.git`.
    pub skip: Vec<String>,
    /// Trust the size and skip reading content.
    pub size_only: bool,
}

/// One side of a comparison.
pub struct Side<'a> {
    pub place: &'a dyn FileSystem,
    pub folder: &'a str,
}

/// Compare `left` with `right`, recursively. Rows are sorted by path; `progress` gets each path as it is
/// compared. A folder found on one side only is one row.
pub async fn compare(
    left: Side<'_>,
    right: Side<'_>,
    options: &CompareOptions,
    cancel: &Cancel,
    progress: Option<UnboundedSender<String>>,
) -> Result<Vec<Row>> {
    let mut rows = Vec::new();
    let mut todo = vec![(String::new(), 0)];
    let mut walk = Walk::default();
    while let Some((folder, depth)) = todo.pop() {
        cancel.check()?;
        let (a, b) = cancel
            .guard(async { tokio::join!(list(&left, &folder, options), list(&right, &folder, options)) })
            .await?;
        let (a, b) = match (a, b) {
            (Ok(a), Ok(b)) => (a, b),
            // Not being able to open the folders that were asked for is an error; deeper ones are a row.
            (Err(e), _) | (_, Err(e)) if folder.is_empty() => return Err(e),
            _ => {
                rows.push(Row { path: folder, status: Status::Unknown, left: None, right: None });
                continue;
            }
        };
        for (name, (a, b)) in walk.pair(depth, a, b)? {
            let path = if folder.is_empty() { name } else { join(&folder, &name) };
            let status = match (&a, &b) {
                (Some(_), None) => Status::OnlyLeft,
                (None, Some(_)) => Status::OnlyRight,
                (Some(a), Some(b)) if a.kind != b.kind => Status::Changed,
                (Some(a), Some(b)) => match a.kind {
                    EntryKind::Folder => {
                        todo.push((path, depth + 1));
                        continue;
                    }
                    EntryKind::Link => Status::Unknown,
                    EntryKind::File => {
                        if let Some(progress) = &progress {
                            let _ = progress.send(path.clone());
                        }
                        same_file(&left, &right, &path, a, b, options, cancel).await?
                    }
                },
                (None, None) => continue,
            };
            rows.push(Row { path, status, left: a, right: b });
        }
    }
    rows.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(rows)
}

async fn list(side: &Side<'_>, folder: &str, options: &CompareOptions) -> Result<Vec<Entry>> {
    let path = if folder.is_empty() { side.folder.to_string() } else { join(side.folder, folder) };
    let entries = side.place.list(&path).await?;
    let wanted = entries.into_iter().filter(|e| e.name != "." && e.name != "..");
    Ok(wanted.filter(|e| !options.skip.contains(&e.name)).collect())
}

async fn same_file(
    left: &Side<'_>,
    right: &Side<'_>,
    path: &str,
    a: &Entry,
    b: &Entry,
    options: &CompareOptions,
    cancel: &Cancel,
) -> Result<Status> {
    if a.size != b.size {
        return Ok(Status::Changed);
    }
    if options.size_only || a.size == 0 {
        return Ok(Status::Same);
    }
    let work = async { tokio::join!(digest(left, path), digest(right, path)) };
    Ok(match cancel.guard(work).await? {
        (Ok(a), Ok(b)) if a == b => Status::Same,
        (Ok(_), Ok(_)) => Status::Changed,
        _ => Status::Unknown,
    })
}

async fn digest(side: &Side<'_>, path: &str) -> Result<[u8; 32]> {
    let path = join(side.folder, path);
    let mut hash = Sha256::new();
    let mut offset = 0;
    loop {
        let data = side.place.read(&path, offset, 64 * 1024).await?;
        if data.is_empty() {
            return Ok(hash.finalize().into());
        }
        offset += data.len() as u64;
        hash.update(&data);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Error;
    use crate::fs::BoxFuture;
    use std::collections::BTreeMap;

    /// Files in memory; a path ending in `@` is a link, and one ending in `!` cannot be read.
    struct Memory(BTreeMap<&'static str, Vec<u8>>);
    fn unused<'a, T: Send + 'a>() -> BoxFuture<'a, Result<T>> {
        Box::pin(std::future::ready(Err(Error::Unsupported("test".into()))))
    }
    impl FileSystem for Memory {
        fn label(&self) -> String {
            "memory".into()
        }
        fn home(&self) -> BoxFuture<'_, Result<String>> {
            unused()
        }
        fn list<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Vec<Entry>>> {
            Box::pin(async move {
                let base = format!("{}/", path.trim_end_matches('/'));
                let mut entries: BTreeMap<String, Entry> = BTreeMap::new();
                for (file, data) in &self.0 {
                    let Some(rest) = file.strip_prefix(&base) else { continue };
                    let (name, kind) = match rest.split_once('/') {
                        Some((name, _)) => (name, EntryKind::Folder),
                        None if rest.ends_with('@') => (rest, EntryKind::Link),
                        None => (rest, EntryKind::File),
                    };
                    let size = if kind == EntryKind::File { data.len() as u64 } else { 0 };
                    let entry =
                        Entry { name: name.into(), kind, size, modified: None, mode: None, owner: None };
                    entries.insert(name.into(), entry);
                }
                if entries.is_empty() {
                    Err(Error::NotFound(path.into()))
                } else {
                    Ok(entries.into_values().collect())
                }
            })
        }
        fn stat<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<Entry>> {
            unused()
        }
        fn read<'a>(&'a self, path: &'a str, offset: u64, len: usize) -> BoxFuture<'a, Result<Vec<u8>>> {
            Box::pin(async move {
                if path.ends_with('!') {
                    return Err(Error::Denied(path.into()));
                }
                // Short reads are allowed, so give short reads.
                Ok(self.0[path].iter().skip(offset as usize).take(len.min(3)).copied().collect())
            })
        }
        fn write<'a>(&'a self, _: &'a str, _: u64, _: &'a [u8]) -> BoxFuture<'a, Result<()>> {
            unused()
        }
        fn finish<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<()>> {
            unused()
        }
        fn mkdir<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<()>> {
            unused()
        }
        fn rename<'a>(&'a self, _: &'a str, _: &'a str) -> BoxFuture<'a, Result<()>> {
            unused()
        }
        fn remove<'a>(&'a self, _: &'a str, _: bool) -> BoxFuture<'a, Result<()>> {
            unused()
        }
        fn chmod<'a>(&'a self, _: &'a str, _: u32) -> BoxFuture<'a, Result<()>> {
            unused()
        }
        fn set_modified<'a>(&'a self, _: &'a str, _: i64) -> BoxFuture<'a, Result<()>> {
            unused()
        }
    }
    fn memory(files: &[(&'static str, &str)]) -> Memory {
        Memory(files.iter().map(|(n, d)| (*n, d.as_bytes().to_vec())).collect())
    }

    #[tokio::test]
    async fn every_kind_of_difference_is_reported() {
        let left = memory(&[
            ("/a/same", "hello world"),
            ("/a/edited", "aaaa"),
            ("/a/longer", "aaaa"),
            ("/a/sub/deep/same", "x"),
            ("/a/sub/gone", "x"),
            ("/a/old/one", "1"),
            ("/a/link@", ""),
            ("/a/kind", "file"),
            ("/a/locked!", "xy"),
            ("/a/.git/head", "1"),
        ]);
        let right = memory(&[
            ("/b/same", "hello world"),
            ("/b/edited", "aaab"),
            ("/b/longer", "aaaaa"),
            ("/b/sub/deep/same", "x"),
            ("/b/sub/new", "x"),
            ("/b/link@", ""),
            ("/b/kind/inside", "folder"),
            ("/b/locked!", "xy"),
            ("/b/.git/head", "2"),
        ]);
        let options = CompareOptions { skip: vec![".git".into()], ..CompareOptions::default() };
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let sides = || (Side { place: &left, folder: "/a" }, Side { place: &right, folder: "/b/" });
        let (a, b) = sides();
        let rows = compare(a, b, &options, &Cancel::new(), Some(tx)).await.unwrap();
        let got: Vec<_> = rows.iter().map(|r| (r.path.as_str(), r.status)).collect();
        assert_eq!(
            got,
            [
                ("edited", Status::Changed),
                ("kind", Status::Changed),
                ("link@", Status::Unknown),
                ("locked!", Status::Unknown),
                ("longer", Status::Changed),
                ("old", Status::OnlyLeft),
                ("same", Status::Same),
                ("sub/deep/same", Status::Same),
                ("sub/gone", Status::OnlyLeft),
                ("sub/new", Status::OnlyRight),
            ]
        );
        assert!(rx.recv().await.is_some());
        let (a, b) = sides();
        let options = CompareOptions { size_only: true, ..options };
        let rows = compare(a, b, &options, &Cancel::new(), None).await.unwrap();
        assert_eq!(rows.iter().find(|r| r.path == "edited").unwrap().status, Status::Same);
    }

    #[tokio::test]
    async fn a_missing_top_folder_and_cancelling_are_errors() {
        let one = memory(&[("/a/x", "1")]);
        let sides = |folder| (Side { place: &one, folder: "/a" }, Side { place: &one, folder });
        let (a, b) = sides("/none");
        let options = CompareOptions::default();
        assert!(matches!(compare(a, b, &options, &Cancel::new(), None).await, Err(Error::NotFound(_))));
        let cancel = Cancel::new();
        cancel.cancel();
        let (a, b) = sides("/a");
        assert!(matches!(compare(a, b, &options, &cancel, None).await, Err(Error::Cancelled)));
    }

    #[tokio::test]
    async fn folders_that_go_too_deep_are_an_error() {
        let deep: &'static str = Box::leak(format!("/a{}/x", "/d".repeat(200)).into_boxed_str());
        let one = memory(&[(deep, "1")]);
        let (a, b) = (Side { place: &one, folder: "/a" }, Side { place: &one, folder: "/a" });
        let got = compare(a, b, &CompareOptions::default(), &Cancel::new(), None).await;
        assert!(matches!(got, Err(Error::Invalid(_))), "{got:?}");
    }
}
