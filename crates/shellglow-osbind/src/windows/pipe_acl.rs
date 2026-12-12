// SPDX-License-Identifier: GPL-3.0-only
//! Who may open the AI pipe on Windows: only the account Shellglow runs as (ADR 0018).
//!
//! Without this, Windows gives a new pipe its default list: full control for the system, administrators and
//! the owner, and reading for everyone, which lets other accounts on this computer knock. The token would still
//! keep them out, but they shouldn't reach the door at all. Moved here from the AI server so that all `unsafe`
//! code lives in this crate (ADR 0021 R9); it is kept to the calls Windows offers no safe form of, each with what
//! makes it sound.

use std::io;
use tokio::net::windows::named_pipe::{NamedPipeClient, NamedPipeServer, ServerOptions};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, LocalFree};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{
    GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, SID_AND_ATTRIBUTES,
    TOKEN_INFORMATION_CLASS, TOKEN_QUERY, TokenIntegrityLevel, TokenUser,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

/// A security descriptor that lets in this account and no one else, for every pipe of one endpoint.
pub struct PipeAccess {
    descriptor: PSECURITY_DESCRIPTOR,
}

// SAFETY: the descriptor is written once, by Windows, in `new`, and only read after that (Windows copies it into
// each pipe it makes). Nothing else holds the pointer, and it is freed once, in `drop`.
unsafe impl Send for PipeAccess {}
// SAFETY: as above; sharing it only ever reads it.
unsafe impl Sync for PipeAccess {}

impl PipeAccess {
    /// The access list for this account.
    ///
    /// # Errors
    /// When Windows can't say who this process runs as, or can't make the list.
    pub fn new() -> io::Result<Self> {
        let sid = account()?;
        // Protected (P), so nothing is inherited, with one entry: all access (GA) for this account.
        Self::from_text(&format!("O:{sid}D:P(A;;GA;;;{sid})"))
    }

    /// The same, and only for programs with at least this process's rights: one that runs as an administrator
    /// isn't reached by the same account's ordinary programs, which the access list alone would let in (ADR 0058).
    ///
    /// # Errors
    /// As [`PipeAccess::new`].
    pub fn for_my_level() -> io::Result<Self> {
        let sid = account()?;
        // SAFETY: GetCurrentProcess gives a handle to this process that needs no closing.
        let level = sid_of(unsafe { GetCurrentProcess() }, TokenIntegrityLevel)?;
        // The label: nothing below this level may write to it (NW) or read from it (NR).
        Self::from_text(&format!("O:{sid}D:P(A;;GA;;;{sid})S:(ML;;NWNR;;;{level})"))
    }

    fn from_text(text: &str) -> io::Result<Self> {
        let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
        let mut descriptor: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        // SAFETY: `wide` ends in a NUL and lives for the call; Windows writes a pointer it allocated into
        // `descriptor`, which `drop` gives back with LocalFree. The size isn't wanted, so its pointer is null.
        let made = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                wide.as_ptr(),
                SDDL_REVISION_1,
                &raw mut descriptor,
                std::ptr::null_mut(),
            )
        };
        if made == 0 || descriptor.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self { descriptor })
    }

    /// The same list for another thing Windows makes. Valid while `self` is.
    pub(crate) fn attributes(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES {
            nLength: u32::try_from(size_of::<SECURITY_ATTRIBUTES>()).unwrap_or(u32::MAX),
            lpSecurityDescriptor: self.descriptor,
            bInheritHandle: 0,
        }
    }

    /// Makes the pipe with this access list in place of the default one.
    ///
    /// # Errors
    /// What Windows says when the pipe can't be made (for one, `PermissionDenied` when the name is taken).
    pub fn create(&self, options: &ServerOptions, address: &str) -> io::Result<NamedPipeServer> {
        let mut attributes = self.attributes();
        // SAFETY: `attributes` is a whole SECURITY_ATTRIBUTES that lives for the call, and its descriptor is valid
        // for as long as `self` is; Windows copies what it needs before returning.
        unsafe { options.create_with_security_attributes_raw(address, (&raw mut attributes).cast()) }
    }
}

impl Drop for PipeAccess {
    fn drop(&mut self) {
        // SAFETY: the pointer came from ConvertStringSecurityDescriptorToSecurityDescriptorW, which allocates it
        // with LocalAlloc, and is freed only here.
        unsafe { LocalFree(self.descriptor.cast()) };
    }
}

