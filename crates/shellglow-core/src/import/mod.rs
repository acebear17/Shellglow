// SPDX-License-Identifier: GPL-3.0-only
//! Reading hosts saved by other programs. Every reader is a pure function from text or bytes to
//! [`Imported`], and none of them carries a password, passphrase or private key: those are left out
//! and a warning names the host they belonged to.

mod common;
mod csv;
mod known_hosts;
mod merge;
mod mremoteng;
mod mxtsessions;
mod putty;
mod securecrt;
mod ssh_config;
mod superputty;
mod vet;
mod wsl;
mod xml;

pub use common::decode_text;
pub use csv::{Column, Mapping, Sheet, detect_columns, export_csv, import_csv, sheet_to_fill};
pub use known_hosts::import_known_hosts;
pub(crate) use merge::merge_mapped;
pub use merge::{MergeReport, MergedHost, merge};
pub use mremoteng::import_mremoteng;
pub use mxtsessions::import_mxtsessions;
pub use putty::{import_putty_registry, import_putty_session};
pub use securecrt::import_securecrt;
pub(crate) use ssh_config::strip_kept;
pub use ssh_config::{
    COMMENTS, ExportNote, ExportNoteKind, Exported, INACTIVE, PRESERVED, export_ssh_config,
    export_ssh_config_with_notes, import_ssh_config, import_ssh_config_from,
};
pub use superputty::import_superputty;
pub use vet::{is_elsewhere, vet};
pub use wsl::import_wsl;

pub(crate) use common::{
    bracket, check_host, check_user, default_label, key_for, parse_forward, parse_hops, parse_port, pasted,
    percent_decode, set_port, split_host_port, split_user, to_proxy_command, tokens,
};

use crate::model::{Forward, Group, Host, Identity, Key, KnownHost, Macro, Snippet};
use crate::{Error, Result};

/// `Host::extra` key that marks a host made only so others can jump through it.
pub const HIDDEN: &str = "hidden";
/// `Host::extra` key holding the other names an SSH config file gives the same host.
pub const ALIASES: &str = "aliases";

/// Replacing a key in the host editor also replaces the old list of alternatives.
pub fn forget_other_keys(extra: &mut std::collections::BTreeMap<String, String>) {
    if let Some(text) = extra.get_mut(PRESERVED) {
        *text = text
            .lines()
            .filter(|l| {
                !crate::openssh::lexer::split(l)
                    .ok()
                    .flatten()
                    .is_some_and(|l| matches!(l.key.as_str(), "identityfile" | "certificatefile"))
            })
            .collect::<Vec<_>>()
            .join("\n");
    }
}

/// True for a host that exists only as a hop for others and stays out of lists.
pub fn is_hidden(host: &Host) -> bool {
    host.extra.get(HIDDEN).is_some_and(|v| v == "true")
}

/// What a file held.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Imported {
    pub hosts: Vec<Host>,
    pub groups: Vec<Group>,
    pub identities: Vec<Identity>,
    pub keys: Vec<Key>,
    pub snippets: Vec<Snippet>,
    pub forwards: Vec<Forward>,
    pub macros: Vec<Macro>,
    pub known_hosts: Vec<KnownHost>,
    /// Things a person should know: what was left out, and why.
    pub warnings: Vec<String>,
}

/// A file kind that can be imported.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Format {
    SshConfig,
    KnownHosts,
    PuttyRegistry,
    PuttySession,
    Csv,
    MxtSessions,
    SecureCrt,
    MRemoteNg,
    SuperPutty,
    /// Shellglow's own bundle or `.shellglow` host file.
    Shellglow,
}

/// Work out what a file is from its contents, then from its name.
pub fn detect(bytes: &[u8], filename: &str) -> Option<Format> {
    let text = decode_text(bytes);
    let name = filename.rsplit(['/', '\\']).next().unwrap_or(filename).to_lowercase();
    let start = text.trim_start();
    if start.starts_with('{') {
        let ours =
            start.contains("\"shellglow\"") || start.contains(&format!("\"{}\"", crate::legacy::FILE_MARK));
        return ours.then_some(Format::Shellglow);
    }
    // A version 2 file: TOML, whose first setting is the mark.
    let first = start.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#')).unwrap_or("");
    let key = first.split('=').next().unwrap_or("").trim();
    if first.contains('=') && (key == "shellglow" || key == crate::legacy::FILE_MARK) {
        return Some(Format::Shellglow);
    }
    if start.starts_with("REGEDIT4") || start.starts_with("Windows Registry Editor") {
        return start.contains("\\Sessions").then_some(Format::PuttyRegistry);
    }
    if start.starts_with('<') {
        return if start.contains("<VanDyke") {
            Some(Format::SecureCrt)
        } else if start.contains("<ArrayOfSessionData") {
            Some(Format::SuperPutty)
        } else if start.contains("<mrng:Connections") || start.contains("<Connections") {
            Some(Format::MRemoteNg)
        } else {
            None
        };
    }
    let lines = || start.lines().map(str::trim);
    if name.ends_with(".mxtsessions") || name.ends_with(".mobaconf") || lines().any(|l| l == "[Bookmarks]") {
        return Some(Format::MxtSessions);
    }
    if name.starts_with("known_hosts") || lines().any(known_hosts::looks_like_entry) {
        return Some(Format::KnownHosts);
    }
    if lines().any(|l| l.starts_with("HostName=")) && lines().any(|l| l.starts_with("Protocol=")) {
        return Some(Format::PuttySession);
    }
    let sheet = name.ends_with(".csv") || name.ends_with(".tsv");
    // A sheet by name is one whatever its columns are called ("Host name" reads like a line of an SSH config).
    if sheet || (detect_columns(start).has_header && !name.ends_with("config")) {
        return Some(Format::Csv);
    }
    let is_host_line = |l: &str| {
        let keyword = l.split([' ', '\t', '=']).next().unwrap_or_default();
        l.len() > keyword.len() && ["host", "match"].iter().any(|k| keyword.eq_ignore_ascii_case(k))
    };
    (name == "config" || name == "ssh_config" || lines().any(is_host_line)).then_some(Format::SshConfig)
}

/// Detect the kind of file, then read it.
pub fn import_any(bytes: &[u8], filename: &str) -> Result<Imported> {
    let format = detect(bytes, filename)
        .ok_or_else(|| Error::Unsupported("this file is not in a format Shellglow can import".to_string()))?;
    let text = decode_text(bytes);
    Ok(match format {
        Format::SshConfig => import_ssh_config(&text),
        Format::KnownHosts => import_known_hosts(&text),
        Format::PuttyRegistry => import_putty_registry(bytes),
        Format::PuttySession => {
            import_putty_session(filename.rsplit(['/', '\\']).next().unwrap_or(filename), &text)
        }
        Format::Csv => import_csv(&text, &detect_columns(&text)),
        Format::MxtSessions => import_mxtsessions(bytes),
        Format::SecureCrt => import_securecrt(&text),
        Format::MRemoteNg => import_mremoteng(&text),
        Format::SuperPutty => import_superputty(&text),
        Format::Shellglow => crate::export::from_text(&text)?.into(),
    })
}
