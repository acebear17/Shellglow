// SPDX-License-Identifier: GPL-3.0-only
//! SecureCRT's XML export.

use super::common::{
    Builder, Hop, check_host, check_user, password_warning, protocol_word, set_port, split_host_port,
    split_user,
};
use super::{Imported, xml};
use crate::model::{Host, Protocol, Serial, new_id};

/// Read SecureCRT's exported settings.
pub fn import_securecrt(text: &str) -> Imported {
    let mut b = Builder::default();
    match xml::parse(text) {
        Ok(root) => {
            for top in root.children.iter().filter(|n| n.attr("name") == "Sessions") {
                walk(&mut b, top, &mut Vec::new());
            }
        }
        Err(e) => b.warn(format!("The file could not be read: {e}.")),
    }
    b.finish()
}

fn walk(b: &mut Builder, node: &xml::Node, path: &mut Vec<String>) {
    for child in node.children.iter().filter(|n| n.name == "key") {
        let name = child.attr("name").to_string();
        if field(child, "Hostname").is_some() || field(child, "Protocol Name").is_some() {
            // "Default" holds the template new sessions start from.
            if !path.is_empty() || name != "Default" {
                session(b, child, &name, path);
            }
        } else {
            path.push(name);
            b.folder(path);
            walk(b, child, path);
            path.pop();
        }
    }
}

/// A named value; `None` when missing or empty.
fn field<'a>(node: &'a xml::Node, name: &str) -> Option<&'a str> {
    let found = node.children.iter().find(|c| c.name != "key" && c.attr("name") == name)?;
    Some(found.text.trim()).filter(|t| !t.is_empty())
}

fn number<T: std::str::FromStr>(node: &xml::Node, name: &str) -> Option<T> {
    field(node, name)?.parse().ok()
}

fn serial(node: &xml::Node) -> Serial {
    Serial {
        port: field(node, "Com Port").unwrap_or_default().to_string(),
        baud: number(node, "Baud Rate").unwrap_or(9600),
        data_bits: number(node, "Data Bits").unwrap_or(8),
        parity: match number(node, "Parity") {
            Some(1) => "odd",
            Some(2) => "even",
            _ => "none",
        }
        .to_string(),
        stop_bits: if number(node, "Stop Bits") == Some(2) { 2 } else { 1 },
        flow: "none".to_string(),
    }
}

/// Set the address, port and user from the session.
fn place(host: &mut Host, node: &xml::Node, kind: &str) -> Result<(), String> {
    let (user, rest) = split_user(field(node, "Hostname").unwrap_or_default());
    let (address, port) = split_host_port(rest)?;
    check_host(&address)?;
    host.address = address;
    let saved = match host.protocol {
        Protocol::Ssh | Protocol::Sftp => {
            number(node, &format!("[{}] Port", kind.to_uppercase())).or_else(|| number(node, "[SSH2] Port"))
        }
        _ => number(node, "Port"),
    };
    set_port(host, port.or(saved));
    host.options.username =
        field(node, "Username").or(user).filter(|u| check_user(u).is_ok()).map(str::to_string);
    Ok(())
}

fn session(b: &mut Builder, node: &xml::Node, name: &str, path: &[String]) {
    let kind = field(node, "Protocol Name").unwrap_or("SSH2");
    let Some(protocol) = protocol_word(kind.split('/').next().unwrap_or(kind)) else {
        b.warn(format!("{name}: sessions of this kind ({kind}) are not supported."));
        return;
    };
    let mut host = Host { id: new_id(), label: name.to_string(), protocol, ..Host::default() };
    if protocol == Protocol::Serial {
        host.serial = Some(serial(node));
    } else if let Err(e) = place(&mut host, node, kind) {
        b.warn(format!("{name} was left out: {e}."));
        return;
    }
    if kind.eq_ignore_ascii_case("raw") {
        host.extra.insert("raw".to_string(), "true".to_string());
    }
    if ["Password", "Password V2", "Passphrase"].iter().any(|f| field(node, f).is_some()) {
        b.warn(password_warning(name));
    }
    let key = field(node, "Identity Filename V2").or_else(|| field(node, "Identity Filename"));
    host.options.key = b.key(name, key, None);
    match field(node, "Firewall Name") {
        None | Some("None") => {}
        Some(f) => match f.strip_prefix("Session:") {
            Some(target) => b.via(&host.id, vec![Hop::Named(target.replace('\\', "/"))]),
            None => b.warn(format!("{name}: its proxy ({f}) is not part of the file. Set it up again.")),
        },
    }
    host.group = b.folder(path);
    let full: Vec<&str> = path.iter().map(String::as_str).chain([name]).collect();
    b.name(&full.join("/"), &host.id);
    b.host(host);
}
