// SPDX-License-Identifier: GPL-3.0-only
//! OpenSSH client configuration, read and written.

use super::common::{
    Builder, bracket, check_host, check_user, clean, parse_forward, parse_hops, parse_port, set_port,
    to_proxy_command, tokens,
};
use super::{ALIASES, HIDDEN, Imported, is_hidden};
use crate::export::Bundle;
use crate::model::{ForwardKind, Host, Id, Protocol, Proxy, new_id};
use std::collections::{BTreeMap, BTreeSet};

const IGNORE: &str = "shellglow:ignore";
const KNOWN: [&str; 17] = [
    "hostname",
    "port",
    "user",
    "identityfile",
    "certificatefile",
    "proxyjump",
    "proxycommand",
    "forwardagent",
    "forwardx11",
    "forwardx11trusted",
    "compression",
    "serveraliveinterval",
    "setenv",
    "localforward",
    "remoteforward",
    "dynamicforward",
    "remotecommand",
];
/// Settings that add up instead of the first one winning.
const LISTS: [&str; 6] =
    ["identityfile", "certificatefile", "setenv", "localforward", "remoteforward", "dynamicforward"];

struct Block {
    patterns: Vec<String>,
    /// A `Host` block, whose plain names become hosts. (`Match` blocks only add settings.)
    names_hosts: bool,
    ignored: bool,
    settings: Vec<(String, String)>,
}

/// The most blocks, and the most names, one file may have.
const MOST_BLOCKS: usize = 3000;

/// The settings that apply to one name: for lists all of them, else the first.
type Resolved = BTreeMap<String, Vec<String>>;

/// Read an SSH config. `# shellglow:ignore` inside a block, at the end of its `Host` line or right above
/// it keeps that block out.
pub fn import_ssh_config(text: &str) -> Imported {
    let mut b = Builder::default();
    let mut blocks = parse(&mut b, text);
    // Every name is looked up in every block.
    if blocks.len() > MOST_BLOCKS {
        b.warn(format!("Only the first {MOST_BLOCKS} parts were read."));
        blocks.truncate(MOST_BLOCKS);
    }
    let mut names = 0;
    let mut made: BTreeSet<String> = BTreeSet::new();
    for block in blocks.iter().filter(|block| block.names_hosts && !block.ignored) {
        // Names of one line that lead to the same place become one host with other names.
        let mut line: Vec<(Resolved, usize)> = Vec::new();
        for name in block.patterns.iter().filter(|p| !p.contains(['*', '?', '!'])) {
            names += 1;
            if names > MOST_BLOCKS || !made.insert(name.to_lowercase()) {
                continue;
            }
            let settings = resolve(&blocks, name);
            let twin = line.iter().find(|(s, _)| *s == settings && points_elsewhere(&settings));
            if let Some((_, index)) = twin
                && let Some(host) = b.out.hosts.get_mut(*index)
            {
                let aliases = host.extra.entry(ALIASES.to_string()).or_default();
                if !aliases.is_empty() {
                    aliases.push(' ');
                }
                aliases.push_str(name);
                continue;
            }
            if let Some(host) = make_host(&mut b, &settings, name) {
                connect(&mut b, &blocks, &settings, &host);
                let at = b.out.hosts.len();
                if b.host(host) {
                    line.push((settings, at));
                }
            }
        }
    }
    b.finish()
}

/// True when the address does not depend on the name.
fn points_elsewhere(settings: &Resolved) -> bool {
    first(settings, "hostname").is_some_and(|h| !h.contains('%'))
}

fn first<'a>(settings: &'a Resolved, key: &str) -> Option<&'a str> {
    settings.get(key).and_then(|v| v.first()).map(String::as_str)
}

