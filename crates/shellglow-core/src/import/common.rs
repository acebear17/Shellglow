// SPDX-License-Identifier: GPL-3.0-only
//! Pieces every reader shares: text decoding, folders, keys, hops, forwards.

use super::{ALIASES, HIDDEN, Imported};
use crate::model::{Forward, ForwardKind, Group, Host, Id, Key, Protocol, new_id};
use std::collections::HashMap;
use zeroize::Zeroizing;

/// What bytes 0x80 to 0x9F mean in Windows-1252.
const CP1252: [char; 32] = [
    '\u{20AC}', '\u{81}', '\u{201A}', '\u{192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}', '\u{2C6}',
    '\u{2030}', '\u{160}', '\u{2039}', '\u{152}', '\u{8D}', '\u{17D}', '\u{8F}', '\u{90}', '\u{2018}',
    '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}', '\u{2DC}', '\u{2122}', '\u{161}',
    '\u{203A}', '\u{153}', '\u{9D}', '\u{17E}', '\u{178}',
];

/// Bytes to text: UTF-16 (with a mark, or obviously so), UTF-8, else Windows-1252. The text is wiped
/// when dropped, because files being imported may hold passwords.
pub fn decode_text(bytes: &[u8]) -> Zeroizing<String> {
    match bytes {
        [0xFF, 0xFE, rest @ ..] => from_chars(|| utf16(rest, u16::from_le_bytes)),
        [0xFE, 0xFF, rest @ ..] => from_chars(|| utf16(rest, u16::from_be_bytes)),
        [a, 0, ..] if *a != 0 => from_chars(|| utf16(bytes, u16::from_le_bytes)),
        _ => {
            let body = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
            match std::str::from_utf8(body) {
                Ok(s) => {
                    let mut out = Zeroizing::new(String::with_capacity(s.len()));
                    out.push_str(s);
                    out
                }
                Err(_) => from_chars(|| body.iter().map(|b| cp1252(*b))),
            }
        }
    }
}

/// Exactly as much room as the text takes, reserved in one go, so growing never leaves an unwiped copy behind
/// and nothing is reserved that isn't used. The characters are worked out twice: once to count, once to keep.
fn from_chars<I: Iterator<Item = char>>(chars: impl Fn() -> I) -> Zeroizing<String> {
    let len = chars().map(char::len_utf8).fold(0usize, usize::saturating_add);
    let mut out = Zeroizing::new(String::with_capacity(len));
    out.extend(chars());
    out
}

fn utf16(data: &[u8], unit: fn([u8; 2]) -> u16) -> impl Iterator<Item = char> + '_ {
    let units = data.as_chunks::<2>().0.iter().map(move |pair| unit(*pair));
    char::decode_utf16(units).map(|r| r.unwrap_or('\u{FFFD}'))
}

fn cp1252(b: u8) -> char {
    match b {
        0x80..=0x9F => CP1252.get(usize::from(b - 0x80)).copied().unwrap_or('\u{FFFD}'),
        _ => char::from(b),
    }
}

/// `%41` to `A`; a `%` that is not an escape stays.
pub(crate) fn percent_decode(s: &str) -> String {
    let hex = |b: Option<u8>| b.and_then(|b| char::from(b).to_digit(16)).and_then(|d| u8::try_from(d).ok());
    let mut out = Vec::with_capacity(s.len());
    let mut bytes = s.bytes();
    while let Some(b) = bytes.next() {
        let mut ahead = bytes.clone();
        match (b, hex(ahead.next()), hex(ahead.next())) {
            (b'%', Some(high), Some(low)) => {
                out.push(high * 16 + low);
                bytes = ahead;
            }
            _ => out.push(b),
        }
    }
    match String::from_utf8(out) {
        Ok(s) => s,
        Err(e) => e.into_bytes().iter().map(|b| cp1252(*b)).collect(),
    }
}

/// Drop control characters, so a value can never start a new line in a file we write.
pub(crate) fn clean(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).collect::<String>().trim().to_string()
}

