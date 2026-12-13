// SPDX-License-Identifier: GPL-3.0-only
//! An installer that has to replace Shellglow while it is open (ADR 0034). Windows Installer leaves that to
//! Windows' Restart Manager: it asks every window of the program whether it may close, tells it to, and starts it
//! again afterwards if the program asked for that beforehand.

use std::cell::RefCell;
use std::ffi::{OsStr, OsString};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::sync::mpsc;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Recovery::{
    RESTART_NO_CRASH, RESTART_NO_HANG, RESTART_NO_REBOOT, RegisterApplicationRestart,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, ENDSESSION_CLOSEAPP, GetMessageW, MSG, RegisterClassW,
    WM_ENDSESSION, WM_QUERYENDSESSION, WNDCLASSW, WS_EX_TOOLWINDOW, WS_OVERLAPPED,
};

/// What to do when an installer asks.
struct Asked {
    may_close: Box<dyn Fn() -> bool>,
    close: Box<dyn Fn()>,
}

thread_local! {
    /// Set once on the thread that owns the window, which is also where Windows calls [`answer`].
    static ASKED: RefCell<Option<Asked>> = const { RefCell::new(None) };
}

/// Have Windows start this program again, with `args`, after an installer closed it. Not after a crash or a restart
/// of Windows.
///
/// # Errors
/// When Windows refuses, such as for arguments of more than 1,024 characters.
pub fn reopen_after_setup(args: &[OsString]) -> io::Result<()> {
    let mut line: Vec<u16> = Vec::new();
    for arg in args {
        if !line.is_empty() {
            line.push(u16::from(b' '));
        }
        quote(arg, &mut line);
    }
    line.push(0);
    // SAFETY: `line` ends in a zero and lives for the call, which copies it.
    let said = unsafe {
        RegisterApplicationRestart(line.as_ptr(), RESTART_NO_CRASH | RESTART_NO_HANG | RESTART_NO_REBOOT)
    };
    if said < 0 { Err(io::Error::from_raw_os_error(said)) } else { Ok(()) }
}

/// Answer installers that need this program closed: `may_close` says whether it may, and after a yes `close` is told
/// to. Both run on a thread of their own, and `may_close` has to answer within a few seconds. Signing out of
/// Windows isn't asked about. It stays until the program ends.
///
/// # Errors
/// When Windows can't make the window the question comes to.
pub fn on_setup(
    may_close: impl Fn() -> bool + Send + 'static,
    close: impl Fn() + Send + 'static,
) -> io::Result<()> {
    let (told, made) = mpsc::channel();
    std::thread::Builder::new().name("setup".into()).spawn(move || {
        ASKED.with(|a| {
            *a.borrow_mut() = Some(Asked { may_close: Box::new(may_close), close: Box::new(close) });
        });
        let window = window();
        let open = window.is_ok();
        let _ = told.send(window);
        if open {
            listen();
        }
    })?;
    made.recv().map_err(io::Error::other)?
}

/// A window nobody sees. Not a message-only one: those aren't asked.
fn window() -> io::Result<()> {
    let name: Vec<u16> = "ShellglowSetup\0".encode_utf16().collect();
    // SAFETY: null asks for the handle of this program itself, which is never freed.
    let instance = unsafe { GetModuleHandleW(std::ptr::null()) };
    let class = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(answer),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: instance,
        hIcon: std::ptr::null_mut(),
        hCursor: std::ptr::null_mut(),
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: name.as_ptr(),
    };
    // SAFETY: `class` is whole, its name ends in a zero, and `answer` is a window procedure that is always there.
    if unsafe { RegisterClassW(&raw const class) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the class was just registered for this program; the name lives for the call; no parent, menu or data.
    let made = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            name.as_ptr(),
            name.as_ptr(),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        )
    };
    if made.is_null() { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// Hands this thread's messages to [`answer`] until the program ends.
fn listen() {
    let mut message = MSG::default();
    // SAFETY: `message` is a whole MSG that lives for both calls; null means any window of this thread.
    while unsafe { GetMessageW(&raw mut message, std::ptr::null_mut(), 0, 0) } > 0 {
        // SAFETY: `message` was just filled in by Windows.
        unsafe { DispatchMessageW(&raw const message) };
    }
}

unsafe extern "system" fn answer(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let setup = u32::try_from(l & 0xFFFF_FFFF).is_ok_and(|l| l & ENDSESSION_CLOSEAPP != 0);
    match message {
        WM_QUERYENDSESSION if setup => {
            ASKED.with(|a| a.borrow().as_ref().is_none_or(|a| (a.may_close)())).into()
        }
        WM_ENDSESSION if setup => {
            if w != 0 {
                ASKED.with(|a| {
                    if let Some(a) = a.borrow().as_ref() {
                        (a.close)();
                    }
                });
            }
            0
        }
        // SAFETY: what Windows gave this procedure, handed on unchanged.
        _ => unsafe { DefWindowProcW(window, message, w, l) },
    }
}

/// One argument as a program's command line holds it: in quotes when it needs them, with the backslashes before a
/// quote doubled.
fn quote(arg: &OsStr, line: &mut Vec<u16>) {
    const QUOTE: u16 = b'"' as u16;
    const SLASH: u16 = b'\\' as u16;
    let arg: Vec<u16> = arg.encode_wide().collect();
    if !arg.is_empty() && !arg.iter().any(|c| [QUOTE, u16::from(b' '), u16::from(b'\t')].contains(c)) {
        line.extend(arg);
        return;
    }
    line.push(QUOTE);
    let mut slashes = 0;
    for c in arg {
        if c == QUOTE {
            line.extend(std::iter::repeat_n(SLASH, slashes + 1));
        }
        slashes = if c == SLASH { slashes + 1 } else { 0 };
        line.push(c);
    }
    line.extend(std::iter::repeat_n(SLASH, slashes));
    line.push(QUOTE);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_are_quoted_as_programs_read_them() {
        let said = |arg: &str| {
            let mut line = Vec::new();
            quote(OsStr::new(arg), &mut line);
            String::from_utf16(&line).unwrap()
        };
        assert_eq!(said("--profile"), "--profile");
        assert_eq!(said(r"C:\a b\"), r#""C:\a b\\""#);
        assert_eq!(said(r#"a"b"#), r#""a\"b""#);
        assert_eq!(said(r#"a\"b"#), r#""a\\\"b""#);
        assert_eq!(said(""), r#""""#);
    }
}
