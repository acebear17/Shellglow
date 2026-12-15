// SPDX-License-Identifier: GPL-3.0-only
//! OpenSSH client configuration, read into hosts and written back. Reading goes through
//! [`crate::openssh`], so an import resolves every host exactly as the inspector and the live inventory do.
//! What the host model has no field for is kept with the host and written back on export; what runs a
//! program is kept as inactive text.

use super::common::{
    Builder, bracket, check_host, check_user, clean, parse_forward, parse_hops, parse_port, pasted, set_port,
    to_proxy_command, tokens,
};
use super::{ALIASES, HIDDEN, Imported, is_hidden};
use crate::export::Bundle;
use crate::model::{ForwardKind, Host, Id, Options, Protocol, Proxy, new_id};
use crate::openssh::source::{FROM_FILE, FROM_LINE, FROM_NAME, FROM_ROOT};
use crate::openssh::{
    Code, Config, Context, Declared, Effective, Mode, Origin, Request, Setting, Support, directives, lexer,
    resolve,
};
use std::collections::{BTreeMap, BTreeSet};

/// `Host::extra` key: directives the host model has no field for, one per line, written back on export.
pub const PRESERVED: &str = "ssh_config.preserved";
/// `Host::extra` key: directives that run a local program, one per line. Never used; written back on export
/// as comments.
pub const INACTIVE: &str = "ssh_config.inactive";
/// `Host::extra` key: the comment lines above the host's `Host` line.
pub const COMMENTS: &str = "ssh_config.comments";
/// How the key and certificate paths Shellglow filled in were written: first what the tokens stood for, then
/// one a line, the path, a tab and the text.
const WRITTEN: &str = "ssh_config.written";

/// Directives the host model holds itself (the first `IdentityFile` and `CertificateFile`, and forwards on
/// TCP ports, too).
const MAPPED: [&str; 12] = [
    "hostname",
    "port",
    "user",
    "proxyjump",
    "proxycommand",
    "forwardagent",
    "forwardx11",
    "forwardx11trusted",
    "compression",
    "serveraliveinterval",
    "setenv",
    "remotecommand",
];

/// How many names times settings an import resolves: each name is looked up in every block.
const MOST_WORK: usize = 20_000_000;

/// Read an SSH config given as text. `Include` lines are reported, not followed. `# shellglow:ignore` inside a
/// block, at the end of its `Host` line or right above it keeps that block out.
pub fn import_ssh_config(text: &str) -> Imported {
    import_config(&Config::parse_text(text, "config"), &Context::detached(), false)
}

/// Read a configuration loaded from files (with what it includes), resolved with what is known of this
/// computer. Each host records the file and line it came from.
pub fn import_ssh_config_from(config: &Config, cx: &Context) -> Imported {
    import_config(config, cx, true)
}

