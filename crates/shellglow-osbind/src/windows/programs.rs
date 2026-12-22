// SPDX-License-Identifier: GPL-3.0-only
//! The programs that run, and which one started which.

use crate::programs::RunningProgram;
use std::io;
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_NO_MORE_FILES, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};

/// See [`crate::running_programs`].
pub(crate) fn running() -> io::Result<Vec<RunningProgram>> {
    let mut entry = PROCESSENTRY32W {
        dwSize: u32::try_from(size_of::<PROCESSENTRY32W>()).map_err(io::Error::other)?,
        ..Default::default()
    };
    // SAFETY: a snapshot of every program on this computer; the handle it returns is closed below.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE || snapshot.is_null() {
        return Err(io::Error::last_os_error());
    }
    let mut all = Vec::new();
    // SAFETY: the snapshot's handle is open, and `entry` is a whole PROCESSENTRY32W with its size set, as Windows
    // asks; it is written by the call and lives past it.
    let mut more = unsafe { Process32FirstW(snapshot, &raw mut entry) } != 0;
    while more {
        let name: Vec<u16> = entry.szExeFile.iter().copied().take_while(|c| *c != 0).collect();
        all.push(RunningProgram {
            id: entry.th32ProcessID,
            parent: entry.th32ParentProcessID,
            name: String::from_utf16_lossy(&name),
        });
        // SAFETY: as for Process32FirstW.
        more = unsafe { Process32NextW(snapshot, &raw mut entry) } != 0;
    }
    // Why there is no more: a list that ends for any other reason than its end may miss some.
    let end = io::Error::last_os_error();
    // SAFETY: the snapshot's handle is open and closed once, here.
    let _ = unsafe { CloseHandle(snapshot) };
    if end.raw_os_error() != Some(ERROR_NO_MORE_FILES.cast_signed()) {
        return Err(end);
    }
    Ok(all)
}
