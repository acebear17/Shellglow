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
    /// `%C`: OpenSSH's SHA-1 of `%l%h%p%r%j`, in hexadecimal.
    fn connection_hash(&self) -> Option<String> {
        let text = format!(
            "{}{}{}{}{}",
            self.local_host.as_deref()?,
            self.host.as_deref()?,
            self.port.as_deref()?,
            self.remote_user.as_deref()?,
            self.jump.as_deref().unwrap_or_default()
        );
        let hash = ring::digest::digest(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY, text.as_bytes());
        Some(hash.as_ref().iter().map(|b| format!("{b:02x}")).collect())
    }

    fn value(&self, token: char, allowed: Tokens) -> Result<Option<String>, ()> {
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
            'h' => self.host.clone(),
            'n' => self.original.clone(),
            'p' => self.port.clone(),
            'r' => self.remote_user.clone(),
            'u' => self.local_user.clone(),
            'd' => self.home.clone(),
            'i' => self.uid.clone(),
            'l' => self.local_host.clone(),
            'L' => self.local_short.clone(),
            'k' => self.key_alias.clone(),
            'j' => self.jump.clone(),
            'C' => self.connection_hash(),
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

fn fits(out: &str, more: &str) -> Result<(), Unexpanded> {
    if out.len().saturating_add(more.len()) > LONGEST { Err(Unexpanded::TooLong) } else { Ok(()) }
}

/// `%` tokens. On a problem the text comes back as written, with the reason.
pub fn percent(text: &str, allowed: Tokens, values: &TokenValues) -> Result<String, Unexpanded> {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match chars.next() {
            None => return Err(Unexpanded::Dangling),
            Some('%') => out.push('%'),
            Some(token) => match values.value(token, allowed) {
                Ok(Some(v)) => {
                    fits(&out, &v)?;
                    out.push_str(&v);
                }
                Ok(None) => return Err(Unexpanded::NoValue(token)),
                Err(()) if later(token, allowed) => return Err(Unexpanded::NoValue(token)),
                Err(()) => return Err(Unexpanded::UnknownToken(token)),
            },
        }
    }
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
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("${") {
        out.push_str(rest.get(..at).unwrap_or_default());
        let after = rest.get(at + 2..).unwrap_or_default();
        let end = after.find('}').ok_or(Unexpanded::Unclosed)?;
        let name = after.get(..end).unwrap_or_default();
        let value = env.get(name).ok_or_else(|| Unexpanded::NoVariable(name.to_string()))?;
        fits(&out, value)?;
        out.push_str(value);
        rest = after.get(end + 1..).unwrap_or_default();
    }
    out.push_str(rest);
    Ok(out)
}

/// A leading `~` or `~/`, and `~user` for the signed-in user only.
pub fn tilde(text: &str, home: Option<&Path>, local_user: Option<&str>) -> Result<String, Unexpanded> {
    let Some(rest) = text.strip_prefix('~') else { return Ok(text.to_string()) };
    let (user, path) = match rest.find(['/', '\\']) {
        Some(at) => (rest.get(..at).unwrap_or_default(), rest.get(at..).unwrap_or_default()),
        None => (rest, ""),
    };
    if !user.is_empty() && Some(user) != local_user {
        return Err(Unexpanded::Tilde);
    }
    let home = home.ok_or(Unexpanded::Tilde)?.to_string_lossy();
    if path.is_empty() {
        return Ok(home.into_owned());
    }
    let home = home.trim_end_matches(['/', '\\']);
    Ok(format!("{home}{path}"))
}