fn import_config(config: &Config, cx: &Context, provenance: bool) -> Imported {
    let mut b = Builder::default();
    for d in &config.diagnostics {
        // Unknown settings are named together at the end, and a bad port with its host.
        let later = match d.code {
            Code::UnknownDirective | Code::DeprecatedDirective => true,
            Code::BadValue => d.message.starts_with("Port "),
            _ => false,
        };
        if later {
            continue;
        }
        let message = match (d.code, d.line) {
            (Code::IncludeNotFollowed, _) | (_, None) => d.message.clone(),
            (_, Some(line)) if provenance => {
                let file = d.file.as_deref().map(|f| f.display().to_string()).unwrap_or_default();
                format!("{file} line {line}: {}", d.message)
            }
            (_, Some(line)) => format!("Line {line}: {}", d.message),
        };
        b.warn(message);
    }
    let names: Vec<Declared> = config.declarations().into_iter().filter(|d| !d.ignored).collect();
    let most = (MOST_WORK / config.items.len().max(1)).max(1);
    if names.len() > most {
        b.warn(format!("Only the first {most} hosts were read."));
    }
    let mut kept: BTreeSet<String> = BTreeSet::new();
    let mut unknown: BTreeSet<String> = BTreeSet::new();
    let mut matches: BTreeMap<usize, String> = BTreeMap::new();
    // Names of one line that lead to the same place become one host with other names.
    let mut line: Vec<(usize, Vec<String>, usize)> = Vec::new();
    let mut done: BTreeSet<&str> = BTreeSet::new();
    for declared in names.iter().take(most) {
        let name = declared.name.as_str();
        if done.contains(name) {
            continue;
        }
        let e = resolve(config, &Request::host(name), cx, Mode::Import);
        // Declared where it does not apply, in a conditional include: a later block may still declare it.
        if !e.active.contains(&declared.block) {
            continue;
        }
        done.insert(name);
        for d in e.diagnostics.iter().filter(|d| d.code == Code::TooManyEntries) {
            b.warn(format!("{name}: {}.", d.message));
        }
        for u in &e.unevaluated {
            matches.entry(u.block.id).or_insert_with(|| {
                format!("\"Match {}\" was left out, with its settings: {}.", clean(&u.block.header), u.reason)
            });
        }
        let mut settings = as_written(&e);
        settings.extend(files(&e, "identityfile"));
        settings.extend(files(&e, "certificatefile"));
        let twin = line
            .iter()
            .find(|(block, s, _)| *block == declared.block && *s == settings && points_elsewhere(&e));
        if let Some((_, _, index)) = twin
            && let Some(host) = b.out.hosts.get_mut(*index)
        {
            let aliases = host.extra.entry(ALIASES.to_string()).or_default();
            if !aliases.is_empty() {
                aliases.push(' ');
            }
            aliases.push_str(name);
            continue;
        }
        let Some(mut host) = make_host(&mut b, &e, name) else { continue };
        keep(&mut b, &e, &mut host, &mut kept, &mut unknown);
        if let Some(block) = config.blocks.get(declared.block)
            && !block.comments.is_empty()
            && !block.comments.iter().any(|c| pasted(c))
        {
            host.extra.insert(COMMENTS.to_string(), block.comments.join("\n"));
        }
        if provenance {
            let file =
                config.path(declared.at.file).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
            let root = config.path(0).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
            host.extra.insert(FROM_FILE.to_string(), file);
            host.extra.insert(FROM_ROOT.to_string(), root);
            host.extra.insert(FROM_LINE.to_string(), declared.at.line.to_string());
            host.extra.insert(FROM_NAME.to_string(), name.to_string());
        }
        connect(&mut b, config, cx, &e, &host);
        let at = b.out.hosts.len();
        if b.host(host) {
            line.push((declared.block, settings, at));
        }
    }
    for warning in matches.into_values() {
        b.warn(warning);
    }
    if !kept.is_empty() {
        let list: Vec<String> = kept.into_iter().collect();
        b.warn(format!(
            "These settings are kept with the hosts and written back on export, but Shellglow does not use them itself: {}.",
            list.join(", ")
        ));
    }
    if !unknown.is_empty() {
        let list: Vec<String> = unknown.into_iter().collect();
        b.warn(format!(
            "These are not settings Shellglow knows; they are kept as they are: {}.",
            list.join(", ")
        ));
    }
    b.finish()
}

/// Every value the files gave, as written: names of one line whose values are the same are one host, even
/// where a token would expand differently for each.
fn as_written(e: &Effective) -> Vec<String> {
    let mut out = Vec::new();
    for s in &e.settings {
        for v in s.values.iter().filter(|v| matches!(v.origin, Origin::Config(_))) {
            out.push(format!("{} {}", s.key, v.args.join(" ")));
        }
    }
    out
}

/// True when the address does not depend on the name.
fn points_elsewhere(e: &Effective) -> bool {
    e.get("hostname")
        .and_then(|s| s.values.first())
        .is_some_and(|v| !v.origin.is_default() && !v.args.first().is_some_and(|h| h.contains('%')))
}

/// The setting, when the files set it.
fn written<'a>(e: &'a Effective, key: &str) -> Option<&'a Setting> {
    e.get(key).filter(|s| s.values.iter().any(|v| matches!(v.origin, Origin::Config(_))))
}

/// The first word of a setting, as written.
fn word<'a>(e: &'a Effective, key: &str) -> Option<&'a str> {
    written(e, key)?.values.first()?.args.first().map(String::as_str)
}

/// A setting's whole value as written.
fn raw<'a>(e: &'a Effective, key: &str) -> Option<&'a str> {
    written(e, key)?.values.first().map(|v| v.raw.as_str())
}

fn yes(e: &Effective, key: &str) -> Option<bool> {
    // `ForwardAgent` may also name a socket, which still means yes.
    word(e, key).map(|w| !matches!(w.to_lowercase().as_str(), "no" | "false"))
}