/// Closes a handle when it goes.
struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle came from OpenProcessToken or OpenProcess, and is closed only here.
        unsafe { CloseHandle(self.0) };
    }
}

/// The account this process runs as, as text such as `S-1-5-21-…-1001`.
pub(crate) fn account() -> io::Result<String> {
    // SAFETY: GetCurrentProcess gives a handle to this process that needs no closing.
    account_of(unsafe { GetCurrentProcess() })
}

/// Whether the program at the other end of a pipe this process opened runs as the same account, so a pipe
/// another account made first under the name expected isn't spoken to (ADR 0031).
///
/// # Errors
/// When Windows can't say who made the pipe, or who that program runs as.
pub fn pipe_server_is_mine(pipe: &NamedPipeClient) -> io::Result<bool> {
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    let id = server_of(pipe)?;
    // SAFETY: OpenProcess only reads its arguments; the handle it gives is closed by `Handle`.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id) };
    if process.is_null() {
        return Err(io::Error::last_os_error());
    }
    let process = Handle(process);
    Ok(account_of(process.0)? == account()?)
}

/// Whether the program at the other end of a pipe runs in the same sign-in session as this one, so its window is on
/// the screen the person is looking at (ADR 0058).
///
/// # Errors
/// When Windows can't say who made the pipe, or the session of either program.
pub fn pipe_server_shares_my_session(pipe: &NamedPipeClient) -> io::Result<bool> {
    Ok(session_of(server_of(pipe)?)? == session_of(std::process::id())?)
}

