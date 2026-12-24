// SPDX-License-Identifier: GPL-3.0-only
//! Windows calls with no safe form in the standard library.

pub(crate) mod contain;
pub(crate) mod dpapi;
pub(crate) mod files;
pub(crate) mod job;
pub(crate) mod looks;
pub(crate) mod pipe_acl;
pub(crate) mod programs;
pub(crate) mod setup;
pub(crate) mod window_move;

use crate::binding::BindingError;
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

/// This computer's id: the one Windows made when it was installed.
pub(crate) fn machine() -> Result<String, BindingError> {
    let key = winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags(r"SOFTWARE\Microsoft\Cryptography", winreg::enums::KEY_READ)
        .map_err(|e| BindingError::System(e.to_string()))?;
    let id: String = key.get_value("MachineGuid").map_err(|e| BindingError::System(e.to_string()))?;
    let id = id.trim().to_ascii_lowercase();
    if id.is_empty() {
        return Err(BindingError::System("this computer has no id".into()));
    }
    Ok(id)
}

/// How much memory this computer has, in bytes.
pub(crate) fn memory() -> Option<u64> {
    let mut status = MEMORYSTATUSEX {
        dwLength: u32::try_from(size_of::<MEMORYSTATUSEX>()).ok()?,
        dwMemoryLoad: 0,
        ullTotalPhys: 0,
        ullAvailPhys: 0,
        ullTotalPageFile: 0,
        ullAvailPageFile: 0,
        ullTotalVirtual: 0,
        ullAvailVirtual: 0,
        ullAvailExtendedVirtual: 0,
    };
    // SAFETY: `status` is a whole MEMORYSTATUSEX with its length set, as Windows asks, and lives for the call.
    (unsafe { GlobalMemoryStatusEx(&raw mut status) } != 0).then_some(status.ullTotalPhys)
}

/// Where the pointer is on the screen, in physical pixels.
pub(crate) fn pointer() -> Option<(i32, i32)> {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut at = POINT { x: 0, y: 0 };
    // SAFETY: GetCursorPos writes one POINT, for which `at` has room and lives through the call.
    (unsafe { GetCursorPos(&raw mut at) } != 0).then_some((at.x, at.y))
}
