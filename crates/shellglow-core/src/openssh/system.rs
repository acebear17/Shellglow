// SPDX-License-Identifier: GPL-3.0-only
//! An optional transport through the system's own OpenSSH client (ADR 0046). This module only plans: it
//! finds the program, works out its arguments and a configuration file for one connection, and refuses what
//! policy forbids. Starting the process (in a pseudo-terminal) and stopping it belong to the session layer.
//!
//! What it guarantees:
//! - it is never chosen silently: [`plan`] is only called for a host a person set to use it, and refuses
//!   unless `ssh.system_client` allows it;
//! - no secret Shellglow keeps is ever an argument, a variable or in the file: the plan has no field for
//!   one, and the client asks for a password or passphrase itself, on its terminal, or uses the agent. What
//!   a person wrote into their own configuration (a token in `SetEnv`, say) is copied into the file, so the
//!   file is as private as that configuration;
//! - policy is passed as `-o` options and written at the top of the file, before any host, so neither the
//!   configuration nor a jump host can loosen it; the file given with `-F` is the one resolved here, so
//!   `Match exec` is never run and the system-wide file is not read;
//! - connections are never shared or left in the background, so ending the process ends the session;
//! - programs a configuration would run (`ProxyCommand`, `LocalCommand`, `KnownHostsCommand`) are passed
//!   only once a person confirmed them and policy permits them.

use super::directives::Support;
use super::lexer;
use super::pattern;
use super::policy::{CommandRule, Effect, Restrictions, is_legacy, names_legacy_key};
use super::resolve::{Effective, Origin, Request};
use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

/// The system's `ssh` program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemClient {
    pub program: PathBuf,
}

/// Find `ssh`: on Windows the one Windows ships first, then the folders of `PATH`. Folders that are not
/// absolute (such as `.`) are skipped, so a program in the current folder is never taken.
pub fn locate(path: Option<&OsStr>) -> Option<SystemClient> {
    let name = if cfg!(windows) { "ssh.exe" } else { "ssh" };
    let mut places: Vec<PathBuf> = Vec::new();
    if cfg!(windows)
        && let Some(root) = std::env::var_os("SystemRoot")
    {
        places.push(PathBuf::from(root).join("System32").join("OpenSSH"));
    }
    if let Some(path) = path {
        places.extend(std::env::split_paths(path).filter(|p| p.is_absolute()));
    }
    places.into_iter().map(|p| p.join(name)).find(|p| p.is_file()).map(|program| SystemClient { program })
}

/// What the system client supports, from `ssh -Q`. Without it, policy lists are passed whole, and a client
/// too old for a name in them refuses to start.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Capabilities {
    pub kex: Vec<String>,
    pub ciphers: Vec<String>,
    pub macs: Vec<String>,
    pub keys: Vec<String>,
}

impl SystemClient {
    /// Ask the program what it supports. Runs only the program itself, with `-Q`.
    pub fn capabilities(&self) -> Capabilities {
        let query = |what: &str| -> Vec<String> {
            std::process::Command::new(&self.program)
                .args(["-Q", what])
                .stdin(std::process::Stdio::null())
                .output()
                .ok()
                .filter(|o| o.status.success())
                .map(|o| String::from_utf8_lossy(&o.stdout).lines().map(|l| l.trim().to_string()).collect())
                .unwrap_or_default()
        };
        Capabilities {
            kex: query("kex"),
            ciphers: query("cipher"),
            macs: query("mac"),
            keys: query("HostKeyAlgorithms"),
        }
    }
}

/// What a person has confirmed for this connection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Authorisation {
    /// They confirmed the programs this host's configuration runs.
    pub run_local_commands: bool,
}

/// Why a connection through the system client was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// `ssh.system_client` does not allow the system client.
    NotAllowed,
    /// The host name could be read as an option.
    BadHost,
    /// These directives run programs and have not been confirmed.
    NeedsConfirmation(Vec<String>),
    /// Policy forbids something the connection cannot do without.
    Blocked(Vec<String>),
    /// The connection goes through this host, which was not resolved with it.
    UnknownJump(String),
    /// The connection goes through this host twice, with different settings: one file can't hold both.
    AmbiguousJump(String),
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refusal::NotAllowed => write!(f, "the system OpenSSH client is not allowed"),
            Refusal::BadHost => write!(f, "the host name is not one ssh can be given"),
            Refusal::NeedsConfirmation(list) => write!(f, "{} must be confirmed first", list.join(", ")),
            Refusal::Blocked(list) => write!(f, "your organisation does not allow {}", list.join(", ")),
            Refusal::UnknownJump(name) => write!(f, "the jump host {name} was not looked up"),
            Refusal::AmbiguousJump(name) => {
                write!(f, "{name} is used more than once, with different users or ports")
            }
        }
    }
}

