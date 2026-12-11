// SPDX-License-Identifier: GPL-3.0-only
//! The profiles Shellglow comes with (ADR 0038 §4), in the order they are offered. Their ids are kept in hosts'
//! options and in policy, so an id is never renamed or reused.

use super::Rule;

/// A profile that comes with Shellglow.
pub struct BuiltIn {
    /// Kept in hosts and policy: never changes.
    pub id: &'static str,
    /// What the window calls it, in English; the window translates it.
    pub name: &'static str,
    /// What it is for, in English; the window translates it.
    pub description: &'static str,
    rules: fn() -> Vec<Rule>,
}

impl BuiltIn {
    #[must_use]
    pub fn rules(&self) -> Vec<Rule> {
        (self.rules)()
    }
}

fn rule(name: &str, pattern: &str, color: u8) -> Rule {
    Rule::new(name, pattern, color)
}

/// The rules every general profile begins with.
fn general() -> Vec<Rule> {
    vec![
        rule("error", r"(?i)\b(error|errors|fail(ed|ure)?|fatal|panic|denied|refused|critical)\b", 9),
        rule("warning", r"(?i)\b(warn(ing)?s?|deprecated|timeout|timed out)\b", 11),
        rule("good", r"(?i)\b(ok|success(ful(ly)?)?|passed|done|active|running|up)\b", 10),
        rule("info", r"(?i)\b(info|notice|debug)\b", 12),
        rule("ipv4", r"\b\d{1,3}(\.\d{1,3}){3}(:\d+)?(/\d+)?\b", 13),
    ]
}

fn none() -> Vec<Rule> {
    Vec::new()
}

fn shell() -> Vec<Rule> {
    let mut r = general();
    r.push(rule("flag", r"(^|\s)--?[A-Za-z][\w-]*", 14));
    r.push(rule("path", r"(^|\s)(/[\w.+-]+){2,}", 12));
    r
}

fn network() -> Vec<Rule> {
    let mut r = general();
    r.push(rule("down", r"(?i)\b(administratively down|down|err-disabled|shutdown)\b", 9));
    r.push(rule("port", r"\b(Gi|Te|Fa|Eth|Vlan|Lo|Po|GigabitEthernet|TenGigabitEthernet)[\d/.]+\b", 14));
    let mac = r"\b([0-9a-fA-F]{4}\.){2}[0-9a-fA-F]{4}\b|\b([0-9a-fA-F]{2}[:-]){5}[0-9a-fA-F]{2}\b";
    r.push(rule("mac", mac, 13));
    r
}

fn log() -> Vec<Rule> {
    let mut r = general();
    let time = r"\b\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}:\d{2}(\.\d+)?\b|\b\d{2}:\d{2}:\d{2}\b";
    r.push(rule("time", time, 8));
    r
}

fn sql() -> Vec<Rule> {
    let words = r"(?i)\b(select|insert|update|delete|from|where|join|left|inner|group by|order by|create|drop|alter|table|values|and|or|null)\b";
    vec![rule("keyword", words, 12)]
}

/// Every built-in profile, in the order they are offered.
pub static ALL: &[BuiltIn] = &[
    BuiltIn { id: "none", name: "None", description: "Nothing is coloured.", rules: none },
    BuiltIn {
        id: "standard",
        name: "Standard",
        description: "Errors, warnings, success words and addresses.",
        rules: general,
    },
    BuiltIn {
        id: "shell",
        name: "Shell",
        description: "Standard, with options and file paths.",
        rules: shell,
    },
    BuiltIn {
        id: "network",
        name: "Network gear",
        description: "Standard, with interfaces, link states and MAC addresses.",
        rules: network,
    },
    BuiltIn { id: "log", name: "Logs", description: "Standard, with times and dates.", rules: log },
    BuiltIn { id: "sql", name: "SQL", description: "SQL keywords.", rules: sql },
];

