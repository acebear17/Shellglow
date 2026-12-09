// SPDX-License-Identifier: GPL-3.0-only
//! The program was first called Shellyard. What a person kept under that name comes along once, the first
//! time Shellglow starts; nothing is ever written under the old name.

use std::path::{Path, PathBuf};

/// The old names, of the profile folder, the portable data folder, the database and the keychain entries.
pub const PROFILE: &str = "Shellyard";
pub const PORTABLE: &str = "Shellyard-Data";
const DATABASE: &str = "shellyard.db";
pub const KEYCHAIN: &str = "Shellyard";
/// The old name of this program's entry in AI programs' settings.
pub const ASSISTANT_ENTRY: &str = "shellyard";
/// The old name of a file of hosts.
pub const FILE_MARK: &str = "shellyard";

/// The new folder; an old one beside it is moved there first, when there is no new one yet.
pub fn folder(new: PathBuf, old_name: &str) -> PathBuf {
    let old = new.with_file_name(old_name);
    if !new.exists() && old.is_dir() {
        // In use or not allowed: the old one keeps working where it is.
        if std::fs::rename(&old, &new).is_err() {
            return old;
        }
    }
    new
}

/// The database in a profile folder, renamed from the old name when only that one is there.
pub fn database(profile: &Path) -> PathBuf {
    let new = profile.join("shellglow.db");
    let old = profile.join(DATABASE);
    if !new.exists() && old.is_file() {
        for end in ["", "-wal", "-shm"] {
            let from = profile.join(format!("{DATABASE}{end}"));
            if from.exists() {
                let _ = std::fs::rename(&from, profile.join(format!("shellglow.db{end}")));
            }
        }
    }
    new
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_kept_under_the_old_name_comes_along() {
        let base = std::env::temp_dir().join(format!("shellglow-legacy-{}", crate::model::new_id()));
        std::fs::create_dir_all(base.join(PROFILE)).unwrap();
        std::fs::write(base.join(PROFILE).join(DATABASE), "db").unwrap();
        let profile = folder(base.join("Shellglow"), PROFILE);
        assert_eq!(profile, base.join("Shellglow"));
        assert_eq!(std::fs::read_to_string(database(&profile)).unwrap(), "db");
        assert!(!base.join(PROFILE).exists());
        // A second start changes nothing.
        assert_eq!(folder(base.join("Shellglow"), PROFILE), base.join("Shellglow"));
        let _ = std::fs::remove_dir_all(base);
    }
}