/// A connection through the system client, planned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// The name to connect to, given after `--`.
    pub destination: String,
    /// The configuration file to pass with `-F`: the resolved settings, flattened.
    pub config: String,
    /// `-o` options from policy, which win over the file.
    pub options: Vec<(String, String)>,
    /// What was left out or changed, for a person.
    pub notes: Vec<String>,
}

/// Directives never passed on. A shared connection could have been opened without this policy and would
/// outlive the session, and a client that goes to the background can't be stopped with it.
const NEVER_PASSED: [&str; 4] = ["controlmaster", "controlpath", "controlpersist", "forkafterauthentication"];

/// Commands OpenSSH reads as the rest of the line rather than as arguments.
const WHOLE_LINE: [&str; 4] = ["proxycommand", "localcommand", "remotecommand", "knownhostscommand"];

/// The hosts `ProxyJump` goes through, each with the user and port it names: they decide `Match user` there.
pub fn hops(effective: &Effective) -> Vec<Request> {
    let list = effective.value("proxyjump").unwrap_or_default();
    if list.eq_ignore_ascii_case("none") {
        return Vec::new();
    }
    list.split(',')
        .map(|hop| {
            let hop = hop.trim();
            let hop = hop.strip_prefix("ssh://").unwrap_or(hop).trim_end_matches('/');
            let (user, hop) = hop.rsplit_once('@').map_or((None, hop), |(user, host)| (Some(user), host));
            let (host, port) = match hop.strip_prefix('[').and_then(|v6| v6.split_once(']')) {
                Some((v6, port)) => (v6, port.strip_prefix(':')),
                None => match hop.split_once(':') {
                    // More than one colon is a bare IPv6 address.
                    Some((host, port)) if !port.contains(':') => (host, Some(port)),
                    _ => (hop, None),
                },
            };
            Request {
                user: user.map(str::to_string),
                port: port.and_then(|p| p.parse().ok()),
                ..Request::host(host)
            }
        })
        .filter(|hop| !hop.host.is_empty())
        .collect()
}

/// Every host a connection goes through, resolved: the hops `ProxyJump` names, and the hops of those. A host
/// asked for with two users or ports is there twice, since `Match user` may decide differently for each.
pub fn jumps(effective: &Effective, mut resolve: impl FnMut(&Request) -> Effective) -> Vec<Effective> {
    let mut found: Vec<Effective> = Vec::new();
    let mut asked: Vec<Request> = vec![Request::host(&effective.host)];
    let mut waiting = hops(effective);
    while let Some(request) = waiting.pop() {
        // One more than is allowed, so a plan sees there are too many.
        if found.len() > MAX_JUMPS || asked.contains(&request) {
            continue;
        }
        let hop = resolve(&request);
        waiting.extend(hops(&hop));
        found.push(hop);
        asked.push(request);
    }
    found
}

/// Whether one block of the file can stand for both: the same settings, where the user and port may also
/// differ if both were asked for, since the client is then given them as arguments.
fn same_block(a: &Effective, b: &Effective) -> bool {
    let written = |e: &Effective| -> Vec<(String, Vec<Vec<String>>)> {
        let mut out: Vec<_> = e
            .settings
            .iter()
            .filter(|s| !s.is_default() && !s.values.is_empty() && !matches!(s.key.as_str(), "user" | "port"))
            .map(|s| (s.key.clone(), s.values.iter().map(|v| v.args.clone()).collect()))
            .collect();
        out.sort();
        out
    };
    let asked = |e: &Effective, key: &str| e.origin(key) == Some(&Origin::Request);
    ["user", "port"].iter().all(|k| (asked(a, k) && asked(b, k)) || a.value(k) == b.value(k))
        && written(a) == written(b)
}

/// More hops than anyone chains; a plan that needs more is refused.
const MAX_JUMPS: usize = 32;

