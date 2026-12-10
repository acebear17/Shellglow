// SPDX-License-Identifier: GPL-3.0-only
//! The program was first called Shellyard. What a person kept under that name comes along once, the first
//! time Shellglow starts. A database with active journals keeps its old name until a clean start.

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
/// A database with journals stays under its old name: moving a set of files cannot be atomic. Unexpected
/// journals under the new name may be from an interrupted older migration; preserve them and stop startup.
pub fn database(profile: &Path) -> crate::Result<PathBuf> {
    let new = profile.join("shellglow.db");
    let old = profile.join(DATABASE);
    if new.exists() || !old.is_file() {
        return Ok(new);
    }
    if ["-wal", "-shm", "-journal"].iter().any(|end| profile.join(format!("shellglow.db{end}")).exists()) {
        // Another start renamed and opened it since the look above: these are its journals.
        if new.exists() {
            return Ok(new);
        }
        return Err(crate::Error::Store(
            "an interrupted database migration needs recovery; the database and journals have been preserved"
                .into(),
        ));
    }
    if ["-wal", "-shm", "-journal"].iter().any(|end| profile.join(format!("{DATABASE}{end}")).exists()) {
        return Ok(old);
    }
    let renamed = std::fs::rename(&old, &new);
    after_rename(renamed, old, new)
}

/// Which name to open after trying to rename. Never a name with nothing there: opening one would start an
/// empty database beside the kept one.
fn after_rename(renamed: std::io::Result<()>, old: PathBuf, new: PathBuf) -> crate::Result<PathBuf> {
    match renamed {
        Ok(()) => Ok(new),
        // In use or not allowed: the old one keeps working where it is.
        Err(_) if old.is_file() => Ok(old),
        // Another start renamed it first.
        Err(_) if new.is_file() => Ok(new),
        Err(e) => Err(e.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_that_loses_the_rename_to_another_opens_the_renamed_database() {
        let base = std::env::temp_dir().join(format!("shellglow-legacy-race-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let (old, new) = (base.join(DATABASE), base.join("shellglow.db"));
        let lost = || Err(std::io::ErrorKind::NotFound.into());
        std::fs::write(&new, "db").unwrap();
        assert_eq!(after_rename(lost(), old.clone(), new.clone()).unwrap(), new);
        std::fs::rename(&new, &old).unwrap();
        assert_eq!(after_rename(lost(), old.clone(), new.clone()).unwrap(), old);
        std::fs::remove_file(&old).unwrap();
        assert!(after_rename(lost(), old, new).is_err());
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
    fn the_journal_comes_along_and_a_failed_move_keeps_the_old_name() {
        let base = std::env::temp_dir().join(format!("shellglow-legacy-{}", crate::model::new_id()));
        let profile = base.join("journal");
        std::fs::create_dir_all(&profile).unwrap();
        std::fs::write(profile.join(DATABASE), "db").unwrap();
        std::fs::write(profile.join(format!("{DATABASE}-wal")), "wal").unwrap();
        std::fs::write(profile.join(format!("{DATABASE}-shm")), "shm").unwrap();
        // Something in the way of the second journal file: nothing moves, the old name stays in use.
        std::fs::create_dir_all(profile.join("shellglow.db-shm").join("in-the-way")).unwrap();
        assert!(database(&profile).is_err());
        assert!(!profile.join("shellglow.db").exists());
        assert!(!profile.join("shellglow.db-wal").exists(), "the journal moved back");
        assert_eq!(std::fs::read_to_string(profile.join(format!("{DATABASE}-wal"))).unwrap(), "wal");
        assert_eq!(std::fs::read_to_string(profile.join(DATABASE)).unwrap(), "db");
        // Once nothing is in the way, the complete old set stays usable without a multi-file rename.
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
