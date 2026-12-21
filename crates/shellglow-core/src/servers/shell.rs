// SPDX-License-Identifier: GPL-3.0-only
//! What SSH and Telnet clients get as a shell. Injected, and absent by default.

use crate::{Error, Result};
use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::sync::{mpsc, oneshot};

/// What a client asked for.
#[derive(Clone, Debug)]
pub struct ShellRequest {
    /// Run this and end, or `None` for an interactive shell.
    pub command: Option<String>,
    /// Columns and rows when the client has a terminal.
    pub terminal: Option<(u16, u16)>,
    /// The client's terminal type, such as `xterm-256color`.
    pub term: String,
    /// The folder to start in.
    pub folder: PathBuf,
}

/// Something that can open a shell.
pub trait Shell: Send + Sync {
    /// Called inside the Tokio runtime, on a thread that may block (opening a terminal and starting a
    /// program can take a while).
    fn open(&self, request: ShellRequest) -> Result<ShellIo>;
}

/// Open a shell for a client without holding up the threads that serve everyone else.
pub(super) async fn start(shell: Arc<dyn Shell>, request: ShellRequest) -> Result<ShellIo> {
    tokio::task::spawn_blocking(move || shell.open(request))
        .await
        .map_err(|e| Error::Protocol(format!("could not start the shell: {e}")))?
}

/// Both ends of a running shell. Dropping it ends the shell.
pub struct ShellIo {
    /// What the client types. Closing it means end of input.
    pub input: mpsc::Sender<Vec<u8>>,
    /// What the shell prints. `None` means it ended.
    pub output: mpsc::Receiver<Vec<u8>>,
    /// Told the new columns and rows.
    pub resize: Box<dyn Fn(u16, u16) + Send + Sync>,
    /// The exit code, once it ended.
    pub exit: oneshot::Receiver<u32>,
    /// Dropped to end the shell.
    pub keep: Box<dyn std::any::Any + Send + Sync>,
}

/// Sends back what it receives; Ctrl+D (0x04) ends it. For trying connections out.
#[derive(Clone, Copy, Debug, Default)]
pub struct EchoShell;

impl Shell for EchoShell {
    fn open(&self, request: ShellRequest) -> Result<ShellIo> {
        let (input, mut typed) = mpsc::channel::<Vec<u8>>(16);
        let (printed, output) = mpsc::channel(16);
        let (done, exit) = oneshot::channel();
        tokio::spawn(async move {
            if let Some(command) = request.command {
                let _ = printed.send(command.into_bytes()).await;
            } else {
                while let Some(data) = typed.recv().await {
                    if data.contains(&4) || printed.send(data).await.is_err() {
                        break;
                    }
                }
            }
            let _ = done.send(0);
        });
        Ok(ShellIo { input, output, resize: Box::new(|_, _| {}), exit, keep: Box::new(()) })
    }
}

/// This computer's own shell: in a pseudo-terminal when the client has a terminal, over pipes
/// otherwise (so commands that carry binary data stay intact).
#[derive(Clone, Debug)]
pub struct PlatformShell {
    /// The shell program.
    pub program: String,
    /// The argument that makes it run one command (`-c`, or `/C` on Windows).
    pub command_flag: String,
}

impl Default for PlatformShell {
    fn default() -> Self {
        match cfg!(windows) {
            // By its full path: a cmd.exe in the folder it starts in must not be the one that runs.
            true => Self {
                program: crate::session::local::system32("cmd.exe").to_string_lossy().into_owned(),
                command_flag: "/C".into(),
            },
            false => Self { program: "/bin/sh".into(), command_flag: "-c".into() },
        }
    }
}

impl Shell for PlatformShell {
    fn open(&self, request: ShellRequest) -> Result<ShellIo> {
        match request.terminal {
            Some(size) => self.in_terminal(&request, size),
            None => self.over_pipes(&request),
        }
    }
}

