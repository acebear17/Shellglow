// SPDX-License-Identifier: GPL-3.0-only
//! OpenSSH `known_hosts`.

use super::Imported;
use super::common::{Builder, clean};
use crate::model::{KnownHost, new_id};
use base64::Engine;

fn is_key_type(s: &str) -> bool {
    ["ssh-", "ecdsa-sha2-", "sk-ssh-", "sk-ecdsa-"].iter().any(|p| s.starts_with(p))
}

/// True for a line that can only be a known host.
pub(super) fn looks_like_entry(line: &str) -> bool {
    let mut words = line.split_whitespace();
    let first = match words.next() {
        Some("@revoked" | "@cert-authority") => words.next(),
        other => other,
    };
    first.is_some_and(|w| !w.starts_with('#'))
        && words.next().is_some_and(is_key_type)
        && words.next().is_some_and(|k| k.starts_with("AAAA"))
}

/// Read a `known_hosts` file. Hashed names are kept as they are; revoked keys and certificate
/// authorities are reported, not imported, so they can never turn into a trusted key.
pub fn import_known_hosts(text: &str) -> Imported {
    let mut b = Builder::default();
    for (number, line) in (1usize..).zip(text.lines()) {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut words = line.split_whitespace();
        let names = words.next().unwrap_or_default();
        if names.starts_with('@') {
            let host = clean(words.next().unwrap_or_default());
            b.warn(match names {
                "@revoked" => {
                    format!("Line {number}: the key for {host} is marked as revoked and was not imported.")
                }
                "@cert-authority" => {
                    format!("Line {number}: the certificate authority for {host} was not imported.")
                }
                _ => format!("Line {number}: the mark {} is not known.", clean(names)),
            });
            continue;
        }
        let (Some(algorithm), Some(key)) = (words.next(), words.next()) else {
            b.warn(format!("Line {number} is not a known host."));
            continue;
        };
        let engine = base64::engine::general_purpose::STANDARD;
        if !is_key_type(algorithm) || !engine.decode(key).is_ok_and(|k| k.len() > 8) {
            b.warn(format!("Line {number} does not hold a key Shellglow can read."));
            continue;
        }
        for name in names.split(',').filter(|n| !n.is_empty()) {
            if !name.starts_with("|1|") && name.contains(['*', '?', '!']) {
                b.warn(format!("Line {number}: the pattern {} was not imported.", clean(name)));
                continue;
            }
            let host = match name.strip_prefix('[').and_then(|n| n.strip_suffix("]:22")) {
                Some(plain) => plain.to_string(),
                None => name.to_string(),
            };
            b.out.known_hosts.push(KnownHost {
                id: new_id(),
                host,
                algorithm: algorithm.to_string(),
                key: key.to_string(),
                added: 0,
            });
        }
    }
    b.finish()
}
