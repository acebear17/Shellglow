// SPDX-License-Identifier: GPL-3.0-only
//! Giving a file or folder another name only while nothing has that name, on Unix. A plain rename replaces a
//! file, a link or an empty folder that is already called that.

use std::io;
use std::path::Path;

/// Moves `from` to `to` unless anything is called `to`: a file, a folder (empty or not) or a link, which is
/// then left as it is, and the error's kind is [`io::ErrorKind::AlreadyExists`].
///
/// On Linux the system does it in one step (`renameat2` with `RENAME_NOREPLACE`), so nothing open(to)?.metadata() under that
/// name at any moment is replaced. Where it can't (a kernel or a file system that doesn't know how, or another
/// Unix, which Shellglow is not built for) it is done in steps, each of which refuses a name that is taken:
/// - a file or link gets the second name as well (a hard link), and then loses the first, only while the first
///   still names it. Should the first name not come off, the second is taken away again, only while it still
///   names that file, and the move has failed: it is never said to be done with the file still under its first
///   name;
/// - a folder can't have two names, and neither can a file where the file system has no hard links. An empty
///   one of the same kind is made at `to` first, and the rename replaces that one only while it is still the
///   one made here (same device and inode). It is removed again, under the same condition, when the rename
///   fails.
///
/// # What is not kept in steps
///
/// In one step there is no moment between looking and moving. In steps there is, for the empty file or folder
/// made at `to`: someone able to write to that folder could put their own empty folder, or any file, in its
/// place after it was last looked at and before the rename, which then replaces theirs; for a folder also
/// between its being made and its being first looked at. No call of those systems closes that, so it is
/// accepted there, and only there: what is kept is that nothing already under the name when the move starts is
/// ever replaced, and that the move still works where there are neither hard links nor the one-step call
/// (rather than leaving what was to be moved where it was). The hard link has no such moment.
pub fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    match at_once(from, to) {
        // The kernel doesn't have the call, or this file system doesn't have the flag.
        Err(e) if matches!(e.raw_os_error(), Some(libc::ENOSYS | libc::EINVAL)) => {}
        done => return done,
    }
    in_steps(from, to, &PLAIN)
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

/// What the steps are made of, so that a test can have one fail, or something happen between two.
struct Steps<'a> {
    /// Gives a file a second name, never over anything.
    link: fn(&Path, &Path) -> io::Result<()>,
    /// Takes a name from a file.
    unlink: fn(&Path) -> io::Result<()>,
    /// Runs after `to` was taken and before `from` gives way.
    between: &'a dyn Fn(),
}
fn nothing() {}
const PLAIN: Steps<'static> = Steps {
    link: |from, to| std::fs::hard_link(from, to),
    unlink: |at| std::fs::remove_file(at),
    between: &nothing,
};

