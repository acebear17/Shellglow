// SPDX-License-Identifier: GPL-3.0-only
//! The one error type every core interface returns. Messages never contain secrets.

/// What went wrong, in words a person can act on.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("could not connect: {0}")]
    Connect(String),
    #[error("sign-in failed: {0}")]
    Auth(String),
    #[error("the server's identity is not trusted: {0}")]
    HostKey(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("not allowed: {0}")]
    Denied(String),
    #[error("invalid input: {0}")]
    Invalid(String),
    #[error("storage problem: {0}")]
    Store(String),
    #[error("protocol problem: {0}")]
    Protocol(String),
    #[error("not supported: {0}")]
    Unsupported(String),
    #[error("cancelled")]
    Cancelled,
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    /// Wipes the words it holds, for an error that may repeat what a server printed and isn't passed on.
    pub fn wipe(&mut self) {
        use zeroize::Zeroize;
        match self {
            Error::Connect(m)
            | Error::Auth(m)
            | Error::HostKey(m)
            | Error::NotFound(m)
            | Error::Denied(m)
            | Error::Invalid(m)
            | Error::Store(m)
            | Error::Protocol(m)
            | Error::Unsupported(m) => m.zeroize(),
            // What the system said can't be wiped where it is (its type is the standard library's own): it is let
            // go of, keeping only what kind of failure it was.
            Error::Io(e) => *e = std::io::Error::from(e.kind()),
            Error::Cancelled => {}
        }
    }

    /// Its words, written at their final size into memory that is wiped when let go of: no copy is left
    /// behind as they are put together.
    pub fn words(&self) -> zeroize::Zeroizing<String> {
        crate::wiped::shown(self)
    }
}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Error::Store(e.to_string())
    }
}
impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Error::Invalid(e.to_string())
    }
}
impl From<russh::Error> for Error {
    fn from(e: russh::Error) -> Self {
        if hung_up(&e) { Error::Connect(HUNG_UP.into()) } else { Error::Protocol(e.to_string()) }
    }
}
/// What a dropped connection is called, in plain words.
pub const HUNG_UP: &str = "the server closed the connection. It may be restarting, or refusing this computer after several failed sign-ins";
/// Whether the other side simply went away.
pub fn hung_up(e: &russh::Error) -> bool {
    use std::io::ErrorKind as K;
    match e {
        russh::Error::IO(e) => {
            matches!(e.kind(), K::ConnectionReset | K::ConnectionAborted | K::BrokenPipe | K::UnexpectedEof)
        }
        russh::Error::HUP | russh::Error::Disconnect => true,
        _ => false,
    }
}
impl From<regex::Error> for Error {
    fn from(e: regex::Error) -> Self {
        Error::Invalid(e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::Error;

    #[test]
    fn wiping_an_error_leaves_none_of_its_words() {
        let mut e = Error::Protocol("the server said hunter2".into());
        e.wipe();
        assert!(matches!(&e, Error::Protocol(m) if m.is_empty()), "{e:?}");
        let mut e = Error::Cancelled;
        e.wipe();
        assert!(matches!(e, Error::Cancelled));
        // What the system said goes too; what kind of failure it was stays.
        let mut e = Error::Io(std::io::Error::other("the server said hunter2"));
        e.wipe();
        assert!(!e.to_string().contains("hunter2"), "{e}");
        assert!(matches!(&e, Error::Io(io) if io.kind() == std::io::ErrorKind::Other));
    }

    #[test]
    fn an_error_s_words_are_written_at_their_final_size() {
        for e in [
            Error::Protocol("the server said hunter2, and more words after it".into()),
            Error::Io(std::io::Error::other("a long message from the system about the password hunter2")),
            Error::Auth("x".repeat(1000)),
            Error::Cancelled,
        ] {
            let words = e.words();
            assert_eq!(*words, e.to_string());
            // Never grown on the way: no copy of the words is left behind in memory let go of.
            assert_eq!(words.capacity(), words.len(), "{e}");
        }
    }
}
