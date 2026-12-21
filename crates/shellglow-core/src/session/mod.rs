// SPDX-License-Identifier: GPL-3.0-only
//! Everything a terminal can talk to, behind one kind of link: bytes out, bytes in.

pub mod cd;
pub mod folder;
pub mod local;
pub mod net;
pub mod plain;
pub mod record;
pub mod refused;
pub mod serial;
pub mod ssh;
pub mod x11;

use crate::fs::BoxFuture;
use crate::secret::Secret;
use crate::{Error, Result};
use tokio::sync::mpsc;

/// What a terminal sends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToRemote {
    Data(Vec<u8>),
    Resize { cols: u16, rows: u16 },
    Close,
}

/// What a terminal receives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FromRemote {
    Data(Vec<u8>),
    /// The end: an exit code when there was one, and why.
    Closed {
        code: Option<i32>,
        reason: String,
    },
}

/// A running connection to something that reads and writes bytes.
pub struct Link {
    pub tx: mpsc::Sender<ToRemote>,
    pub rx: mpsc::Receiver<FromRemote>,
}

/// The far ends of a link, for the thing that serves it.
pub struct LinkEnd {
    pub tx: mpsc::Sender<FromRemote>,
    pub rx: mpsc::Receiver<ToRemote>,
}

/// A connected pair. The small buffers are the brake that stops a flood from filling memory.
pub fn link() -> (Link, LinkEnd) {
    let (atx, arx) = mpsc::channel(256);
    let (btx, brx) = mpsc::channel(32);
    (Link { tx: atx, rx: brx }, LinkEnd { tx: btx, rx: arx })
}

/// Replays a recorded session: the second adapter at the transport seam, used by tests and demos.
pub fn replay(chunks: Vec<(u64, Vec<u8>)>) -> Link {
    let (l, end) = link();
    tokio::spawn(async move {
        // What is typed into a recording goes nowhere, but must not look like a lost connection.
        let mut typed = end.rx;
        tokio::spawn(async move { while typed.recv().await.is_some() {} });
        for (wait, data) in chunks {
            tokio::time::sleep(std::time::Duration::from_millis(wait)).await;
            if end.tx.send(FromRemote::Data(data)).await.is_err() {
                return;
            }
        }
        let _ = end.tx.send(FromRemote::Closed { code: Some(0), reason: "end of recording".into() }).await;
    });
    l
}

/// Something only a person can decide while connecting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Question {
    /// A server not seen before, or one whose key changed (`previous` is the old fingerprint).
    HostKey {
        host: String,
        algorithm: String,
        fingerprint: String,
        previous: Option<String>,
    },
    Password {
        user: String,
        host: String,
        retry: bool,
    },
    Passphrase {
        key: String,
        retry: bool,
    },
    /// Questions from the server; true means the answer may be shown.
    Interactive {
        title: String,
        text: String,
        prompts: Vec<(String, bool)>,
    },
    /// Who to sign in as, and the password (which may be left empty). Answered with both; the name may
    /// differ from `user`.
    SignIn {
        host: String,
        /// The port it is reached on.
        port: u16,
        user: String,
        retry: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Trust and remember.
    Trust,
    /// Trust this time only.
    Once,
    Text(Vec<Secret>),
    Cancel,
}

/// Asks the person, and tells them what is happening. Injected; the UI provides one.
pub trait Prompter: Send + Sync {
    fn ask(&self, q: Question) -> BoxFuture<'_, Answer>;
    /// A line for the connection log.
    fn log(&self, line: String);
    /// One X11 program of a connection forwarding untrusted was turned away (no cookie could be made for it, or
    /// the X server went away): programs already connected carry on, and later ones are tried again.
    fn x11_program_refused(&self, why: x11::NoUntrusted) {
        self.log(format!("An X11 program was turned away: {why}"));
    }
    /// The server turned down the request to forward X11, so this terminal has none.
    fn x11_server_refused(&self) {
        self.log("This terminal has no X11 forwarding: the server refused it".into());
    }
    /// Untrusted X11 forwarding was chosen and couldn't be set up, so this shell has none. Shells started before it
    /// on the same connection keep theirs.
    fn x11_refused(&self, why: x11::NoUntrusted) {
        self.log(format!("This terminal has no X11 forwarding: {why}"));
    }
}

/// Whether a server's key is one we know.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Known {
    Yes,
    New,
    /// The key differs, or is of another kind than the one we know; the fingerprint we had.
    Changed(String),
    /// Our list can't be read, so nothing can be said.
    Unreadable,
}

/// Look a server's key up among the ones known for it, as (algorithm, key).
pub fn judge<'a>(known: impl Iterator<Item = (&'a str, &'a str)>, algorithm: &str, key: &str) -> Known {
    let mut other = None;
    for (a, k) in known {
        if a == algorithm && k == key {
            return Known::Yes;
        }
        // One of the same kind says more about what changed.
        if other.is_none() || a == algorithm {
            other = Some(k);
        }
    }
    other.map_or(Known::New, |k| Known::Changed(ssh::fingerprint_of(k)))
}

/// The memory of server keys. Injected; the store provides one.
pub trait KnownHosts: Send + Sync {
    fn check(&self, host: &str, port: u16, algorithm: &str, key: &str) -> Known;
    fn remember(&self, host: &str, port: u16, algorithm: &str, key: &str) -> Result<()>;
    /// Key algorithms already known for a host, so it is asked for one of those.
    fn algorithms(&self, host: &str, port: u16) -> Vec<String>;
}

