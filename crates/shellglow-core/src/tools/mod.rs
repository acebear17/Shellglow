// SPDX-License-Identifier: GPL-3.0-only
//! The toolbox: network, system, text and key tools. Each tool is one file.
//!
//! Tools that ask the operating system something go through a [`CommandRunner`], so the same tool works
//! on this computer, on a remote host over SSH, or against recorded output in a test.

pub mod convert;
pub mod details;
pub mod dns;
pub mod duplicates;
pub mod httping;
pub mod hwinfo;
pub mod keygen;
pub mod listports;
pub mod netscan;
pub mod ping;
pub mod portscan;
pub mod processes;
pub mod run;
pub mod scanprofile;
pub mod search;
pub mod subnet;
pub mod textdiff;
pub mod topports;
pub mod whois;
pub mod wol;

use crate::fs::BoxFuture;
use crate::{Error, Result};
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;
use tokio::task::JoinSet;

/// The kind of system a command runs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Windows,
    Linux,
}

impl Platform {
    /// The system this program runs on.
    pub fn current() -> Self {
        if cfg!(windows) { Self::Windows } else { Self::Linux }
    }
}

/// Runs a program and returns what it printed. A program that fails is an error.
pub trait CommandRunner: Send + Sync {
    fn run<'a>(&'a self, program: &'a str, args: &'a [&'a str]) -> BoxFuture<'a, Result<String>>;
}

/// Runs programs on this computer, without a window, and stops them after `timeout`.
#[derive(Clone, Debug)]
pub struct SystemRunner {
    pub timeout: Duration,
}

impl Default for SystemRunner {
    fn default() -> Self {
        Self { timeout: Duration::from_secs(60) }
    }
}

impl CommandRunner for SystemRunner {
    fn run<'a>(&'a self, program: &'a str, args: &'a [&'a str]) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            let mut plain = std::process::Command::new(program);
            plain.args(args);
            // In a Flatpak, the computer's program, started outside it (ADR 0017, item 7).
            let plain = shellglow_osbind::host::outside_of(&plain)?.unwrap_or(plain);
            let mut command = tokio::process::Command::from(plain);
            command.stdin(std::process::Stdio::null()).kill_on_drop(true);
            #[cfg(windows)]
            command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
            let output = tokio::time::timeout(self.timeout, command.output())
                .await
                .map_err(|_| Error::Io(std::io::Error::from(std::io::ErrorKind::TimedOut)))??;
            let text = String::from_utf8_lossy(&output.stdout).into_owned();
            if output.status.success() {
                return Ok(text);
            }
            let problem = String::from_utf8_lossy(&output.stderr).trim().to_string();
            let problem = if problem.is_empty() { text.trim().to_string() } else { problem };
            Err(Error::Io(std::io::Error::other(format!("{program}: {problem}"))))
        })
    }
}

/// A stop button shared between whoever starts a tool and the tool itself.
#[derive(Clone, Debug)]
pub struct Cancel(Arc<watch::Sender<bool>>);

impl Default for Cancel {
    fn default() -> Self {
        Self(Arc::new(watch::Sender::new(false)))
    }
}

impl Cancel {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn cancel(&self) {
        self.0.send_replace(true);
    }
    pub fn is_cancelled(&self) -> bool {
        *self.0.borrow()
    }
    /// Resolves once [`Cancel::cancel`] has been called.
    pub async fn cancelled(&self) {
        let mut seen = self.0.subscribe();
        // The sender lives in `self`, so this only ends when the value turns true.
        let _ = seen.wait_for(|stopped| *stopped).await;
    }
    pub fn check(&self) -> Result<()> {
        if self.is_cancelled() { Err(Error::Cancelled) } else { Ok(()) }
    }
    /// Run `work`, giving up as soon as the button is pressed.
    pub async fn guard<T>(&self, work: impl Future<Output = T>) -> Result<T> {
        tokio::select! {
            biased;
            () = self.cancelled() => Err(Error::Cancelled),
            value = work => Ok(value),
        }
    }
}

/// Run one job per item with at most `parallel` at once, handing each result to `done`.
/// Cancelling drops everything still running.
pub(crate) async fn in_parallel<T, R, F>(
    items: impl IntoIterator<Item = T>,
    parallel: usize,
    cancel: &Cancel,
    job: impl Fn(T) -> F,
    mut done: impl FnMut(R),
) -> Result<()>
where
    R: Send + 'static,
    F: Future<Output = R> + Send + 'static,
{
    let mut items = items.into_iter();
    let mut running = JoinSet::new();
    loop {
        cancel.check()?;
        while running.len() < parallel.max(1) {
            let Some(item) = items.next() else { break };
            running.spawn(job(item));
        }
        match cancel.guard(running.join_next()).await? {
            None => return Ok(()),
            Some(Ok(result)) => done(result),
            Some(Err(problem)) => {
                return Err(Error::Io(std::io::Error::other(format!("a worker stopped: {problem}"))));
            }
        }
    }
}