/// Lets the program at the other end of a pipe bring its window to the front. Windows allows that only to the
/// program the person just used, which is the one they started, and that one may pass it on (ADR 0058).
///
/// # Errors
/// When Windows can't say who made the pipe, or this program may not take the front itself.
pub fn let_pipe_server_come_forward(pipe: &NamedPipeClient) -> io::Result<()> {
    use windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;
    let id = server_of(pipe)?;
    // SAFETY: takes a number and touches no memory of this process.
    if unsafe { AllowSetForegroundWindow(id) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// The id of the process that made a pipe.
fn server_of(pipe: &NamedPipeClient) -> io::Result<u32> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::Pipes::GetNamedPipeServerProcessId;
    let mut id = 0u32;
    // SAFETY: the handle is the pipe's, open for as long as `pipe` is borrowed; Windows writes one u32 into `id`.
    if unsafe { GetNamedPipeServerProcessId(pipe.as_raw_handle(), &raw mut id) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(id)
}

fn session_of(process: u32) -> io::Result<u32> {
    use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
    let mut session = 0u32;
    // SAFETY: Windows only writes one u32 into `session`.
    if unsafe { ProcessIdToSessionId(process, &raw mut session) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(session)
}

/// The account a process runs as, as text such as `S-1-5-21-…-1001`.
fn account_of(process: HANDLE) -> io::Result<String> {
    sid_of(process, TokenUser)
}

/// The account (`TokenUser`) or the level of rights (`TokenIntegrityLevel`) of a process, as text. No other kind
/// may be asked for: only these two are answered with a structure that is one SID_AND_ATTRIBUTES.
fn sid_of(process: HANDLE, what: TOKEN_INFORMATION_CLASS) -> io::Result<String> {
    if what != TokenUser && what != TokenIntegrityLevel {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut token: HANDLE = std::ptr::null_mut();
    // SAFETY: `process` is a valid process handle for the call; on success Windows writes a token handle into
    // `token`, which `Handle` closes.
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &raw mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let token = Handle(token);
    let mut size = 0u32;
    // SAFETY: with no buffer, Windows only writes the size it needs into `size` (and says the buffer is too small).
    unsafe { GetTokenInformation(token.0, what, std::ptr::null_mut(), 0, &raw mut size) };
    let wanted = usize::try_from(size).unwrap_or(0);
    if wanted < size_of::<SID_AND_ATTRIBUTES>() {
        return Err(io::Error::last_os_error());
    }
    // u64s, so the structure at its start is aligned as it has to be.
    let mut buffer = vec![0u64; wanted.div_ceil(size_of::<u64>())];
    // SAFETY: `buffer` holds at least `size` bytes, and Windows writes no more than that.
    if unsafe { GetTokenInformation(token.0, what, buffer.as_mut_ptr().cast(), size, &raw mut size) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: on success the buffer starts with a TOKEN_USER or a TOKEN_MANDATORY_LABEL (checked above), each of
    // which is one SID_AND_ATTRIBUTES (aligned, and as big as checked above), whose SID points further into the same buffer, which lives until the end of this function.
    let sid = unsafe { (*buffer.as_ptr().cast::<SID_AND_ATTRIBUTES>()).Sid };
    let mut text: windows_sys::core::PWSTR = std::ptr::null_mut();
    // SAFETY: `sid` is valid (above); Windows writes a NUL-ended string it allocated into `text`.
    if unsafe { ConvertSidToStringSidW(sid, &raw mut text) } == 0 || text.is_null() {
        return Err(io::Error::last_os_error());
    }
    let mut length = 0;
    // SAFETY: `text` ends in a NUL, so every place read up to it is inside the string.
    while unsafe { *text.add(length) } != 0 {
        length += 1;
    }
    // SAFETY: the `length` places before the NUL are the string.
    let wide = unsafe { std::slice::from_raw_parts(text, length) };
    let sid = String::from_utf16_lossy(wide);
    // SAFETY: Windows allocated `text` with LocalAlloc; it isn't used after this.
    unsafe { LocalFree(text.cast()) };
    // A SID is only S, digits and dashes; anything else would change the meaning of the access list around it.
    if !sid.starts_with("S-") || !sid.chars().all(|c| c == 'S' || c == '-' || c.is_ascii_digit()) {
        return Err(io::Error::other("this account's id has an unexpected form"));
    }
    Ok(sid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(clippy::unwrap_used)] // A test: a failure is the finding.
    fn this_account_is_found_and_the_list_is_made() {
        let sid = account().unwrap();
        assert!(sid.starts_with("S-1-"), "{sid}");
        let only = PipeAccess::new().unwrap();
        let address = format!(r"\\.\pipe\shellglow-test-owner-only-{}", std::process::id());
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(async {
            let _server = only.create(ServerOptions::new().first_pipe_instance(true), &address).unwrap();
            // The same account can open it.
            let client = tokio::net::windows::named_pipe::ClientOptions::new().open(&address).unwrap();
            // And its server is known to run as this account (ADR 0031: KeePassXC's pipe).
            assert!(pipe_server_is_mine(&client).unwrap());
        });
    }

    #[test]
    #[allow(clippy::unwrap_used)] // A test: a failure is the finding.
    fn a_pipe_for_this_level_is_labelled_and_its_own_level_gets_in() {
        // SAFETY: GetCurrentProcess gives a handle to this process that needs no closing.
        let level = sid_of(unsafe { GetCurrentProcess() }, TokenIntegrityLevel).unwrap();
        assert!(level.starts_with("S-1-16-"), "{level}");
        let only = PipeAccess::for_my_level().unwrap();
        let address = format!(r"\\.\pipe\shellglow-test-my-level-{}", std::process::id());
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(async {
            let _server = only.create(ServerOptions::new().first_pipe_instance(true), &address).unwrap();
            let client = tokio::net::windows::named_pipe::ClientOptions::new().open(&address).unwrap();
            assert!(pipe_server_is_mine(&client).unwrap());
            assert!(pipe_server_shares_my_session(&client).unwrap());
        });
    }

    #[test]
    #[allow(clippy::unwrap_used)] // A test: a failure is the finding.
    fn the_list_for_this_level_holds_its_label() {
        // That Windows then keeps programs below the level out can't be tried here: no process can give a label
        // above its own level, and a lower one would need a second program.
        let only = PipeAccess::for_my_level().unwrap();
        let mut present = 0;
        let (mut list, mut defaulted) = (std::ptr::null_mut(), 0);
        // SAFETY: the descriptor is valid while `only` is; Windows writes the three answers.
        let read = unsafe {
            windows_sys::Win32::Security::GetSecurityDescriptorSacl(
                only.descriptor,
                &raw mut present,
                &raw mut list,
                &raw mut defaulted,
            )
        };
        assert!(read != 0 && present != 0 && !list.is_null());
    }
}
