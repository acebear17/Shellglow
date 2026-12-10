// SPDX-License-Identifier: GPL-3.0-only
//! mRemoteNG `confCons.xml`, when the file as a whole is not encrypted.

use super::common::{Builder, Hop, check_host, check_user, password_warning, protocol_word, set_port};
use super::{Imported, xml};
use crate::model::{Host, Protocol, new_id};

/// Read a `confCons.xml`.
pub fn import_mremoteng(text: &str) -> Imported {
    let mut b = Builder::default();
    match xml::parse(text) {
        Ok(root) if root.attr("FullFileEncryption").eq_ignore_ascii_case("true") => {
            b.warn("The whole file is encrypted. Export it again without encryption.");
        }
        Ok(root) => walk(&mut b, &root, &mut Vec::new()),
        Err(e) => b.warn(format!("The file could not be read: {e}.")),
    }
    b.finish()
}

/// A setting, taken from the nearest folder that does not inherit it itself.
fn value<'a>(node: &'a xml::Node, parents: &[&'a xml::Node], name: &str) -> &'a str {
    let flag = format!("Inherit{name}");
    let mut current = node;
    for parent in parents.iter().rev() {
        if !current.attr(&flag).eq_ignore_ascii_case("true") {
            break;
        }
        current = parent;
    }
    current.attr(name).trim()
}

/// `parents` holds the folders above, outermost first.
fn walk<'a>(b: &mut Builder, node: &'a xml::Node, parents: &mut Vec<&'a xml::Node>) {
    for child in node.children.iter().filter(|c| c.name == "Node") {
        if child.attr("Type") == "Container" {
            parents.push(child);
            let path: Vec<&str> = parents.iter().map(|p| p.attr("Name")).collect();
            b.folder(&path);
            walk(b, child, parents);
            parents.pop();
        } else {
            connection(b, child, parents);
        }
    }
}

fn connection(b: &mut Builder, node: &xml::Node, parents: &[&xml::Node]) {
    let get = |name| value(node, parents, name);
    let label = node.attr("Name");
    let kind = get("Protocol");
    let Some(protocol) = protocol_word(kind) else {
        b.warn(format!("{label}: connections of this kind ({kind}) are not supported."));
        return;
    };
    let mut host = Host {
        id: new_id(),
        label: label.to_string(),
        address: node.attr("Hostname").trim().to_string(),
        protocol,
        notes: node.attr("Descr").to_string(),
        ..Host::default()
    };
    if let Err(e) = check_host(&host.address) {
        b.warn(format!("{label} was left out: {e}."));
        return;
    }
    if protocol == Protocol::Browser {
        if !host.address.contains("://") {
            host.address = format!("{}://{}", kind.to_lowercase(), host.address);
        }
    } else {
        set_port(&mut host, get("Port").parse().ok());
    }
    if kind.eq_ignore_ascii_case("raw") {
        host.extra.insert("raw".to_string(), "true".to_string());
    }
    let user = get("Username");
    if !user.is_empty() && check_user(user).is_ok() {
        host.options.username = Some(user.to_string());
    }
    if !get("Domain").is_empty() && protocol == Protocol::Rdp {
        host.extra.insert("domain".to_string(), get("Domain").to_string());
    }
    if !get("Password").is_empty() {
        b.warn(password_warning(label));
    }
    let through = get("SSHTunnelConnectionName");
    if !through.is_empty() {
        b.via(&host.id, vec![Hop::Named(through.to_string())]);
    }
    let folder: Vec<&str> = parents.iter().map(|p| p.attr("Name")).collect();
    host.group = b.folder(&folder);
    b.name(label, &host.id);
    b.host(host);
}