/// A built-in profile by its id.
#[must_use]
pub fn find(id: &str) -> Option<&'static BuiltIn> {
    ALL.iter().find(|b| b.id == id)
}

/// A built-in profile's rules; none for an id that isn't one.
#[must_use]
pub fn built_in(id: &str) -> Vec<Rule> {
    find(id).map(BuiltIn::rules).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::super::{Colour, Highlighter};
    use super::*;

    /// What a line gets under a profile: each coloured piece of text and its palette colour.
    fn marks(id: &str, line: &str) -> Vec<(String, u8)> {
        let (h, bad) = Highlighter::new(&built_in(id));
        assert!(bad.is_empty(), "{id}: {bad:?}");
        let chars: Vec<char> = line.chars().collect();
        let mut out: Vec<_> = h
            .spans(line)
            .into_iter()
            .map(|(r, s)| {
                let text: String = chars[r.clone()].iter().collect();
                let c = match s.fg {
                    Some(Colour::Palette(c)) => c,
                    _ => 255,
                };
                (r.start, text, c)
            })
            .collect();
        out.sort();
        out.into_iter().map(|(_, t, c)| (t, c)).collect()
    }
    fn m(pairs: &[(&str, u8)]) -> Vec<(String, u8)> {
        pairs.iter().map(|(t, c)| ((*t).to_string(), *c)).collect()
    }

    #[test]
    fn ids_never_change() {
        let ids: Vec<_> = ALL.iter().map(|b| b.id).collect();
        for kept in ["none", "standard", "shell", "network", "log", "sql"] {
            assert!(ids.contains(&kept), "{kept}");
        }
        let mut unique = ids.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), ids.len());
        assert!(built_in("no-such").is_empty() && built_in("none").is_empty());
    }

    // What the six first profiles did before ADR 0038, line by line: a change here must be meant.
    #[test]
    fn the_first_profiles_still_mark_what_they_marked() {
        let cases: &[(&str, &str, &[(&str, u8)])] = &[
            ("standard", "é ERROR at 10.0.0.1:22", &[("ERROR", 9), ("10.0.0.1:22", 13)]),
            ("standard", "terrors and errorless", &[]),
            ("standard", "Connection refused; Permission denied", &[("refused", 9), ("denied", 9)]),
            (
                "standard",
                "warning: deprecated, timed out",
                &[("warning", 11), ("deprecated", 11), ("timed out", 11)],
            ),
            (
                "standard",
                "OK done, tests passed, Successfully",
                &[("OK", 10), ("done", 10), ("passed", 10), ("Successfully", 10)],
            ),
            ("standard", "[INFO] debug notice", &[("INFO", 12), ("debug", 12), ("notice", 12)]),
            ("standard", "net 192.168.1.0/24 gw 192.168.1.1", &[("192.168.1.0/24", 13), ("192.168.1.1", 13)]),
            (
                "shell",
                "ls -la --color=auto /usr/local/bin",
                &[(" -la", 14), (" --color", 14), (" /usr/local/bin", 12)],
            ),
            ("network", "Gi1/0/1 is administratively down", &[("Gi1/0/1", 14), ("administratively down", 9)]),
            (
                "network",
                "aabb.ccdd.eeff 00:11:22:33:44:55",
                &[("aabb.ccdd.eeff", 13), ("00:11:22:33:44:55", 13)],
            ),
            (
                "log",
                "2026-12-11 10:00:01.5 started at 10:00:02",
                &[("2026-12-11 10:00:01.5", 8), ("10:00:02", 8)],
            ),
            (
                "sql",
                "SELECT a FROM t WHERE b IS NULL",
                &[("SELECT", 12), ("FROM", 12), ("WHERE", 12), ("NULL", 12)],
            ),
            ("none", "error 10.0.0.1", &[]),
        ];
        for (id, line, want) in cases {
            assert_eq!(marks(id, line), m(want), "{id}: {line}");
        }
    }
}