/// Split on spaces, honouring single and double quotes. A backslash is an ordinary character.
pub(crate) fn tokens(text: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut quote = None;
    let mut started = false;
    for c in text.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => current.push(c),
            None if c == '"' || c == '\'' => {
                quote = Some(c);
                started = true;
            }
            None if c.is_whitespace() => {
                if started {
                    out.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            None => {
                current.push(c);
                started = true;
            }
        }
    }
    if quote.is_some() {
        return Err("a quote is never closed".to_string());
    }
    if started {
        out.push(current);
    }
    Ok(out)
}

/// The user part is everything before the last `@`.
pub(crate) fn split_user(s: &str) -> (Option<&str>, &str) {
    match s.rsplit_once('@') {
        Some(("", rest)) => (None, rest),
        Some((user, rest)) => (Some(user), rest),
        None => (None, s),
    }
}

/// `host`, `host:port`, `[v6]`, `[v6]:port` or a bare IPv6 address. Errors never repeat the text.
pub(crate) fn split_host_port(s: &str) -> Result<(String, Option<u16>), String> {
    let (host, port) = if let Some(rest) = s.strip_prefix('[') {
        let (host, after) = rest.split_once(']').ok_or("the address has '[' but no ']'")?;
        match after.strip_prefix(':') {
            Some(p) => (host, Some(p)),
            None if after.is_empty() => (host, None),
            None => return Err("only ':port' may follow ']'".to_string()),
        }
    } else {
        match s.split_once(':') {
            Some((_, rest)) if rest.contains(':') => (s, None),
            Some((h, p)) => (h, Some(p)),
            None => (s, None),
        }
    };
    let port = match port {
        None | Some("") => None,
        Some(p) => Some(parse_port(p)?),
    };
    Ok((host.to_string(), port))
}

/// IPv6 addresses need brackets wherever a port may follow.
pub(crate) fn bracket(address: &str) -> String {
    if address.contains(':') && !address.contains("://") {
        format!("[{address}]")
    } else {
        address.to_string()
    }
}

pub(crate) fn parse_port(s: &str) -> Result<u16, String> {
    match s.trim().parse::<u16>() {
        Ok(p) if p > 0 => Ok(p),
        _ => Err("the port must be a number from 1 to 65535".to_string()),
    }
}

/// Addresses go to other programs, so one that looks like an option or holds spaces is refused.
pub(crate) fn check_host(host: &str) -> Result<(), String> {
    if host.is_empty() {
        Err("the host is missing".to_string())
    } else if host.starts_with('-') {
        Err("a host cannot start with '-'".to_string())
    } else if host.chars().any(|c| c.is_whitespace() || c.is_control()) {
        Err("a host cannot contain spaces".to_string())
    } else if !crate::hosts::is_host_name(host) {
        Err("the host has a character that isn't allowed".to_string())
    } else {
        Ok(())
    }
}

pub(crate) fn check_user(user: &str) -> Result<(), String> {
    if user.starts_with('-') {
        Err("a user name cannot start with '-'".to_string())
    } else if user.chars().any(char::is_control) {
        Err("a user name cannot contain control characters".to_string())
    } else if !crate::hosts::is_user_name(user) {
        Err("the user name has a character that isn't allowed".to_string())
    } else {
        Ok(())
    }
}

/// Keep the port only when it differs from the protocol's own.
pub(crate) fn set_port(host: &mut Host, port: Option<u16>) {
    host.options.port = port.filter(|p| *p > 0 && *p != host.protocol.default_port());
}

pub(crate) fn default_label(host: &Host) -> String {
    match &host.options.username {
        Some(u) => format!("{u}@{}", host.address),
        None => host.address.clone(),
    }
}

/// A host that exists only to be jumped through.
pub(crate) fn hidden_hop(address: &str, port: Option<u16>, user: Option<&str>) -> Host {
    let mut host = Host { id: new_id(), address: address.to_string(), ..Host::default() };
    set_port(&mut host, port);
    host.options.username = user.filter(|u| !u.is_empty()).map(str::to_string);
    host.label = default_label(&host);
    host.extra.insert(HIDDEN.to_string(), "true".to_string());
    host
}

/// `user@host:port,host2`, each part a hop in order.
pub(crate) fn parse_hops(list: &str) -> Result<Vec<Host>, String> {
    list.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|hop| {
            let hop = hop.strip_prefix("ssh://").unwrap_or(hop).trim_end_matches('/');
            let (user, rest) = split_user(hop);
            let (host, port) = split_host_port(rest)?;
            check_host(&host)?;
            let user = user.map(|u| u.split_once(':').map_or(u, |(u, _)| u));
            check_user(user.unwrap_or_default())?;
            Ok(hidden_hop(&host, port, user))
        })
        .collect()
}

