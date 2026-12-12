// SPDX-License-Identifier: GPL-3.0-only
//! `%` tokens, `${NAME}` variables and a leading `~`, expanded as ssh_config(5) describes. Values come from
//! the resolved configuration and an injected [`Context`](super::Context), never from running anything.

use super::directives::Tokens;
use std::collections::BTreeMap;
use std::path::Path;

/// The values tokens stand for. `None`: unknown here, so a token for it is left as written and reported.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TokenValues {
    /// `%h`: the remote host name, after `HostName`.
    pub host: Option<String>,
    /// `%n`: the name as asked for.
    pub original: Option<String>,
    /// `%p`
    pub port: Option<String>,
    /// `%r`
    pub remote_user: Option<String>,
    /// `%u`
    pub local_user: Option<String>,
    /// `%d`
    pub home: Option<String>,
    /// `%i`
    pub uid: Option<String>,
    /// `%l`: this computer's name, with its domain where known.
    pub local_host: Option<String>,
    /// `%L`: this computer's name without its domain.
    pub local_short: Option<String>,
    /// `%k`: `HostKeyAlias`, else the name as asked for.
    pub key_alias: Option<String>,
    /// `%j`: `ProxyJump`, or empty.
    pub jump: Option<String>,
}

impl TokenValues {
    /// `%C`: OpenSSH's SHA-1 of `%l%h%p%r%j`, in hexadecimal. What is hashed is taken from `left`: the
    /// result is short, the work may not be.
    fn connection_hash(&self, left: &mut usize) -> Result<Option<String>, Unexpanded> {
        let (Some(local), Some(host), Some(port), Some(user)) =
            (&self.local_host, &self.host, &self.port, &self.remote_user)
        else {
            return Ok(None);
        };
        let mut hash = ring::digest::Context::new(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY);
        for part in [local, host, port, user, self.jump.as_deref().unwrap_or_default()] {
            take(left, part.len())?;
            hash.update(part.as_bytes());
        }
        Ok(Some(hash.finish().as_ref().iter().map(|b| format!("{b:02x}")).collect()))
    }

    /// What a token stands for, except `%C`. `Err`: the directive does not accept it.
    fn value(&self, token: char, allowed: Tokens) -> Result<Option<&str>, ()> {
        let full = matches!(allowed, Tokens::Full | Tokens::LocalCommand | Tokens::KnownHostsCommand);
        let known = match token {
            'h' => !matches!(allowed, Tokens::None),
            'n' | 'p' | 'r' => matches!(allowed, Tokens::Proxy) || full,
            'C' | 'd' | 'i' | 'j' | 'k' | 'L' | 'l' | 'u' => full,
            _ => false,
        };
        if !known {
            return Err(());
        }
        Ok(match token {
            'h' => self.host.as_deref(),
            'n' => self.original.as_deref(),
            'p' => self.port.as_deref(),
            'r' => self.remote_user.as_deref(),
            'u' => self.local_user.as_deref(),
            'd' => self.home.as_deref(),
            'i' => self.uid.as_deref(),
            'l' => self.local_host.as_deref(),
            'L' => self.local_short.as_deref(),
            'k' => self.key_alias.as_deref(),
            'j' => self.jump.as_deref(),
            _ => None,
        })
    }
}

/// Why a value could not be expanded completely.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unexpanded {
    /// A token the directive does not accept: OpenSSH refuses it.
    UnknownToken(char),
    /// A token whose value Shellglow does not have (`%T`, or a value not given in the context).
    NoValue(char),
    /// A `%` at the very end.
    Dangling,
    /// `${NAME}` for a variable that is not set: OpenSSH refuses it.
    NoVariable(String),
    /// `${` without `}`.
    Unclosed,
    /// The result would be longer than any real value.
    TooLong,
    /// `~user` for a user other than the signed-in one, or no home folder.
    Tilde,
}

impl std::fmt::Display for Unexpanded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Unexpanded::UnknownToken(c) => write!(f, "%{c} is not a token this directive accepts"),
            Unexpanded::NoValue(c) => write!(f, "%{c} has no value until the connection is made"),
            Unexpanded::Dangling => write!(f, "a % ends the value"),
            Unexpanded::NoVariable(name) => write!(f, "the environment variable {name} is not set"),
            Unexpanded::Unclosed => write!(f, "${{ is never closed"),
            Unexpanded::TooLong => write!(f, "it is too long once expanded"),
            Unexpanded::Tilde => write!(f, "~ could not be expanded"),
        }
    }
}

/// The longest a value may grow to, in bytes: a short line naming one long variable many times could
/// otherwise fill the memory.
const LONGEST: usize = 64 * 1024;

