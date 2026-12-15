// SPDX-License-Identifier: GPL-3.0-only
//! An mxtsessions file (`.mxtsessions`, or the bookmarks inside a `.mobaconf`), from public community
//! notes about the layout: `name=#icon#type%host%port%user%...` under `[Bookmarks]` sections.

use super::Imported;
use super::common::{
    Builder, check_host, check_user, clean, decode_text, hidden_hop, parse_port, password_warning, set_port,
};
use crate::model::{Host, Id, Identity, Protocol, Proxy, Serial, new_id};
use std::collections::HashMap;

#[derive(PartialEq)]
enum Section {
    Bookmarks,
    Passwords,
    Credentials,
    Other,
}

/// Read an mxtsessions file. Anything unclear is left out rather than guessed.
pub fn import_mxtsessions(bytes: &[u8]) -> Imported {
    let mut b = Builder::default();
    let text = decode_text(bytes);
    if is_sealed(&text) {
        b.warn("This file is protected by a password. Export only the sessions, then import that file.");
        return b.finish();
    }
    let mut section = Section::Other;
    let mut folder: Option<Id> = None;
    let mut credentials: HashMap<String, Id> = HashMap::new();
    // Saved sign-ins may come after the bookmarks that use them.
    let mut users: Vec<(Id, String)> = Vec::new();
    for line in text.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            folder = None;
            section = match name {
                n if n == "Bookmarks" || n.starts_with("Bookmarks_") => Section::Bookmarks,
                "Passwords" => Section::Passwords,
                "Credentials" => Section::Credentials,
                _ => Section::Other,
            };
            continue;
        }
        match section {
            Section::Bookmarks => {
                if let Some(path) = line.strip_prefix("SubRep=") {
                    folder = b.folder_path(&unescape(path));
                } else if !line.starts_with("ImgNum=") {
                    bookmark(&mut b, line, folder.as_ref(), &mut users);
                }
            }
            Section::Passwords => {
                if let Some((name, _)) = line.split_once('=') {
                    // "ssh22:root@web" names the kind and port first.
                    let name = clean(name.rsplit_once(':').map_or(name, |(_, n)| n));
                    b.warn(super::common::password_warning(&name));
                }
            }
            Section::Credentials => {
                let Some((name, value)) = line.split_once('=') else { continue };
                let name = clean(name);
                let user = clean(value.split(':').next().unwrap_or_default());
                // Without a ':' there is no telling the user from the password.
                if value.contains(':') && !user.is_empty() && check_user(&user).is_ok() {
                    let identity =
                        Identity { id: new_id(), label: name.clone(), username: user, ..Identity::default() };
                    credentials.insert(name.to_lowercase(), identity.id.clone());
                    b.out.identities.push(identity);
                }
                b.warn(super::common::password_warning(&name));
            }
            Section::Other => {}
        }
    }
    let at: HashMap<Id, usize> = b.out.hosts.iter().enumerate().map(|(n, h)| (h.id.clone(), n)).collect();
    for (host, name) in users {
        match credentials.get(&name.to_lowercase()) {
            Some(id) => {
                if let Some(h) = at.get(&host).and_then(|n| b.out.hosts.get_mut(*n)) {
                    h.options.identity = Some(id.clone());
                }
            }
            None => b.warn(format!("The saved sign-in {name} is not in the file. Choose one for its hosts.")),
        }
    }
    b.finish()
}

/// A settings file saved with a password is one long run of base64.
fn is_sealed(text: &str) -> bool {
    let t = text.trim();
    t.len() >= 24
        && t.len().is_multiple_of(4)
        && t.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '='))
}

/// Characters the format cannot hold are written as words.
fn unescape(s: &str) -> String {
    [("__DIEZE__", "#"), ("__PERCENT__", "%"), ("__PTVIRG__", ";"), ("__DBLQUO__", "\""), ("__PIPE__", "|")]
        .iter()
        .fold(s.to_string(), |s, (word, c)| s.replace(word, c))
        .trim()
        .to_string()
}