/// A key that stays in its file. `certificate` is the path of the certificate file.
pub(crate) fn key_for(path: Option<&str>, certificate: Option<&str>) -> Key {
    let file = path.or(certificate).unwrap_or_default();
    Key {
        id: new_id(),
        label: file.rsplit(['/', '\\']).next().unwrap_or(file).to_string(),
        path: path.map(str::to_string),
        certificate: certificate.map(str::to_string),
        ..Key::default()
    }
}

/// `%h`, `%p` and `%r` to the words [`crate::model::Proxy::Command`] uses.
pub(crate) fn to_proxy_command(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some((before, after)) = rest.split_once('%') {
        out.push_str(before);
        let word: String = after.chars().take_while(char::is_ascii_alphabetic).collect();
        let (replacement, used) = match word.as_str() {
            _ if after.starts_with('%') => ("%", 1),
            "h" | "host" => ("%host", word.len()),
            "p" | "port" => ("%port", word.len()),
            "r" | "user" => ("%user", word.len()),
            _ => ("%", 0),
        };
        out.push_str(replacement);
        rest = after.get(used..).unwrap_or_default();
    }
    out.push_str(rest);
    out
}

/// `[bind:]port:host:hostport` (or `[bind:]port` for a dynamic forward), as `ssh -L`, `-R` and `-D` take it.
pub(crate) fn parse_forward(kind: ForwardKind, spec: &str) -> Result<Forward, String> {
    if spec.contains('/') {
        return Err("forwards to a socket file are not supported".to_string());
    }
    let mut parts: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut in_brackets = false;
    for c in spec.trim().chars() {
        match c {
            '[' => in_brackets = true,
            ']' => in_brackets = false,
            ':' if !in_brackets => parts.push(std::mem::take(&mut current)),
            c => current.push(c),
        }
    }
    parts.push(current);
    let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
    let (bind, bind_port, target, target_port) = match (kind, parts.as_slice()) {
        (ForwardKind::Dynamic, [p]) => (None, parse_port(p)?, "", 0),
        (ForwardKind::Dynamic, [b, p]) => (Some(*b), parse_port(p)?, "", 0),
        // A remote forward may let the server pick the port.
        (ForwardKind::Remote, ["0", h, hp]) => (None, 0, *h, parse_port(hp)?),
        (ForwardKind::Remote, [b, "0", h, hp]) => (Some(*b), 0, *h, parse_port(hp)?),
        (ForwardKind::Remote, [_] | [_, _]) => {
            return Err("a remote forward needs a target host and port".to_string());
        }
        (ForwardKind::Local | ForwardKind::Remote, [p, h, hp]) => (None, parse_port(p)?, *h, parse_port(hp)?),
        (ForwardKind::Local | ForwardKind::Remote, [b, p, h, hp]) => {
            (Some(*b), parse_port(p)?, *h, parse_port(hp)?)
        }
        _ => return Err("expected [address:]port:host:port".to_string()),
    };
    if kind != ForwardKind::Dynamic {
        check_host(target)?;
    }
    let bind_address = match bind {
        None | Some("localhost") => "127.0.0.1",
        Some("" | "*") => "0.0.0.0",
        Some(b) => {
            check_host(b)?;
            b
        }
    };
    let label = match kind {
        ForwardKind::Local => format!("{bind_port} to {target}:{target_port}"),
        ForwardKind::Remote => format!("remote {bind_port} to {target}:{target_port}"),
        ForwardKind::Dynamic => format!("SOCKS on {bind_port}"),
    };
    Ok(Forward {
        id: new_id(),
        label,
        kind,
        bind_address: bind_address.to_string(),
        bind_port,
        target_host: target.to_string(),
        target_port,
        ..Forward::default()
    })
}