/// Plan a connection for a resolved host. `jumps` holds the hosts it goes through (see [`jumps`]): the
/// client starts itself again for each, with the same file but without the `-o` options, so each gets its
/// own block and policy is written into the file as well.
pub fn plan(
    effective: &Effective,
    jumps: &[Effective],
    restrictions: &Restrictions,
    auth: Authorisation,
    caps: Option<&Capabilities>,
) -> Result<Plan, Refusal> {
    if !restrictions.system_client {
        return Err(Refusal::NotAllowed);
    }
    if let Some(last) = jumps.get(MAX_JUMPS) {
        return Err(Refusal::UnknownJump(last.host.clone()));
    }
    let mut hosts: Vec<Effective> = Vec::new();
    for e in std::iter::once(effective).chain(jumps) {
        if !plain_name(&e.host) {
            return Err(Refusal::BadHost);
        }
        match hosts.iter().find(|h| h.host == e.host) {
            Some(h) if same_block(h, e) => {}
            Some(_) => return Err(Refusal::AmbiguousJump(e.host.clone())),
            None => {
                let mut e = e.clone();
                e.apply_policy(restrictions);
                hosts.push(e);
            }
        }
    }
    for e in &hosts {
        if let Some(missing) = hops(e).into_iter().find(|n| hosts.iter().all(|h| h.host != n.host)) {
            return Err(Refusal::UnknownJump(missing.host));
        }
    }
    let commands_allowed = restrictions.local_commands == CommandRule::Ask && auth.run_local_commands;
    let mut unconfirmed: Vec<String> = Vec::new();
    for s in hosts.iter().flat_map(Effective::needing_confirmation) {
        if !unconfirmed.contains(&s.name) {
            unconfirmed.push(s.name.clone());
        }
    }
    if !unconfirmed.is_empty() && !auth.run_local_commands {
        return Err(Refusal::NeedsConfirmation(unconfirmed));
    }
    let needs_proxy = |e: &Effective| {
        e.get("proxycommand").is_some_and(|s| !s.values.is_empty() && !s.first().eq_ignore_ascii_case("none"))
    };
    if !commands_allowed && hosts.iter().any(needs_proxy) {
        return Err(Refusal::Blocked(vec!["ProxyCommand".into()]));
    }

    let mut options = forced(restrictions, commands_allowed);
    let mut config =
        String::from("# Written by Shellglow for one connection through the system OpenSSH client.\n");
    // Before any block, so these come first for every host.
    for (key, value) in &options {
        config.push_str(&format!("{key} {value}\n"));
    }
    let mut notes = Vec::new();
    for (at, e) in hosts.iter().enumerate() {
        config.push_str(&format!("\nHost {}\n", e.host));
        let lists = algorithms(e, restrictions, caps)?;
        for (key, value) in &lists {
            config.push_str(&format!("    {key} {value}\n"));
        }
        block(e, commands_allowed, &lists, &mut config, &mut notes);
        if at == 0 {
            options.extend(lists);
        }
        for u in &e.unevaluated {
            notes.push(format!("a Match block of {} was left out: {}", e.host, u.reason));
        }
    }
    Ok(Plan { destination: effective.host.clone(), config, options, notes })
}

/// A name `ssh` reads as a host and a `Host` line reads as that name alone.
fn plain_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && name.chars().all(|c| c.is_alphanumeric() || ['.', '-', '_', ':', '%', '+'].contains(&c))
}

/// The settings of one host, as lines of its block.
fn block(
    e: &Effective,
    commands_allowed: bool,
    lists: &[(String, String)],
    config: &mut String,
    notes: &mut Vec<String>,
) {
    for s in &e.settings {
        let values: Vec<_> = s.values.iter().filter(|v| !v.origin.is_default()).collect();
        if values.is_empty() || lists.iter().any(|(key, _)| key.eq_ignore_ascii_case(&s.key)) {
            continue;
        }
        if NEVER_PASSED.contains(&s.key.as_str()) {
            notes.push(format!("{} was left out: each session has a connection of its own", s.name));
            continue;
        }
        match s.support() {
            Support::Unknown => {
                notes.push(format!("{} was left out: OpenSSH may not know it", s.name));
                continue;
            }
            Support::Deprecated => continue,
            _ => {}
        }
        if s.is_executable() && !commands_allowed {
            notes.push(format!("{} was left out: it runs a program that was not confirmed", s.name));
            continue;
        }
        let whole = WHOLE_LINE.contains(&s.key.as_str());
        let mut lines: Vec<Vec<String>> = values
            .iter()
            .map(|v| if whole && !v.raw.is_empty() { vec![v.raw.clone()] } else { v.args.clone() })
            .collect();
        match s.restriction.as_ref().map(|r| &r.effect) {
            Some(Effect::Blocked) => {
                let why = s.restriction.as_ref().map_or("", |r| r.message.as_str());
                notes.push(format!("{} was left out: {why}", s.name));
                continue;
            }
            Some(Effect::Replaced(v)) => lines = vec![vec![v.clone()]],
            // Algorithm lists were written already, inside policy's; here nothing of the list was left.
            Some(Effect::Narrowed(_)) if s.key.ends_with("algorithms") => {
                let why = s.restriction.as_ref().map_or("", |r| r.message.as_str());
                notes.push(format!("{} was left out: {why}", s.name));
                continue;
            }
            Some(Effect::Narrowed(removed)) => {
                lines.retain(|l| l.first().is_none_or(|a| !removed.contains(a)));
            }
            None => {}
        }
        for args in lines {
            let words: Vec<String> = if whole {
                args.iter().map(|a| a.chars().filter(|c| !c.is_control() || *c == '\t').collect()).collect()
            } else {
                args.iter().map(|a| lexer::quote(a)).collect()
            };
            config.push_str(&format!("    {} {}\n", s.name, words.join(" ")));
        }
    }
}

