// SPDX-License-Identifier: GPL-3.0-only
//! Programs that end together (ADR 0015): what a password manager's program starts in turn, such as the
//! `node` behind npm's `bw.cmd`, holds the same secrets in its environment, so it is stopped with it, even once
//! the program itself has ended and its id says nothing any more. A Windows job does this by its handle.

use std::io;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::process::{Child, Command};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject,
    TerminateJobObject,
};
use windows_sys::Win32::System::Threading::{
    CREATE_SUSPENDED, OpenProcess, OpenThread, PROCESS_SET_QUOTA, PROCESS_TERMINATE, ResumeThread,
    THREAD_SUSPEND_RESUME,
};

/// The creation flag that starts a program paused, for [`ProgramGroup::adopt_paused`].
pub const START_PAUSED: u32 = CREATE_SUSPENDED;

/// A group of programs: every one still running in it is stopped when it is dropped.
pub struct ProgramGroup {
    job: HANDLE,
}

// SAFETY: the handle is a kernel object's, owned by this value alone and closed once, in `drop`; Windows lets
// any thread use it.
unsafe impl Send for ProgramGroup {}
// SAFETY: as above; `add` only hands the handle to Windows, which serialises what it does with the job.
unsafe impl Sync for ProgramGroup {}

impl ProgramGroup {
    /// An empty group.
    ///
    /// # Errors
    /// When Windows can't make it.
    pub fn new() -> io::Result<Self> {
        // SAFETY: no security attributes and no name, both given as null as Windows allows; the handle it
        // returns is owned by the value made from it, which closes it.
        let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if job.is_null() {
            return Err(io::Error::last_os_error());
        }
        let group = Self { job };
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let size =
            u32::try_from(size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>()).map_err(io::Error::other)?;
        // SAFETY: the job's handle is open; `limits` is a whole JOBOBJECT_EXTENDED_LIMIT_INFORMATION of the
        // size given, as this information class asks, and lives for the call, which only reads it.
        let set = unsafe {
            SetInformationJobObject(
                group.job,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size,
            )
        };
        if set == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(group)
    }