fn bookmark(b: &mut Builder, line: &str, folder: Option<&Id>, users: &mut Vec<(Id, String)>) {
    // A name may hold '=', so the real one is the one with the icon behind it.
    let Some((name, rest)) = line.split_once("=#").or_else(|| line.split_once("= #")) else { return };
    let name = clean(&unescape(name));
    let Some((_icon, rest)) = rest.split_once('#') else { return };
    // The settings, the font, how it opens, a comment, a colour.
    let mut parts = rest.split('#');
    let fields: Vec<String> = parts.next().unwrap_or_default().split('%').map(unescape).collect();
    let notes = clean(&unescape(parts.nth(2).unwrap_or_default()));
    let raw_fields: Vec<&str> = rest.split('#').next().unwrap_or_default().split('%').collect();
    let field = |i: usize| fields.get(i).map(String::as_str).unwrap_or_default();
    let protocol = match field(0).parse::<u32>() {
        Ok(0) => Protocol::Ssh,
        Ok(1) => Protocol::Telnet,
        Ok(2) => Protocol::Rlogin,
        Ok(3) => Protocol::Xdmcp,
        Ok(4) => Protocol::Rdp,
        Ok(5) => Protocol::Vnc,
        Ok(6) => Protocol::Ftp,
        Ok(7) => Protocol::Sftp,
        Ok(8) => Protocol::Serial,
        Ok(9) => Protocol::File,
        Ok(10) => Protocol::Shell,
        Ok(11) => Protocol::Browser,
        Ok(12) => Protocol::Mosh,
        Ok(13) => Protocol::S3,
        Ok(14) => Protocol::Wsl,
        _ => {
            b.warn(format!("{name}: sessions of this kind are not supported."));
            return;
        }
    };
    // Mosh sessions name the user before the port.
    let swapped = protocol == Protocol::Mosh && field(2).parse::<u16>().is_err();
    let (port_at, user_at) = if swapped { (3, 2) } else { (2, 3) };
    let mut host = Host {
        id: new_id(),
        label: name.clone(),
        address: field(1).to_string(),
        protocol,
        group: folder.cloned(),
        notes,
        ..Host::default()
    };
    match protocol {
        Protocol::Serial => {
            // Some versions write a port's position instead of its name.
            let named =
                fields.iter().skip(1).filter_map(|f| f.split_whitespace().next()).find(|f| is_port(f));
            let port = match named {
                Some(p) => p,
                None if field(1).parse::<i64>().is_ok() => "",
                None => field(1),
            };
            // Some versions add this much to a speed typed by hand.
            let speed =
                field(2).parse::<u32>().ok().map(|n| if n > 100_000_000 { n - 100_000_000 } else { n });
            if port.is_empty() {
                b.warn(format!("{name}: choose its serial port; the file does not say which."));
            }
            host.serial = Some(Serial {
                port: port.to_string(),
                baud: speed.filter(|n| (50..=10_000_000).contains(n)).unwrap_or(9600),
                data_bits: 8,
                parity: "none".to_string(),
                stop_bits: 1,
                flow: "none".to_string(),
            });
            host.address.clear();
        }
        Protocol::Shell
        | Protocol::Wsl
        | Protocol::File
        | Protocol::Browser
        | Protocol::S3
        | Protocol::WebDav
        | Protocol::AzureBlob
        | Protocol::Gcs => {
            // A bare number is a choice in a list, not a name.
            if host.address.parse::<i64>().is_ok() {
                host.address.clear();
            }
        }
        _ => {
            if let Err(e) = check_host(&host.address) {
                b.warn(format!("{name} was left out: {e}."));
                return;
            }
            set_port(&mut host, field(port_at).parse().ok());
        }
    }
    let takes_user = matches!(
        protocol,
        Protocol::Ssh
            | Protocol::Telnet
            | Protocol::Rlogin
            | Protocol::Rdp
            | Protocol::Ftp
            | Protocol::Sftp
            | Protocol::Mosh
    );
    let user = field(user_at);
    if takes_user && !user.is_empty() && user != "<default>" && user.parse::<i64>().is_err() {
        if let Some(saved) = user.strip_prefix('[').and_then(|u| u.strip_suffix(']')) {
            users.push((host.id.clone(), saved.to_string()));
        } else if check_user(user).is_ok() {
            host.options.username = Some(user.to_string());
        }
    }
    if protocol == Protocol::Ssh {
        // Its own place in newer files; looked for in older ones.
        let own = Some(field(14)).filter(|f| !f.is_empty() && f.parse::<i64>().is_err());
        let path =
            own.or_else(|| fields.iter().skip(16).map(String::as_str).find(|f| is_key_path(f))).map(expand);
        host.options.key = b.key(&name, path.as_deref(), None);
        host.options.command = Some(field(7)).filter(|c| !c.is_empty()).map(str::to_string);
        let mut hops = Vec::new();
        let list =
            |i: usize| raw_fields.get(i).map(|f| f.split("__PIPE__").collect::<Vec<_>>()).unwrap_or_default();
        let (ports, users, keys) = (list(9), list(10), list(15));
        for (i, at) in list(8).into_iter().enumerate().filter(|(_, a)| !a.trim().is_empty()) {
            let at = unescape(at);
            let user = unescape(users.get(i).copied().unwrap_or_default());
            let port = parse_port(ports.get(i).copied().unwrap_or("22")).ok();
            if check_host(&at).is_err() || check_user(&user).is_err() {
                b.warn(format!(
                    "{name}: a server it goes through could not be read; check it before connecting."
                ));
                continue;
            }
            let mut hop = hidden_hop(&at, port, Some(user.as_str()));
            let path = keys.get(i).map(|k| expand(&unescape(k))).filter(|k| !k.is_empty());
            hop.options.key = b.key(&name, path.as_deref(), None);
            hops.push(hop);
        }
        b.via_hosts(&host.id, hops);
        host.options.proxy = proxy(b, &name, [field(19), field(20), field(21), field(22)]);
    }
    b.host(host);
}