impl PlatformShell {
    fn in_terminal(&self, request: &ShellRequest, size: (u16, u16)) -> Result<ShellIo> {
        let fail = |what: &str, e: &dyn std::fmt::Display| Error::Protocol(format!("{what}: {e}"));
        let pair =
            native_pty_system().openpty(pty_size(size)).map_err(|e| fail("could not open a terminal", &e))?;
        let run = request.command.as_deref().map(|text| (self.command_flag.as_str(), text));
        let term = [("TERM", request.term.as_str())];
        let mut command = if let Some((program, args)) = outside(&self.program, run, &term, &request.folder)?
        {
            let mut command = CommandBuilder::new(program);
            command.args(args);
            command.cwd(home());
            // As for a local terminal: the computer's shell takes the terminal as its own only if nothing in
            // the sandbox holds it.
            command.set_controlling_tty(false);
            command
        } else {
            let mut command = CommandBuilder::new(&self.program);
            if let Some(text) = &request.command {
                let how = terminal_command(&self.program, &self.command_flag, text);
                for (name, value) in how.env {
                    command.env(name, value);
                }
                command.args(how.args);
            }
            command.cwd(plain(&request.folder));
            command
        };
        command.env("TERM", &request.term);
        if cfg!(windows) {
            command.env(SAFE_SEARCH, "1");
        }
        let mut reader = pair.master.try_clone_reader().map_err(|e| fail("terminal", &e))?;
        let mut writer = pair.master.take_writer().map_err(|e| fail("terminal", &e))?;
        let mut child =
            pair.slave.spawn_command(command).map_err(|e| fail("could not start the shell", &e))?;
        drop(pair.slave);

        let (input, mut typed) = mpsc::channel::<Vec<u8>>(64);
        let (printed, output) = mpsc::channel(64);
        let (done, exit) = oneshot::channel();
        let ended = Arc::new(AtomicBool::new(false));
        let killer = EndOnDrop { killer: Mutex::new(child.clone_killer()), ended: ended.clone() };
        let master: Arc<Mutex<Option<Box<dyn MasterPty + Send>>>> = Arc::new(Mutex::new(Some(pair.master)));

        std::thread::spawn(move || {
            let mut buffer = [0u8; 8192];
            while let Ok(n @ 1..) = reader.read(&mut buffer) {
                let Some(data) = buffer.get(..n) else { break };
                if printed.blocking_send(data.to_vec()).is_err() {
                    break;
                }
            }
        });
        std::thread::spawn(move || {
            while let Some(data) = typed.blocking_recv() {
                if writer.write_all(&data).and_then(|()| writer.flush()).is_err() {
                    break;
                }
            }
        });
        let closing = master.clone();
        std::thread::spawn(move || {
            let code = child.wait().map_or(1, |status| status.exit_code());
            ended.store(true, Ordering::SeqCst);
            let _ = done.send(code);
            // Closing the terminal ends the reader above; on Windows nothing else does.
            let last = closing.lock().ok().and_then(|mut master| master.take());
            drop(last);
        });
        let resize = Box::new(move |columns, rows| {
            if let Ok(master) = master.lock()
                && let Some(master) = master.as_ref()
            {
                // A shell that has just ended can't be resized, which doesn't matter.
                let _ = master.resize(pty_size((columns, rows)));
            }
        });
        Ok(ShellIo { input, output, resize, exit, keep: Box::new(killer) })
    }

    fn over_pipes(&self, request: &ShellRequest) -> Result<ShellIo> {
        let run = request.command.as_deref().map(|text| (self.command_flag.as_str(), text));
        let mut command = match outside(&self.program, run, &[], &request.folder)? {
            Some((program, args)) => {
                let mut command = quiet_command(program);
                command.args(args).current_dir(home());
                command
            }
            None => {
                let mut command = quiet_command(&self.program);
                if let Some(text) = &request.command {
                    shell_argument(&mut command, &self.command_flag, text);
                }
                command.current_dir(plain(&request.folder));
                command
            }
        };
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;
        let (stdin, stdout, stderr) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
        let (input, mut typed) = mpsc::channel::<Vec<u8>>(64);
        let (printed, output) = mpsc::channel(64);
        let (done, exit) = oneshot::channel();
        tokio::spawn(async move {
            let Some(mut stdin) = stdin else { return };
            while let Some(data) = typed.recv().await {
                if stdin.write_all(&data).await.is_err() || stdin.flush().await.is_err() {
                    break;
                }
            }
        });
        tokio::spawn(pump(stdout, printed.clone()));
        tokio::spawn(pump(stderr, printed));
        let mut tree = Tree::of(&child);
        let waiter = tokio::spawn(async move {
            let code = child.wait().await.ok().and_then(|s| s.code()).and_then(|c| u32::try_from(c).ok());
            tree.ended();
            let _ = done.send(code.unwrap_or(1));
        });
        Ok(ShellIo { input, output, resize: Box::new(|_, _| {}), exit, keep: Box::new(AbortOnDrop(waiter)) })
    }
}

/// Ends a program and everything it started, unless it has ended by itself.
pub(super) struct Tree(Option<u32>);

