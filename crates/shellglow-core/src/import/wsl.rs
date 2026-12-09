// SPDX-License-Identifier: GPL-3.0-only
//! The list of Linux systems `wsl -l -q` prints.

use super::Imported;
use super::common::{Builder, decode_text};
use crate::model::{Host, Protocol, new_id};

const SYSTEMS: [&str; 10] =
    ["ubuntu", "debian", "fedora", "arch", "opensuse", "suse", "kali", "alpine", "oracle", "alma"];

/// Read the output of `wsl -l -q` (UTF-16LE) or `wsl -l`.
pub fn import_wsl(bytes: &[u8]) -> Imported {
    let mut b = Builder::default();
    for line in decode_text(bytes).lines() {
        let name = line.trim_matches(|c: char| c.is_whitespace() || c == '\0' || c == '*' || c == '\u{FEFF}');
        // `wsl -l` writes "(Default)" after one of them.
        let name = name.strip_suffix(')').and_then(|n| n.split_once(" (")).map_or(name, |(n, _)| n);
        let valid = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
        // Docker keeps its own systems in the list; they hold no shell to open.
        if !valid || name.starts_with('-') || name.to_lowercase().starts_with("docker-desktop") {
            continue;
        }
        let lower = name.to_lowercase();
        let os = SYSTEMS.into_iter().find(|os| lower.contains(os)).unwrap_or_default();
        b.host(Host {
            id: new_id(),
            label: name.to_string(),
            address: name.to_string(),
            protocol: Protocol::Wsl,
            os: os.to_string(),
            ..Host::default()
        });
    }
    b.finish()
}
