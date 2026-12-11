// SPDX-License-Identifier: GPL-3.0-only
//! Giving a file or folder another name only while nothing has that name, on Linux and macOS. A plain rename
//! replaces a file, a link or an empty folder that is already called that.

use std::io;
use std::path::Path;

/// Moves `from` to `to` unless anything is called `to`: a file, a folder (empty or not) or a link, which is
/// then left as it is, and the error's kind is [`io::ErrorKind::AlreadyExists`].
///
/// On Linux the system does it in one step (`renameat2` with `RENAME_NOREPLACE`), so nothing made under that
/// name at any moment is replaced. Where it can't (another Unix, or a file system that doesn't know how) it is
/// done in steps, each of which refuses a name that is taken:
/// - a file or link gets the second name as well (a hard link), and then loses the first, only while the first
///   still names it;
/// - a folder can't have two names, so an empty folder is made at `to` first, and the rename replaces that one
///   only while it is still the one made here (same device and inode). It is removed again, under the same
///   condition, when the rename fails.
///
/// In steps, what is looked at can still change before the next step: someone able to write to the folder
/// could swap the empty folder between its being made and its being looked at, or between the last look and
/// the rename. In one step there is no such moment.
pub fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    match at_once(from, to) {
        // The kernel doesn't have the call, or this file system doesn't have the flag.
        Err(e) if matches!(e.raw_os_error(), Some(libc::ENOSYS | libc::EINVAL)) => {}
        done => return done,
    }
    in_steps(from, to, || {})
}