impl Tree {
    /// For a program that was started with [`quiet_command`].
    pub(super) fn of(child: &tokio::process::Child) -> Self {
        Self(child.id())
    }
    /// It has ended: its number may belong to someone else now.
    pub(super) fn ended(&mut self) {
        self.0 = None;
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let Some(pid) = self.0 else { return };
        // The whole group it leads.
        #[cfg(unix)]
        shellglow_osbind::stop_group(pid);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let mut end = std::process::Command::new(crate::session::local::system32("taskkill.exe"));
            end.args(["/F", "/T", "/PID"]).arg(pid.to_string()).creation_flags(NO_WINDOW);
            let quiet = || std::process::Stdio::null();
            end.stdin(quiet()).stdout(quiet()).stderr(quiet());
            // Dropped inside async code: ending them takes a moment, which must not hold up its thread.
            std::thread::spawn(move || {
                let _ = end.status();
            });
        }
    }
}

#[cfg(windows)]
const NO_WINDOW: u32 = 0x0800_0000;

/// Tells cmd.exe not to look for commands in the folder it runs in before the PATH, so a file left
/// there (`hostname.bat`) can't stand in for a real command.
const SAFE_SEARCH: &str = "NoDefaultCurrentDirectoryInExePath";

/// A command that doesn't flash up a console window, and leads a group of its own.
pub(super) fn quiet_command(program: impl AsRef<std::ffi::OsStr>) -> tokio::process::Command {
    let mut command = tokio::process::Command::new(program);
    #[cfg(windows)]
    command.creation_flags(NO_WINDOW).env(SAFE_SEARCH, "1");
    #[cfg(not(windows))]
    command.process_group(0);
    command
}

/// In a Flatpak, the computer's shell, started outside it (ADR 0017, item 7): `program` with `run` (the flag that
/// makes it run one command, and the command), its settings `env`, in `folder`. None anywhere else.
pub(super) fn outside(
    program: &str,
    run: Option<(&str, &str)>,
    env: &[(&str, &str)],
    folder: &Path,
) -> Result<Option<(std::ffi::OsString, Vec<std::ffi::OsString>)>> {
    use std::ffi::OsString;
    if !shellglow_osbind::host::sandboxed() {
        return Ok(None);
    }
    let args: Vec<OsString> = run.map(|(flag, text)| vec![flag.into(), text.into()]).unwrap_or_default();
    let env: Vec<(OsString, Option<OsString>)> =
        env.iter().map(|(k, v)| (OsString::from(k), Some(OsString::from(v)))).collect();
    let outside =
        shellglow_osbind::host::program_and_args(program.as_ref(), &args, &env, Some(&plain(folder)))?;
    Ok(Some(outside))
}

/// Where `flatpak-spawn` itself starts: the home folder, which the sandbox has.
pub(super) fn home() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"))
}

