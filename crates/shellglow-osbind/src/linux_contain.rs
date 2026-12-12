// SPDX-License-Identifier: GPL-3.0-only
//! What the app sets for a program it contains on Linux (ADR 0056). The program shuts itself in further.

use std::io;
use std::os::unix::process::CommandExt;
use std::process::Command;

/// Starts the program with `memory` bytes of address space at most, with no open file but its standard ones, and
/// so that the system ends it when the thread that starts it ends: that thread must wait for it to its end.
pub fn contained_start(command: &mut Command, memory: u64) {
    let parent = libc::pid_t::try_from(std::process::id()).unwrap_or(0);
    let kill = libc::c_ulong::try_from(libc::SIGKILL).unwrap_or(9);
    let limit = libc::rlimit { rlim_cur: memory, rlim_max: memory };
    // SAFETY: the hook runs in the new process between fork and exec, where only async-signal-safe calls may be
    // made: prctl, getppid, setrlimit, close_range and _exit are plain system calls, reading errno is safe, and
    // nothing here allocates or takes a lock. `limit` is a whole rlimit the closure owns. close_range only marks
    // files to be closed by exec, so none goes while the standard library still uses it.
    unsafe {
        command.pre_exec(move || {
            let none: libc::c_ulong = 0;
            if libc::prctl(libc::PR_SET_PDEATHSIG, kill, none, none, none) == -1 {
                return Err(io::Error::last_os_error());
            }
            // Shellglow already gone before that was set: nothing would stop it any more.
            if libc::getppid() != parent {
                libc::_exit(1);
            }
            let (first, last): (libc::c_uint, libc::c_uint) = (3, libc::c_uint::MAX);
            if libc::syscall(libc::SYS_close_range, first, last, libc::CLOSE_RANGE_CLOEXEC) == -1 {
                return Err(io::Error::last_os_error());
            }
            if libc::setrlimit(libc::RLIMIT_AS, &raw const limit) == -1 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::process::Stdio;

    #[test]
    fn it_has_its_memory_and_its_standard_files_only() {
        let file = std::fs::File::open("/dev/null").unwrap();
        // SAFETY: duplicates an open descriptor, without the mark that closes it on exec; the new one is owned
        // here alone.
        let left_open = unsafe { OwnedFd::from_raw_fd(libc::dup(file.as_raw_fd())) };
        let n = left_open.as_raw_fd();
        let mut c = Command::new("sh");
        c.args(["-c", &format!("ulimit -v; test -e /proc/self/fd/{n} && echo open")]);
        contained_start(&mut c, 512 << 20);
        let out = c.output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "524288");
    }

    #[test]
    fn it_ends_with_the_thread_that_started_it() {
        let started = std::thread::spawn(|| {
            let mut c = Command::new("sleep");
            c.arg("30").stdout(Stdio::null());
            contained_start(&mut c, 512 << 20);
            c.spawn().unwrap()
        });
        let mut child = started.join().unwrap();
        let start = std::time::Instant::now();
        child.wait().unwrap();
        assert!(start.elapsed() < std::time::Duration::from_secs(10));
    }
}
