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
    /// A refusal of the vault that the window words for itself.
    #[error("{}", .0.plain())]
    Vault(VaultError),
}

/// Why the vault refused. Typed, so that nothing reads the words to tell one refusal from another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VaultError {
    WrongPassword,
    WrongPin,
    PinGone,
    WrongCode,
    NotACode,
    TooManyTries {
        seconds: u64,
    },
    PasswordNeeded,
    PasswordTooShort {
        least: usize,
    },
    PinTooShort {
        least: usize,
    },
    PinIsMaster,
    MasterIsPin,
    /// The PIN was chosen with Shellglow 0.1.0, and the new master password can be written in too many ways
    /// to be told apart from it: the PIN is chosen again, or turned off, first (ADR 0039).
    RenewPinFirst,
    /// As [`Self::RenewPinFirst`], for a new PIN and a master password chosen with Shellglow 0.1.0.
    RenewMasterFirst,
    NoRecoveryCode,
    CodesNotAllowed,
    PinNotAllowed,
    OtherAccount,
    FolderOfOtherAccount,
    NotTheSame,
    /// A new vault was made and is kept, but Shellglow locked before it was opened: its recovery code was
    /// never shown.
    MadeWhileLocked,
    NothingToRestore,
    SecretTooLong,
    HoldsTooMuch,
    TooLarge,
    TooManyPasswords,
    ChangedElsewhere,
    AccountNotCarried,
    /// A version 1 vault can't be moved to its own folder here: nothing keeps the old and the new apart.
    CannotMove,
    /// The system's keyring is locked or not answering; what was found.
    KeyringLocked(String),
    Newer,
    NoBinding,
}

impl VaultError {
    /// The same refusal as a plain error: its kind, and its words in English.
    pub fn plain(&self) -> Error {
        use VaultError as V;
        let of: fn(String) -> Error = match self {
            V::WrongPassword | V::WrongPin | V::PinGone | V::WrongCode => Error::Auth,
            V::NotACode
            | V::PasswordTooShort { .. }
            | V::PinTooShort { .. }
            | V::PinIsMaster
            | V::MasterIsPin
            | V::RenewPinFirst
            | V::RenewMasterFirst
            | V::NoRecoveryCode => Error::Invalid,
            V::TooManyTries { .. }
            | V::PasswordNeeded
            | V::CodesNotAllowed
            | V::PinNotAllowed
            | V::OtherAccount
            | V::FolderOfOtherAccount
            | V::NotTheSame
            | V::MadeWhileLocked => Error::Denied,
            V::NothingToRestore => Error::NotFound,
            V::SecretTooLong
            | V::HoldsTooMuch
            | V::TooLarge
            | V::TooManyPasswords
            | V::ChangedElsewhere
            | V::AccountNotCarried
            | V::CannotMove
            | V::KeyringLocked(_) => Error::Store,
            V::Newer | V::NoBinding => Error::Unsupported,
        };
        of(match self {
            V::WrongPassword => "that password isn't right".into(),
            V::WrongPin => "that PIN isn't right".into(),
            V::PinGone => "too many wrong PINs: use the master password".into(),
            V::WrongCode => "that recovery code isn't right".into(),
            V::NotACode => "that isn't a recovery code".into(),
            V::TooManyTries { seconds } => format!("too many wrong tries; try again in {seconds} seconds"),
            V::PasswordNeeded => "the master password is needed".into(),
            V::PasswordTooShort { least } => format!("the master password needs at least {least} characters"),
            V::PinTooShort { least } => format!("a PIN needs at least {least} characters"),
            V::PinIsMaster => "the PIN can't be the master password".into(),
            V::MasterIsPin => "the master password can't be the PIN".into(),
            V::RenewPinFirst => "choose your PIN again, or turn it off, before a master password with this many accented letters: the PIN was chosen with Shellglow 0.1.0".into(),
            V::RenewMasterFirst => "choose a new master password before a PIN with this many accented letters: yours was chosen with Shellglow 0.1.0".into(),
            V::NoRecoveryCode => "this vault has no recovery code".into(),
            V::CodesNotAllowed => "your organisation doesn't allow recovery codes".into(),
            V::PinNotAllowed => "your organisation doesn't allow a PIN".into(),
            V::OtherAccount => "this vault belongs to a different account".into(),
            V::FolderOfOtherAccount => "the vault's folder belongs to a different account".into(),
            V::NotTheSame => "this isn't the vault Shellglow had open; quit Shellglow to use another one".into(),
            V::MadeWhileLocked => "the new vault was made, but Shellglow locked before it was opened, so its recovery code wasn't shown; open it with the master password and make a new recovery code".into(),
            V::NothingToRestore => "there is no vault to restore".into(),
            V::SecretTooLong => "a secret is too long".into(),
            V::HoldsTooMuch => "the vault holds too much".into(),
            V::TooLarge => "the vault would be larger than it can read back".into(),
            V::TooManyPasswords => "the vault would hold more passwords than it can read back".into(),
            V::ChangedElsewhere => "another copy of Shellglow changed the vault; lock it and open it again".into(),
            V::AccountNotCarried => "unlocking with your account couldn't be carried over to the new recovery code just now: try again, or turn it off first".into(),
            V::CannotMove => {
                "this computer can't keep the old and the new vault apart: nothing was changed".into()
            }
            V::KeyringLocked(said) => said.clone(),
            V::Newer => "this vault was made by a newer Shellglow".into(),
            V::NoBinding => "this computer has no way to tie the vault to your account".into(),
        })
    }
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
            // The only words it holds are Shellglow's own and the keyring's name for its state.
            Error::Cancelled | Error::Vault(_) => {}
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
