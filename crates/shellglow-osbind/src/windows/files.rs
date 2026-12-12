// SPDX-License-Identifier: GPL-3.0-only
//! Who owns the vault's files on Windows and who else may read them (ADR 0020 D5, checks 2 and 3).
//!
//! Windows describes both in its security descriptor language (SDDL), which is read here as text: only the calls
//! that fetch and set the descriptor need `unsafe`.

use crate::files::Access;
use std::io;
use std::path::Path;
use windows_sys::Win32::Foundation::{ERROR_SUCCESS, LocalFree};
use windows_sys::Win32::Security::Authorization::{
    ConvertSecurityDescriptorToStringSecurityDescriptorW,
    ConvertStringSecurityDescriptorToSecurityDescriptorW, GetNamedSecurityInfoW, SDDL_REVISION_1,
    SE_FILE_OBJECT, SetNamedSecurityInfoW,
};
use windows_sys::Win32::Security::{
    ACL, DACL_SECURITY_INFORMATION, GetSecurityDescriptorControl, GetSecurityDescriptorDacl,
    GetSecurityDescriptorOwner, OWNER_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION,
    PSECURITY_DESCRIPTOR, PSID, SE_DACL_PROTECTED, UNPROTECTED_DACL_SECURITY_INFORMATION,
};

/// A path as Windows takes it: UTF-16, ending in a NUL.
fn wide(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str().encode_wide().chain([0]).collect()
}

/// A descriptor Windows allocated, given back with `LocalFree` when it goes.
struct Descriptor(PSECURITY_DESCRIPTOR);

impl Drop for Descriptor {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the pointer came from a Windows call that allocates with LocalAlloc; freed once, here.
            unsafe { LocalFree(self.0.cast()) };
        }
    }
}

/// The owner and access list of a file or folder, as SDDL text.
fn sddl(path: &Path) -> io::Result<String> {
    let name = wide(path);
    let mut descriptor = Descriptor(std::ptr::null_mut());
    // SAFETY: `name` ends in a NUL and lives for the call; the owner, group, list and audit pointers aren't
    // wanted, so they are null, which Windows allows when the descriptor itself is asked for; Windows writes a
    // descriptor it allocated, which `Descriptor` frees.
    let error = unsafe {
        GetNamedSecurityInfoW(
            name.as_ptr(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &raw mut descriptor.0,
        )
    };
    if error != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(i32::try_from(error).unwrap_or(i32::MAX)));
    }
    let mut text: windows_sys::core::PWSTR = std::ptr::null_mut();
    // SAFETY: the descriptor is valid (above); Windows writes a NUL-ended string it allocated into `text`; the
    // length isn't wanted, so its pointer is null.
    let made = unsafe {
        ConvertSecurityDescriptorToStringSecurityDescriptorW(
            descriptor.0,
            SDDL_REVISION_1,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            &raw mut text,
            std::ptr::null_mut(),
        )
    };
    if made == 0 || text.is_null() {
        return Err(io::Error::last_os_error());
    }
    let mut length = 0;
    // SAFETY: `text` ends in a NUL, so every place read up to it is inside the string.
    while unsafe { *text.add(length) } != 0 {
        length += 1;
    }
    // SAFETY: the `length` places before the NUL are the string.
    let out = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(text, length) });
    // SAFETY: Windows allocated `text` with LocalAlloc; it isn't used after this.
    unsafe { LocalFree(text.cast()) };
    Ok(out)
}

/// Whether `path` is this account's, and whether anyone else but the system and administrators may open it.
pub(crate) fn access(path: &Path) -> io::Result<Access> {
    let me = super::pipe_acl::account()?;
    Ok(judge(&sddl(path)?, &me))
}

/// Reads SDDL such as `O:S-1-5-21-…D:PAI(A;;FA;;;SY)(A;;FA;;;S-1-5-21-…)`.
pub(crate) fn judge(sddl: &str, me: &str) -> Access {
    let is_me = |sid: &str| {
        sid == me
            // Windows writes the built-in Administrator account as LA, and its owner rights as OW.
            || (sid == "LA" && me.ends_with("-500"))
    };
    let Some(rest) = sddl.strip_prefix("O:") else { return Access::NotMine };
    let owner_end = ["G:", "D:", "S:"].iter().filter_map(|m| rest.find(m)).min().unwrap_or(rest.len());
    let (owner, rest) = rest.split_at(owner_end);
    // Made by an elevated run of this account: Administrators or the system own it. Both are trusted already
    // (check 3), and the owner can be set back to this account, so it is only wider than it should be.
    if owner == "BA" || owner == "SY" {
        return Access::Wider;
    }
    if !is_me(owner) {
        return Access::NotMine;
    }
    let Some(dacl) = rest.find("D:").and_then(|at| rest.get(at + 2..)) else { return Access::Wider };
    // No list at all lets everyone in.
    if dacl.starts_with("NO_ACCESS_CONTROL") {
        return Access::Wider;
    }
    let dacl = dacl.split("S:").next().unwrap_or(dacl);
    for ace in dacl.split('(').skip(1) {
        let ace = ace.split(')').next().unwrap_or("");
        let fields: Vec<&str> = ace.split(';').collect();
        let (Some(kind), Some(flags), Some(sid)) = (fields.first(), fields.get(1), fields.get(5)) else {
            return Access::Wider;
        };
        // Entries that deny, or only pass down to what is made inside, let no one in here.
        let allows = matches!(*kind, "A" | "OA" | "XA" | "ZA");
        // Flags are two letters each, run together (`OICIIO`): `CIOI` holds no IO, though the letters line up.
        let inherit_only = flags.as_bytes().chunks(2).any(|f| f == b"IO");
        if !allows || inherit_only {
            continue;
        }
        if !(is_me(sid) || matches!(*sid, "SY" | "S-1-5-18" | "BA" | "S-1-5-32-544" | "OW")) {
            return Access::Wider;
        }
    }
    Access::Private
}