fn parse(b: &mut Builder, text: &str) -> Vec<Block> {
    let new = |patterns, names_hosts, ignored| Block { patterns, names_hosts, ignored, settings: Vec::new() };
    let mut blocks = Vec::new();
    // What comes before the first block applies to everything.
    let mut current = new(vec!["*".to_string()], false, false);
    let mut unsupported: BTreeSet<String> = BTreeSet::new();
    let mut ignore_next = false;
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    // For each line, the first line after it that isn't a comment: worked out once, from the end.
    let mut after: Vec<Option<&str>> = vec![None; lines.len()];
    let mut next = None;
    for (slot, line) in after.iter_mut().zip(&lines).rev() {
        *slot = next;
        if !line.starts_with('#') {
            next = Some(*line);
        }
    }
    for (number, line) in lines.iter().enumerate() {
        if let Some(comment) = line.strip_prefix('#') {
            if comment.contains(IGNORE) {
                let after = after.get(number).copied().flatten();
                if after.is_some_and(|l| matches!(split_line(l).0.as_str(), "host" | "match")) {
                    ignore_next = true;
                } else {
                    current.ignored = true;
                }
            }
            continue;
        }
        let (key, value) = split_line(line);
        match key.as_str() {
            "" => {}
            "host" => {
                let ignored = std::mem::take(&mut ignore_next) || value.contains(IGNORE);
                blocks.push(std::mem::replace(&mut current, new(words(&value), true, ignored)));
            }
            "match" => {
                let ignored = std::mem::take(&mut ignore_next) || value.contains(IGNORE);
                let patterns = match words(&value).as_slice() {
                    [all] if all.eq_ignore_ascii_case("all") => vec!["*".to_string()],
                    [what, list]
                        if what.eq_ignore_ascii_case("host") || what.eq_ignore_ascii_case("originalhost") =>
                    {
                        list.split(',').map(str::to_string).collect()
                    }
                    _ => {
                        b.warn(format!("\"Match {}\" was left out, with its settings.", clean(&value)));
                        Vec::new()
                    }
                };
                blocks.push(std::mem::replace(&mut current, new(patterns, false, ignored)));
            }
            "include" => b.warn(format!("The included file {} was not read. Import it too.", clean(&value))),
            _ => {
                if !KNOWN.contains(&key.as_str()) && !current.ignored {
                    unsupported.insert(key.clone());
                }
                current.settings.push((key, value));
            }
        }
    }
    blocks.push(current);
    if !unsupported.is_empty() {
        let list: Vec<String> = unsupported.into_iter().collect();
        b.warn(format!("These settings have no match here and were left out: {}.", list.join(", ")));
    }
    blocks
}

/// `Key value` or `Key=value`, the key in lower case.
fn split_line(line: &str) -> (String, String) {
    let line = line.trim();
    let end = line.find(|c: char| c.is_whitespace() || c == '=').unwrap_or(line.len());
    let (key, rest) = line.split_at_checked(end).unwrap_or((line, ""));
    let rest = rest.trim_start();
    let rest = rest.strip_prefix('=').unwrap_or(rest);
    (key.to_lowercase(), rest.trim().to_string())
}

/// Words up to a trailing comment. Each name is matched against every pattern, so their number and length
/// are kept to what any real file has.
fn words(value: &str) -> Vec<String> {
    const MOST_WORDS: usize = 256;
    const LONGEST: usize = 1024;
    let list = tokens(value).unwrap_or_else(|_| value.split_whitespace().map(str::to_string).collect());
    list.into_iter()
        .take_while(|w| !w.starts_with('#'))
        .filter(|w| w.len() <= LONGEST)
        .take(MOST_WORDS)
        .collect()
}

/// `*` and `?` patterns, remembering only the last star so it stays quick on any input.
fn glob(pattern: &str, text: &str) -> bool {
    let (pattern, text): (Vec<char>, Vec<char>) = (pattern.chars().collect(), text.chars().collect());
    let (mut p, mut t) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while t < text.len() {
        match pattern.get(p) {
            Some('*') => {
                star = Some((p, t));
                p += 1;
            }
            Some(c) if *c == '?' || Some(c) == text.get(t) => {
                p += 1;
                t += 1;
            }
            _ => match star {
                Some((at, from)) => {
                    p = at + 1;
                    t = from + 1;
                    star = Some((at, t));
                }
                None => return false,
            },
        }
    }
    pattern.iter().skip(p).all(|c| *c == '*')
}

fn applies(block: &Block, name: &str) -> bool {
    let name = name.to_lowercase();
    let fits = |p: &str| glob(&p.to_lowercase(), &name);
    let refused = block.patterns.iter().filter_map(|p| p.strip_prefix('!')).any(fits);
    !refused && block.patterns.iter().filter(|p| !p.starts_with('!')).any(|p| fits(p))
}