/// Protocol words the various programs use.
pub(crate) fn protocol_word(word: &str) -> Option<Protocol> {
    let w = word.trim().to_lowercase();
    Some(match w.as_str() {
        "" | "ssh" | "ssh1" | "ssh2" => Protocol::Ssh,
        "raw" | "telnet" => Protocol::Telnet,
        "rlogin" | "rsh" => Protocol::Rlogin,
        "http" | "https" | "web" | "url" => Protocol::Browser,
        "ftps" => Protocol::Ftp,
        "scp" => Protocol::Sftp,
        "com" => Protocol::Serial,
        other => Protocol::from_id(other)?,
    })
}

pub(crate) fn password_warning(name: &str) -> String {
    format!("{name}: the saved password was left out. Add it to the vault to use it again.")
}

/// The most hosts, folders or keys one file may bring: the rest isn't even read. The same as `vet` keeps.
pub(crate) const MOST: usize = 20_000;

/// Collects what a reader finds, sharing folders and keys.
#[derive(Default)]
pub(crate) struct Builder {
    pub out: Imported,
    folders: HashMap<String, Id>,
    keys: HashMap<(String, String), Id>,
    hops: Vec<(Id, Vec<Hop>)>,
    /// The first host given each name.
    names: HashMap<String, Id>,
    /// Things left out because there were too many: hosts, folders, keys.
    left: [usize; 3],
}

/// Where each host is in the list, and the hosts a hop could be, by address and port, and by name.
#[derive(Default)]
struct Places {
    at: HashMap<Id, usize>,
    placed: HashMap<(String, Option<u16>), Vec<usize>>,
    named: HashMap<String, Vec<usize>>,
}

impl Places {
    fn add(&mut self, n: usize, h: &Host) {
        self.at.entry(h.id.clone()).or_insert(n);
        if h.protocol != Protocol::Ssh {
            return;
        }
        self.placed.entry((h.address.to_ascii_lowercase(), h.options.port)).or_default().push(n);
        let aliases = h.extra.get(ALIASES).map(String::as_str).unwrap_or_default();
        for name in std::iter::once(h.label.as_str()).chain(aliases.split(' ')) {
            self.named.entry(name.to_ascii_lowercase()).or_default().push(n);
        }
    }
}

pub(crate) enum Hop {
    Host(Box<Host>),
    /// Another host in the same file, by the name given to [`Builder::name`].
    Named(String),
}

/// Whether text given where a file's path belongs is the private key itself.
pub fn pasted(text: &str) -> bool {
    ["PRIVATE KEY", "PuTTY-User-Key-File", "BEGIN "].iter().any(|w| text.contains(w))
        || text.contains(['\n', '\r'])
}

impl Builder {
    pub fn warn(&mut self, text: impl Into<String>) {
        let text = text.into();
        /// More than this, nobody reads.
        const MOST: usize = 500;
        if self.out.warnings.len() < MOST && !self.out.warnings.contains(&text) {
            self.out.warnings.push(text);
        }
    }

    /// The group for a path, made along with its parents when needed.
    pub fn folder<S: AsRef<str>>(&mut self, parts: &[S]) -> Option<Id> {
        let mut parent: Option<Id> = None;
        let mut path = String::new();
        for name in parts.iter().map(|p| clean(p.as_ref())).filter(|p| !p.is_empty()) {
            path.push('\0');
            path.push_str(&name.to_lowercase());
            let id = match self.folders.get(&path) {
                Some(id) => id.clone(),
                None if self.out.groups.len() >= MOST => {
                    self.left[1] += 1;
                    return parent;
                }
                None => {
                    let group = Group { id: new_id(), name, parent: parent.clone(), ..Group::default() };
                    let id = group.id.clone();
                    self.out.groups.push(group);
                    self.folders.insert(path.clone(), id.clone());
                    id
                }
            };
            parent = Some(id);
        }
        parent
    }

    /// Split `a/b\c` and make the folders.
    pub fn folder_path(&mut self, path: &str) -> Option<Id> {
        let parts: Vec<&str> = path.split(['/', '\\']).collect();
        self.folder(&parts)
    }

