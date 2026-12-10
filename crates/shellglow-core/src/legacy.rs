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
///
/// The journal files (`-wal`, `-shm`) go first and the database last, so a database is never found under the
/// new name without the changes its journal still holds. When any of it can't be moved, what was moved goes
/// back and the old name stays in use.
pub fn database(profile: &Path) -> PathBuf {
    let new = profile.join("shellglow.db");
    let old = profile.join(DATABASE);
    if new.exists() || !old.is_file() {
        return new;
    }
    let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
    for end in ["-wal", "-shm", ""] {
        let from = profile.join(format!("{DATABASE}{end}"));
        let to = profile.join(format!("shellglow.db{end}"));
        let done = if from.exists() {
            std::fs::rename(&from, &to).map(|()| moved.push((from, to)))
        } else if end.is_empty() {
            // The database itself went away meanwhile: nothing to bring along.
            Err(std::io::ErrorKind::NotFound.into())
        } else {
            // A journal left under the new name by something else must not be applied to the old database.
            match std::fs::remove_file(&to) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            }
        };
        if done.is_err() {
            // In use or not allowed: the old one keeps working where it is.
            for (from, to) in moved.into_iter().rev() {
                let _ = std::fs::rename(&to, &from);
            }
            return old;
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

    #[test]
    fn the_journal_comes_along_and_a_failed_move_keeps_the_old_name() {
        let base = std::env::temp_dir().join(format!("shellglow-legacy-{}", crate::model::new_id()));
        let profile = base.join("journal");
        std::fs::create_dir_all(&profile).unwrap();
        std::fs::write(profile.join(DATABASE), "db").unwrap();
        std::fs::write(profile.join(format!("{DATABASE}-wal")), "wal").unwrap();
        std::fs::write(profile.join(format!("{DATABASE}-shm")), "shm").unwrap();
        // Something in the way of the second journal file: nothing moves, the old name stays in use.
        std::fs::create_dir_all(profile.join("shellglow.db-shm").join("in-the-way")).unwrap();
        assert_eq!(database(&profile), profile.join(DATABASE));
        assert!(!profile.join("shellglow.db").exists());
        assert!(!profile.join("shellglow.db-wal").exists(), "the journal moved back");
        assert_eq!(std::fs::read_to_string(profile.join(format!("{DATABASE}-wal"))).unwrap(), "wal");
        assert_eq!(std::fs::read_to_string(profile.join(DATABASE)).unwrap(), "db");
        // Once nothing is in the way, all three come along.
        std::fs::remove_dir_all(profile.join("shellglow.db-shm")).unwrap();
        assert_eq!(database(&profile), profile.join("shellglow.db"));
        for (end, text) in [("", "db"), ("-wal", "wal"), ("-shm", "shm")] {
            assert_eq!(std::fs::read_to_string(profile.join(format!("shellglow.db{end}"))).unwrap(), text);
            assert!(!profile.join(format!("{DATABASE}{end}")).exists());
        }
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn a_stray_journal_under_the_new_name_is_not_applied_to_the_old_database() {
        let base = std::env::temp_dir().join(format!("shellglow-legacy-{}", crate::model::new_id()));
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(base.join(DATABASE), "db").unwrap();
        std::fs::write(base.join("shellglow.db-wal"), "stray").unwrap();
        assert_eq!(database(&base), base.join("shellglow.db"));
        assert!(!base.join("shellglow.db-wal").exists());
        let _ = std::fs::remove_dir_all(base);
    }
}
