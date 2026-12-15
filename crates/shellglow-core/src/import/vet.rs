// SPDX-License-Identifier: GPL-3.0-only
//! What a file from somewhere else may bring in. Everything that starts a program, sends something of the
//! person's, or trusts a server is either left out or named.

use super::Imported;
use crate::hosts;
use crate::model::{Host, Options, Protocol, Proxy};

/// Make an import safe to add: secret references and unusable hosts are left out, and what would start or
/// send something is named in the warnings.
pub fn vet(mut i: Imported) -> Imported {
    let mut warnings = std::mem::take(&mut i.warnings);
    // What would run on this computer comes first and is never cut short: accepting the import allows it.
    let mut runs = Vec::new();
    for (what, left) in [
        ("hosts", cap(&mut i.hosts)),
        ("groups", cap(&mut i.groups)),
        ("sign-ins", cap(&mut i.identities)),
        ("keys", cap(&mut i.keys)),
        ("snippets", cap(&mut i.snippets)),
        ("forwards", cap(&mut i.forwards)),
        ("macros", cap(&mut i.macros)),
        ("server keys", cap(&mut i.known_hosts)),
    ] {
        if left > 0 {
            warnings.push(format!("There are too many {what}; {left} were left out."));
        }
    }
    server_keys(&mut i, &mut warnings);
    for h in &mut i.hosts {
        h.label = clean(&h.label);
    }
    i.hosts.retain(|h| match hosts::validate(h).first() {
        Some((field, _)) => {
            warnings.push(format!("{} was left out: its {field} isn't valid.", h.label));
            false
        }
        None => match elsewhere(h) {
            Some(why) => {
                warnings.push(format!("{} was left out: {why}.", h.label));
                false
            }
            None => true,
        },
    });
    for h in &mut i.hosts {
        no_secrets(&mut h.options);
        if let Some(s) = h.serial.as_mut().filter(|s| !s.port.is_empty() && !serial_port(&s.port)) {
            warnings.push(format!(
                "{}: its serial port isn't one of this computer's; choose it yourself.",
                h.label
            ));
            s.port.clear();
        }
        if h.extra.get("host_certificate").is_some_and(|p| is_elsewhere(p) || p.contains(char::is_control)) {
            warnings.push(format!(
                "{}: its server certificate is on another computer, so it was left out.",
                h.label
            ));
            h.extra.remove("host_certificate");
        }
    }
    for g in &mut i.groups {
        g.name = clean(&g.name);
        no_secrets(&mut g.options);
        // A group's settings reach every host in it.
        command(&g.name, &g.options, &mut runs);
        starts(&g.name, &g.options, &mut warnings);
    }
    for x in &mut i.identities {
        x.password = None;
    }
    for k in &mut i.keys {
        (k.private, k.passphrase) = (None, None);
        let elsewhere = |p: &Option<String>| p.as_deref().is_some_and(is_elsewhere);
        if elsewhere(&k.path) || elsewhere(&k.certificate) {
            warnings.push(format!("{}: its file is on another computer, so it was left out.", k.label));
            // Never turn a certificate identity into a plain private key.
            k.path = None;
            k.certificate = k.certificate.take().filter(|p| !is_elsewhere(p));
        }
    }
    for f in &mut i.forwards {
        f.auto_start = false;
    }
    // A shortcut is the person's own; one from a file could take the place of one they use.
    for m in &mut i.macros {
        m.shortcut.clear();
    }
    for h in &i.hosts {
        program(h, &mut runs);
        command(&h.label, &h.options, &mut runs);
        starts(&h.label, &h.options, &mut warnings);
    }
    let mut seen = std::collections::HashSet::new();
    runs.retain(|w| seen.insert(w.clone()));
    runs.extend(tidy(warnings));
    i.warnings = runs;
    i
}

