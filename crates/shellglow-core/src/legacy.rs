// SPDX-License-Identifier: GPL-3.0-only
//! The program was first called Shellyard. What a person kept under that name comes along once, the first
//! time Shellglow starts. The profile folder is renamed; the database in it keeps the file name it has.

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
        let renamed = std::fs::rename(&old, &new);
        return after_rename(&renamed, old, new);
    }
    new
}

/// Which folder to use after trying to rename. One in use or not allowed to move keeps working where it is;
/// one that is gone was moved by another start, and must not be made again, empty.
fn after_rename(renamed: &std::io::Result<()>, old: PathBuf, new: PathBuf) -> PathBuf {
    if renamed.is_err() && old.is_dir() { old } else { new }
}

/// The database in a profile folder: under the old name when only that one is there. It is never renamed:
/// another start, or one still running, could then open the name just left and find an empty database there.
///
/// Unexpected journals under the new name beside an old database may be from an interrupted migration made by an
/// earlier build; preserve them and stop startup.
pub fn database(profile: &Path) -> crate::Result<PathBuf> {
    let new = profile.join("shellglow.db");
    let old = profile.join(DATABASE);
    if new.exists() || !old.is_file() {
        return Ok(new);
    }
    if ["-wal", "-shm", "-journal"].iter().any(|end| profile.join(format!("shellglow.db{end}")).exists()) {
        return Err(crate::Error::Store(
            "an interrupted database migration needs recovery; the database and journals have been preserved"
                .into(),
        ));
    }
    Ok(old)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_that_loses_the_rename_to_another_uses_the_renamed_folder() {
        let base = std::env::temp_dir().join(format!("shellglow-legacy-{}", crate::model::new_id()));
        let (old, new) = (base.join(PROFILE), base.join("Shellglow"));
        let failed = || Err(std::io::ErrorKind::NotFound.into());
        std::fs::create_dir_all(&new).unwrap();
        assert_eq!(after_rename(&failed(), old.clone(), new.clone()), new);
        std::fs::create_dir_all(&old).unwrap();
        assert_eq!(after_rename(&failed(), old.clone(), new.clone()), old);
        assert_eq!(after_rename(&Ok(()), old, new.clone()), new);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn what_was_kept_under_the_old_name_comes_along() {
        let base = std::env::temp_dir().join(format!("shellglow-legacy-{}", crate::model::new_id()));
        std::fs::create_dir_all(base.join(PROFILE)).unwrap();
        std::fs::write(base.join(PROFILE).join(DATABASE), "db").unwrap();
        let profile = folder(base.join("Shellglow"), PROFILE);
        assert_eq!(profile, base.join("Shellglow"));
        assert_eq!(std::fs::read_to_string(database(&profile).unwrap()).unwrap(), "db");
        assert!(!base.join(PROFILE).exists());
        // A second start changes nothing.
        assert_eq!(folder(base.join("Shellglow"), PROFILE), base.join("Shellglow"));
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn the_database_keeps_its_name_and_its_journals() {
        let base = std::env::temp_dir().join(format!("shellglow-legacy-{}", crate::model::new_id()));
        let profile = base.join("journal");
        std::fs::create_dir_all(&profile).unwrap();
        std::fs::write(profile.join(DATABASE), "db").unwrap();
        std::fs::write(profile.join(format!("{DATABASE}-wal")), "wal").unwrap();
        std::fs::write(profile.join(format!("{DATABASE}-shm")), "shm").unwrap();
        // A journal under the new name is not this database's: startup stops rather than guess.
        std::fs::create_dir_all(profile.join("shellglow.db-shm").join("in-the-way")).unwrap();
        assert!(database(&profile).is_err());
        assert!(!profile.join("shellglow.db").exists());
        assert!(!profile.join("shellglow.db-wal").exists());
        assert_eq!(std::fs::read_to_string(profile.join(format!("{DATABASE}-wal"))).unwrap(), "wal");
        assert_eq!(std::fs::read_to_string(profile.join(DATABASE)).unwrap(), "db");
        // Without it, the old set is used as it is.
        std::fs::remove_dir_all(profile.join("shellglow.db-shm")).unwrap();
        assert_eq!(database(&profile).unwrap(), profile.join(DATABASE));
        for (end, text) in [("", "db"), ("-wal", "wal"), ("-shm", "shm")] {
            assert_eq!(std::fs::read_to_string(profile.join(format!("{DATABASE}{end}"))).unwrap(), text);
            assert!(!profile.join(format!("shellglow.db{end}")).exists());
        }
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn a_stray_journal_under_the_new_name_is_not_applied_to_the_old_database() {
        let base = std::env::temp_dir().join(format!("shellglow-legacy-{}", crate::model::new_id()));
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(base.join(DATABASE), "db").unwrap();
        std::fs::write(base.join("shellglow.db-wal"), "stray").unwrap();
        assert!(database(&base).is_err());
        assert_eq!(std::fs::read_to_string(base.join("shellglow.db-wal")).unwrap(), "stray");
        assert!(base.join(DATABASE).exists());
        let _ = std::fs::remove_dir_all(base);
    }
}
