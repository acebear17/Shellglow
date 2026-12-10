// SPDX-License-Identifier: GPL-3.0-only
//! Logins kept in password managers, matched to a host by its address (ADR 0025). Names, user names and
//! addresses only: never a value. The value is read through its reference when the person picks one.

use super::SecretName;
use crate::secret::SecretRef;
use std::collections::HashSet;
use std::net::IpAddr;

/// A login a password manager keeps, without its password.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Login {
    /// The registry's id of the manager that keeps it (`passbolt`, `bitwarden`, `1password`).
    pub provider: &'static str,
    /// Where its password is: what a host keeps when it is linked to it.
    pub reference: SecretRef,
    pub label: String,
    pub username: Option<String>,
}

/// The longest address looked at: a host name is at most 253 characters, a URI with a path somewhat more.
const MOST_ADDRESS: usize = 2048;

/// The host an address names, as it is compared: without its scheme (`ssh://`), user (`joe@`), port, path,
/// query or fragment; a host name in lower case, without a final dot; an IP address as the standard writes
/// it (`[::1]` and `::1` alike). `None` when nothing is left.
pub fn host_of(address: &str) -> Option<String> {
    split(address).map(|(host, _)| host)
}

/// The port an address names (`ssh://web:2222`, `10.0.0.1:2222`, `[::1]:2222`); none when it names none, or
/// one that isn't a number.
pub fn port_of(address: &str) -> Option<u16> {
    split(address).and_then(|(_, port)| port)
}

/// The host an address names, as [`host_of`] gives it, and its port when it names one.
fn split(address: &str) -> Option<(String, Option<u16>)> {
    let a = address.trim();
    if a.is_empty() || a.len() > MOST_ADDRESS {
        return None;
    }
    let a = a.split_once("://").map_or(a, |(_, rest)| rest);
    let a = a.split(['/', '?', '#']).next().unwrap_or_default();
    // The user may hold an @ of its own: the host is after the last one.
    let a = a.rsplit('@').next().unwrap_or_default();
    let (host, port) = if let Some(rest) = a.strip_prefix('[') {
        let (host, after) = rest.split_once(']').unwrap_or((rest, ""));
        (host, after.strip_prefix(':'))
    } else if a.matches(':').count() == 1 {
        a.split_once(':').map_or((a, None), |(host, port)| (host, Some(port)))
    } else {
        // No port, or an IPv6 address written without brackets (which can't have one).
        (a, None)
    };
    let port = port.and_then(|p| p.trim().parse::<u16>().ok());
    let host = host.trim().trim_end_matches('.');
    if host.is_empty() || host.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    // An IPv6 address may name a zone (`%eth0`), which is the same address.
    let bare = host.split('%').next().unwrap_or(host);
    let host = match bare.parse::<IpAddr>() {
        Ok(ip) => ip.to_string(),
        Err(_) => host.to_lowercase(),
    };
    Some((host, port))
}

/// Whether two addresses name the same host.
pub fn same_host(a: &str, b: &str) -> bool {
    matches!((host_of(a), host_of(b)), (Some(a), Some(b)) if a == b)
}

