// SPDX-License-Identifier: GPL-3.0-only
//! The programs that may read what is typed in a terminal, as the system has them.

use std::io;

/// A program that may read what is typed in a terminal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalProgram {
    pub id: u32,
    /// The program that started it, which may have ended since.
    pub parent: u32,
    /// Its file: on Windows with the whole path, elsewhere only the first letters of its name (15 on Linux). Empty
    /// for another account's where the system keeps that to itself.
    pub file: String,
}

/// The programs that may read what is typed in the terminal this one was started in: on Linux and macOS the group
/// that the terminal listens to, nobody where it has no terminal. Windows doesn't say which of its programs a console
/// listens to, so there it is all that the console serves.
///
/// # Errors
/// When the system doesn't say, or might hide one of them. On Windows also when its console isn't one that this program
/// opened.
pub fn programs_in_terminal(started: u32) -> io::Result<Vec<TerminalProgram>> {
    in_terminal(started)
}

#[cfg(windows)]
use crate::windows::programs::in_terminal;

/// What a line of Linux's `/proc/…/stat` says: a program, its group, and the group that its terminal listens to (0 or
/// less when it has none). None for any other text.
#[must_use]
pub fn stat_line(line: &str) -> Option<(TerminalProgram, i64, i64)> {
    // id (name) state parent group session terminal listens-to …; the name may hold spaces and brackets.
    let (start, rest) = line.rsplit_once(") ")?;
    let (id, name) = start.split_once(" (")?;
    let mut numbers = rest.split_whitespace().skip(1).map_while(|n| n.parse::<i64>().ok());
    let (parent, group, front) = (numbers.next()?, numbers.next()?, numbers.nth(2)?);
    let program =
        TerminalProgram { id: id.parse().ok()?, parent: parent.try_into().ok()?, file: name.to_string() };
    Some((program, group, front))
}

#[cfg(target_os = "linux")]
fn in_terminal(started: u32) -> io::Result<Vec<TerminalProgram>> {
    // The name in it need not be text.
    let stat = |id: &str| {
        let line = std::fs::read(format!("/proc/{id}/stat"))?;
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
    for entry in std::fs::read_dir("/proc")? {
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
    let front = info(started.try_into().map_err(io::Error::other)?)?.e_tpgid;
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
        let (parent, file) = match info(*id) {
            Ok(info) => {
                let name = info.pbi_comm.iter().map(|c| c.cast_unsigned()).take_while(|b| *b != 0);
                (info.pbi_ppid, String::from_utf8_lossy(&name.collect::<Vec<u8>>()).into_owned())
            }
            // It has ended since.
            Err(e) if e.raw_os_error() == Some(libc::ESRCH) => continue,
            // It is another account's.
            Err(_) => (0, String::new()),
        };
        found.push(TerminalProgram { id: id.cast_unsigned(), parent, file });
    }
    Ok(found)
}

/// What macOS says of the program with this id.
#[cfg(target_os = "macos")]
fn info(id: libc::pid_t) -> io::Result<libc::proc_bsdinfo> {
    let size = size_of::<libc::proc_bsdinfo>().try_into().map_err(io::Error::other)?;
    // SAFETY: proc_bsdinfo is integers and arrays of integers, so all zeros is one of its values.
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    // SAFETY: `info` is owned here and lives for the call, which writes no more than the size given: its own.
    let written = unsafe { libc::proc_pidinfo(id, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size) };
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
