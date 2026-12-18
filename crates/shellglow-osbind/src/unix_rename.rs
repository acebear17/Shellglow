// SPDX-License-Identifier: GPL-3.0-only
//! Giving a file or folder another name only while nothing has that name, on Unix. A plain rename replaces a
//! file, a link or an empty folder that is already called that.

use std::io;
use std::path::Path;

/// Moves `from` to `to` unless anything is called `to`: a file, a folder (empty or not) or a link, which is
/// then left as it is, and the error's kind is [`io::ErrorKind::AlreadyExists`].
///
/// The system does it in one step (`renameat2` with `RENAME_NOREPLACE` on Linux, `renamex_np` with `RENAME_EXCL`
/// on macOS), so nothing made under that name at any moment is replaced. Where it can't (some network file
/// systems; another Unix, which Shellglow is not built for) nothing is moved and the system's refusal is given:
/// imitating it in steps would leave moments in which someone else's file is replaced.
///
/// # Errors
/// When the name is taken, or the system can't or won't do it. Nothing has moved then.
pub fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    return at_once(from, to);
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = (from, to);
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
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

#[cfg(target_os = "macos")]
fn at_once(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let name = |path: &Path| {
        std::ffi::CString::new(path.as_os_str().as_bytes())
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))
    };
    let (from, to) = (name(from)?, name(to)?);
    // SAFETY: renamex_np only reads its two names, which are NUL-terminated strings owned here until after the
    // call, and the flags, an integer.
    let done = unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) };
    if done == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
mod tests {
    #![allow(clippy::unwrap_used)] // Tests: a failure is the finding.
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
    /// What something is, and how it is put at a name.
    type Taken = (&'static str, fn(&Path));

    #[test]
    fn a_file_a_folder_and_a_link_move_to_a_name_nothing_has() {
        let dir = folder("free");
        let (from, to) = (dir.join("from"), dir.join("to"));
        std::fs::write(&from, "file").unwrap();
        rename_no_replace(&from, &to).unwrap();
        assert_eq!(std::fs::read_to_string(&to).unwrap(), "file");
        assert!(!from.exists());
        std::fs::remove_file(&to).unwrap();

        std::fs::create_dir(&from).unwrap();
        std::fs::write(from.join("inside"), "folder").unwrap();
        rename_no_replace(&from, &to).unwrap();
        assert_eq!(std::fs::read_to_string(to.join("inside")).unwrap(), "folder");
        assert!(!from.exists());
        std::fs::remove_dir_all(&to).unwrap();

        // A link is moved as a link, even one that leads nowhere.
        std::os::unix::fs::symlink("nowhere", &from).unwrap();
        rename_no_replace(&from, &to).unwrap();
        assert_eq!(std::fs::read_link(&to).unwrap(), Path::new("nowhere"));
        assert!(std::fs::symlink_metadata(&from).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn nothing_called_that_is_replaced_whatever_it_is() {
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
                let refused = rename_no_replace(from, &taken).unwrap_err();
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