/// Every login listed, each once, by name.
pub fn every(listed: &[(&'static str, SecretName)]) -> Vec<Login> {
    once_by_name(listed.iter())
}

fn once_by_name<'a>(listed: impl Iterator<Item = &'a (&'static str, SecretName)>) -> Vec<Login> {
    let mut seen: HashSet<&SecretRef> = HashSet::new();
    let mut all: Vec<Login> = Vec::new();
    for (provider, n) in listed {
        if !seen.insert(&n.reference) {
            continue;
        }
        all.push(Login {
            provider,
            reference: n.reference.clone(),
            label: n.label.clone(),
            username: n.username.clone().filter(|u| !u.trim().is_empty()),
        });
    }
    all.sort_by(|a, b| a.label.to_lowercase().cmp(&b.label.to_lowercase()).then(a.provider.cmp(b.provider)));
    all
}

/// The logins whose addresses name the host at `address`, reached on `port`: those for `user` first, then by
/// name. A saved address that names a port names that port only: two machines behind one address are told apart
/// by theirs.
pub fn matching(listed: &[(&'static str, SecretName)], address: &str, port: u16, user: &str) -> Vec<Login> {
    let Some(host) = host_of(address) else { return Vec::new() };
    let fits = |a: &String| split(a).is_some_and(|(h, p)| h == host && p.is_none_or(|p| p == port));
    let mut all = once_by_name(listed.iter().filter(|(_, n)| n.addresses.iter().any(fits)));
    let user = user.trim();
    // Stable: those for this user keep their order by name.
    all.sort_by_key(|l| user.is_empty() || l.username.as_deref() != Some(user));
    all
}

/// What a login is called where it is offered: its name, and the user name when it has one.
pub fn shown(login: &Login) -> String {
    match &login.username {
        Some(user) => format!("{} ({user})", login.label),
        None => login.label.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(label: &str, user: Option<&str>, addresses: &[&str]) -> (&'static str, SecretName) {
        let reference = SecretRef::Passbolt(format!("passbolt://{label}/password"));
        let mut n = SecretName::new(reference, label);
        n.username = user.map(str::to_string);
        n.addresses = addresses.iter().map(|a| (*a).to_string()).collect();
        ("passbolt", n)
    }

    #[test]
    fn the_host_is_read_out_of_any_way_an_address_is_written() {
        for (written, host) in [
            ("ssh://192.0.2.215", "192.0.2.215"),
            ("192.0.2.141", "192.0.2.141"),
            ("https://Web.Example.COM/login?next=1", "web.example.com"),
            ("ssh://joe@web.example.com:2222/home", "web.example.com"),
            ("admin@192.0.2.141", "192.0.2.141"),
            ("web.example.com:22", "web.example.com"),
            ("web.example.com.", "web.example.com"),
            ("ssh://[2001:DB8::1]:22", "2001:db8::1"),
            ("[2001:db8:0:0:0:0:0:1]", "2001:db8::1"),
            ("2001:db8::1", "2001:db8::1"),
            ("fe80::1%eth0", "fe80::1"),
            ("ssh://a@b@host.example", "host.example"),
            ("  10.0.0.1  ", "10.0.0.1"),
        ] {
            assert_eq!(host_of(written).as_deref(), Some(host), "{written}");
        }
        for nothing in ["", "   ", "ssh://", "joe@", "https:///path", "a b.example", "[]"] {
            assert_eq!(host_of(nothing), None, "{nothing:?}");
        }
    }

    #[test]
    fn only_the_same_host_matches() {
        assert!(same_host("ssh://192.0.2.215", "192.0.2.215"));
        assert!(same_host("WEB.example.com", "ssh://web.example.com:2222"));
        assert!(same_host("[::1]", "::1"));
        for (a, b) in [
            ("10.0.0.1", "10.0.0.10"),
            ("10.0.0.10", "10.0.0.1"),
            ("web.example.com", "web.example.co"),
            ("web.example.com", "example.com"),
            ("db.web.example.com", "web.example.com"),
            ("", ""),
        ] {
            assert!(!same_host(a, b), "{a} and {b}");
        }
    }

    #[test]
    fn logins_for_a_host_come_with_the_one_for_its_user_first() {
        let listed = vec![
            named("Another", Some("root"), &["192.0.2.141"]),
            named("Web backend login", Some("admin"), &["192.0.2.141"]),
            named("web-01", Some("deploy"), &["ssh://192.0.2.215"]),
            named("Near miss", Some("admin"), &["192.0.2.14"]),
            named("Nowhere", None, &[]),
        ];
        let found = matching(&listed, "192.0.2.141", 22, "admin");
        let labels: Vec<&str> = found.iter().map(|l| l.label.as_str()).collect();
        assert_eq!(labels, ["Web backend login", "Another"]);
        // Without a user, by name.
        let found = matching(&listed, "192.0.2.141", 22, "");
        let labels: Vec<&str> = found.iter().map(|l| l.label.as_str()).collect();
        assert_eq!(labels, ["Another", "Web backend login"]);
        let found = matching(&listed, "deploy@192.0.2.215", 22, "deploy");
        assert_eq!(found.len(), 1);
        assert_eq!(found.first().map(shown).as_deref(), Some("web-01 (deploy)"));
        assert!(matching(&listed, "", 22, "").is_empty());
        assert!(matching(&listed, "192.0.2.21", 22, "").is_empty());
    }

    #[test]
    fn a_port_in_a_saved_address_must_be_the_host_s_own() {
        // Two machines behind one address, told apart by their ports.
        let listed = vec![
            named("VM a", Some("root"), &["ssh://198.51.100.4:2222"]),
            named("VM b", Some("root"), &["198.51.100.4:2223"]),
            named("Any port", None, &["198.51.100.4"]),
            named("Web", None, &["https://198.51.100.4/login"]),
        ];
        let labels = |port| -> Vec<String> {
            matching(&listed, "198.51.100.4", port, "").into_iter().map(|l| l.label).collect()
        };
        assert_eq!(labels(2222), ["Any port", "VM a", "Web"]);
        assert_eq!(labels(2223), ["Any port", "VM b", "Web"]);
        assert_eq!(labels(22), ["Any port", "Web"]);
        assert_eq!(port_of("ssh://joe@[2001:db8::1]:2200/x"), Some(2200));
        assert_eq!(port_of("2001:db8::1"), None);
        assert_eq!(port_of("web.example.com"), None);
        assert_eq!(port_of("web.example.com:ssh"), None);
    }

    #[test]
    fn every_login_is_listed_once_by_name() {
        let mut listed = vec![named("b", None, &[]), named("A", Some(" "), &[]), named("c", None, &[])];
        listed.push(named("b", None, &[]));
        let all = every(&listed);
        let labels: Vec<&str> = all.iter().map(|l| l.label.as_str()).collect();
        assert_eq!(labels, ["A", "b", "c"]);
        // A blank user name is none.
        assert_eq!(all.first().and_then(|l| l.username.clone()), None);
    }
}