/// Makes `path` this account's, with access for it, the system and administrators only, nothing inherited.
pub(crate) fn make_private(path: &Path, folder: bool) -> io::Result<()> {
    let me = super::pipe_acl::account()?;
    let pass_down = if folder { "OICI" } else { "" };
    let text = format!("O:{me}D:P(A;{pass_down};FA;;;{me})(A;{pass_down};FA;;;SY)(A;{pass_down};FA;;;BA)");
    let text: Vec<u16> = text.encode_utf16().chain([0]).collect();
    let mut descriptor = Descriptor(std::ptr::null_mut());
    // SAFETY: `text` ends in a NUL and lives for the call; Windows writes a descriptor it allocated, which
    // `Descriptor` frees; the size isn't wanted.
    let made = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            text.as_ptr(),
            SDDL_REVISION_1,
            &raw mut descriptor.0,
            std::ptr::null_mut(),
        )
    };
    if made == 0 || descriptor.0.is_null() {
        return Err(io::Error::last_os_error());
    }
    let mut owner: PSID = std::ptr::null_mut();
    let mut defaulted = 0;
    // SAFETY: the descriptor is valid; Windows writes a pointer into it (not a copy) into `owner`.
    if unsafe { GetSecurityDescriptorOwner(descriptor.0, &raw mut owner, &raw mut defaulted) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut present = 0;
    let mut dacl: *mut ACL = std::ptr::null_mut();
    // SAFETY: as above, for the access list.
    if unsafe { GetSecurityDescriptorDacl(descriptor.0, &raw mut present, &raw mut dacl, &raw mut defaulted) }
        == 0
        || present == 0
    {
        return Err(io::Error::last_os_error());
    }
    let name = wide(path);
    // SAFETY: `name` ends in a NUL; `owner` and `dacl` point into the descriptor, which lives until the end of
    // this function; the group and audit list aren't changed, so they are null.
    let error = unsafe {
        SetNamedSecurityInfoW(
            name.as_ptr(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            owner,
            std::ptr::null_mut(),
            dacl,
            std::ptr::null(),
        )
    };
    if error != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(i32::try_from(error).unwrap_or(i32::MAX)));
    }
    Ok(())
}

/// The access list in a descriptor's text: whether it keeps the folder's entries out, and its entries.
fn access_list(sddl: &str) -> Option<(bool, &str)> {
    let list = sddl.get(sddl.find("D:")? + 2..)?;
    // Without any entry there is nothing to compare by.
    let (flags, entries) = list.split_at(list.find('(')?);
    Some((flags.contains('P'), entries))
}

