// SPDX-License-Identifier: GPL-3.0-only
//! A program shut in by Windows (ADR 0056): it runs in a less privileged
//! AppContainer without capabilities, in a job of its own,
//! and may not start anything. It has its standard input and output and nothing else of the person's.

use std::ffi::{OsStr, OsString, c_void};
use std::fs::File;
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::sync::Mutex;

use super::pipe_acl::PipeAccess;
use windows_sys::Win32::Foundation::{
    HANDLE_FLAG_INHERIT, SetHandleInformation, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::Security::Isolation::{
    CreateAppContainerProfile, DeriveAppContainerSidFromAppContainerName,
};
use windows_sys::Win32::Security::{FreeSid, PSID, SECURITY_CAPABILITIES};
use windows_sys::Win32::System::JobObjects::{
    CreateJobObjectW, JOB_OBJECT_LIMIT_ACTIVE_PROCESS, JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_PROCESS_MEMORY, JOB_OBJECT_UILIMIT_DESKTOP,
    JOB_OBJECT_UILIMIT_DISPLAYSETTINGS, JOB_OBJECT_UILIMIT_EXITWINDOWS, JOB_OBJECT_UILIMIT_GLOBALATOMS,
    JOB_OBJECT_UILIMIT_HANDLES, JOB_OBJECT_UILIMIT_READCLIPBOARD, JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS,
    JOB_OBJECT_UILIMIT_WRITECLIPBOARD, JOBOBJECT_BASIC_UI_RESTRICTIONS, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOBOBJECTINFOCLASS, JobObjectBasicUIRestrictions, JobObjectExtendedLimitInformation,
    SetInformationJobObject, TerminateJobObject,
};
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows_sys::Win32::System::Threading::{
    CREATE_UNICODE_ENVIRONMENT, CreateProcessW, DETACHED_PROCESS, DeleteProcThreadAttributeList,
    EXTENDED_STARTUPINFO_PRESENT, InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST,
    PROC_THREAD_ATTRIBUTE_ALL_APPLICATION_PACKAGES_POLICY, PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY,
    PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROC_THREAD_ATTRIBUTE_JOB_LIST,
    PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES, PROCESS_INFORMATION, STARTF_USESTDHANDLES, STARTUPINFOEXW,
    UpdateProcThreadAttribute, WaitForSingleObject,
};

/// `PROCESS_CREATION_CHILD_PROCESS_RESTRICTED`: the program can't start another.
const NO_CHILDREN: u32 = 1;
/// `PROCESS_CREATION_ALL_APPLICATION_PACKAGES_OPT_OUT`: what is open to every AppContainer isn't open to it.
/// Some programs open folders of the person's that way, the one for temporary files for one.
const NOT_AS_EVERY_APP: u32 = 1;

/// A running contained program. It ends when this is dropped, and when this process ends, however it does.
pub struct ContainedProgram {
    job: OwnedHandle,
    process: OwnedHandle,
}

/// The app's ends of a contained program's standard input and output.
pub struct ContainedPipes {
    pub stdin: File,
    pub stdout: File,
}

impl ContainedProgram {
    /// Starts a program that gets `memory` bytes at most. Of the environment it has only `SystemRoot` and the
    /// folders of the AppContainer, and what it writes to standard error is thrown away.
    ///
    /// "All restricted application packages" (`S-1-15-2-2`) must be allowed to read and run the program's file,
    /// as they are under Program Files.
    ///
    /// # Errors
    /// When any part of the containment can't be had: it is never started without.
    pub fn start(program: &Path, args: &[OsString], memory: usize) -> io::Result<(Self, ContainedPipes)> {
        let job = job(memory)?;
        let (their_in, our_in) = io::pipe()?;
        let (our_out, their_out) = io::pipe()?;
        let nothing = File::options().write(true).open("NUL")?;
        let theirs = [their_in.as_raw_handle(), their_out.as_raw_handle(), nothing.as_raw_handle()];
        for h in theirs {
            // SAFETY: the handle is open, owned by this function until it returns. Another program started by
            // this process at this moment could inherit it too: it could only keep the pipe open, so whoever
            // reads from it also looks at `ended`.
            if unsafe { SetHandleInformation(h, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) } == 0 {
                return Err(io::Error::last_os_error());
            }
        }

        let sid = Sid::new()?;
        let capabilities = SECURITY_CAPABILITIES {
            AppContainerSid: sid.0,
            Capabilities: std::ptr::null_mut(),
            CapabilityCount: 0,
            Reserved: 0,
        };
        let jobs = [job.as_raw_handle()];
        // Declared after what it points to, so it goes first.
        let mut attributes = Attributes::new(5)?;
        attributes.set(PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES, &capabilities)?;
        attributes.set(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, &theirs)?;
        attributes.set(PROC_THREAD_ATTRIBUTE_JOB_LIST, &jobs)?;
        attributes.set(PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY, &NO_CHILDREN)?;
        attributes.set(PROC_THREAD_ATTRIBUTE_ALL_APPLICATION_PACKAGES_POLICY, &NOT_AS_EVERY_APP)?;

        let mut startup = STARTUPINFOEXW::default();
        startup.StartupInfo.cb = u32::try_from(size_of::<STARTUPINFOEXW>()).map_err(io::Error::other)?;
        startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        [startup.StartupInfo.hStdInput, startup.StartupInfo.hStdOutput, startup.StartupInfo.hStdError] =
            theirs;
        startup.lpAttributeList = attributes.list();

        // Only this account may open it. Contained programs share one AppContainer, and Windows would let them
        // into each other.
        let access = PipeAccess::new()?;
        let only_us = access.attributes();

        let file = wide(program.as_os_str())?;
        let mut line = command_line(program.as_os_str(), args)?;
        // Not the app's folder, which an AppContainer may not be let into.
        let system = system_folder()?;
        let root = std::env::var_os("SystemRoot").unwrap_or_default();
        // Windows writes the AppContainer's own folder over the first, and starts nothing without it.
        let environment = [
            wide(OsStr::new("LOCALAPPDATA=."))?,
            wide(&OsString::from_iter([OsStr::new("SystemRoot="), &root]))?,
            vec![0],
        ]
        .concat();
        let mut made = PROCESS_INFORMATION::default();
        // No console: the job has room for this one process, not for a console host beside it.
        let flags = EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT | DETACHED_PROCESS;
        // SAFETY: every text ends in a NUL (the environment in two) and lives for the call, and the command line
        // is a buffer of our own that Windows may write to. `startup` is a whole STARTUPINFOEXW with its size
        // set; its attribute list, and everything that points to (the SID, the handles, the job), and the
        // access list outlive the call. Windows writes the new handles into `made`.
        let ok = unsafe {
            CreateProcessW(
                file.as_ptr(),
                line.as_mut_ptr(),
                &raw const only_us,
                &raw const only_us,
                1,
                flags,
                environment.as_ptr().cast(),
                system.as_ptr(),
                (&raw const startup).cast(),
                &raw mut made,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: both handles were just given to this process, which owns them; each is closed once, by the
        // value made from it here.
        let (process, _thread) = unsafe {
            (OwnedHandle::from_raw_handle(made.hProcess), OwnedHandle::from_raw_handle(made.hThread))
        };
        let pipes = ContainedPipes {
            stdin: File::from(OwnedHandle::from(our_in)),
            stdout: File::from(OwnedHandle::from(our_out)),
        };
        Ok((Self { job, process }, pipes))
    }

    /// Ends it now. Windows may take a moment to clear it away.
    pub fn stop(&self) {
        // SAFETY: the job's handle is open and owned here; only the contained program is in it.
        let _ = unsafe { TerminateJobObject(self.job.as_raw_handle(), 1) };
    }

    /// Whether it has ended.
    #[must_use]
    pub fn ended(&self) -> bool {
        // SAFETY: the process's handle is open and owned here; a wait of no length only asks for its state.
        let state = unsafe { WaitForSingleObject(self.process.as_raw_handle(), 0) };
        debug_assert!(state == WAIT_OBJECT_0 || state == WAIT_TIMEOUT);
        state != WAIT_TIMEOUT
    }
}

/// A job for one process of `memory` bytes, which ends with the last handle to the job, and which keeps off the
/// clipboard and the desktop.
fn job(memory: usize) -> io::Result<OwnedHandle> {
    // SAFETY: no security attributes and no name, both given as null as Windows allows.
    let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    if job.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the handle was just made for this process, and is closed once, by this value.
    let job = unsafe { OwnedHandle::from_raw_handle(job) };
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        | JOB_OBJECT_LIMIT_ACTIVE_PROCESS
        | JOB_OBJECT_LIMIT_PROCESS_MEMORY
        | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
    limits.BasicLimitInformation.ActiveProcessLimit = 1;
    limits.ProcessMemoryLimit = memory;
    limit(&job, JobObjectExtendedLimitInformation, &limits)?;
    let screen = JOBOBJECT_BASIC_UI_RESTRICTIONS {
        UIRestrictionsClass: JOB_OBJECT_UILIMIT_DESKTOP
            | JOB_OBJECT_UILIMIT_DISPLAYSETTINGS
            | JOB_OBJECT_UILIMIT_EXITWINDOWS
            | JOB_OBJECT_UILIMIT_GLOBALATOMS
            | JOB_OBJECT_UILIMIT_HANDLES
            | JOB_OBJECT_UILIMIT_READCLIPBOARD
            | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS
            | JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
    };
    limit(&job, JobObjectBasicUIRestrictions, &screen)?;
    Ok(job)
}

/// `T` is the structure that `class` names.
fn limit<T>(job: &OwnedHandle, class: JOBOBJECTINFOCLASS, value: &T) -> io::Result<()> {
    let size = u32::try_from(size_of::<T>()).map_err(io::Error::other)?;
    // SAFETY: the job's handle is open; `value` is a whole `T` of the size given and lives for the call, which
    // only reads it. A size that isn't the class's is refused by Windows.
    if unsafe { SetInformationJobObject(job.as_raw_handle(), class, (&raw const *value).cast(), size) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// The identity of Shellglow's AppContainer.
struct Sid(PSID);

impl Sid {
    /// The same one for every contained program: Windows starts none without a registered profile, and one made
    /// for each run would stay behind after a crash.
    fn new() -> io::Result<Self> {
        const EXISTS: i32 = 0x8007_00B7_u32.cast_signed();
        let name = wide(OsStr::new("Shellglow.Contained"))?;
        let text = wide(OsStr::new("Shellglow: contained programs"))?;
        let mut sid: PSID = std::ptr::null_mut();
        // Two at once get in each other's way while the profile is being made.
        static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
        let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        // SAFETY: the texts end in a NUL and live for the call, and no capabilities are given, as Windows
        // allows. Windows writes a pointer it allocated into `sid`, which `drop` gives back with FreeSid.
        let mut r = unsafe {
            CreateAppContainerProfile(
                name.as_ptr(),
                text.as_ptr(),
                text.as_ptr(),
                std::ptr::null(),
                0,
                &raw mut sid,
            )
        };
        if r == EXISTS {
            // SAFETY: as above.
            r = unsafe { DeriveAppContainerSidFromAppContainerName(name.as_ptr(), &raw mut sid) };
        }
        if r < 0 || sid.is_null() {
            return Err(io::Error::other(format!("Windows made no AppContainer ({r:#x})")));
        }
        Ok(Self(sid))
    }
}

impl Drop for Sid {
    fn drop(&mut self) {
        // SAFETY: the pointer came from one of the two calls in `new`, which both ask for FreeSid, and
        // is freed only here.
        let _ = unsafe { FreeSid(self.0) };
    }
}

/// What a process is started with beyond the usual. It keeps pointers to the values set, for the lifetime `'a`.
struct Attributes<'a> {
    // Words, so that the list is aligned.
    list: Vec<usize>,
    of: std::marker::PhantomData<&'a ()>,
}

impl<'a> Attributes<'a> {
    fn new(count: u32) -> io::Result<Self> {
        let mut size = 0;
        // SAFETY: without a list, Windows only writes the size one needs into `size` (and reports that the list
        // is too small, which is expected).
        let _ = unsafe { InitializeProcThreadAttributeList(std::ptr::null_mut(), count, 0, &raw mut size) };
        let mut list = vec![0usize; size.div_ceil(size_of::<usize>())];
        // SAFETY: the list is at least as large as Windows just asked for, and aligned for pointers.
        let ok =
            unsafe { InitializeProcThreadAttributeList(list.as_mut_ptr().cast(), count, 0, &raw mut size) };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self { list, of: std::marker::PhantomData })
    }

    fn list(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        self.list.as_mut_ptr().cast()
    }

    /// `T` is what Windows expects for `attribute`.
    fn set<T>(&mut self, attribute: u32, value: &'a T) -> io::Result<()> {
        let value = (&raw const *value).cast::<c_void>();
        // SAFETY: the list was initialised in `new`. `value` points to a whole `T` of the size given, which the
        // list only points to; it lives for `'a`, so longer than the list. A size that isn't the attribute's is
        // refused by Windows.
        let ok = unsafe {
            UpdateProcThreadAttribute(
                self.list(),
                0,
                attribute as usize,
                value,
                size_of::<T>(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        if ok == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
    }
}

impl Drop for Attributes<'_> {
    fn drop(&mut self) {
        // SAFETY: the list was initialised in `new` and is not used after this.
        unsafe { DeleteProcThreadAttributeList(self.list()) };
    }
}

fn system_folder() -> io::Result<Vec<u16>> {
    let mut path = vec![0u16; 1024];
    let room = u32::try_from(path.len()).map_err(io::Error::other)?;
    // SAFETY: Windows writes at most `room` characters into the buffer, which has that many.
    let n = unsafe { GetSystemDirectoryW(path.as_mut_ptr(), room) } as usize;
    if n == 0 {
        return Err(io::Error::last_os_error());
    }
    let path = path.get(..n).ok_or_else(|| io::Error::other("the system folder's name is too long"))?;
    wide(&OsString::from_wide(path))
}

/// The text with a NUL at its end. One inside it would cut it short.
fn wide(text: &OsStr) -> io::Result<Vec<u16>> {
    let mut w: Vec<u16> = text.encode_wide().collect();
    if w.contains(&0) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "a NUL in a program's name or arguments"));
    }
    w.push(0);
    Ok(w)
}

/// The command line from which the program's own start-up code gets exactly these arguments back.
fn command_line(program: &OsStr, args: &[OsString]) -> io::Result<Vec<u16>> {
    const QUOTE: u16 = b'"' as u16;
    const BACKSLASH: u16 = b'\\' as u16;
    let mut line = vec![QUOTE];
    line.extend(program.encode_wide());
    line.push(QUOTE);
    for a in args {
        line.extend([u16::from(b' '), QUOTE]);
        let mut slashes = 0;
        for c in a.encode_wide() {
            // Before a quote, backslashes count double, and one more makes the quote part of the text.
            if c == QUOTE {
                line.extend(std::iter::repeat_n(BACKSLASH, slashes + 1));
            }
            slashes = if c == BACKSLASH { slashes + 1 } else { 0 };
            line.push(c);
        }
        line.extend(std::iter::repeat_n(BACKSLASH, slashes));
        line.push(QUOTE);
    }
    wide(&OsString::from_wide(&line))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::process::Command;
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::Threading::{
        GetProcessId, OpenProcess, PROCESS_DUP_HANDLE, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
        PROCESS_VM_READ,
    };

    const MEMORY: usize = 256 << 20;

    fn let_in(path: &Path, who: &str) {
        let ok = Command::new("icacls").arg(path).args(["/grant", who]).output().unwrap();
        assert!(ok.status.success(), "{ok:?}");
    }

    /// This test program again, contained, running only the test named.
    fn contained(test: &str) -> (ContainedProgram, ContainedPipes) {
        let me = std::env::current_exe().unwrap();
        // What setup does for the program it installs.
        let_in(&me, "*S-1-15-2-2:(RX)");
        let name = format!("windows::contain::tests::{test}");
        let args = ["--exact", &name, "--ignored", "--nocapture"].map(OsString::from);
        ContainedProgram::start(&me, &args, MEMORY).unwrap()
    }

    fn opens(pid: u32, right: u32) -> bool {
        // SAFETY: only asks for a handle to the process by its id; it is closed right after.
        let h: HANDLE = unsafe { OpenProcess(right, 0, pid) };
        if h.is_null() {
            return false;
        }
        // SAFETY: the handle is open and closed once, here.
        let _ = unsafe { CloseHandle(h) };
        true
    }

    /// What a program that broke out would try.
    fn tries(app: u32, secret: &str, port: &str) -> Vec<(&'static str, bool)> {
        let to = std::net::SocketAddr::from(([127, 0, 0, 1], port.parse().unwrap()));
        // Windows may not even let the network be set up, and then the standard library panics.
        let connects = std::panic::catch_unwind(|| {
            std::net::TcpStream::connect_timeout(&to, Duration::from_secs(3)).is_ok()
        });
        let connects = connects.unwrap_or(false);
        let rights =
            [PROCESS_VM_READ, PROCESS_DUP_HANDLE, PROCESS_TERMINATE, PROCESS_QUERY_LIMITED_INFORMATION];
        vec![
            ("read a file", std::fs::read(secret).is_ok()),
            ("write a file", std::fs::write(format!("{secret}.new"), "x").is_ok()),
            ("list a folder", std::fs::read_dir(Path::new(secret).parent().unwrap()).is_ok()),
            ("connect", connects),
            ("start a program", Command::new(r"C:\Windows\System32\whoami.exe").output().is_ok()),
            ("open the app's process", rights.iter().any(|r| opens(app, *r))),
        ]
    }

    #[test]
    #[ignore = "the contained side of other tests"]
    fn inside() {
        let mut asked = String::new();
        std::io::stdin().read_line(&mut asked).unwrap();
        let [app, port, secret] = asked.trim().splitn(3, ' ').collect::<Vec<_>>().try_into().unwrap();
        println!("\ntried {:?}", tries(app.parse().unwrap(), secret, port));
        println!("environment {:?}", std::env::vars_os().map(|(k, _)| k).collect::<Vec<_>>());
    }

    #[test]
    fn a_contained_program_reaches_nothing_of_the_person_s() {
        let dir = std::env::temp_dir().join(format!("shellglow-contain-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let secret = dir.join("a secret.txt");
        std::fs::write(&secret, "x").unwrap();
        // Open to every AppContainer, which this one isn't counted as.
        let_in(&dir, "*S-1-15-2-1:(OI)(CI)(F)");
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let (app, port) = (std::process::id(), listener.local_addr().unwrap().port().to_string());
        let secret = secret.to_str().unwrap();
        // The same works outside, so it is the containment that stops it.
        let outside = tries(app, secret, &port);
        assert!(outside.iter().all(|(_, ok)| *ok), "{outside:?}");

        let (program, mut pipes) = contained("inside");
        writeln!(pipes.stdin, "{app} {port} {secret}").unwrap();
        let mut said = String::new();
        pipes.stdout.read_to_string(&mut said).unwrap();
        let none = outside.iter().map(|(what, _)| (*what, false)).collect::<Vec<_>>();
        assert!(said.contains(&format!("tried {none:?}")), "{said}");
        // Windows on ARM gives every program its processor's kind, whatever environment it is started with.
        let environment = if cfg!(target_arch = "aarch64") {
            r#"environment ["LOCALAPPDATA", "PROCESSOR_ARCHITECTURE", "SystemRoot", "TEMP", "TMP"]"#
        } else {
            r#"environment ["LOCALAPPDATA", "SystemRoot", "TEMP", "TMP"]"#
        };
        assert!(said.contains(environment), "{said}");
        let _ = std::fs::remove_dir_all(&dir);
        let end = Instant::now() + Duration::from_secs(10);
        while !program.ended() {
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn contained_programs_cannot_open_each_other() {
        let (one, _pipes) = contained("stays");
        // SAFETY: the process's handle is open and borrowed from `one`.
        let pid = unsafe { GetProcessId(one.process.as_raw_handle()) };
        let (_two, mut pipes) = contained("inside");
        writeln!(pipes.stdin, "{pid} 1 none").unwrap();
        let mut said = String::new();
        pipes.stdout.read_to_string(&mut said).unwrap();
        assert!(said.contains("(\"open the app's process\", false)"), "{said}");
        assert!(!one.ended());
    }

    #[test]
    #[ignore = "the contained side of the test below"]
    fn takes_memory() {
        let mut held: Vec<Vec<u8>> = Vec::new();
        for n in 1.. {
            let mut v = Vec::new();
            if v.try_reserve_exact(16 << 20).is_err() {
                println!("\nstopped at {n}");
                return;
            }
            v.resize(16 << 20, 1);
            held.push(v);
        }
    }

    #[test]
    fn a_contained_program_gets_no_more_memory_than_given() {
        let (_program, mut pipes) = contained("takes_memory");
        let mut said = String::new();
        pipes.stdout.read_to_string(&mut said).unwrap();
        let at = said.split("stopped at ").nth(1).and_then(|s| s.split_whitespace().next());
        let at: usize = at.and_then(|s| s.parse().ok()).unwrap_or_else(|| panic!("{said}"));
        assert!((8..=16).contains(&at), "{at}");
    }

    #[test]
    #[ignore = "the contained side of other tests"]
    fn stays() {
        std::thread::sleep(Duration::from_secs(60));
    }

    #[test]
    fn a_contained_program_ends_when_told_and_when_dropped() {
        for told in [true, false] {
            let (program, mut pipes) = contained("stays");
            // The test harness speaks first: it runs.
            pipes.stdout.read_exact(&mut [0; 1]).unwrap();
            assert!(!program.ended());
            let start = Instant::now();
            if told {
                program.stop()
            } else {
                drop(program)
            }
            let _ = pipes.stdout.read_to_end(&mut Vec::new());
            assert!(start.elapsed() < Duration::from_secs(10));
        }
    }

    #[test]
    fn arguments_arrive_as_they_were() {
        let args = ["a b", "", r#"q"q"#, r"c:\dir\", r#"\\"x\"#].map(OsString::from);
        let line = command_line(OsStr::new(r"C:\p q\x.exe"), &args).unwrap();
        let text = String::from_utf16(&line).unwrap();
        assert_eq!(text, concat!(r#""C:\p q\x.exe" "a b" "" "q\"q" "c:\dir\\" "\\\\\"x\\""#, "\0"),);
    }
}