    /// Starts a program in the group: paused, put in it, then let run, so nothing it starts is outside it.
    /// `flags` are the creation flags it is started with otherwise. Whether it joined comes back with it: when
    /// Windows won't put it in (Shellglow's own job forbids it), it runs all the same, outside.
    ///
    /// # Errors
    /// When it can't be started, or can't be let run (then it is stopped).
    pub fn start(&self, command: &mut Command, flags: u32) -> io::Result<(Child, bool)> {
        command.creation_flags(flags | CREATE_SUSPENDED);
        let mut child = command.spawn()?;
        let joined = self.add(&child).is_ok();
        if let Err(e) = resume(child.id()) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(e);
        }
        Ok((child, joined))
    }

    /// Puts a program that something else started paused (`CREATE_SUSPENDED`), such as an async runtime, in the
    /// group by its id, then lets it run. A paused program can't end, so its id can't be given to another one in
    /// between. Whether it joined comes back: when Windows won't put it in, it is left paused, and the caller
    /// stops it (a program that can't be stopped with what it starts is never let run).
    ///
    /// # Errors
    /// When it can't be let run (the caller then stops it).
    pub fn adopt_paused(&self, pid: u32) -> io::Result<bool> {
        // SAFETY: only asks for a handle to the process by its id, with the rights a job needs; it is closed
        // right after use.
        let process = unsafe { OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid) };
        let joined = if process.is_null() {
            false
        } else {
            // SAFETY: both handles are open for the call: the job's is owned here, the process's was just
            // opened with the rights the call needs.
            let added = unsafe { AssignProcessToJobObject(self.job, process) } != 0;
            // SAFETY: the process's handle is open and closed once, here.
            let _ = unsafe { CloseHandle(process) };
            added
        };
        if joined {
            resume(pid)?;
        }
        Ok(joined)
    }

    /// Stops every program in the group now.
    pub fn stop(&self) {
        // SAFETY: the job's handle is open and owned here; stopping what is in it changes nothing of this
        // process's memory.
        let _ = unsafe { TerminateJobObject(self.job, 1) };
    }

    /// Puts a program that was just started in the group; what it starts from then on is in it too.
    ///
    /// # Errors
    /// When Windows won't (the program already ended, or is in a job that doesn't allow it).
    pub fn add(&self, child: &Child) -> io::Result<()> {
        // SAFETY: both handles are open for the call: the job's is owned here, the program's is borrowed from
        // `child`, which keeps it open while borrowed.
        let added = unsafe { AssignProcessToJobObject(self.job, child.as_raw_handle()) };
        if added == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

/// Lets a program started paused run: its one thread, as a program just made has, is resumed.
fn resume(pid: u32) -> io::Result<()> {
    // SAFETY: a snapshot of every thread on this computer; the handle it returns is closed below.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
    if snapshot == INVALID_HANDLE_VALUE || snapshot.is_null() {
        return Err(io::Error::last_os_error());
    }
    let mut entry = THREADENTRY32 {
        dwSize: u32::try_from(size_of::<THREADENTRY32>()).map_err(io::Error::other)?,
        cntUsage: 0,
        th32ThreadID: 0,
        th32OwnerProcessID: 0,
        tpBasePri: 0,
        tpDeltaPri: 0,
        dwFlags: 0,
    };
    let mut resumed = 0;
    let mut failed = None;
    // SAFETY: the snapshot's handle is open, and `entry` is a whole THREADENTRY32 with its size set, as
    // Windows asks; it is written by the call and lives past it.
    let mut more = unsafe { Thread32First(snapshot, &raw mut entry) } != 0;
    while more {
        if entry.th32OwnerProcessID == pid {
            // SAFETY: only asks for a handle to the thread by its id; it is closed right after use.
            let thread = unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID) };
            if thread.is_null() {
                failed = Some(io::Error::last_os_error());
            } else {
                // SAFETY: the thread's handle is open, with the right to resume it, and closed once here.
                let count = unsafe { ResumeThread(thread) };
                // SAFETY: as above.
                let _ = unsafe { CloseHandle(thread) };
                if count == u32::MAX {
                    failed = Some(io::Error::last_os_error());
                } else {
                    resumed += 1;
                }
            }
        }
        // SAFETY: as for Thread32First.
        more = unsafe { Thread32Next(snapshot, &raw mut entry) } != 0;
    }
    // SAFETY: the snapshot's handle is open and closed once, here.
    let _ = unsafe { CloseHandle(snapshot) };
    match (resumed, failed) {
        (0, Some(e)) => Err(e),
        // Not NotFound: that would read as a program that isn't installed.
        (0, None) => Err(io::Error::other("the program has no thread to run")),
        _ => Ok(()),
    }
}

impl Drop for ProgramGroup {
    fn drop(&mut self) {
        // SAFETY: the handle is open and owned by this value, and closed only here; closing the last handle to
        // the job stops every program still in it, which is what it is for.
        let _ = unsafe { CloseHandle(self.job) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};

    fn ping(seconds: &str) -> Command {
        let mut c = Command::new("ping");
        c.args(["-n", seconds, "127.0.0.1"]).stdout(Stdio::null()).stderr(Stdio::null());
        c
    }

    #[test]
    fn programs_in_a_group_end_with_it() {
        let group = ProgramGroup::new().unwrap();
        let (mut child, joined) = group.start(&mut ping("30"), 0).unwrap();
        assert!(joined);
        let start = std::time::Instant::now();
        drop(group);
        child.wait().unwrap();
        assert!(start.elapsed() < std::time::Duration::from_secs(10));
    }

    #[test]
    fn a_program_started_in_a_group_runs_and_can_be_stopped() {
        let group = ProgramGroup::new().unwrap();
        // Let run after joining: it ends by itself.
        let (mut child, _) = group.start(&mut ping("1"), 0).unwrap();
        assert!(child.wait().unwrap().success());
        let (mut child, _) = group.start(&mut ping("30"), 0).unwrap();
        let start = std::time::Instant::now();
        group.stop();
        child.wait().unwrap();
        assert!(start.elapsed() < std::time::Duration::from_secs(10));
    }
}