#[cfg(target_os = "linux")]
fn at_once(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let name = |path: &Path| {
        std::ffi::CString::new(path.as_os_str().as_bytes())
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))
    };
    let (from, to) = (name(from)?, name(to)?);
    // SAFETY: renameat2 only reads its two names, which are NUL-terminated strings owned here until after the
    // call. The other arguments are the integers the kernel reads: `AT_FDCWD` twice, so both names are taken
    // from the current folder when relative, and the flags.
    let done = unsafe {
        libc::syscall(
            libc::SYS_renameat2,
            libc::AT_FDCWD,
            from.as_ptr(),
            libc::AT_FDCWD,
            to.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if done == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

/// The same without the system's help. `between` runs after `to` was taken and before `from` gives way.
fn in_steps(from: &Path, to: &Path, between: impl FnOnce()) -> io::Result<()> {
    use std::os::unix::fs::MetadataExt;
    let same = |a: &std::fs::Metadata, b: &std::fs::Metadata| (a.dev(), a.ino()) == (b.dev(), b.ino());
    if !std::fs::symlink_metadata(from)?.is_dir() {
        // A link is refused over anything.
        std::fs::hard_link(from, to)?;
        let moved = std::fs::symlink_metadata(to);
        between();
        // Something else that has the first name by now keeps it.
        if let (Ok(moved), Ok(first)) = (moved, std::fs::symlink_metadata(from))
            && same(&moved, &first)
        {
            let _ = std::fs::remove_file(from);
        }
        return Ok(());
    }
    // Making a folder is refused over anything too.
    std::fs::create_dir(to)?;
    let made = std::fs::symlink_metadata(to);
    let still_made = || match (&made, std::fs::symlink_metadata(to)) {
        (Ok(made), Ok(now)) => now.is_dir() && same(made, &now),
        _ => false,
    };
    between();
    if !still_made() {
        // Whatever is called that now is someone else's: neither replaced nor removed.
        return Err(io::Error::from(io::ErrorKind::AlreadyExists));
    }
    std::fs::rename(from, to).inspect_err(|_| {
        // Only the folder made here, and only while it is empty.
        if still_made() {
            let _ = std::fs::remove_dir(to);
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::MetadataExt;
    use std::path::PathBuf;

    fn folder(name: &str) -> PathBuf {
        let mut random = [0u8; 8];
        getrandom::fill(&mut random).unwrap();
        let tag: String = random.iter().map(|b| format!("{b:02x}")).collect();
        let dir = std::env::temp_dir().join(format!("shellglow-rename-{name}-{tag}"));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
    fn inode(path: &Path) -> u64 {
        std::fs::symlink_metadata(path).unwrap().ino()
    }
    type Way = fn(&Path, &Path) -> io::Result<()>;
    /// What something is, and how it is put at a name.
    type Taken = (&'static str, fn(&Path));
    /// The way the system offers, and the way without it, which Linux would otherwise never take here.
    const WAYS: [Way; 2] = [rename_no_replace, |from, to| in_steps(from, to, || {})];

    #[test]
    fn a_file_a_folder_and_a_link_move_to_a_name_nothing_has() {
        for way in WAYS {
            let dir = folder("free");
            let (from, to) = (dir.join("from"), dir.join("to"));
            std::fs::write(&from, "file").unwrap();
            way(&from, &to).unwrap();
            assert_eq!(std::fs::read_to_string(&to).unwrap(), "file");
            assert!(!from.exists());
            std::fs::remove_file(&to).unwrap();

            std::fs::create_dir(&from).unwrap();
            std::fs::write(from.join("inside"), "folder").unwrap();
            way(&from, &to).unwrap();
            assert_eq!(std::fs::read_to_string(to.join("inside")).unwrap(), "folder");
            assert!(!from.exists());
            std::fs::remove_dir_all(&to).unwrap();

            // A link is moved as a link, even one that leads nowhere.
            std::os::unix::fs::symlink("nowhere", &from).unwrap();
            way(&from, &to).unwrap();
            assert_eq!(std::fs::read_link(&to).unwrap(), Path::new("nowhere"));
            assert!(std::fs::symlink_metadata(&from).is_err());
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn nothing_called_that_is_replaced_whatever_it_is() {
        for way in WAYS {
            let dir = folder("taken");
            let (file, full) = (dir.join("file"), dir.join("full"));
            std::fs::write(&file, "moving").unwrap();
            std::fs::create_dir(&full).unwrap();
            std::fs::write(full.join("inside"), "moving").unwrap();
            // A plain rename replaces each of these with the file, and the empty folder with the folder.
            let taken = dir.join("taken");
            let place: [Taken; 3] = [
                ("a file", |at| std::fs::write(at, "there").unwrap()),
                ("an empty folder", |at| std::fs::create_dir(at).unwrap()),
                ("a link that leads nowhere", |at| std::os::unix::fs::symlink("nowhere", at).unwrap()),
            ];
            for (what, put) in place {
                put(&taken);
                let there = inode(&taken);
                for from in [&file, &full] {
                    let refused = way(from, &taken).unwrap_err();
                    assert_eq!(refused.kind(), io::ErrorKind::AlreadyExists, "{what}");
                    assert_eq!(inode(&taken), there, "{what} is still the one that was there");
                }
                assert_eq!(std::fs::read_to_string(&file).unwrap(), "moving");
                assert_eq!(std::fs::read_to_string(full.join("inside")).unwrap(), "moving");
                if std::fs::symlink_metadata(&taken).unwrap().is_dir() {
                    std::fs::remove_dir(&taken).unwrap();
                } else {
                    std::fs::remove_file(&taken).unwrap();
                }
            }
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn on_linux_the_system_itself_refuses_a_name_that_is_taken() {
        let dir = folder("at-once");
        let (from, to) = (dir.join("from"), dir.join("to"));
        std::fs::create_dir(&from).unwrap();
        std::fs::create_dir(&to).unwrap();
        // Not one of the answers after which it would be done in steps instead.
        assert_eq!(at_once(&from, &to).unwrap_err().raw_os_error(), Some(libc::EEXIST));
        std::fs::remove_dir(&to).unwrap();
        at_once(&from, &to).unwrap();
        assert!(to.is_dir() && !from.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn in_steps_a_folder_put_where_the_one_made_here_was_is_neither_replaced_nor_removed() {
        let dir = folder("swapped");
        let (from, to) = (dir.join("from"), dir.join("to"));
        std::fs::create_dir(&from).unwrap();
        std::fs::write(from.join("inside"), "moving").unwrap();
        let theirs = dir.join("theirs");
        std::fs::create_dir(&theirs).unwrap();
        let their = inode(&theirs);
        // Someone takes away the empty folder made here and puts their own, as empty, under its name.
        let refused = in_steps(&from, &to, || {
            std::fs::remove_dir(&to).unwrap();
            std::fs::rename(&theirs, &to).unwrap();
        })
        .unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(inode(&to), their);
        assert_eq!(std::fs::read_dir(&to).unwrap().count(), 0);
        assert_eq!(std::fs::read_to_string(from.join("inside")).unwrap(), "moving");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn in_steps_the_folder_made_here_is_removed_again_when_the_move_fails() {
        let dir = folder("failed");
        let (from, to) = (dir.join("from"), dir.join("to"));
        std::fs::create_dir(&from).unwrap();
        // What was to be moved is gone by the time its place is ready.
        assert!(in_steps(&from, &to, || std::fs::remove_dir(&from).unwrap()).is_err());
        assert!(std::fs::symlink_metadata(&to).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn in_steps_a_file_that_took_the_first_name_meanwhile_keeps_it() {
        let dir = folder("renamed");
        let (from, to) = (dir.join("from"), dir.join("to"));
        std::fs::write(&from, "moving").unwrap();
        in_steps(&from, &to, || {
            std::fs::remove_file(&from).unwrap();
            std::fs::write(&from, "newer").unwrap();
        })
        .unwrap();
        assert_eq!(std::fs::read_to_string(&to).unwrap(), "moving");
        assert_eq!(std::fs::read_to_string(&from).unwrap(), "newer");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
