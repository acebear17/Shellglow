// SPDX-License-Identifier: GPL-3.0-only
//! An installer closing a program and opening it again (ADR 0034), through Windows' own Restart Manager, which
//! Windows Installer uses. The program is a copy of this test.
#![cfg(windows)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};
use windows_sys::Win32::System::RestartManager::{
    CCH_RM_SESSION_KEY, RmEndSession, RmRegisterResources, RmRestart, RmShutdown, RmStartSession,
};

/// Not a test of its own: what the copy does. It notes each start, and closes when asked unless `refuse` is there.
#[test]
fn the_program() {
    let folder = std::env::current_exe().unwrap().parent().unwrap().to_path_buf();
    if !folder.join("is-the-copy").exists() {
        return;
    }
    let again = std::env::args().any(|a| a == "opened again");
    let args = ["the_program", "--exact", "opened again"].map(Into::into);
    shellglow_osbind::reopen_after_setup(&args).unwrap();
    let (asked, refuse) = (folder.join("asked"), folder.join("refuse"));
    let may = move || {
        std::fs::write(&asked, "").unwrap();
        !refuse.exists()
    };
    shellglow_osbind::on_setup(may, || std::process::exit(0)).unwrap();
    std::fs::write(folder.join(if again { "second" } else { "first" }), "").unwrap();
    // Ends by itself, whatever happens to the test.
    std::thread::sleep(Duration::from_secs(60));
}

fn until(what: &str, done: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(30);
    while !done() {
        assert!(Instant::now() < end, "{what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

struct Program {
    folder: PathBuf,
    exe: PathBuf,
    child: Child,
}

impl Program {
    fn start(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("shellglow-setup-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("is-the-copy"), "").unwrap();
        let exe = folder.join(format!("setup-{name}.exe"));
        std::fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
        let child = Command::new(&exe).args(["the_program", "--exact"]).spawn().unwrap();
        until("the program starts", || folder.join("first").exists());
        Self { folder, exe, child }
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

/// What Windows Installer does with a file in use: what closing said, then, if it is to open `again`, what that said.
fn replace(file: &Path, again: bool) -> (u32, u32) {
    let mut session = 0;
    let mut key = [0u16; CCH_RM_SESSION_KEY as usize + 1];
    let name: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
    let names = [name.as_ptr()];
    // SAFETY: `session` and `key` are as large as asked for; `names` is one string that ends in a zero; everything
    // lives until the session, which is ended here, is over.
    unsafe {
        assert_eq!(RmStartSession(&raw mut session, 0, key.as_mut_ptr()), 0);
        let none = std::ptr::null();
        assert_eq!(RmRegisterResources(session, 1, names.as_ptr(), 0, none, 0, std::ptr::null()), 0);
        let closed = RmShutdown(session, 0, None);
        let opened = if again { RmRestart(session, 0, None) } else { 0 };
        RmEndSession(session);
        (closed, opened)
    }
}

#[test]
fn an_installer_closes_it_and_opens_it_again() {
    let mut program = Program::start("yes");
    assert_eq!(replace(&program.exe, true), (0, 0));
    assert!(program.child.try_wait().unwrap().is_some_and(|s| s.success()), "it closed by itself");
    assert!(program.folder.join("asked").exists());
    until("it opens again, with its arguments", || program.folder.join("second").exists());
    // The second one answers the same way, which also ends it.
    assert_eq!(replace(&program.exe, false).0, 0);
}

#[test]
fn an_installer_is_refused_while_something_would_be_lost() {
    let mut program = Program::start("no");
    std::fs::write(program.folder.join("refuse"), "").unwrap();
    assert_ne!(replace(&program.exe, true).0, 0);
    assert!(program.folder.join("asked").exists());
    assert!(program.child.try_wait().unwrap().is_none(), "it stays open");
}