/// How a filled-in path was written, for the export; nothing when the two are the same.
fn written_as(e: &Effective, key: &str, path: &str) -> Option<String> {
    let v = written(e, key)?.values.iter().find(|v| v.expanded.first().is_some_and(|x| x == path))?;
    let text = v.args.first()?;
    // `%j` and `%C` depend on the jump hosts, which can change on their own.
    let plain =
        |t: &str| !t.contains(char::is_control) && !pasted(t) && !t.contains("%j") && !t.contains("%C");
    (text != path && plain(text) && plain(path)).then(|| format!("{path}\t{text}"))
}

/// What the tokens in a path can stand for. Once any of it changes, the text would name another file.
fn token_values(host: &Host, o: &Options) -> String {
    let user = o.username.as_deref().unwrap_or_default();
    format!("{} {} {user} {:?}", clean(&host.label), clean(&host.address), o.port)
}

/// The text a path was read from, while it still means that path for this host, exported as `name`.
fn as_first_written<'a>(host: &'a Host, o: &Options, name: &str, path: &'a str) -> &'a str {
    let mut kept = host.extra.get(WRITTEN).map(String::as_str).unwrap_or_default().lines();
    if name != host.label || kept.next() != Some(token_values(host, o).as_str()) {
        return path;
    }
    kept.filter_map(|l| l.split_once('\t')).find(|(p, _)| *p == path).map_or(path, |(_, text)| text)
}

/// The file every line of `IdentityFile` or `CertificateFile` names, `none` left out. `~/` stays, since it is
/// understood when the key is read; what is not (`%` tokens, `${NAME}`, `~user`) is filled in where it can be.
fn files(e: &Effective, key: &str) -> Vec<String> {
    let Some(s) = written(e, key) else { return Vec::new() };
    s.values
        .iter()
        .filter_map(|v| {
            let written = v.args.first()?;
            let home = written.starts_with('~') && !written.starts_with("~/");
            let filled = home || written.contains('%') || written.contains("${");
            if filled { v.expanded.first() } else { Some(written) }
        })
        .filter(|p| !p.eq_ignore_ascii_case("none"))
        .cloned()
        .collect()
}

/// Everything except the hops and forwards.
fn make_host(b: &mut Builder, e: &Effective, name: &str) -> Option<Host> {
    let address = if written(e, "hostname").is_some() { e.hostname().to_string() } else { name.to_string() };
    if let Err(why) = check_host(&address) {
        b.warn(format!("{name} was left out: {why}."));
        return None;
    }
    let mut host = Host { id: new_id(), label: name.to_string(), address, ..Host::default() };
    match word(e, "port").map(parse_port) {
        Some(Ok(port)) => set_port(&mut host, Some(port)),
        Some(Err(why)) => b.warn(format!("{name}: {why}.")),
        None => {}
    }
    let (keys, certificates) = (files(e, "identityfile"), files(e, "certificatefile"));
    if certificates.len() > 1 {
        b.warn(format!("{name} · {}", crate::words::say("Only the first CertificateFile is used.")));
    }
    for file in keys.iter().skip(1).filter(|p| p.contains(['%', '$']) || super::is_elsewhere(p)) {
        b.warn(format!(
            "{name} · IdentityFile {file} · {}",
            crate::words::say("Choose a local file without tokens.")
        ));
    }
    host.options.key =
        b.key(name, keys.first().map(String::as_str), certificates.first().map(String::as_str));
    let texts: Vec<String> = [("identityfile", &keys), ("certificatefile", &certificates)]
        .into_iter()
        .filter_map(|(key, paths)| written_as(e, key, paths.first()?))
        .collect();
    host.options.username = word(e, "user").filter(|u| check_user(u).is_ok()).map(str::to_string);
    if host.options.key.is_some() && !texts.is_empty() {
        let text = format!("{}\n{}", token_values(&host, &host.options), texts.join("\n"));
        host.extra.insert(WRITTEN.to_string(), text);
    }
    host.options.agent_forwarding = yes(e, "forwardagent");
    host.options.x11_forwarding = yes(e, "forwardx11");
    // OpenSSH's untrusted default is not Shellglow's: only what the file says counts, either way.
    host.options.x11_untrusted = yes(e, "forwardx11trusted").map(|trusted| !trusted);
    host.options.compression = yes(e, "compression");
    host.options.keepalive_secs = word(e, "serveraliveinterval")
        .and_then(|s| if s == "none" { Some(0) } else { directives::seconds(s) });
    let no_agent = word(e, "identityagent").is_some_and(|a| a.eq_ignore_ascii_case("none"))
        || (yes(e, "identitiesonly") == Some(true) && !keys.is_empty());
    if no_agent {
        host.options.agent_auth = Some(false);
    }
    host.options.command =
        raw(e, "remotecommand").filter(|c| !c.eq_ignore_ascii_case("none")).map(str::to_string);
    host.options.proxy = raw(e, "proxycommand")
        .filter(|c| !c.eq_ignore_ascii_case("none") && old_style_jump(c).is_none())
        .map(|c| Proxy::Command { command: to_proxy_command(c) });
    let mut env = BTreeMap::new();
    let pairs = written(e, "setenv").and_then(|s| s.values.first()).map(|v| v.args.as_slice());
    for pair in pairs.unwrap_or_default() {
        match pair.split_once('=') {
            Some(("TERM", value)) => host.options.term = Some(value.to_string()),
            Some((k, value)) => {
                env.entry(k.to_string()).or_insert_with(|| value.to_string());
            }
            None => {}
        }
    }
    host.options.env = Some(env).filter(|e| !e.is_empty());
    Some(host)
}