    /// The key for a file, shared by every host that names it. A pasted private key is refused.
    pub fn key(&mut self, host: &str, path: Option<&str>, certificate: Option<&str>) -> Option<Id> {
        let path = path.map(str::trim).filter(|p| !p.is_empty());
        let certificate = certificate.map(str::trim).filter(|c| !c.is_empty());
        if path.is_some_and(pasted) || certificate.is_some_and(pasted) {
            self.warn(format!("{host}: the private key itself was in the file and was left out."));
            return None;
        }
        path.or(certificate)?;
        let slot = (path.unwrap_or_default().to_string(), certificate.unwrap_or_default().to_string());
        if let Some(id) = self.keys.get(&slot) {
            return Some(id.clone());
        }
        if self.out.keys.len() >= MOST {
            self.left[2] += 1;
            return None;
        }
        let key = key_for(path, certificate);
        let id = key.id.clone();
        self.out.keys.push(key);
        self.keys.insert(slot, id.clone());
        Some(id)
    }

    /// Add a host, unless the file already brought as many as can be. False when it was left out.
    pub fn host(&mut self, host: Host) -> bool {
        if self.out.hosts.len() >= MOST {
            self.left[0] += 1;
            return false;
        }
        self.out.hosts.push(host);
        true
    }

    /// Whether no more hosts are taken.
    pub fn full(&self) -> bool {
        self.out.hosts.len() >= MOST
    }

    /// Remember a name other hosts in the file may jump through. The first host with a name keeps it.
    pub fn name(&mut self, name: &str, id: &Id) {
        self.names.entry(name.to_lowercase()).or_insert_with(|| id.clone());
    }

    pub fn via(&mut self, host: &Id, hops: Vec<Hop>) {
        if !hops.is_empty() {
            self.hops.push((host.clone(), hops));
        }
    }

    pub fn via_hosts(&mut self, host: &Id, hops: Vec<Host>) {
        self.via(host, hops.into_iter().map(|h| Hop::Host(Box::new(h))).collect());
    }

    /// Link hops to hosts in the file, or add them as hidden hosts.
    pub fn finish(mut self) -> Imported {
        let mut places = Places::default();
        for (n, h) in self.out.hosts.iter().enumerate() {
            places.add(n, h);
        }
        for (id, hops) in std::mem::take(&mut self.hops) {
            let Some(&at) = places.at.get(&id) else { continue };
            let label = self.out.hosts.get(at).map(|h| h.label.clone()).unwrap_or_default();
            let mut jump: Vec<Id> = Vec::new();
            // A list of hops no program would use is cut short.
            for hop in hops.into_iter().take(16) {
                let found = match hop {
                    Hop::Host(hop) => match self.link(*hop, &mut places) {
                        Some(found) => found,
                        None => continue,
                    },
                    Hop::Named(name) => match self.names.get(&name.to_lowercase()) {
                        Some(found) => found.clone(),
                        None => {
                            self.warn(format!(
                                "{label}: the host it goes through ({name}) is not in the file."
                            ));
                            continue;
                        }
                    },
                };
                if found == id {
                    self.warn(format!("{label}: it was set to go through itself; that was left out."));
                } else if !jump.contains(&found) {
                    jump.push(found);
                }
            }
            if !jump.is_empty()
                && let Some(host) = self.out.hosts.get_mut(at)
            {
                host.options.jump = Some(jump);
            }
        }
        for (what, left) in ["hosts", "folders", "keys"].into_iter().zip(self.left) {
            if left > 0 {
                self.warn(format!("There are too many {what}; {left} were left out."));
            }
        }
        self.out
    }

    /// The host in the file a hop is, else the hop added as a hidden host. None when no more fit.
    fn link(&mut self, hop: Host, places: &mut Places) -> Option<Id> {
        let address = hop.address.to_ascii_lowercase();
        let placed = places.placed.get(&(address.clone(), hop.options.port));
        let named = places.named.get(&address).filter(|_| hop.options.port.is_none());
        // The first in the file that fits, as it is listed.
        let first = placed
            .into_iter()
            .chain(named)
            .flatten()
            .copied()
            .filter(|n| {
                self.out.hosts.get(*n).is_some_and(|h| {
                    hop.options.username.is_none() || hop.options.username == h.options.username
                })
            })
            .min();
        if let Some(h) = first.and_then(|n| self.out.hosts.get(n)) {
            return Some(h.id.clone());
        }
        if self.full() {
            self.left[0] += 1;
            return None;
        }
        let id = hop.id.clone();
        places.add(self.out.hosts.len(), &hop);
        self.out.hosts.push(hop);
        Some(id)
    }
}