/// The same without the system's help.
fn in_steps(from: &Path, to: &Path, steps: &Steps) -> io::Result<()> {
    use std::os::unix::fs::MetadataExt;
    let same = |a: &std::fs::Metadata, b: &std::fs::Metadata| (a.dev(), a.ino()) == (b.dev(), b.ino());
    let folder = std::fs::symlink_metadata(from)?.is_dir();
    if !folder {
        // A link is refused over anything.
        match (steps.link)(from, to) {
            Ok(()) => {
                let moved = std::fs::symlink_metadata(to);
                (steps.between)();
                let names = |at: &Path| match (&moved, std::fs::symlink_metadata(at)) {
                    (Ok(moved), Ok(now)) => same(moved, &now),
                    _ => false,
                };
                // Something else that has the first name by now keeps it.
                if !names(from) {
                    return Ok(());
                }
                return (steps.unlink)(from).or_else(|failed| {
                    // Gone from the first name all the same: moved.
                    if !names(from) {
                        return Ok(());
                    }
                    // Still under its first name, so not moved: the second goes again, only while it is this
                    // file's, and whoever asked hears that it failed.
                    if names(to) {
                        let _ = std::fs::remove_file(to);
                    }
                    Err(failed)
                });
            }
            Err(e) if matches!(e.kind(), io::ErrorKind::AlreadyExists | io::ErrorKind::NotFound) => {
                return Err(e);
            }
            // No second name is to be had here (a file system without hard links): an empty file takes the
            // name instead, as an empty folder does for a folder.
            Err(_) => {}
        }
    }
    // Making a file or a folder is refused over anything too.
    let made = if folder {
        std::fs::create_dir(to)?;
        std::fs::symlink_metadata(to)
    } else {
        std::fs::OpenOptions::new().write(true).create_new(true).open(to)?.metadata()
    };
    let still_made = || match (&made, std::fs::symlink_metadata(to)) {
        (Ok(made), Ok(now)) => now.is_dir() == folder && same(made, &now),
        _ => false,
    };
    (steps.between)();
    if !still_made() {
        // Whatever is called that now is someone else's: neither replaced nor removed.
        return Err(io::Error::from(io::ErrorKind::AlreadyExists));
    }
    std::fs::rename(from, to).inspect_err(|_| {
        // Only the one made here, and only while it is empty.
        if still_made() {
            let _ = if folder { std::fs::remove_dir(to) } else { std::fs::remove_file(to) };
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
    /// The way the system offers, and the ways without it, which Linux would otherwise never take here: with
    /// hard links, and where the file system has none.
    const WAYS: [Way; 3] =
        [rename_no_replace, |from, to| in_steps(from, to, &PLAIN), |from, to| in_steps(from, to, &NO_LINKS)];
    /// A file system that gives no file a second name.
    const NO_LINKS: Steps<'static> =
        Steps { link: |_, _| Err(io::Error::from(io::ErrorKind::Unsupported)), ..PLAIN };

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
        let swap = || {
            std::fs::remove_dir(&to).unwrap();
            std::fs::rename(&theirs, &to).unwrap();
        };
        let refused = in_steps(&from, &to, &Steps { between: &swap, ..PLAIN }).unwrap_err();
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
        let gone = || std::fs::remove_dir(&from).unwrap();
        assert!(in_steps(&from, &to, &Steps { between: &gone, ..PLAIN }).is_err());
        assert!(std::fs::symlink_metadata(&to).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn in_steps_a_file_that_took_the_first_name_meanwhile_keeps_it() {
        let dir = folder("renamed");
        let (from, to) = (dir.join("from"), dir.join("to"));
        std::fs::write(&from, "moving").unwrap();
        let newer = || {
            std::fs::remove_file(&from).unwrap();
            std::fs::write(&from, "newer").unwrap();
        };
        in_steps(&from, &to, &Steps { between: &newer, ..PLAIN }).unwrap();
        assert_eq!(std::fs::read_to_string(&to).unwrap(), "moving");
        assert_eq!(std::fs::read_to_string(&from).unwrap(), "newer");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn in_steps_a_file_whose_first_name_does_not_come_off_is_not_said_to_have_moved() {
        let dir = folder("stuck");
        let (from, to) = (dir.join("from"), dir.join("to"));
        std::fs::write(&from, "moving").unwrap();
        let stuck = Steps { unlink: |_| Err(io::Error::from(io::ErrorKind::PermissionDenied)), ..PLAIN };
        let failed = in_steps(&from, &to, &stuck).unwrap_err();
        assert_eq!(failed.kind(), io::ErrorKind::PermissionDenied);
        // Where it was, and under that name alone.
        assert_eq!(std::fs::read_to_string(&from).unwrap(), "moving");
        assert!(std::fs::symlink_metadata(&to).is_err());
        // A first name that is gone all the same, whatever was answered, is a file that moved.
        let gone = Steps {
            unlink: |at| std::fs::remove_file(at).and(Err(io::Error::from(io::ErrorKind::Interrupted))),
            ..PLAIN
        };
        in_steps(&from, &to, &gone).unwrap();
        assert_eq!(std::fs::read_to_string(&to).unwrap(), "moving");
        assert!(std::fs::symlink_metadata(&from).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn without_hard_links_a_file_put_where_the_one_made_here_was_is_neither_replaced_nor_removed() {
        let dir = folder("no-links");
        let (from, to) = (dir.join("from"), dir.join("to"));
        std::fs::write(&from, "moving").unwrap();
        let theirs = dir.join("theirs");
        std::fs::write(&theirs, "theirs").unwrap();
        // Someone takes away the empty file made here and puts their own under its name.
        let swap = || {
            std::fs::remove_file(&to).unwrap();
            std::fs::rename(&theirs, &to).unwrap();
        };
        let refused = in_steps(&from, &to, &Steps { between: &swap, ..NO_LINKS }).unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read_to_string(&to).unwrap(), "theirs");
        assert_eq!(std::fs::read_to_string(&from).unwrap(), "moving");
        std::fs::remove_file(&to).unwrap();
        // The empty file made here is removed again when the move fails: what was to be moved is gone.
        let gone = || std::fs::remove_file(&from).unwrap();
        assert!(in_steps(&from, &to, &Steps { between: &gone, ..NO_LINKS }).is_err());
        assert!(std::fs::symlink_metadata(&to).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