/// Take a person's own files out of what was kept from an SSH config, before it is shared: where it was read
/// from, the keys it names and the programs it runs. With `paths`, also comments, the name it had there and
/// any setting that names a file, since each often holds the person's name.
pub fn strip_kept(extra: &mut BTreeMap<String, String>, paths: bool) {
    for key in [FROM_FILE, FROM_ROOT, FROM_LINE, INACTIVE, WRITTEN] {
        extra.remove(key);
    }
    if paths {
        extra.remove(COMMENTS);
        extra.remove(FROM_NAME);
    }
    let Some(kept) = extra.remove(PRESERVED) else { return };
    let shared = |line: &&str| {
        let Some(line) = lexer::split(line).ok().flatten() else { return false };
        let names_key = matches!(
            directives::key_of(&line.key).as_str(),
            "identityfile" | "certificatefile" | "identityagent" | "pkcs11provider" | "securitykeyprovider"
        );
        !names_key && !(paths && line.args.iter().any(|a| a.contains(['/', '\\', '~'])))
    };
    let kept: Vec<&str> = kept.lines().filter(shared).collect();
    if !kept.is_empty() {
        extra.insert(PRESERVED.to_string(), kept.join("\n"));
    }
}

const FORWARDS: [&str; 3] = ["localforward", "remoteforward", "dynamicforward"];

/// Keep what the host model has no field for: as text to write back, or, for what runs a program, as
/// inactive text.
fn keep(
    b: &mut Builder,
    e: &Effective,
    host: &mut Host,
    kept: &mut BTreeSet<String>,
    unknown: &mut BTreeSet<String>,
) {
    let (mut preserved, mut inactive) = (Vec::new(), Vec::new());
    for s in &e.settings {
        if MAPPED.contains(&s.key.as_str()) || s.support() == Support::Deprecated {
            continue;
        }
        let values: Vec<_> = s.values.iter().filter(|v| matches!(v.origin, Origin::Config(_))).collect();
        // The first key and certificate are the host's own; forwards on ports are forwards.
        let skip = usize::from(matches!(s.key.as_str(), "identityfile" | "certificatefile"));
        let is_forward = FORWARDS.contains(&s.key.as_str());
        let mut any = false;
        for v in values.iter().skip(skip) {
            if is_forward && forward(s, v).is_ok() {
                continue;
            }
            // Checked for every setting: whatever its name, a key must not be kept as text.
            if v.args.iter().any(|a| pasted(a)) || pasted(&v.raw) {
                b.warn(format!("{}: a private key was in the file itself and was left out.", host.label));
                continue;
            }
            any = true;
            let args: Vec<String> = v.args.iter().map(|a| lexer::quote(a)).collect();
            let text = format!("{} {}", s.name, args.join(" "));
            if s.is_executable() {
                inactive.push(text);
            } else {
                preserved.push(text);
            }
        }
        if !any {
            continue;
        }
        if s.is_executable() {
            b.warn(format!(
                "{}: {} runs a program on this computer; it is kept as inactive text and never run.",
                host.label, s.name
            ));
            continue;
        }
        let ours = is_forward || matches!(s.key.as_str(), "identityfile" | "certificatefile");
        match s.support() {
            Support::Unknown => {
                unknown.insert(clean(&s.key));
            }
            Support::Native => {}
            _ if ours => {}
            _ => {
                kept.insert(s.key.clone());
            }
        }
    }
    if !preserved.is_empty() {
        host.extra.insert(PRESERVED.to_string(), preserved.join("\n"));
    }
    if !inactive.is_empty() {
        host.extra.insert(INACTIVE.to_string(), inactive.join("\n"));
    }
}