/// Kind (1 and 2 are SOCKS, 3 is HTTP), address, port, user.
fn proxy(b: &mut Builder, name: &str, [kind, at, port, user]: [&str; 4]) -> Option<Proxy> {
    if at.is_empty() || !matches!(kind, "1" | "2" | "3") {
        return None;
    }
    if check_host(at).is_err() || check_user(user).is_err() {
        b.warn(format!("{name}: its proxy could not be read; check it before connecting."));
        return None;
    }
    let host = at.to_string();
    let user = Some(user).filter(|u| !u.is_empty()).map(str::to_string);
    if user.is_some() {
        b.warn(password_warning(name));
    }
    let port = parse_port(port).ok();
    Some(if kind == "3" {
        Proxy::Http { host, port: port.unwrap_or(8080), user, password: None }
    } else {
        Proxy::Socks5 { host, port: port.unwrap_or(1080), user, password: None }
    })
}

/// "COM3", "/dev/ttyUSB0".
fn is_port(s: &str) -> bool {
    let com = s.len() > 3
        && s.is_char_boundary(3)
        && s.get(..3).is_some_and(|c| c.eq_ignore_ascii_case("com"))
        && s.get(3..).is_some_and(|n| n.chars().all(|c| c.is_ascii_digit()));
    com || s.starts_with("/dev/")
}

/// Only something that is clearly the path of a key.
fn is_key_path(s: &str) -> bool {
    let lower = s.to_lowercase();
    let file = lower.rsplit(['/', '\\']).next().unwrap_or_default();
    let is_path = file.len() < lower.len();
    let ending = [".ppk", ".pem", ".key", ".openssh", ".rsa", ".ed25519"].iter().any(|e| file.ends_with(e));
    is_path && (ending || (file.starts_with("id_") && !file.ends_with(".pub")))
}

fn expand(path: &str) -> String {
    [("_ProfileDir_", "~"), ("_DesktopDir_", "~/Desktop"), ("_DocumentsDir_", "~/Documents")]
        .iter()
        .fold(path.to_string(), |p, (word, folder)| p.replace(word, folder))
}