fn resolve(blocks: &[Block], name: &str) -> Resolved {
    let mut out = Resolved::new();
    // An ignored block's own names still resolve, so a jump through one finds its address.
    let usable = |block: &&Block| {
        let named = || block.names_hosts && block.patterns.iter().any(|p| p.eq_ignore_ascii_case(name));
        applies(block, name) && (!block.ignored || named())
    };
    for (key, value) in blocks.iter().filter(usable).flat_map(|block| &block.settings) {
        // Whichever kind of proxy comes first rules out the other.
        let ruled_out = match key.as_str() {
            "proxyjump" => out.contains_key("proxycommand"),
            "proxycommand" => out.contains_key("proxyjump"),
            _ => false,
        };
        if ruled_out || (out.contains_key(key) && !LISTS.contains(&key.as_str())) {
            continue;
        }
        let entry = out.entry(key.clone()).or_default();
        // More than any host needs; it also keeps looking for doubles quick.
        if entry.len() < 64 && !entry.contains(value) {
            entry.push(value.clone());
        }
    }
    out
}

/// The first word of a setting.
fn word(settings: &Resolved, key: &str) -> Option<String> {
    words(first(settings, key)?).into_iter().next()
}

fn yes(settings: &Resolved, key: &str) -> Option<bool> {
    // `ForwardAgent` may also name a socket, which still means yes.
    word(settings, key).map(|w| !matches!(w.to_lowercase().as_str(), "no" | "false"))
}

