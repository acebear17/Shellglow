// SPDX-License-Identifier: GPL-3.0-only
//! The programs that may read what is typed in a terminal, as the system has them.

use std::io;

/// A program that may read what is typed in a terminal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalProgram {
    pub id: u32,
    /// The program that started it, which may have ended since.
    pub parent: u32,
    /// Its file: on Windows with the whole path, or empty where the system keeps another account's to itself; elsewhere
    /// only the first 15 bytes of its name.
    pub file: String,
}

/// The programs that may read what is typed in the terminal this one was started in: on Linux and macOS the group
/// that the terminal listens to, nobody where it has no terminal. Windows doesn't say which of its programs a console
/// listens to, so there it is all that the console serves.
///
/// # Errors
/// When the system doesn't say, or might hide one of them. On Windows also when its console isn't one that this program
/// opened. But one that Windows keeps to itself, as it may another account's, is only left out there, unless a program
/// that was found started it.
pub fn programs_in_terminal(started: u32) -> io::Result<Vec<TerminalProgram>> {
    in_terminal(started)
}

#[cfg(windows)]
use crate::windows::programs::in_terminal;

/// What a line of Linux's `/proc/…/stat` says: a program, its group (0 once it has ended), and the group that its
/// terminal listens to (0 or less when it has none). None for any other text.
#[must_use]
pub fn stat_line(line: &str) -> Option<(TerminalProgram, i64, i64)> {
    // id (name) state parent group session terminal listens-to …; the name may hold spaces and brackets.
    let (start, rest) = line.rsplit_once(") ")?;
    let (id, name) = start.split_once(" (")?;
    let mut numbers = rest.split_whitespace().skip(1).map_while(|n| n.parse::<i64>().ok());
    let (parent, group, front) = (numbers.next()?, numbers.next()?, numbers.nth(2)?);
    // A zombie: it reads nothing any more, but whoever started it hasn't asked yet how it ended.
    let group = if rest.starts_with('Z') { 0 } else { group };
    let program =
        TerminalProgram { id: id.parse().ok()?, parent: parent.try_into().ok()?, file: name.to_string() };
    Some((program, group, front))
}

#[cfg(target_os = "linux")]
fn in_terminal(started: u32) -> io::Result<Vec<TerminalProgram>> {
    listed(std::path::Path::new("/proc"), started)
}

