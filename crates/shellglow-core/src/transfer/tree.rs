// SPDX-License-Identifier: GPL-3.0-only
//! Removing a folder and everything in it, for places that can only remove one thing at a time.

use crate::fs::join;
use crate::{Error, Result};

/// How deep folders may go, and how many of them may wait to be removed at once.
const MAX_DEPTH: usize = 128;
const MAX_FOLDERS: usize = 100_000;

/// A place whose folders are emptied one name at a time.
pub(crate) trait Tree {
    /// The names in a folder, each with whether it is a folder. Links are not folders.
    async fn children(&mut self, folder: &str) -> Result<Vec<(String, bool)>>;
    async fn remove_file(&mut self, path: &str) -> Result<()>;
    async fn remove_folder(&mut self, path: &str) -> Result<()>;
}

/// Removes `root` and everything in it. Folders are visited before the ones inside them, then
/// removed in the opposite order; links are removed as links, never followed.
pub(crate) async fn remove_tree(place: &mut impl Tree, root: &str) -> Result<()> {
    let root = root.trim_end_matches('/');
    if root.is_empty() {
        return Err(Error::Denied("the root folder cannot be removed".into()));
    }
    let mut todo = vec![(root.to_string(), 0)];
    let mut folders = Vec::new();
    while let Some((folder, depth)) = todo.pop() {
        for (name, is_folder) in place.children(&folder).await? {
            if matches!(name.as_str(), "" | "." | "..") {
                continue;
            }
            if name.contains('/') {
                return Err(Error::Protocol("the server sent a name that is not allowed".into()));
            }
            let child = join(&folder, &name);
            if !is_folder {
                place.remove_file(&child).await?;
            } else if depth >= MAX_DEPTH || todo.len() + folders.len() >= MAX_FOLDERS {
                return Err(Error::Invalid("the folders go too deep".into()));
            } else {
                todo.push((child, depth + 1));
            }
        }
        folders.push(folder);
    }
    for folder in folders.iter().rev() {
        place.remove_folder(folder).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// Paths ending in `/` are folders.
    struct Paths {
        left: BTreeSet<String>,
        done: Vec<String>,
    }
    impl Tree for Paths {
        async fn children(&mut self, folder: &str) -> Result<Vec<(String, bool)>> {
            let base = format!("{folder}/");
            let mut out = vec![(".".to_string(), true), ("..".to_string(), true)];
            for p in &self.left {
                let Some(rest) = p.strip_prefix(&base) else { continue };
                match rest.split_once('/') {
                    Some((name, "")) => out.push((name.into(), true)),
                    None => out.push((rest.into(), false)),
                    Some(_) => {}
                }
            }
            Ok(out)
        }
        async fn remove_file(&mut self, path: &str) -> Result<()> {
            assert!(self.left.remove(path), "{path}");
            self.done.push(path.into());
            Ok(())
        }
        async fn remove_folder(&mut self, path: &str) -> Result<()> {
            let inside = format!("{path}/");
            assert!(!self.left.iter().any(|p| p.starts_with(&inside) && *p != inside), "{path} is not empty");
            assert!(self.left.remove(&inside), "{path}");
            self.done.push(inside);
            Ok(())
        }
    }
    fn paths(list: &[&str]) -> Paths {
        Paths { left: list.iter().map(|p| p.to_string()).collect(), done: Vec::new() }
    }

    #[tokio::test]
    async fn everything_inside_goes_first() {
        let mut place = paths(&["/a/", "/a/x", "/a/b/", "/a/b/y", "/a/b/c/", "/keep"]);
        remove_tree(&mut place, "/a/").await.unwrap();
        assert_eq!(place.left, BTreeSet::from(["/keep".to_string()]));
        assert_eq!(place.done.last().map(String::as_str), Some("/a/"));
    }

    #[tokio::test]
    async fn the_root_and_endless_folders_are_refused() {
        let mut place = paths(&["/x"]);
        assert!(matches!(remove_tree(&mut place, "/").await, Err(Error::Denied(_))));
        let deep: Vec<String> = (1..=200).map(|n| format!("/a{}", "/d".repeat(n)) + "/").collect();
        let mut place = paths(&deep.iter().map(String::as_str).collect::<Vec<_>>());
        place.left.insert("/a/".into());
        assert!(matches!(remove_tree(&mut place, "/a").await, Err(Error::Invalid(_))));
        assert!(place.done.is_empty(), "no folder is removed before the whole tree is known");
    }
}