/// Everything except the hops and forwards.
fn make_host(b: &mut Builder, settings: &Resolved, name: &str) -> Option<Host> {
    let address = match word(settings, "hostname") {
        Some(h) => h.replace("%h", name).replace("%%", "%"),
        None => name.to_string(),
    };
    if let Err(e) = check_host(&address) {
        b.warn(format!("{name} was left out: {e}."));
        return None;
    }
    let mut host = Host { id: new_id(), label: name.to_string(), address, ..Host::default() };
    match word(settings, "port").map(|p| parse_port(&p)) {
        Some(Ok(port)) => set_port(&mut host, Some(port)),
        Some(Err(e)) => b.warn(format!("{name}: {e}.")),
        None => {}
    }
    let files = |key: &str| -> Vec<String> {
        let all = settings.get(key).into_iter().flatten().filter_map(|v| words(v).into_iter().next());
        all.filter(|p| !p.eq_ignore_ascii_case("none")).collect()
    };
    let (keys, certificates) = (files("identityfile"), files("certificatefile"));
    if keys.len() > 1 {
        b.warn(format!("{name}: only the first of its {} keys was kept.", keys.len()));
    }
    let key = keys.first().map(String::as_str);
    host.options.key = b.key(name, key, certificates.first().map(String::as_str));
    host.options.username = word(settings, "user").filter(|u| check_user(u).is_ok());
    host.options.agent_forwarding = yes(settings, "forwardagent");
    host.options.x11_forwarding = yes(settings, "forwardx11");
    // OpenSSH's untrusted default is not Shellglow's: only what the file says counts, either way.
    host.options.x11_untrusted = yes(settings, "forwardx11trusted").map(|trusted| !trusted);
    host.options.compression = yes(settings, "compression");
    host.options.keepalive_secs = word(settings, "serveraliveinterval").and_then(|s| s.parse().ok());
    host.options.command =
        first(settings, "remotecommand").filter(|c| !c.eq_ignore_ascii_case("none")).map(str::to_string);
    host.options.proxy = first(settings, "proxycommand")
        .filter(|c| !c.eq_ignore_ascii_case("none") && old_style_jump(c).is_none())
        .map(|c| Proxy::Command { command: to_proxy_command(c) });
    let mut env = BTreeMap::new();
    for pair in settings.get("setenv").into_iter().flatten().flat_map(|v| words(v)) {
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

/// Hops and forwards.
fn connect(b: &mut Builder, blocks: &[Block], settings: &Resolved, host: &Host) {
    let name = &host.label;
    for (key, kind) in [
        ("localforward", ForwardKind::Local),
        ("remoteforward", ForwardKind::Remote),
        ("dynamicforward", ForwardKind::Dynamic),
    ] {
        for value in settings.get(key).into_iter().flatten() {
            match parse_forward(kind, &words(value).join(":")) {
                Ok(mut f) => {
                    f.host.clone_from(&host.id);
                    b.out.forwards.push(f);
                }
                Err(e) => b.warn(format!("{name}: a port forward was left out: {e}.")),
            }
        }
    }
    let Some(list) = jump_list(settings) else { return };
    match parse_hops(&list) {
        Ok(hops) => {
            // Each hop is looked up in every block; no real list is this long.
            let hops = hops.into_iter().take(16).map(|hop| hop_host(b, blocks, hop)).collect();
            b.via_hosts(&host.id, hops);
        }
        Err(e) => b.warn(format!("{name}: its jump host was left out: {e}.")),
    }
}

/// `ProxyJump`, or the older `ProxyCommand ssh -W %h:%p jump` that means the same.
fn jump_list(settings: &Resolved) -> Option<String> {
    if let Some(list) = word(settings, "proxyjump") {
        return Some(list).filter(|l| !l.eq_ignore_ascii_case("none"));
    }
    old_style_jump(first(settings, "proxycommand")?)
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
fn hop_host(b: &mut Builder, blocks: &[Block], hop: Host) -> Host {
    let settings = resolve(blocks, &hop.address);
    let Some(mut host) = make_host(b, &settings, &hop.address) else { return hop };
    host.id = hop.id;
    host.options.port = hop.options.port.or(host.options.port);
    host.options.username = hop.options.username.or(host.options.username);
    host.extra.insert(HIDDEN.to_string(), "true".to_string());
    host
}

/// Write SSH, SFTP and Mosh hosts as an SSH config.
pub fn export_ssh_config(bundle: &Bundle) -> String {
    let exported = |h: &&Host| matches!(h.protocol, Protocol::Ssh | Protocol::Sftp | Protocol::Mosh);
    let mut names: BTreeMap<Id, String> = BTreeMap::new();
    let mut taken: BTreeSet<String> = BTreeSet::new();
    for host in bundle.hosts.iter().filter(exported) {
        let wanted = plain_name(if is_hidden(host) { &host.address } else { &host.label });
        let mut name = wanted.clone();
        let mut n = 2;
        while !taken.insert(name.to_lowercase()) {
            name = format!("{wanted}-{n}");
            n += 1;
        }
        names.insert(host.id.clone(), name);
    }
    let mut out = String::from("# Written by Shellglow\n");
    for host in bundle.hosts.iter().filter(exported) {
        let mut aliases = vec![names.get(&host.id).cloned().unwrap_or_default()];
        let others = host.extra.get(ALIASES).map(String::as_str).unwrap_or_default();
        aliases.extend(others.split_whitespace().map(plain_name).filter(|a| taken.insert(a.to_lowercase())));
        write_host(&mut out, bundle, host, &aliases.join(" "), &names);
    }
    out
}

fn write_host(out: &mut String, bundle: &Bundle, host: &Host, aliases: &str, names: &BTreeMap<Id, String>) {
    let o = bundle.effective_options(host);
    out.push_str(&format!("\nHost {aliases}\n"));
    // Cleaned, so a value can never add a setting of its own.
    let mut line = |key: &str, value: &str| {
        let value = clean(value);
        if !value.is_empty() {
            out.push_str(&format!("    {key} {value}\n"));
        }
    };
    line("HostName", &quoted(&host.address.replace('%', "%%")));
    line("Port", &o.port.map(|p| p.to_string()).unwrap_or_default());
    line("User", &quoted(o.username.as_deref().unwrap_or_default()));
    if let Some(key) = bundle.keys.iter().find(|k| Some(&k.id) == o.key.as_ref()) {
        line("IdentityFile", &quoted(key.path.as_deref().unwrap_or_default()));
        // A certificate kept as text, not as a file, cannot be named here.
        let certificate = key.certificate.as_deref().unwrap_or_default();
        if !certificate.contains("-cert-v01@") {
            line("CertificateFile", &quoted(certificate));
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
        Some(Proxy::Socks5 { host, port, .. }) => {
            line("# SOCKS proxy to set up by hand:", &format!("{host}:{port}"))
        }
        Some(Proxy::Http { host, port, .. }) => {
            line("# HTTP proxy to set up by hand:", &format!("{host}:{port}"))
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