/// The algorithm lists policy bounds, for one host: its own list where that is inside policy's, else
/// policy's. Never wider than either: OpenSSH applies `+`, `-` and `^` to its own defaults, which Shellglow
/// does not know, so older algorithms are only offered where the host names them.
fn algorithms(
    e: &Effective,
    r: &Restrictions,
    caps: Option<&Capabilities>,
) -> Result<Vec<(String, String)>, Refusal> {
    let mut out = Vec::new();
    for (name, allowed, supported) in [
        ("KexAlgorithms", &r.kex, caps.map(|c| &c.kex)),
        ("Ciphers", &r.ciphers, caps.map(|c| &c.ciphers)),
        ("MACs", &r.macs, caps.map(|c| &c.macs)),
        ("HostKeyAlgorithms", &r.host_key_algorithms, caps.map(|c| &c.keys)),
        ("CASignatureAlgorithms", &r.host_key_algorithms, caps.map(|c| &c.keys)),
    ] {
        let Some(allowed) = allowed else { continue };
        let theirs = e.value(name).unwrap_or_default();
        // About certificates: only a host's own list is bounded.
        if theirs.is_empty() && name == "CASignatureAlgorithms" {
            continue;
        }
        let (sign, names) = match theirs.chars().next() {
            Some(c @ ('+' | '-' | '^')) => (Some(c), theirs.get(1..).unwrap_or_default()),
            _ => (None, theirs),
        };
        let names: Vec<&str> = names.split(',').filter(|n| !n.is_empty()).collect();
        let named = |a: &String| names.iter().any(|n| pattern::wildcard(n, a));
        let mut list: Vec<&String> = match sign {
            None if names.is_empty() => allowed.iter().filter(|a| !is_legacy(a)).collect(),
            // The host's own order.
            None => {
                names.iter().flat_map(|n| allowed.iter().filter(move |a| pattern::wildcard(n, a))).collect()
            }
            Some('-') => allowed.iter().filter(|a| !is_legacy(a) && !named(a)).collect(),
            Some('^') => {
                let usual = allowed.iter().filter(|a| !is_legacy(a) || named(a));
                let (first, rest): (Vec<_>, Vec<_>) = usual.partition(|a| named(a));
                first.into_iter().chain(rest).collect()
            }
            Some(_) => allowed.iter().filter(|a| !is_legacy(a) || named(a)).collect(),
        };
        let mut seen = BTreeSet::new();
        list.retain(|n| seen.insert(*n));
        list.retain(|n| supported.is_none_or(|s| s.is_empty() || s.contains(n)));
        if list.is_empty() {
            // An empty list would mean the client's own.
            return Err(Refusal::Blocked(vec![name.to_string()]));
        }
        let list: Vec<&str> = list.into_iter().map(String::as_str).collect();
        out.push((name.to_string(), list.join(",")));
    }
    out.extend(own_keys(e, r, caps)?);
    Ok(out)
}