fn forward(s: &Setting, v: &crate::openssh::Value) -> Result<crate::model::Forward, String> {
    let kind = match s.key.as_str() {
        "localforward" => ForwardKind::Local,
        "remoteforward" => ForwardKind::Remote,
        _ => ForwardKind::Dynamic,
    };
    parse_forward(kind, &v.args.join(":"))
}

/// Hops and forwards.
fn connect(b: &mut Builder, config: &Config, cx: &Context, e: &Effective, host: &Host) {
    let name = &host.label;
    for key in FORWARDS {
        let Some(s) = written(e, key) else { continue };
        for v in &s.values {
            match forward(s, v) {
                Ok(mut f) => {
                    f.host.clone_from(&host.id);
                    b.out.forwards.push(f);
                }
                Err(why) => b.warn(format!("{name}: a port forward was kept but is not used: {why}.")),
            }
        }
    }
    let Some(list) = jump_list(e) else { return };
    match parse_hops(&list) {
        Ok(hops) => {
            // Each hop is looked up in every block; no real list is this long.
            let hops = hops.into_iter().take(16).map(|hop| hop_host(b, config, cx, hop)).collect();
            b.via_hosts(&host.id, hops);
        }
        Err(why) => b.warn(format!("{name}: its jump host was left out: {why}.")),
    }
}

/// `ProxyJump`, or the older `ProxyCommand ssh -W %h:%p jump` that means the same.
fn jump_list(e: &Effective) -> Option<String> {
    if let Some(list) = word(e, "proxyjump") {
        return Some(list.to_string()).filter(|l| !l.eq_ignore_ascii_case("none"));
    }
    old_style_jump(raw(e, "proxycommand")?)
}

fn old_style_jump(command: &str) -> Option<String> {
    let list = tokens(command).ok()?;
    let rest: Vec<&str> = list.iter().map(String::as_str).filter(|w| *w != "-q").collect();
    match rest.as_slice() {
        ["ssh", "-W", "%h:%p" | "[%h]:%p", jump] | ["ssh", jump, "-W", "%h:%p" | "[%h]:%p"]
            if !jump.starts_with('-') =>
        {
            Some((*jump).to_string())
        }
        _ => None,
    }
}

/// A hop gets the settings its name has in the file, under what the hop itself says.
fn hop_host(b: &mut Builder, config: &Config, cx: &Context, hop: Host) -> Host {
    // With the user and port the hop itself names, which `Match user` there compares.
    let request =
        Request { user: hop.options.username.clone(), port: hop.options.port, ..Request::host(&hop.address) };
    let e = resolve(config, &request, cx, Mode::Import);
    let Some(mut host) = make_host(b, &e, &hop.address) else { return hop };
    host.id = hop.id;
    host.options.port = hop.options.port.or(host.options.port);
    host.options.username = hop.options.username.or(host.options.username);
    host.extra.insert(HIDDEN.to_string(), "true".to_string());
    host
}

/// What an export could not write as it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportNote {
    /// The host's label.
    pub host: String,
    pub kind: ExportNoteKind,
    pub detail: String,
}

/// How an export differs from what Shellglow holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportNoteKind {
    /// Not written at all.
    Omitted,
    /// Written, but not all of it, or in a form that means less.
    Lossy,
    /// Written under another name.
    Renamed,
    /// Written as a comment: it runs a program and was kept inactive.
    Inactive,
}

/// An SSH config and what it could not hold.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Exported {
    pub text: String,
    pub notes: Vec<ExportNote>,
}

/// Write SSH, SFTP and Mosh hosts as an SSH config.
pub fn export_ssh_config(bundle: &Bundle) -> String {
    export_ssh_config_with_notes(bundle).text
}

