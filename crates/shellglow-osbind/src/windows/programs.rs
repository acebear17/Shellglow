// SPDX-License-Identifier: GPL-3.0-only
//! The programs that a terminal's console serves.
//!
//! Windows has a documented call only for the console a program is in itself (`GetConsoleProcessList`), and a program
//! can be in one at a time: each question about a terminal's would take a helper program. So every program that runs
//! is asked for its console instead. Microsoft's headers have that question but don't describe it, so its answer
//! counts only while it is what it has to be: the program that Shellglow itself started to run the terminal's console.

use crate::programs::TerminalProgram;
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows_sys::Wdk::System::Threading::{NtQueryInformationProcess, ProcessOwnerInformation};
use windows_sys::Win32::Foundation::{ERROR_NO_MORE_FILES, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};

/// See [`crate::programs_in_terminal`].
pub(crate) fn in_terminal(started: u32) -> io::Result<Vec<TerminalProgram>> {
    let all = running()?;
    let own = open(started).and_then(|p| console(&p)).ok_or_else(|| io::Error::other("it has no console"))?;
    // The two lowest bits aren't part of the id.
    if !all.iter().any(|p| p.id as usize == own & !3 && p.parent == std::process::id()) {
        return Err(io::Error::other("its console isn't one of Shellglow's"));
    }
    let (mut found, mut silent) = (Vec::new(), Vec::new());
    for program in all {
        let process = open(program.id);
        match process.as_ref().and_then(console) {
            Some(console) if console == own => {
                found.push(TerminalProgram {
                    file: process.as_ref().map(file).unwrap_or_default(),
                    ..program
                });
            }
            Some(_) => {}
            None => silent.push(program),
        }
    }
    // Another account's may not be asked: one that was started from here counts.
    silent.retain(|s| found.iter().any(|f| f.id == s.parent));
    found.append(&mut silent);
    Ok(found)
}

fn open(id: u32) -> Option<OwnedHandle> {
    // SAFETY: OpenProcess only reads its arguments.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id) };
    // SAFETY: the handle was just opened, and is owned by the value made from it alone, which closes it.
    (!process.is_null()).then(|| unsafe { OwnedHandle::from_raw_handle(process) })
}

/// The program that runs this one's console, by its id with the lowest bit set. Without a console it is another
/// number: 1, or the id of the program that started it.
fn console(process: &OwnedHandle) -> Option<usize> {
    let mut console = 0usize;
    // SAFETY: the handle is open for the call, with the right the question needs. `console` is owned here and lives
    // for the call, which writes no more than the size given: its own. Windows checks that size against the question's,
    // and allows no place for the length it wrote.
    let status = unsafe {
        NtQueryInformationProcess(
            process.as_raw_handle(),
            ProcessOwnerInformation,
            (&raw mut console).cast(),
            u32::try_from(size_of::<usize>()).ok()?,
            std::ptr::null_mut(),
        )
    };
    (status == 0).then_some(console)
}

/// The path of a program's file, empty when Windows doesn't say. Reading it is slow, so only a few are asked.
fn file(process: &OwnedHandle) -> String {
    // The longest path there can be.
    let mut path = vec![0u16; 32_768];
    let mut length = 32_768;
    // SAFETY: the handle is open for the call, with the right it needs; `path` has room for `length` characters, and
    // both live for the call, which writes no more than that and sets `length` to what it wrote.
    let read = unsafe {
        QueryFullProcessImageNameW(
            process.as_raw_handle(),
            PROCESS_NAME_WIN32,
            path.as_mut_ptr(),
            &raw mut length,
        )
    };
    let read = if read == 0 { None } else { path.get(..length as usize) };
    String::from_utf16_lossy(read.unwrap_or_default())
}

/// Every program that runs, its file yet to be asked for.
fn running() -> io::Result<Vec<TerminalProgram>> {
    let mut entry = PROCESSENTRY32W {
        dwSize: u32::try_from(size_of::<PROCESSENTRY32W>()).map_err(io::Error::other)?,
        ..Default::default()
    };
    // SAFETY: CreateToolhelp32Snapshot only reads its arguments.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the handle was just opened, and is owned by the value made from it alone, which closes it.
    let snapshot = unsafe { OwnedHandle::from_raw_handle(snapshot) };
    let mut all = Vec::new();
    // SAFETY: the snapshot's handle is open, and `entry` is a whole PROCESSENTRY32W with its size set, as Windows
    // asks; it is written by the call and lives past it.
    let mut more = unsafe { Process32FirstW(snapshot.as_raw_handle(), &raw mut entry) } != 0;
    while more {
        all.push(TerminalProgram {
            id: entry.th32ProcessID,
            parent: entry.th32ParentProcessID,
            file: String::new(),
        });
        // SAFETY: as for Process32FirstW.
        more = unsafe { Process32NextW(snapshot.as_raw_handle(), &raw mut entry) } != 0;
    }
    // Why there is no more: a list that ends for any other reason than its end may miss some.
    let end = io::Error::last_os_error();
    if end.raw_os_error() != Some(ERROR_NO_MORE_FILES.cast_signed()) {
        return Err(end);
    }
    Ok(all)
}