/// The host's list for a person's own keys, without older signatures where policy forbids them. A pattern
/// that lets one in is replaced by the other names it stands for, when the client told which it knows.
/// `None` when nothing has to change.
fn own_keys(
    e: &Effective,
    r: &Restrictions,
    caps: Option<&Capabilities>,
) -> Result<Option<(String, String)>, Refusal> {
    const NAME: &str = "PubkeyAcceptedAlgorithms";
    let theirs = e.value(NAME).unwrap_or_default();
    if !r.legacy_off || theirs.starts_with('-') {
        return Ok(None);
    }
    let names = theirs.trim_start_matches(['+', '^']);
    let sign = theirs.get(..theirs.len() - names.len()).unwrap_or_default();
    if !names.split(',').any(names_legacy_key) {
        return Ok(None);
    }
    let known = caps.map(|c| c.keys.as_slice()).unwrap_or_default();
    let mut list: Vec<&str> = Vec::new();
    for name in names.split(',').filter(|n| !n.is_empty()) {
        if names_legacy_key(name) {
            let others = known.iter().filter(|k| pattern::wildcard(name, k) && !names_legacy_key(k));
            list.extend(others.map(String::as_str));
        } else {
            list.push(name);
        }
    }
    match (list.is_empty(), sign) {
        (false, _) => Ok(Some((NAME.to_string(), format!("{sign}{}", list.join(","))))),
        // An empty list would mean the client's own; that is right only where the host added to it.
        (true, "") => Err(Refusal::Blocked(vec![NAME.to_string()])),
        (true, _) => Ok(None),
    }
}

/// What policy decides for every host of the connection.
fn forced(r: &Restrictions, commands_allowed: bool) -> Vec<(String, String)> {
    let mut options = Vec::new();
    let mut force = |key: &str, value: &str| options.push((key.to_string(), value.to_string()));
    let word = |on: bool| if on { "yes" } else { "no" };
    if let Some(mode) = &r.strict_host_keys {
        force(
            "StrictHostKeyChecking",
            match mode.as_str() {
                "strict" => "yes",
                "accept_new" => "accept-new",
                _ => "ask",
            },
        );
        // Two ways round the question.
        force("NoHostAuthenticationForLocalhost", "no");
        force("VerifyHostKeyDNS", "no");
    }
    for (key, on) in [
        ("ForwardAgent", r.agent_forwarding),
        ("ForwardX11", r.x11_forwarding),
        ("Compression", r.compression),
    ] {
        if let Some(on) = on {
            force(key, word(on));
        }
    }
    if r.x11_untrusted {
        force("ForwardX11Trusted", "no");
    }
    if r.forwarding == Some(false) {
        force("ClearAllForwardings", "yes");
        force("Tunnel", "no");
    }
    if r.non_loopback_bind == Some(false) {
        force("GatewayPorts", "no");
    }
    if r.forwarding == Some(false) || r.non_loopback_bind == Some(false) {
        // The `~C` command line can add forwards while connected.
        force("EscapeChar", "none");
    }
    if r.agent_off {
        force("IdentityAgent", "none");
    }
    if let Some(secs) = r.keepalive_secs {
        force("ServerAliveInterval", &secs.to_string());
    }
    if !commands_allowed {
        force("PermitLocalCommand", "no");
        force("KnownHostsCommand", "none");
    }
    options
}

impl Plan {
    /// The arguments, given the file the configuration was written to.
    pub fn args(&self, config_file: &Path) -> Vec<OsString> {
        let mut out: Vec<OsString> = vec!["-F".into(), config_file.as_os_str().to_os_string()];
        for (key, value) in &self.options {
            out.push("-o".into());
            out.push(format!("{key}={value}").into());
        }
        out.push("--".into());
        out.push(self.destination.clone().into());
        out
    }

    /// Write the configuration to a new file in `folder`, removed when the returned guard is dropped. Give a
    /// folder only this user can read, such as Shellglow's own: on Windows the file takes its rights from the
    /// folder, and on Unix it is made readable by this user alone.
    /// Keep the guard until the session ends: jump hosts read the file later.
    pub fn write_config(&self, folder: &Path) -> std::io::Result<ConfigFile> {
        use std::io::Write;
        let mut name = [0u8; 12];
        getrandom::fill(&mut name).map_err(|e| std::io::Error::other(e.to_string()))?;
        let name: String = name.iter().map(|b| format!("{b:02x}")).collect();
        let path = folder.join(format!("shellglow-ssh-{name}.conf"));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&path)?;
        // From here on it is removed, also when writing it fails.
        let guard = ConfigFile(path);
        file.write_all(self.config.as_bytes())?;
        Ok(guard)
    }
}

/// A configuration file written for one connection; removed when dropped.
#[derive(Debug)]
pub struct ConfigFile(PathBuf);

impl ConfigFile {
    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for ConfigFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