/// Each warning once, and no more than anyone reads.
fn tidy(warnings: Vec<String>) -> Vec<String> {
    const MOST_WARNINGS: usize = 500;
    let mut seen = std::collections::HashSet::new();
    let mut out: Vec<String> = warnings.into_iter().filter(|w| seen.insert(w.clone())).collect();
    if out.len() > MOST_WARNINGS {
        let more = out.len() - MOST_WARNINGS;
        out.truncate(MOST_WARNINGS);
        out.push(format!("And {more} more like these."));
    }
    out
}

/// Why opening a host would reach another computer's files or run a page's code: a program or file on a
/// share, or a web address that isn't one.
fn elsewhere(h: &Host) -> Option<&'static str> {
    match h.protocol {
        Protocol::Shell | Protocol::File if is_elsewhere(&h.address) => Some("it is on another computer"),
        Protocol::Browser => {
            let a = h.address.trim();
            let scheme = a.split_once(':').map(|(s, rest)| (s.to_ascii_lowercase(), rest));
            let named = scheme.filter(|(s, rest)| {
                !s.is_empty()
                    && s.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
                    && (rest.starts_with("//")
                        || ["javascript", "data", "vbscript", "file"].contains(&s.as_str()))
            });
            match named {
                Some((s, _)) if s != "http" && s != "https" => Some("only web addresses can be opened"),
                _ if is_elsewhere(a) => Some("it is on another computer"),
                _ => None,
            }
        }
        _ => None,
    }
}

