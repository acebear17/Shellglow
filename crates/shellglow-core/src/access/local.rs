// SPDX-License-Identifier: GPL-3.0-only
//! Files on this computer that AI programs may send or receive (ADR 0021 R3): only inside the folders the
//! person listed in `ai_access.local_folders`, never a place that holds keys, and a download never replaces
//! a file that is already there.

use super::paths;
use crate::{Error, Result};
use std::path::{Path, PathBuf};

/// Where an upload is read from (`exists`) or a download is written to, after every link is followed.
///
/// # Errors
/// Denied when no folder is shared, the place is outside them or holds keys; invalid for a relative path, a
/// path naming no file, a folder, or a download onto something already there.
pub fn inside(path: &str, folders: &[PathBuf], exists: bool) -> Result<PathBuf> {
    if folders.is_empty() {
        return Err(Error::Denied("no folder on this computer is shared with AI programs".into()));
    }
    let given = Path::new(path);
    if !given.is_absolute() {
        return Err(Error::Invalid("the path on this computer must be absolute".into()));
    }
    let real = if exists {
        let real =
            std::fs::canonicalize(given).map_err(|_| Error::NotFound("that file on this computer".into()))?;
        if !real.is_file() {
            return Err(Error::Invalid("only a file can be sent".into()));
        }
        real
    } else {
        let name = given.file_name().ok_or_else(|| Error::Invalid("the path must name a file".into()))?;
        let folder = given.parent().ok_or_else(|| Error::Invalid("the path must name a file".into()))?;
        let folder = std::fs::canonicalize(folder)
            .map_err(|_| Error::NotFound("that folder on this computer".into()))?;
        let real = folder.join(name);
        // Not even a link: the download is made new, so nothing there is replaced or followed.
        if std::fs::symlink_metadata(&real).is_ok() {
            return Err(Error::Invalid("a file with that name is already there".into()));
        }
        real
    };
    let shared = folders.iter().filter_map(|f| std::fs::canonicalize(f).ok()).any(|f| real.starts_with(&f));
    if !shared {
        return Err(Error::Denied("that place on this computer isn't shared with AI programs".into()));
    }
    let text = real.to_string_lossy().replace('\\', "/");
    if paths::is_sensitive(&text) || paths::is_protected(&text) || paths::is_startup(&text) {
        return Err(Error::Denied("it touches a place on this computer that holds passwords or keys".into()));
    }
    Ok(real)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_shared_folders_and_never_keys_or_existing_files() {
        let root = std::env::temp_dir().join(format!("shellglow-local-{}", std::process::id()));
        let shared = root.join("shared");
        let other = root.join("other");
        let keys = shared.join(".ssh");
        for d in [&shared, &other, &keys] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(shared.join("a.txt"), b"a").unwrap();
        std::fs::write(other.join("b.txt"), b"b").unwrap();
        std::fs::write(keys.join("id_ed25519"), b"k").unwrap();
        let folders = vec![shared.clone()];
        let p = |p: &Path| p.to_string_lossy().into_owned();
        assert!(inside(&p(&shared.join("a.txt")), &folders, true).is_ok());
        assert!(matches!(inside(&p(&shared.join("a.txt")), &[], true), Err(Error::Denied(_))));
        assert!(matches!(inside(&p(&other.join("b.txt")), &folders, true), Err(Error::Denied(_))));
        assert!(matches!(inside(&p(&keys.join("id_ed25519")), &folders, true), Err(Error::Denied(_))));
        assert!(matches!(inside("a.txt", &folders, true), Err(Error::Invalid(_))));
        // Climbing out with .. ends outside, where links and dots lead.
        let out = shared.join("..").join("other").join("b.txt");
        assert!(matches!(inside(&p(&out), &folders, true), Err(Error::Denied(_))));
        // A download goes somewhere new.
        assert!(inside(&p(&shared.join("new.txt")), &folders, false).is_ok());
        assert!(matches!(inside(&p(&shared.join("a.txt")), &folders, false), Err(Error::Invalid(_))));
        assert!(matches!(inside(&p(&other.join("new.txt")), &folders, false), Err(Error::Denied(_))));
        let _ = std::fs::remove_dir_all(root);
    }
}