/// Write SSH, SFTP and Mosh hosts as an SSH config, saying what could not be written as it is. The result
/// is only text: nothing is ever written to a person's own configuration.
pub fn export_ssh_config_with_notes(bundle: &Bundle) -> Exported {
    let exported = |h: &&Host| matches!(h.protocol, Protocol::Ssh | Protocol::Sftp | Protocol::Mosh);
    let mut notes = Vec::new();
    let mut note =
        |host: &Host, kind, detail: String| notes.push(ExportNote { host: host.label.clone(), kind, detail });
    let mut names: BTreeMap<Id, String> = BTreeMap::new();
    let mut taken: BTreeSet<String> = BTreeSet::new();
    for host in &bundle.hosts {
        if !exported(&host) {
            note(
                host,
                ExportNoteKind::Omitted,
                format!("{} hosts have no place in an SSH config", host.protocol.id()),
            );
            continue;
        }
        let shown = if is_hidden(host) { &host.address } else { &host.label };
        let wanted = plain_name(shown);
        let mut name = wanted.clone();
        let mut n = 2;
        while !taken.insert(name.to_lowercase()) {
            name = format!("{wanted}-{n}");
            n += 1;
        }
        if name != *shown {
            note(host, ExportNoteKind::Renamed, format!("written as {name}"));
        }
        names.insert(host.id.clone(), name);
    }
    let mut out = String::from("# Written by Shellglow\n");
    for host in bundle.hosts.iter().filter(exported) {
        let mut aliases = vec![names.get(&host.id).cloned().unwrap_or_default()];
        let others = host.extra.get(ALIASES).map(String::as_str).unwrap_or_default();
        aliases.extend(others.split_whitespace().map(plain_name).filter(|a| taken.insert(a.to_lowercase())));
        write_host(&mut out, bundle, host, &aliases.join(" "), &names, &mut note);
    }
    Exported { text: out, notes }
}