/// How a command line reaches a shell started in a terminal.
struct TerminalCommand {
    args: Vec<String>,
    env: Vec<(&'static str, String)>,
}

/// The terminal quotes arguments the usual Windows way, which cmd.exe doesn't read: given `/S`, it takes
/// one quoted argument as written, which works unless the text has quotes of its own or ends in `\`
/// (doubled by that quoting). Those reach it through the environment, expanded once.
fn terminal_command(program: &str, flag: &str, text: &str) -> TerminalCommand {
    // The last part of a Windows path, whichever separator it uses, on any system.
    let name = program.rsplit(['\\', '/']).next().unwrap_or(program).to_lowercase();
    let is_cmd = matches!(name.as_str(), "cmd.exe" | "cmd");
    let args = |list: &[&str]| list.iter().map(|s| (*s).to_string()).collect();
    match () {
        () if !is_cmd => TerminalCommand { args: args(&[flag, text]), env: Vec::new() },
        () if !text.contains('"') && !text.ends_with('\\') => {
            TerminalCommand { args: args(&["/S", flag, text]), env: Vec::new() }
        }
        () => TerminalCommand {
            args: args(&["/S", flag, "%SHELLGLOW_COMMAND%"]),
            env: vec![("SHELLGLOW_COMMAND", text.to_string())],
        },
    }
}

/// Give a command line to a platform shell exactly as written.
pub(super) fn shell_argument(command: &mut tokio::process::Command, flag: &str, text: &str) {
    #[cfg(windows)]
    command.arg(flag).raw_arg(text);
    #[cfg(not(windows))]
    command.arg(flag).arg(text);
}

/// Programs on Windows don't understand the `\\?\` form canonical paths have.
pub(super) fn plain(path: &Path) -> PathBuf {
    match path.to_str().and_then(|p| p.strip_prefix(r"\\?\")) {
        Some(rest) if !rest.starts_with("UNC") => PathBuf::from(rest),
        _ => path.to_path_buf(),
    }
}

async fn pump(from: Option<impl AsyncRead + Unpin>, to: mpsc::Sender<Vec<u8>>) {
    let Some(mut from) = from else { return };
    let mut buffer = vec![0u8; 8192];
    while let Ok(n @ 1..) = from.read(&mut buffer).await {
        let Some(data) = buffer.get(..n) else { break };
        if to.send(data.to_vec()).await.is_err() {
            break;
        }
    }
}

fn pty_size((cols, rows): (u16, u16)) -> PtySize {
    PtySize { rows: rows.max(1), cols: cols.max(1), pixel_width: 0, pixel_height: 0 }
}

struct EndOnDrop {
    killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
    /// Once set, the process id may belong to someone else.
    ended: Arc<AtomicBool>,
}

impl Drop for EndOnDrop {
    fn drop(&mut self) {
        if let Ok(mut killer) = self.killer.lock()
            && !self.ended.load(Ordering::SeqCst)
        {
            // It may be ending right now, which is fine.
            let _ = killer.kill();
        }
    }
}

struct AbortOnDrop(tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_lines_reach_cmd_as_written() {
        let cmd = r"C:\Windows\System32\cmd.exe";
        let plain = terminal_command(cmd, "/C", "echo a & dir");
        assert_eq!((plain.args, plain.env), (vec!["/S".into(), "/C".into(), "echo a & dir".into()], vec![]));
        for awkward in [r#"echo "quoted" & dir"#, r"dir C:\"] {
            let how = terminal_command(cmd, "/C", awkward);
            assert_eq!(how.args, ["/S", "/C", "%SHELLGLOW_COMMAND%"]);
            assert_eq!(how.env, [("SHELLGLOW_COMMAND", awkward.to_string())]);
        }
        let sh = terminal_command("/bin/sh", "-c", r#"echo "x" \"#);
        assert_eq!((sh.args, sh.env), (vec!["-c".into(), r#"echo "x" \"#.into()], vec![]));
    }

    /// A folder with a `hostname.bat` in it, as someone could leave in a shared folder.
    #[cfg(windows)]
    struct Planted(PathBuf);

    #[cfg(windows)]
    impl Planted {
        fn new() -> Self {
            let mut random = [0u8; 8];
            getrandom::fill(&mut random).unwrap();
            let path =
                std::env::temp_dir().join(format!("shellglow-planted-{:x}", u64::from_le_bytes(random)));
            std::fs::create_dir_all(&path).unwrap();
            std::fs::write(path.join("hostname.bat"), "@echo planted\r\n").unwrap();
            Self(path)
        }
    }

    #[cfg(windows)]
    impl Drop for Planted {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[cfg(windows)]
    async fn everything_from(mut io: ShellIo) -> String {
        let mut text = Vec::new();
        let read = async {
            while let Some(data) = io.output.recv().await {
                // ConPTY asks where the cursor is before it goes on.
                if data.windows(4).any(|w| w == b"\x1b[6n") {
                    let _ = io.input.send(b"\x1b[1;1R".to_vec()).await;
                }
                text.extend(data);
                let name = std::env::var("COMPUTERNAME").unwrap().to_lowercase();
                if String::from_utf8_lossy(&text).to_lowercase().contains(&name) {
                    break;
                }
            }
        };
        let _ = tokio::time::timeout(std::time::Duration::from_secs(20), read).await;
        String::from_utf8_lossy(&text).into_owned()
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn files_left_in_the_folder_never_stand_in_for_commands() {
        let planted = Planted::new();
        let shell = PlatformShell::default();
        assert!(Path::new(&shell.program).is_absolute(), "{}", shell.program);
        let request = |terminal| ShellRequest {
            command: Some("hostname".into()),
            terminal,
            term: "xterm".into(),
            folder: planted.0.clone(),
        };
        for terminal in [None, Some((80, 24))] {
            let text = everything_from(shell.open(request(terminal)).unwrap()).await;
            assert!(!text.contains("planted"), "{terminal:?}: {text}");
        }
        let ran = crate::servers::PlatformRunner::default();
        let outcome = crate::servers::CommandRunner::run(&ran, "hostname", &planted.0).await.unwrap();
        assert!(!outcome.output.contains("planted") && outcome.code == Some(0), "{outcome:?}");
    }
}