/// Gives `to` the access list `from` has: its own entries, and what the folder passes down if `from` takes that.
/// If it has that list already nothing is set: on some shares a person may write files but not access lists.
pub(crate) fn copy_access(from: &Path, to: &Path) -> io::Result<()> {
    if let (Ok(wanted), Ok(have)) = (sddl(from), sddl(to))
        && let (Some(wanted), Some(have)) = (access_list(&wanted), access_list(&have))
        && wanted == have
    {
        return Ok(());
    }
    let name = wide(from);
    let mut descriptor = Descriptor(std::ptr::null_mut());
    let mut dacl: *mut ACL = std::ptr::null_mut();
    // SAFETY: `name` ends in a NUL and lives for the call; what isn't wanted is null, as Windows allows; Windows
    // writes a descriptor it allocated, which `Descriptor` frees, and a pointer into it into `dacl`.
    let error = unsafe {
        GetNamedSecurityInfoW(
            name.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &raw mut dacl,
            std::ptr::null_mut(),
            &raw mut descriptor.0,
        )
    };
    if error != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(i32::try_from(error).unwrap_or(i32::MAX)));
    }
    let (mut control, mut revision) = (0, 0);
    // SAFETY: the descriptor is valid (above); Windows writes two numbers.
    if unsafe { GetSecurityDescriptorControl(descriptor.0, &raw mut control, &raw mut revision) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let inherits = if control & SE_DACL_PROTECTED != 0 {
        PROTECTED_DACL_SECURITY_INFORMATION
    } else {
        UNPROTECTED_DACL_SECURITY_INFORMATION
    };
    let name = wide(to);
    // SAFETY: `name` ends in a NUL; `dacl` points into the descriptor, which lives until the end of this function
    // (or is null, which is no list, as `from` has); the owner, group and audit list aren't changed.
    let error = unsafe {
        SetNamedSecurityInfoW(
            name.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | inherits,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            dacl,
            std::ptr::null(),
        )
    };
    if error != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(i32::try_from(error).unwrap_or(i32::MAX)));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: &str = "S-1-5-21-1-2-3-1001";

    #[test]
    fn only_this_account_the_system_and_administrators_count_as_private() {
        let mine = format!("O:{ME}D:PAI(A;;FA;;;SY)(A;;FA;;;BA)(A;;FA;;;{ME})");
        assert_eq!(judge(&mine, ME), Access::Private);
        // Inherited entries count the same; ones only passed down to children don't count here.
        let inherited =
            format!("O:{ME}G:S-1-5-21-1-2-3-513D:AI(A;ID;FA;;;{ME})(A;OICIIO;GA;;;CO)(D;;FA;;;WD)");
        assert_eq!(judge(&inherited, ME), Access::Private);
        // Passed down to children and applying here too: `CI` then `OI` reads as IO only across the two.
        assert_eq!(judge(&format!("O:{ME}D:(A;CIOI;FA;;;WD)(A;;FA;;;{ME})"), ME), Access::Wider);
        assert_eq!(judge(&format!("O:{ME}D:(A;CIOI;FA;;;{ME})"), ME), Access::Private);
        assert_eq!(judge(&format!("O:{ME}D:(A;;FR;;;BU)(A;;FA;;;{ME})"), ME), Access::Wider);
        assert_eq!(judge(&format!("O:{ME}D:(A;;FA;;;WD)"), ME), Access::Wider);
        assert_eq!(judge(&format!("O:{ME}D:NO_ACCESS_CONTROL"), ME), Access::Wider);
        assert_eq!(judge("O:S-1-5-21-1-2-3-1002D:(A;;FA;;;S-1-5-21-1-2-3-1002)", ME), Access::NotMine);
        // Made by an elevated run: the owner goes back to this account, and the vault's own tag still decides.
        assert_eq!(judge("O:BAD:(A;;FA;;;BA)", ME), Access::Wider);
        assert_eq!(judge(&format!("O:SYD:(A;;FA;;;SY)(A;;FA;;;{ME})"), ME), Access::Wider);
        assert_eq!(judge("garbage", ME), Access::NotMine);
    }

    #[test]
    #[allow(clippy::unwrap_used)] // A test: a failure is the finding.
    fn a_file_made_private_is_judged_private_and_a_wider_one_is_found() {
        let dir = std::env::temp_dir().join(format!("shellglow-acl-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("vault.sgv");
        std::fs::write(&file, b"x").unwrap();
        make_private(&file, false).unwrap();
        assert_eq!(access(&file).unwrap(), Access::Private);
        // Everyone may read it now.
        let me = super::super::pipe_acl::account().unwrap();
        let text: Vec<u16> =
            format!("O:{me}D:P(A;;FA;;;{me})(A;;FR;;;WD)").encode_utf16().chain([0]).collect();
        let mut descriptor = Descriptor(std::ptr::null_mut());
        // SAFETY: as in `make_private`.
        let made = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                text.as_ptr(),
                SDDL_REVISION_1,
                &raw mut descriptor.0,
                std::ptr::null_mut(),
            )
        };
        assert_ne!(made, 0);
        let name = wide(&file);
        let (mut present, mut defaulted, mut dacl) = (0, 0, std::ptr::null_mut());
        // SAFETY: as in `make_private`.
        unsafe {
            GetSecurityDescriptorDacl(descriptor.0, &raw mut present, &raw mut dacl, &raw mut defaulted)
        };
        // SAFETY: as in `make_private`.
        let error = unsafe {
            SetNamedSecurityInfoW(
                name.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                dacl,
                std::ptr::null(),
            )
        };
        assert_eq!(error, ERROR_SUCCESS);
        assert_eq!(access(&file).unwrap(), Access::Wider);
        // A file beside it takes the same list, wide or private.
        let beside = dir.join("beside");
        std::fs::write(&beside, b"x").unwrap();
        make_private(&beside, false).unwrap();
        copy_access(&file, &beside).unwrap();
        assert_eq!(access(&beside).unwrap(), Access::Wider);
        make_private(&file, false).unwrap();
        assert_eq!(access(&file).unwrap(), Access::Private);
        copy_access(&file, &beside).unwrap();
        assert_eq!(access(&beside).unwrap(), Access::Private);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn access_lists_compare_without_the_owner() {
        let a = access_list("O:BAD:AI(A;ID;FA;;;BA)");
        assert_eq!(a, Some((false, "(A;ID;FA;;;BA)")));
        assert_eq!(a, access_list("O:SYD:(A;ID;FA;;;BA)"));
        assert_ne!(a, access_list("O:BAD:PAI(A;ID;FA;;;BA)"));
        assert_ne!(a, access_list("O:BAD:(A;;FA;;;BA)"));
        assert_eq!(access_list("O:BAD:NO_ACCESS_CONTROL"), None);
    }
}