fn write_host(
    out: &mut String,
    bundle: &Bundle,
    host: &Host,
    aliases: &str,
    names: &BTreeMap<Id, String>,
    note: &mut impl FnMut(&Host, ExportNoteKind, String),
) {
    let o = bundle.effective_options(host);
    let name = aliases.split(' ').next().unwrap_or_default();
    out.push('\n');
    for comment in host.extra.get(COMMENTS).map(String::as_str).unwrap_or_default().lines() {
        out.push_str(&format!("# {}\n", clean(comment)));
    }
    out.push_str(&format!("Host {aliases}\n"));
    // Cleaned, so a value can never add a setting of its own.
    let mut body = String::new();
    let mut line = |key: &str, value: &str| {
        let value = clean(value);
        if !value.is_empty() {
            body.push_str(&format!("    {key} {value}\n"));
        }
    };
    line("HostName", &quoted(&host.address.replace('%', "%%")));
    line("Port", &o.port.map(|p| p.to_string()).unwrap_or_default());
    line("User", &quoted(o.username.as_deref().unwrap_or_default()));
    if o.password.is_some() {
        note(host, ExportNoteKind::Omitted, "its saved password is never written".into());
    }
    if let Some(key) = bundle.keys.iter().find(|k| Some(&k.id) == o.key.as_ref()) {
        match key.path.as_deref() {
            Some(path) => line("IdentityFile", &quoted(as_first_written(host, &o, name, path))),
            None => note(
                host,
                ExportNoteKind::Omitted,
                format!("its key {} is kept in Shellglow, not in a file", key.label),
            ),
        }
        // A certificate kept as text, not as a file, cannot be named here.
        let certificate = key.certificate.as_deref().unwrap_or_default();
        if certificate.contains("-cert-v01@") {
            note(host, ExportNoteKind::Omitted, "its certificate is kept as text, not as a file".into());
        } else {
            line("CertificateFile", &quoted(as_first_written(host, &o, name, certificate)));
        }
    }
    let jump: Vec<String> = o.jump.iter().flatten().filter_map(|id| names.get(id).cloned()).collect();
    line("ProxyJump", &jump.join(","));
    match &o.proxy {
        Some(Proxy::Command { command }) if jump.is_empty() => {
            let words = [("%host", "%h"), ("%port", "%p"), ("%user", "%r")];
            let command = words.iter().fold(command.clone(), |c, (ours, theirs)| c.replace(ours, theirs));
            line("ProxyCommand", &command);
        }
        Some(Proxy::Socks5 { host: h, port, .. }) => {
            line("# SOCKS proxy to set up by hand:", &format!("{h}:{port}"));
            note(host, ExportNoteKind::Lossy, "its SOCKS proxy is written as a comment".into());
        }
        Some(Proxy::Http { host: h, port, .. }) => {
            line("# HTTP proxy to set up by hand:", &format!("{h}:{port}"));
            note(host, ExportNoteKind::Lossy, "its HTTP proxy is written as a comment".into());
        }
        _ => {}
    }
    for (key, value) in [
        ("ForwardAgent", o.agent_forwarding),
        ("ForwardX11", o.x11_forwarding),
        ("Compression", o.compression),
    ] {
        line(key, value.map_or("", |v| if v { "yes" } else { "no" }));
    }
    if let Some(untrusted) = o.x11_untrusted {
        line("ForwardX11Trusted", if untrusted { "no" } else { "yes" });
    }
    line("ServerAliveInterval", &o.keepalive_secs.map(|s| s.to_string()).unwrap_or_default());
    let term = o.term.map(|t| ("TERM".to_string(), t));
    let pairs: Vec<String> = term
        .into_iter()
        .chain(o.env.unwrap_or_default())
        .map(|(k, v)| format!("\"{}={}\"", clean(&k).replace('"', ""), clean(&v).replace('"', "")))
        .collect();
    line("SetEnv", &pairs.join(" "));
    for f in bundle.forwards.iter().filter(|f| f.host == host.id) {
        let bind = format!("{}:{}", bracket(&f.bind_address), f.bind_port);
        let target = format!("{}:{}", bracket(&f.target_host), f.target_port);
        match f.kind {
            ForwardKind::Local => line("LocalForward", &format!("{bind} {target}")),
            ForwardKind::Remote => line("RemoteForward", &format!("{bind} {target}")),
            ForwardKind::Dynamic => line("DynamicForward", &bind),
        }
    }
    line("RemoteCommand", o.command.as_deref().unwrap_or_default());
    out.push_str(&body);
    for text in host.extra.get(PRESERVED).map(String::as_str).unwrap_or_default().lines() {
        match safe_line(text) {
            Ok(text) => out.push_str(&format!("    {text}\n")),
            Err(why) => note(host, ExportNoteKind::Omitted, format!("{}: {why}", clean(text))),
        }
    }
    for text in host.extra.get(INACTIVE).map(String::as_str).unwrap_or_default().lines() {
        let text = clean(text);
        if text.is_empty() {
            continue;
        }
        out.push_str(&format!("    # Inactive, kept by Shellglow and never run: {text}\n"));
        note(host, ExportNoteKind::Inactive, format!("{text} is written as a comment"));
    }
}

/// A kept line, read again and written in a form that is exactly one setting. Lines that open a block,
/// include a file or run a program are refused: a host from someone else's file can never bring those in.
fn safe_line(text: &str) -> Result<String, &'static str> {
    let line = lexer::split(text).ok().flatten().ok_or("it is not a setting")?;
    if matches!(line.key.as_str(), "host" | "match" | "include") {
        return Err("it would open a block or include a file");
    }
    let name = match directives::lookup(&line.key) {
        Some(d) if d.executable => return Err("it runs a program"),
        Some(d) => d.name.to_string(),
        None => line.name.clone(),
    };
    if name.is_empty() || name.contains(|c: char| !c.is_ascii_alphanumeric()) {
        return Err("its name is not one OpenSSH reads");
    }
    let args: Vec<String> = line.args.iter().map(|a| lexer::quote(a)).collect();
    Ok(format!("{name} {}", args.join(" ")))
}

/// A name that means only itself in a config: no spaces, patterns or quotes.
fn plain_name(label: &str) -> String {
    let swap = |c: char| c.is_whitespace() || c.is_control() || "*?!\"'#,@:%".contains(c);
    let name: String = label.trim().chars().map(|c| if swap(c) { '-' } else { c }).collect();
    match name.trim_matches('-') {
        "" => "host".to_string(),
        name => name.to_string(),
    }
}

fn quoted(value: &str) -> String {
    let value = clean(value).replace('"', "");
    if value.contains([' ', '#']) { format!("\"{value}\"") } else { value }
}