/// Run slow, blocking work off the async threads.
pub(crate) async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|e| Error::Io(std::io::Error::other(format!("a worker stopped: {e}"))))?
}

/// Split one line of comma-separated values; quotes may hold commas and doubled quotes.
pub(crate) fn csv_fields(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = line.trim_end_matches(['\r', '\n']).chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                field.push('"');
            }
            '"' => quoted = !quoted,
            ',' if !quoted => fields.push(std::mem::take(&mut field)),
            _ => field.push(c),
        }
    }
    fields.push(field);
    fields
}

/// Lower-case hexadecimal: the one helper for digests and fingerprints.
pub(crate) fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        // A nibble is always a hex digit; the fallback is never taken.
        out.push(char::from_digit(u32::from(b >> 4), 16).unwrap_or('0'));
        out.push(char::from_digit(u32::from(b & 0x0f), 16).unwrap_or('0'));
    }
    out
}

#[cfg(test)]
pub(crate) mod testing {
    use super::*;
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    /// A runner that answers from recorded output, keyed by the whole command line.
    #[derive(Default)]
    pub struct Recorded {
        pub answers: HashMap<String, String>,
        pub asked: Mutex<Vec<String>>,
    }
    impl Recorded {
        pub fn new(answers: &[(&str, &str)]) -> Self {
            let answers = answers.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
            Self { answers, asked: Mutex::default() }
        }
    }
    impl CommandRunner for Recorded {
        fn run<'a>(&'a self, program: &'a str, args: &'a [&'a str]) -> BoxFuture<'a, Result<String>> {
            Box::pin(async move {
                let line = std::iter::once(program).chain(args.iter().copied()).collect::<Vec<_>>().join(" ");
                self.asked.lock().unwrap().push(line.clone());
                self.answers.get(&line).cloned().ok_or(Error::NotFound(line))
            })
        }
    }

    /// A folder in the system's temp folder, cleaned up when the test ends.
    pub struct Folder(PathBuf);
    impl Folder {
        pub fn new() -> Self {
            let path = std::env::temp_dir().join(format!("shellglow-test-{}", crate::model::new_id()));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
        pub fn path(&self) -> &Path {
            &self.0
        }
        pub fn write(&self, name: &str, data: impl AsRef<[u8]>) -> PathBuf {
            let path = self.0.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, data).unwrap();
            path
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn csv_handles_quotes_and_commas() {
        assert_eq!(csv_fields("\"a,b\",c,\"d\"\"e\",\r\n"), ["a,b", "c", "d\"e", ""]);
    }

    #[tokio::test]
    async fn parallel_work_stays_within_its_limit() {
        let (now, peak) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let mut results = Vec::new();
        in_parallel(
            0..40,
            4,
            &Cancel::new(),
            |n| {
                let (now, peak) = (now.clone(), peak.clone());
                async move {
                    peak.fetch_max(now.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(2)).await;
                    now.fetch_sub(1, Ordering::SeqCst);
                    n
                }
            },
            |n| results.push(n),
        )
        .await
        .unwrap();
        results.sort_unstable();
        assert_eq!(results, (0..40).collect::<Vec<_>>());
        assert_eq!(peak.load(Ordering::SeqCst), 4);
    }

    #[tokio::test]
    async fn cancelling_ends_waiting_work() {
        let cancel = Cancel::new();
        let other = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(20)).await;
            other.cancel();
        });
        let result = in_parallel(0..3, 2, &cancel, |_| std::future::pending::<()>(), |()| {}).await;
        assert!(matches!(result, Err(Error::Cancelled)));
        assert!(matches!(cancel.guard(std::future::ready(1)).await, Err(Error::Cancelled)));
    }

    #[tokio::test]
    async fn system_runner_reports_output_and_failure() {
        let runner = SystemRunner::default();
        let (program, good, bad): (_, &[&str], &[&str]) = if cfg!(windows) {
            ("cmd", &["/c", "echo hello"], &["/c", "exit 3"])
        } else {
            ("sh", &["-c", "echo hello"], &["-c", "exit 3"])
        };
        assert_eq!(runner.run(program, good).await.unwrap().trim(), "hello");
        assert!(runner.run(program, bad).await.is_err());
        assert!(runner.run("shellglow-no-such-program", &[]).await.is_err());
    }
}
