// SPDX-License-Identifier: GPL-3.0-only
//! Errors: one structured shape for scripts (`{ code = "...", message = "..." }`) and one enum for Rust callers.

use serde::{Deserialize, Serialize};

/// An error a script sees as a table `{ code = "...", message = "..." }`, and that execution results carry.
/// `code` is stable and part of the API version; `message` is for people and may change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[error("{code}: {message}")]
pub struct ScriptError {
    pub code: String,
    pub message: String,
}

impl ScriptError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self { code: code.to_string(), message: message.into() }
    }
    /// Whether this error ends the whole execution, so a script can't catch it and go on.
    pub fn is_fatal(&self) -> bool {
        self.code == code::CANCELLED || self.code == code::TIMED_OUT || self.code.starts_with("limit.")
    }
}

/// The stable error codes of API version 1.
pub mod code {
    pub const PERMISSION_DENIED: &str = "permission.denied";
    pub const POLICY_DENIED: &str = "policy.denied";
    pub const LIMIT_MEMORY: &str = "limit.memory";
    pub const LIMIT_INSTRUCTIONS: &str = "limit.instructions";
    pub const LIMIT_OUTPUT: &str = "limit.output";
    pub const LIMIT_TARGETS: &str = "limit.targets";
    pub const LIMIT_NESTING: &str = "limit.nesting";
    pub const LIMIT_FILES: &str = "limit.files";
    pub const LIMIT_CALLS: &str = "limit.calls";
    /// One file, text or report is too large. Not fatal: the script can handle it.
    pub const LIMIT_SIZE: &str = "too_large";
    pub const CANCELLED: &str = "cancelled";
    pub const TIMED_OUT: &str = "timed_out";
    pub const TIMEOUT: &str = "timeout";
    pub const NOT_FOUND: &str = "not_found";
    pub const INVALID_ARGUMENT: &str = "invalid_argument";
    pub const CONNECTION_FAILED: &str = "connection.failed";
    pub const COMMAND_FAILED: &str = "command.failed";
    pub const FILE_EXISTS: &str = "file.exists";
    pub const FILE_FAILED: &str = "file.failed";
    pub const INTERACTION_UNAVAILABLE: &str = "interaction.unavailable";
    pub const INTERACTION_CANCELLED: &str = "interaction.cancelled";
    pub const VAULT_LOCKED: &str = "vault.locked";
    pub const SECRET_INPUT: &str = "terminal.secret_input";
    pub const UNSUPPORTED: &str = "unsupported";
    pub const SYNTAX: &str = "syntax";
    pub const RUNTIME: &str = "runtime";
    pub const INVALID_SCRIPT: &str = "script.invalid";
    pub const SIGNATURE: &str = "script.signature";
    pub const APPROVAL_REQUIRED: &str = "approval.required";
    pub const INTERNAL: &str = "internal";

    /// Every one of them. Any other code is a script's own.
    pub const ALL: &[&str] = &[
        PERMISSION_DENIED,
        POLICY_DENIED,
        LIMIT_MEMORY,
        LIMIT_INSTRUCTIONS,
        LIMIT_OUTPUT,
        LIMIT_TARGETS,
        LIMIT_NESTING,
        LIMIT_FILES,
        LIMIT_CALLS,
        LIMIT_SIZE,
        CANCELLED,
        TIMED_OUT,
        TIMEOUT,
        NOT_FOUND,
        INVALID_ARGUMENT,
        CONNECTION_FAILED,
        COMMAND_FAILED,
        FILE_EXISTS,
        FILE_FAILED,
        INTERACTION_UNAVAILABLE,
        INTERACTION_CANCELLED,
        VAULT_LOCKED,
        SECRET_INPUT,
        UNSUPPORTED,
        SYNTAX,
        RUNTIME,
        INVALID_SCRIPT,
        SIGNATURE,
        APPROVAL_REQUIRED,
        INTERNAL,
    ];
}

/// What the Rust API returns.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Script(#[from] ScriptError),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("invalid: {0}")]
    Invalid(String),
    #[error("changed elsewhere: {0}")]
    Conflict(String),
    #[error("not allowed by policy: {0}")]
    Policy(String),
    #[error("not in that state: {0}")]
    State(String),
    #[error("storage: {0}")]
    Store(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Self::Store(e.to_string())
    }
}

impl From<Error> for ScriptError {
    fn from(e: Error) -> Self {
        let c = match &e {
            Error::Script(s) => return s.clone(),
            Error::Policy(_) => code::POLICY_DENIED,
            Error::NotFound(_) => code::NOT_FOUND,
            _ => code::INTERNAL,
        };
        Self::new(c, e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// Locks a mutex, carrying on after a panic elsewhere: the data behind every lock here stays valid between
/// statements, so a poisoned lock holds nothing half-written.
pub(crate) fn lock<T>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}
