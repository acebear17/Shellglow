// SPDX-License-Identifier: GPL-3.0-only
//! A password manager's program in a session of its own on Linux and macOS, so whatever it starts is stopped
//! with it (ADR 0015).

use std::os::unix::process::CommandExt;
use std::process::Command;

/// Starts the program in a session of its own, away from Shellglow's terminal: its process group has the
/// program's id, so [`stop_group`] stops what it starts too, and one that asks on a terminal fails at once
/// rather than waiting there until its time runs out. On Linux it is also stopped when the thread that
/// started it ends, as it does when Shellglow itself is killed: only for a program the starting thread waits
/// for to its end (see [`own_session_outliving`] for others).
pub fn own_session(command: &mut Command) {
    session(command, true);
}

/// As [`own_session`], for a program that may outlive the thread that starts it (one started from an async
/// task, which may run on any of the runtime's threads, some of which end): Linux ties the signal sent when
/// "the parent" ends to the starting thread, not to Shellglow, so none is asked for. What starts it stops its
/// group when done with it ([`stop_group`]); if Shellglow is killed, the program sees its input close.
pub fn own_session_outliving(command: &mut Command) {
    session(command, false);
}

fn session(command: &mut Command, with_thread: bool) {
    #[cfg(not(target_os = "linux"))]
    let _ = with_thread;
    #[cfg(target_os = "linux")]
    let (parent, kill) = (
        libc::pid_t::try_from(std::process::id()).unwrap_or(0),
        libc::c_ulong::try_from(libc::SIGKILL).unwrap_or(9),
    );
    // SAFETY: the hook runs in the new process between fork and exec, where only async-signal-safe calls may
    // be made: setsid, prctl, getppid and _exit are, reading errno is, and nothing here allocates or takes a
    // lock. prctl's arguments are passed as the unsigned longs the kernel reads.
    unsafe {
        command.pre_exec(move || {
            if libc::setsid() == -1 {
                return Err(std::io::Error::last_os_error());
            }
            #[cfg(target_os = "linux")]
            if with_thread {
                let none: libc::c_ulong = 0;
                if libc::prctl(libc::PR_SET_PDEATHSIG, kill, none, none, none) == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                // Shellglow already gone before that was set: nothing would stop it any more.
                if libc::getppid() != parent {
                    libc::_exit(1);
                }
            }
            Ok(())
        });
    }
}

/// Stops every program in the group a program started with [`own_session`] leads (the group has the
/// program's own id). Nothing is sent for an id that can't be such a group.
pub fn stop_group(id: u32) {
    let Ok(group) = libc::pid_t::try_from(id) else { return };
    if group <= 1 {
        return;
    }
    // In a Flatpak the group holds `flatpak-spawn`, which passes on what it is told to what it started on the
    // computer, but can't pass on SIGKILL: it is asked to end first, and given a moment to (ADR 0017, item 7).
    // Killed from a thread of its own, so whoever stops it doesn't wait; nothing more for a group gone already.
    if crate::host::sandboxed() {
        // SAFETY: as below.
        if unsafe { libc::killpg(group, libc::SIGTERM) } != 0 {
            return;
        }
        let kill = move || {
            std::thread::sleep(std::time::Duration::from_millis(200));
            // SAFETY: as below.
            let _ = unsafe { libc::killpg(group, libc::SIGKILL) };
        };
        if std::thread::Builder::new().name("stop".into()).spawn(kill).is_ok() {
            return;
        }
    }
    // SAFETY: only sends a signal and touches no memory of this process. An id above 1 never names every
    // process or this process's own group, since the program got a session of its own.
    let _ = unsafe { libc::killpg(group, libc::SIGKILL) };
}

/// The user id this process runs as (its effective uid), for checking that a socket's other end is a program of
/// the same account (ADR 0031). Unlike reading `/proc/self`, it works when the process isn't dumpable.
#[must_use]
pub fn effective_uid() -> u32 {
    // SAFETY: geteuid takes nothing, touches no memory and can't fail.
    unsafe { libc::geteuid() }
}

