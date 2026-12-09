// SPDX-License-Identifier: GPL-3.0-only
//! SuperPuTTY `Sessions.xml`.

use super::common::{
    Builder, check_host, check_user, default_label, password_warning, protocol_word, set_port,
};
use super::{Imported, tokens, xml};
use crate::model::{Host, Protocol, Serial, new_id};
use zeroize::Zeroizing;

/// Read a SuperPuTTY `Sessions.xml`.
pub fn import_superputty(text: &str) -> Imported {
    let mut b = Builder::default();
    match xml::parse(text) {
        Ok(root) => root.children.iter().filter(|n| n.name == "SessionData").for_each(|n| session(&mut b, n)),
        Err(e) => b.warn(format!("The file could not be read: {e}.")),
    }
    b.finish()
}

fn session(b: &mut Builder, node: &xml::Node) {
    let id = node.attr("SessionId");
    let (folder, last) = id.rsplit_once('/').unwrap_or(("", id));
    let label = if node.attr("SessionName").is_empty() { last } else { node.attr("SessionName") };
    let proto = node.attr("Proto").to_lowercase();
    let protocol = match proto.as_str() {
        "cygterm" | "mintty" | "wincmd" | "ps" => Some(Protocol::Shell),
        other => protocol_word(other),
    };
    let Some(protocol) = protocol else {
        b.warn(format!("{label}: sessions of this kind ({proto}) are not supported."));
        return;
    };
    let mut host = Host {
        id: new_id(),
        label: label.to_string(),
        address: node.attr("Host").trim().to_string(),
        protocol,
        ..Host::default()
    };
    let port = node.attr("Port").trim().parse::<u32>().unwrap_or(0);
    match protocol {
        Protocol::Serial => {
            host.serial = Some(Serial {
                port: std::mem::take(&mut host.address),
                baud: if port == 0 { 9600 } else { port },
                data_bits: 8,
                parity: "none".to_string(),
                stop_bits: 1,
                flow: "none".to_string(),
            });
        }
        Protocol::Shell => host.address.clear(),
        _ => {
            if let Err(e) = check_host(&host.address) {
                b.warn(format!("{label} was left out: {e}."));
                return;
            }
            set_port(&mut host, u16::try_from(port).ok());
        }
    }
    if proto == "raw" {
        host.extra.insert("raw".to_string(), "true".to_string());
    }
    let user = node.attr("Username").trim();
    if !user.is_empty() && check_user(user).is_ok() {
        host.options.username = Some(user.to_string());
    }
    if !node.attr("Password").is_empty() {
        b.warn(password_warning(label));
    }
    let args = Zeroizing::new(tokens(node.attr("ExtraArgs")).unwrap_or_default());
    let mut words = args.iter();
    while let Some(word) = words.next() {
        match word.as_str() {
            "-pw" => {
                words.next();
                b.warn(password_warning(label));
            }
            "-i" => host.options.key = b.key(label, words.next().map(String::as_str), None),
            "-C" => host.options.compression = Some(true),
            "-A" => host.options.agent_forwarding = Some(true),
            "-X" => host.options.x11_forwarding = Some(true),
            _ => {}
        }
    }
    if host.label.is_empty() {
        host.label = default_label(&host);
    }
    host.group = b.folder_path(folder);
    b.host(host);
}
