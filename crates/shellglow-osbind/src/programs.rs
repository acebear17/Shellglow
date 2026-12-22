// SPDX-License-Identifier: GPL-3.0-only
//! What the system says of the programs that run: on Windows which one started which, on macOS which of them a
//! terminal listens to. Linux says it in `/proc`, which takes no `unsafe` code to read.

/// A program that runs, as Windows lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunningProgram {
    pub id: u32,
    /// The program that started it. That one may have ended, and its id be another program's by now.
    pub parent: u32,
    /// The name of its file, such as `cmd.exe`.
    pub name: String,
}

/// Every program that runs now.
///
/// # Errors
/// When Windows can't list them, or stops before the last one.
#[cfg(windows)]
pub fn running_programs() -> std::io::Result<Vec<RunningProgram>> {
    crate::windows::programs::running()
}

/// A program and its terminal, as macOS knows them.
#[cfg(target_os = "macos")]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProgramInTerminal {
    /// Its name, such as `zsh`, cut to 16 bytes.
    pub name: String,
    /// Its process group.
    pub group: u32,
    /// The process group its terminal listens to; 0 when it has no terminal.
    pub front: u32,
}

/// What macOS says of the program with this id. None when none has it, or it isn't this account's.
#[cfg(target_os = "macos")]
#[must_use]
pub fn program_in_terminal(id: u32) -> Option<ProgramInTerminal> {
    let id = libc::c_int::try_from(id).ok()?;
    let size = libc::c_int::try_from(size_of::<libc::proc_bsdinfo>()).ok()?;
    // SAFETY: proc_bsdinfo is integers and arrays of integers, so all zeros is one of its values.
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    // SAFETY: `info` is owned here and lives for the call, which writes no more than the size given: its own.
    let written = unsafe { libc::proc_pidinfo(id, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size) };
    if written != size {
        return None;
    }
    let name: Vec<u8> = info.pbi_comm.iter().map(|c| c.cast_unsigned()).take_while(|b| *b != 0).collect();
    Some(ProgramInTerminal {
        name: String::from_utf8_lossy(&name).into_owned(),
        group: info.pbi_pgid,
        front: info.e_tpgid,
    })
}

#[cfg(all(test, any(windows, target_os = "macos")))]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};

    #[cfg(windows)]
    #[test]
    fn a_program_is_listed_with_the_one_that_started_it_while_it_runs() {
        let mut child = Command::new("ping")
            .args(["-n", "30", "127.0.0.1"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let id = child.id();
        let mine = |p: &RunningProgram| p.id == id && p.parent == std::process::id();
        let found = running_programs().unwrap().into_iter().find(mine);
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(found.is_some_and(|p| p.name.eq_ignore_ascii_case("ping.exe")));
        assert!(!running_programs().unwrap().iter().any(mine));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_program_has_its_name_and_group_while_it_runs() {
        use std::os::unix::process::CommandExt;
        let mut child =
            Command::new("/bin/sleep").arg("30").stdin(Stdio::null()).process_group(0).spawn().unwrap();
        let id = child.id();
        let found = program_in_terminal(id);
        child.kill().unwrap();
        child.wait().unwrap();
        let found = found.unwrap();
        assert_eq!((found.name.as_str(), found.group), ("sleep", id));
        assert_eq!(program_in_terminal(id), None);
        assert_eq!(program_in_terminal(u32::MAX), None);
    }
}