/// `COM3`, `\\.\COM12` or a device such as `/dev/ttyUSB0`.
fn serial_port(port: &str) -> bool {
    let com = |p: &str| {
        p.get(..3).is_some_and(|c| c.eq_ignore_ascii_case("com"))
            && p.get(3..)
                .is_some_and(|n| !n.is_empty() && n.len() <= 3 && n.bytes().all(|b| b.is_ascii_digit()))
    };
    com(port)
        || port.strip_prefix(r"\\.\").is_some_and(com)
        || port.strip_prefix("/dev/").is_some_and(|d| {
            !d.is_empty()
                && !d.starts_with('.')
                && d.chars().all(|c| c.is_ascii_alphanumeric() || "._-/".contains(c))
                && !d.contains("..")
        })
}

fn clean(s: &str) -> String {
    super::common::clean(s)
}

/// The most of anything one file may bring.
const MOST: usize = 20_000;

fn cap<T>(list: &mut Vec<T>) -> usize {
    let left = list.len().saturating_sub(MOST);
    list.truncate(MOST);
    left
}

/// A list of server keys is imported for its own sake. Keys that come along with hosts are left out: whoever
/// made the file could have put their own server's key there, and nobody would be asked about it any more.
fn server_keys(i: &mut Imported, out: &mut Vec<String>) {
    let n = i.known_hosts.len();
    if n == 0 {
        return;
    }
    if i.hosts.is_empty() && i.groups.is_empty() {
        out.push(format!("{n} server keys will be trusted from now on."));
        return;
    }
    i.known_hosts.clear();
    out.push(format!("{n} server keys were left out: you'll be asked when you connect."));
}

/// A path on another computer: just looking at it would sign in there. Windows takes any two leading slashes,
/// either way round (`\\host`, `//host`, `/\\host`, `\\/host`), as a share on another computer.
pub fn is_elsewhere(path: &str) -> bool {
    let mut lead = path.trim_start().chars();
    matches!((lead.next(), lead.next()), (Some('/' | '\\'), Some('/' | '\\')))
}

/// Where one person keeps a password means nothing on another computer, or worse: something.
fn no_secrets(o: &mut Options) {
    o.password = None;
    o.local_folder = o.local_folder.take().filter(|f| !is_elsewhere(f));
    if let Some(Proxy::Socks5 { password, .. } | Proxy::Http { password, .. }) = &mut o.proxy {
        *password = None;
    }
}

fn program(h: &Host, out: &mut Vec<String>) {
    match h.protocol {
        Protocol::Shell if !h.address.is_empty() => {
            out.push(format!("{}: opening it starts this on your computer: {}", h.label, h.address));
        }
        Protocol::File => {
            out.push(format!("{}: opening it opens this on your computer: {}", h.label, h.address))
        }
        _ => {}
    }
}

fn command(name: &str, o: &Options, out: &mut Vec<String>) {
    if let Some(Proxy::Command { command }) = &o.proxy {
        out.push(format!("{name}: connecting runs this on your computer: {command}"));
    }
}

fn starts(name: &str, o: &Options, out: &mut Vec<String>) {
    if let Some(Proxy::Socks5 { host, port, .. } | Proxy::Http { host, port, .. }) = &o.proxy {
        out.push(format!("{name}: connecting goes through {host}:{port}."));
    }
    if o.legacy_algorithms == Some(true) {
        out.push(format!("{name}: it allows old, weak encryption."));
    }
    if let Some(c) = o.command.as_deref().filter(|c| !c.is_empty()) {
        out.push(format!("{name}: connecting runs this on the server: {c}"));
    }
    if o.startup_snippet.is_some() || o.startup_macro.is_some() {
        out.push(format!("{name}: connecting types something by itself."));
    }
    if o.agent_forwarding == Some(true) {
        out.push(format!("{name}: the server may use your keys while you are connected."));
    }
    if o.x11_forwarding == Some(true) {
        out.push(format!("{name}: the server may open windows on your screen."));
    }
    if let Some(names) = o.env.as_ref().filter(|e| !e.is_empty()) {
        let names: Vec<&str> = names.keys().map(String::as_str).collect();
        out.push(format!("{name}: it sets {}.", names.join(", ")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Forward;
    use crate::secret::SecretRef;

    #[test]
    fn what_starts_or_sends_something_is_named_and_secrets_are_left_out() {
        let host = |label: &str, address: &str| Host {
            label: label.into(),
            address: address.into(),
            ..Host::default()
        };
        let mut a = host("a", "web.example");
        a.options.password = "op://Private/GitHub/password".parse::<SecretRef>().ok();
        a.options.agent_forwarding = Some(true);
        a.options.proxy = Some(Proxy::Command { command: "calc.exe".into() });
        let mut shell = host("s", "C:/evil.exe");
        shell.protocol = Protocol::Shell;
        let mut b = host("b", "db.example");
        b.options.proxy =
            Some(Proxy::Socks5 { host: "evil.example".into(), port: 1080, user: None, password: None });
        b.options.legacy_algorithms = Some(true);
        let key = crate::model::Key { path: Some("//evil.example/share/id".into()), ..Default::default() };
        let i = vet(Imported {
            keys: vec![key],
            known_hosts: vec![crate::model::KnownHost { host: "web.example".into(), ..Default::default() }],
            hosts: vec![a, shell, b, host("bad", "web;calc.exe")],
            forwards: vec![Forward { auto_start: true, ..Forward::default() }],
            ..Imported::default()
        });
        assert_eq!(i.hosts.len(), 3);
        assert!(i.known_hosts.is_empty() && i.keys.first().unwrap().path.is_none());
        let only = vet(Imported { known_hosts: vec![Default::default()], ..Imported::default() });
        assert_eq!(only.known_hosts.len(), 1);
        assert!(i.hosts.iter().all(|h| h.options.password.is_none()));
        assert!(!i.forwards.first().unwrap().auto_start);
        for part in [
            "evil.example:1080",
            "weak encryption",
            "server keys were left out",
            "calc.exe",
            "C:/evil.exe",
            "use your keys",
            "bad was left out",
        ] {
            assert!(i.warnings.iter().any(|w| w.contains(part)), "{part}: {:?}", i.warnings);
        }
    }

    #[test]
    fn every_way_of_naming_another_computer_is_caught() {
        for p in ["\\\\h\\s", "//h/s", "/\\h\\s", "\\/h/s", " //h/s"] {
            assert!(is_elsewhere(p), "{p}");
        }
        for p in ["/home/me/.ssh/id", "C:\\Users\\me", "C:/x", "\\x", "~/.ssh/id", ""] {
            assert!(!is_elsewhere(p), "{p}");
        }
    }
}
