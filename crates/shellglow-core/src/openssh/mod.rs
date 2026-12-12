// SPDX-License-Identifier: GPL-3.0-only
//! OpenSSH client configuration: reading it, resolving it for a host as `ssh -G` does, keeping it as a live
//! host inventory, and planning a connection through the system's own OpenSSH client (ADRs 0045, 0046).
//!
//! The layers, each usable alone:
//!
//! - [`lexer`] splits a line as OpenSSH does; [`directives`] says what each directive is and how far
//!   Shellglow applies it.
//! - [`Config`] is the files read in order, `Include` followed only inside approved folders and within
//!   [`Limits`].
//! - [`resolve()`] works out the [`Effective`] configuration for one host, with the file, line and block of
//!   every value; [`Effective::apply_policy`] marks what policy restricts and what must be confirmed.
//! - [`LocalSource`] keeps a configuration as a host inventory that can be refreshed and watched.
//! - [`system`] plans a connection through the system's `ssh`, without passing it any secret.
//!
//! Nothing here runs a program from a configuration: `Match exec`, `ProxyCommand`, `LocalCommand` and
//! `KnownHostsCommand` stay data until their use is authorised and policy permits it.

pub mod directives;
pub mod expand;
pub mod lexer;
pub mod load;
pub mod pattern;
pub mod policy;
pub mod resolve;
pub mod source;
pub mod system;

pub use directives::{Directive, Multiplicity, Support};
pub use load::{
    Block, BlockKind, Code, Condition, Config, Criterion, Declared, Diagnostic, Entry, Include, Item, Limits,
    LoadError, LoadOptions, Location, Probe, Severity, SourceFile, system_folder,
};
pub use policy::{CommandRule, Effect, Restriction, Restrictions};
pub use resolve::{
    BlockRef, Conflict, Effective, Mode, Origin, Pass, Place, Request, Setting, Unevaluated, Unresolved,
    Value, resolve,
};
pub use source::{Changes, InventoryHost, LocalSource, Reconciliation, SourceStatus, Sources, Watcher};

use std::collections::BTreeMap;
use std::path::PathBuf;

/// What resolution may know about this computer. Injected, so tests and imports are deterministic.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Context {
    /// `%u`, `Match localuser`, and the user when none is set.
    pub local_user: Option<String>,
    /// `~` and `%d`.
    pub home: Option<PathBuf>,
    /// `%l` (and `%L`, its first part).
    pub local_host: Option<String>,
    /// `%i`.
    pub uid: Option<u32>,
    /// For `${NAME}`.
    pub env: BTreeMap<String, String>,
}

impl Context {
    /// Knows nothing: what depends on this computer is left as written and reported.
    pub fn detached() -> Self {
        Self::default()
    }

    /// This computer and its signed-in user.
    pub fn from_system() -> Self {
        // Variables that are not text are left out; asking for them all as text would panic.
        let text = |v: std::ffi::OsString| v.into_string().ok();
        let env: BTreeMap<String, String> =
            std::env::vars_os().filter_map(|(k, v)| Some((text(k)?, text(v)?))).collect();
        // The account this runs as; the variables may be missing, or left over from another account.
        let local_user = uid().and_then(account).or_else(|| named_in(&env, cfg!(windows)));
        let local_host = env.get("COMPUTERNAME").or_else(|| env.get("HOSTNAME")).cloned().or_else(|| {
            std::fs::read_to_string("/etc/hostname")
                .ok()
                .map(|h| h.trim().to_string())
                .filter(|h| !h.is_empty())
        });
        let home = dirs::home_dir();
        Self { local_user, uid: uid(), home, local_host, env }
    }
}

/// The signed-in user's id, as the owner of this process: no system call of our own needed.
#[cfg(unix)]
fn uid() -> Option<u32> {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata("/proc/self").ok().map(|m| m.uid())
}

#[cfg(not(unix))]
fn uid() -> Option<u32> {
    None
}

/// The account's name as the variables give it. Windows sets `USERNAME`; a `USER` there comes from a Unix-like
/// shell or a person, and may be anyone's.
fn named_in(env: &BTreeMap<String, String>, windows: bool) -> Option<String> {
    let names = if windows { ["USERNAME", "USER"] } else { ["USER", "USERNAME"] };
    names.iter().find_map(|n| env.get(*n).filter(|v| !v.is_empty())).cloned()
}

/// The name of a local account. One that only a directory service knows is not found here.
#[cfg(unix)]
fn account(uid: u32) -> Option<String> {
    account_in(&std::fs::read_to_string("/etc/passwd").ok()?, uid)
}

#[cfg(not(unix))]
fn account(_: u32) -> Option<String> {
    None
}

/// The name an `/etc/passwd` file gives an account.
#[cfg(any(unix, test))]
fn account_in(passwd: &str, uid: u32) -> Option<String> {
    passwd.lines().find_map(|line| {
        let mut fields = line.split(':');
        let name = fields.next().filter(|n| !n.is_empty())?;
        (fields.nth(1)?.parse() == Ok(uid)).then(|| name.to_string())
    })
}

/// Control characters dropped, so text from a file can be shown or written on one line.
pub(crate) fn clean(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect::<String>().trim().to_string()
}

#[cfg(test)]
mod tests;