/// How `known_hosts` files name a host.
pub fn host_name(host: &str, port: u16) -> String {
    if port == 22 { host.to_lowercase() } else { format!("[{}]:{port}", host.to_lowercase()) }
}

/// Server keys kept in memory.
#[derive(Default)]
pub struct MemoryKnownHosts(std::sync::Mutex<Vec<(String, String, String)>>);
impl KnownHosts for MemoryKnownHosts {
    fn check(&self, host: &str, port: u16, algorithm: &str, key: &str) -> Known {
        let name = host_name(host, port);
        let Ok(list) = self.0.lock() else { return Known::Unreadable };
        judge(
            list.iter().filter(|(n, _, _)| *n == name).map(|(_, a, k)| (a.as_str(), k.as_str())),
            algorithm,
            key,
        )
    }
    fn remember(&self, host: &str, port: u16, algorithm: &str, key: &str) -> Result<()> {
        let name = host_name(host, port);
        let mut list = self.0.lock().map_err(|_| Error::Store("busy".into()))?;
        list.retain(|(n, a, _)| !(*n == name && a == algorithm));
        list.push((name, algorithm.into(), key.into()));
        Ok(())
    }
    fn algorithms(&self, host: &str, port: u16) -> Vec<String> {
        let name = host_name(host, port);
        self.0
            .lock()
            .map(|l| l.iter().filter(|(n, _, _)| *n == name).map(|(_, a, _)| a.clone()).collect())
            .unwrap_or_default()
    }
}

/// Characters that show nothing themselves but hide or reorder the text around them (direction marks and
/// overrides, zero-width characters, the soft hyphen), so what is shown is not what is there.
pub(crate) fn is_deceptive(c: char) -> bool {
    matches!(
        c,
        '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}'
    )
}

/// Text from the other side, made safe to show to a person: no control characters (line breaks are kept
/// when `lines`) and nothing that hides or reorders the text around it.
pub(crate) fn shown(text: &str, lines: bool) -> String {
    text.chars()
        .filter(|c| !is_deceptive(*c))
        .filter(|c| !c.is_control() || (lines && *c == '\n') || *c == '\t')
        .collect()
}

/// Why a session ended, as the core says it. The window words each in the person's language; one that ends
/// with a colon and a space is followed by what the server said or by a number.
pub mod ended {
    /// The shell on the server ended by itself, with nothing wrong: `exit`, `logout`, or a command that finished.
    pub const SIGNED_OUT: &str = "the shell on the server ended";
    /// It ended with a code other than 0, which follows.
    pub const WITH_CODE: &str = "the shell on the server ended with code: ";
    /// The server stopped it with a signal, whose name follows.
    pub const STOPPED: &str = "the server stopped the shell: ";
    /// The server ended the whole connection, saying nothing.
    pub const SERVER_CLOSED: &str = "the server closed the connection";
    /// The server ended the whole connection, saying what follows.
    pub const SERVER_SAID: &str = "the server closed the connection, saying: ";
    /// The server closed this session but not the connection, and gave no reason.
    pub const SESSION_CLOSED: &str = "the server closed the session";
    /// No answer to the checks that the server is still there.
    pub const TIMED_OUT: &str = "the server stopped answering";
    /// The connection went away: the network, or the server going down.
    pub const LOST: &str = "the connection was lost";
}

/// How long to wait before the n-th try to reconnect, in seconds.
pub fn backoff(attempt: u32, max: u64) -> u64 {
    (1u64 << attempt.min(6)).min(max.max(1))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn a_recording_replays_and_ends() {
        let mut l = replay(vec![(0, b"a".to_vec()), (1, b"b".to_vec())]);
        assert_eq!(l.rx.recv().await, Some(FromRemote::Data(b"a".to_vec())));
        assert_eq!(l.rx.recv().await, Some(FromRemote::Data(b"b".to_vec())));
        assert!(matches!(l.rx.recv().await, Some(FromRemote::Closed { code: Some(0), .. })));
    }
    #[test]
    fn known_hosts_tell_new_same_and_changed_apart() {
        let k = MemoryKnownHosts::default();
        assert_eq!(k.check("Web", 22, "ssh-ed25519", "AAAA"), Known::New);
        k.remember("web", 22, "ssh-ed25519", "AAAA").unwrap();
        assert_eq!(k.check("WEB", 22, "ssh-ed25519", "AAAA"), Known::Yes);
        assert!(matches!(k.check("web", 22, "ssh-ed25519", "BBBB"), Known::Changed(_)));
        assert_eq!(k.check("web", 2222, "ssh-ed25519", "AAAA"), Known::New);
        assert_eq!(k.algorithms("web", 22), ["ssh-ed25519"]);
    }
    #[test]
    fn text_from_servers_shows_what_is_there() {
        // "Sign in to evil" written right to left would read as "live ot ni ngiS".
        let tricky = "Sign in to \u{202e}live\u{202c}\u{200b}\r\n\u{1b}[2Jok\u{feff}\u{ad}";
        assert_eq!(shown(tricky, true), "Sign in to live\n[2Jok");
        assert_eq!(shown(tricky, false), "Sign in to live[2Jok");
        assert_eq!(shown("tab\there", false), "tab\there");
    }
    #[test]
    fn waiting_grows_to_a_limit() {
        assert_eq!([0, 1, 2, 3, 9].map(|n| backoff(n, 30)), [1, 2, 4, 8, 30]);
    }
}