fn add(out: &mut String, more: &str) -> Result<(), Unexpanded> {
    if out.len().saturating_add(more.len()) > LONGEST {
        return Err(Unexpanded::TooLong);
    }
    out.push_str(more);
    Ok(())
}

/// Use up part of what expansion may still insert. Taken before the work is done and never given back, so
/// values that fail cost as much as values that work.
fn take(left: &mut usize, bytes: usize) -> Result<(), Unexpanded> {
    let rest = left.checked_sub(bytes);
    *left = rest.unwrap_or(0);
    rest.map(|_| ()).ok_or(Unexpanded::TooLong)
}

/// `%` tokens, or why they cannot be expanded.
pub fn percent(text: &str, allowed: Tokens, values: &TokenValues) -> Result<String, Unexpanded> {
    let mut left = usize::MAX;
    percent_within(text, allowed, values, &mut left)
}

/// [`percent`], inserting no more than `left` bytes and taking what it inserts from it.
pub(super) fn percent_within(
    text: &str,
    allowed: Tokens,
    values: &TokenValues,
    left: &mut usize,
) -> Result<String, Unexpanded> {
    let mut out = String::new();
    let mut rest = text;
    while let Some((plain, after)) = rest.split_once('%') {
        add(&mut out, plain)?;
        let mut chars = after.chars();
        match chars.next() {
            None => return Err(Unexpanded::Dangling),
            Some('%') => add(&mut out, "%")?,
            Some(token) => match values.value(token, allowed) {
                Ok(Some(v)) => {
                    take(left, v.len())?;
                    add(&mut out, v)?;
                }
                Ok(None) if token == 'C' => {
                    let hash = values.connection_hash(left)?.ok_or(Unexpanded::NoValue(token))?;
                    take(left, hash.len())?;
                    add(&mut out, &hash)?;
                }
                Ok(None) => return Err(Unexpanded::NoValue(token)),
                Err(()) if later(token, allowed) => return Err(Unexpanded::NoValue(token)),
                Err(()) => return Err(Unexpanded::UnknownToken(token)),
            },
        }
        rest = chars.as_str();
    }
    add(&mut out, rest)?;
    Ok(out)
}

/// Tokens a directive accepts whose values exist only while connecting.
fn later(token: char, allowed: Tokens) -> bool {
    match allowed {
        Tokens::LocalCommand => token == 'T',
        Tokens::KnownHostsCommand => matches!(token, 'f' | 'H' | 'I' | 'K' | 't'),
        _ => false,
    }
}

/// `${NAME}` from the environment given.
pub fn variables(text: &str, env: &BTreeMap<String, String>) -> Result<String, Unexpanded> {
    let mut left = usize::MAX;
    variables_within(text, env, &mut left)
}

/// [`variables`], inserting no more than `left` bytes and taking what it inserts from it.
pub(super) fn variables_within(
    text: &str,
    env: &BTreeMap<String, String>,
    left: &mut usize,
) -> Result<String, Unexpanded> {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find("${") {
        add(&mut out, rest.get(..at).unwrap_or_default())?;
        let after = rest.get(at + 2..).unwrap_or_default();
        let end = after.find('}').ok_or(Unexpanded::Unclosed)?;
        let name = after.get(..end).unwrap_or_default();
        let value = env.get(name).ok_or_else(|| Unexpanded::NoVariable(name.to_string()))?;
        take(left, value.len())?;
        add(&mut out, value)?;
        rest = after.get(end + 1..).unwrap_or_default();
    }
    add(&mut out, rest)?;
    Ok(out)
}

/// A leading `~` or `~/`, and `~user` for the signed-in user only.
pub fn tilde(text: &str, home: Option<&Path>, local_user: Option<&str>) -> Result<String, Unexpanded> {
    let mut left = usize::MAX;
    tilde_within(text, home, local_user, &mut left)
}

/// [`tilde`], inserting no more than `left` bytes and taking what it inserts from it.
pub(super) fn tilde_within(
    text: &str,
    home: Option<&Path>,
    local_user: Option<&str>,
    left: &mut usize,
) -> Result<String, Unexpanded> {
    let Some(rest) = text.strip_prefix('~') else { return Ok(text.to_string()) };
    let (user, path) = match rest.find(['/', '\\']) {
        Some(at) => (rest.get(..at).unwrap_or_default(), rest.get(at..).unwrap_or_default()),
        None => (rest, ""),
    };
    if !user.is_empty() && Some(user) != local_user {
        return Err(Unexpanded::Tilde);
    }
    let home = home.ok_or(Unexpanded::Tilde)?.to_string_lossy();
    take(left, home.len())?;
    if path.is_empty() {
        return Ok(home.into_owned());
    }
    let home = home.trim_end_matches(['/', '\\']);
    Ok(format!("{home}{path}"))
}