/// The same, from what `proc` holds.
#[cfg(target_os = "linux")]
fn listed(proc: &std::path::Path, started: u32) -> io::Result<Vec<TerminalProgram>> {
    // The name in it need not be text.
    let stat = |id: &str| {
        let line = std::fs::read(proc.join(id).join("stat"))?;
        stat_line(&String::from_utf8_lossy(&line))
            .ok_or_else(|| io::Error::other("what it says can't be read"))
    };
    // A system that hides the programs of other accounts hides this one, and could hide one that listens.
    stat("1")?;
    let (_, _, front) = stat(&started.to_string())?;
    if front <= 0 {
        return Ok(Vec::new());
    }
    let mut found = Vec::new();
    for entry in std::fs::read_dir(proc)? {
        let name = entry?.file_name();
        let Some(id) = name.to_str().filter(|n| n.bytes().all(|b| b.is_ascii_digit())) else { continue };
        match stat(id) {
            Ok((program, group, _)) if group == front => found.push(program),
            Ok(_) => {}
            // It has ended since.
            Err(e) if matches!(e.raw_os_error(), Some(libc::ENOENT | libc::ESRCH)) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(found)
}

#[cfg(target_os = "macos")]
fn in_terminal(started: u32) -> io::Result<Vec<TerminalProgram>> {
    let started = started.try_into().map_err(io::Error::other)?;
    // SAFETY: the answer to this is a `proc_bsdinfo`: integers and arrays of integers, which may all be zero.
    let front = unsafe { info::<libc::proc_bsdinfo>(started, libc::PROC_PIDTBSDINFO) }?.e_tpgid;
    if front == 0 {
        return Ok(Vec::new());
    }
    let mut ids: [libc::pid_t; 64] = [0; 64];
    let size = size_of_val(&ids).try_into().map_err(io::Error::other)?;
    // SAFETY: `ids` is owned here and lives for the call, which writes no more than the size given: its own.
    let count = unsafe {
        libc::proc_listpgrppids(front.try_into().map_err(io::Error::other)?, ids.as_mut_ptr().cast(), size)
    };
    // With no room left there may be more.
    let listed = usize::try_from(count).ok().filter(|n| *n < ids.len()).and_then(|n| ids.get(..n));
    let mut found = Vec::new();
    for id in listed.ok_or_else(|| io::Error::other("too many programs in one group"))? {
        match program(*id) {
            Ok(program) => found.push(program),
            // It has ended since.
            Err(e) if e.raw_os_error() == Some(libc::ESRCH) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(found)
}

/// The program with this id, another account's too: only the short form is given for those.
#[cfg(target_os = "macos")]
fn program(id: libc::pid_t) -> io::Result<TerminalProgram> {
    // SAFETY: the answer to this is a `proc_bsdshortinfo`: integers and arrays of integers, which may all be zero.
    let info = unsafe { info::<libc::proc_bsdshortinfo>(id, libc::PROC_PIDT_SHORTBSDINFO) }?;
    let name = info.pbsi_comm.iter().map(|c| c.cast_unsigned()).take_while(|b| *b != 0);
    let file = String::from_utf8_lossy(&name.collect::<Vec<u8>>()).into_owned();
    Ok(TerminalProgram { id: info.pbsi_pid, parent: info.pbsi_ppid, file })
}

/// What macOS answers to `what` about a program.
///
/// # Safety
/// `T` is what it answers that with, and all zeros is one of its values.
#[cfg(target_os = "macos")]
unsafe fn info<T>(id: libc::pid_t, what: libc::c_int) -> io::Result<T> {
    let size = size_of::<T>().try_into().map_err(io::Error::other)?;
    // SAFETY: the caller says that all zeros is one of its values.
    let mut info: T = unsafe { std::mem::zeroed() };
    // SAFETY: `info` is owned here and lives for the call, which writes no more than the size given: its own.
    let written = unsafe { libc::proc_pidinfo(id, what, 0, (&raw mut info).cast(), size) };
    if written == size { Ok(info) } else { Err(io::Error::last_os_error()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};

    #[test]
    fn a_line_of_linux_is_a_program_and_whom_its_terminal_listens_to() {
        let program = |id, parent, file: &str| TerminalProgram { id, parent, file: file.into() };
        let (own, group, front) = stat_line("4242 (zsh) S 4200 4242 4242 34816 5000 4194560 0 0\n").unwrap();
        assert_eq!((own, group, front), (program(4242, 4200, "zsh"), 4242, 5000));
        // A name with spaces and brackets, and a program without a terminal.
        let odd = stat_line("7 (my (odd) S 1 sh) R 5 8 7 0 -1 0").unwrap();
        assert_eq!(odd, (program(7, 5, "my (odd) S 1 sh"), 8, -1));
        // One that has ended is in no group any more.
        let ended = stat_line("9 (fish) Z 4242 4242 4242 34816 4242 4194560 0 0").unwrap();
        assert_eq!(ended, (program(9, 4242, "fish"), 0, 4242));
        for no in [
            "",
            "7 (sh)",
            "7 (sh) S 1 7",
            "7 (sh) S a b c d e",
            "x (sh) S 1 7 7 34816 7",
            "7 sh) S 1 7 7 0 7",
        ] {
            assert_eq!(stat_line(no), None, "{no:?}");
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_names_the_group_that_the_terminal_listens_to_unless_it_may_hide_one() {
        let proc = std::env::temp_dir().join(format!("sy-proc-{}", std::process::id()));
        let write = |id: &str, stat: &str| {
            std::fs::create_dir_all(proc.join(id)).unwrap();
            std::fs::write(proc.join(id).join("stat"), stat).unwrap();
        };
        write("50", "50 (zsh) S 9 50 50 34816 51 0");
        write("51", "51 (less) S 50 51 50 34816 51 0");
        write("52", "52 (sleep) S 50 52 50 34816 51 0");
        // Group 0 is of those that have ended.
        write("60", "60 (sh) S 9 60 60 34817 0 0");
        write("61", "61 (sh) Z 60 60 60 34817 0 0");
        // Everybody's first program isn't shown: others may not be either.
        assert!(listed(&proc, 50).is_err());
        write("1", "1 (init) S 0 1 1 0 -1 0");
        write("self", "");
        let less = [TerminalProgram { id: 51, parent: 50, file: "less".into() }];
        assert_eq!(listed(&proc, 50).unwrap(), less);
        assert_eq!(listed(&proc, 60).unwrap(), []);
        // One that has ended since reads nothing, but one that says something else may.
        std::fs::create_dir(proc.join("53")).unwrap();
        assert_eq!(listed(&proc, 50).unwrap(), less);
        write("54", "?");
        assert!(listed(&proc, 50).is_err());
        std::fs::remove_dir_all(proc).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_program_of_another_account_has_its_name_too() {
        // The first one of the system, which is root's.
        assert_eq!(program(1).unwrap().file, "launchd");
    }

    /// What it says of a real terminal is tested where one is opened, in `shellglow-core`.
    #[test]
    fn a_program_that_is_in_no_terminal_of_its_own_has_nobody_there() {
        let mut command = Command::new(if cfg!(windows) { "ping" } else { "sleep" });
        command.args(if cfg!(windows) { ["-n", "30", "127.0.0.1"].as_slice() } else { ["30"].as_slice() });
        #[cfg(unix)]
        crate::own_session(&mut command);
        let none = Stdio::null;
        let mut child = command.stdin(none()).stdout(none()).stderr(none()).spawn().unwrap();
        let found = programs_in_terminal(child.id());
        child.kill().unwrap();
        child.wait().unwrap();
        // On Windows it shares whatever console this test runs in, which Shellglow didn't open.
        assert!(
            if cfg!(windows) { found.is_err() } else { found.as_deref().is_ok_and(<[_]>::is_empty) },
            "{found:?}"
        );
        assert!(programs_in_terminal(child.id()).is_err(), "it has ended");
        assert!(programs_in_terminal(u32::MAX).is_err());
    }
}