/// The home folder the user database has for `uid`, where there is no `getent` to ask (macOS).
#[cfg(not(target_os = "linux"))]
pub(crate) fn home_of(uid: u32) -> std::io::Result<std::path::PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let unknown = || std::io::Error::other("this account isn't in the user database");
    // Room for the longest entry a user database gives.
    let mut text = vec![0; 64 * 1024];
    // SAFETY: passwd is integers and pointers, so all zeros is one of its values; it is only read after
    // getpwuid_r has filled it in.
    let mut entry: libc::passwd = unsafe { std::mem::zeroed() };
    let mut found: *mut libc::passwd = std::ptr::null_mut();
    let mut said = libc::EINTR;
    // A signal may interrupt the question: asked again, a few times.
    for _ in 0..4 {
        // SAFETY: `entry`, `text` and `found` are owned here and outlive the call. getpwuid_r writes the entry
        // into `entry`, its strings into `text` and never past the length given, and into `found` either null
        // or the address of `entry`.
        said =
            unsafe { libc::getpwuid_r(uid, &raw mut entry, text.as_mut_ptr(), text.len(), &raw mut found) };
        if said != libc::EINTR {
            break;
        }
    }
    if said != 0 {
        return Err(std::io::Error::from_raw_os_error(said));
    }
    if found.is_null() || entry.pw_dir.is_null() || entry.pw_uid != uid {
        return Err(unknown());
    }
    // SAFETY: getpwuid_r succeeded, so `pw_dir` is a NUL-terminated string inside `text`, which is still
    // alive and unchanged; the bytes are copied before either is dropped.
    let home = unsafe { std::ffi::CStr::from_ptr(entry.pw_dir) }.to_bytes().to_vec();
    if home.first() != Some(&b'/') {
        return Err(std::io::Error::other("no home folder"));
    }
    Ok(std::path::PathBuf::from(std::ffi::OsString::from_vec(home)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Stdio;

    #[test]
    fn the_effective_uid_is_the_one_this_process_s_files_are_made_with() {
        use std::os::unix::fs::MetadataExt as _;
        let dir = std::env::temp_dir().join(format!("shellglow-euid-{}", std::process::id()));
        std::fs::write(&dir, b"").unwrap();
        let made = std::fs::metadata(&dir).unwrap().uid();
        let _ = std::fs::remove_file(&dir);
        assert_eq!(effective_uid(), made);
    }

    #[test]
    fn what_a_program_in_its_own_session_starts_is_stopped_with_it() {
        let mut c = Command::new("sh");
        c.args(["-c", "sleep 30 & sleep 30"]).stdout(Stdio::null()).stderr(Stdio::null());
        own_session(&mut c);
        let mut child = c.spawn().unwrap();
        let start = std::time::Instant::now();
        stop_group(child.id());
        child.wait().unwrap();
        assert!(start.elapsed() < std::time::Duration::from_secs(10));
    }

    #[test]
    fn a_program_that_may_outlive_its_starting_thread_runs_on_when_that_thread_ends() {
        let started = std::thread::spawn(|| {
            let mut c = Command::new("sleep");
            c.arg("30").stdout(Stdio::null()).stderr(Stdio::null());
            own_session_outliving(&mut c);
            c.spawn().unwrap()
        });
        // The thread that started it has ended.
        let mut child = started.join().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(500));
        let running = child.try_wait().unwrap().is_none();
        stop_group(child.id());
        let _ = child.wait();
        assert!(running, "stopped when the thread that started it ended");
    }

    #[test]
    fn no_signal_for_an_id_that_names_no_program_s_group() {
        // Would stop everything this account runs, or Shellglow's own group.
        stop_group(0);
        stop_group(1);
        stop_group(u32::MAX);
    }
}
