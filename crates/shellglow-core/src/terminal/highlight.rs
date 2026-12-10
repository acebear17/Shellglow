// SPDX-License-Identifier: GPL-3.0-only
//! Colours words a person looks for in output: errors, warnings, addresses.

use regex::RegexSet;

/// A rule: a pattern and the palette colour (0-15) its matches get.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Rule {
    pub name: String,
    pub pattern: String,
    pub color: u8,
}

#[derive(Clone)]
pub struct Highlighter {
    rules: Vec<(regex::Regex, u8)>,
    /// Which rules can match a line, found in one pass; `None` when the set couldn't be built, and each rule
    /// is tried on its own instead.
    any: Option<RegexSet>,
}

fn rule(name: &str, pattern: &str, color: u8) -> Rule {
    Rule { name: name.into(), pattern: pattern.into(), color }
}

/// The named rule sets: `none`, `standard`, `shell`, `network`, `log`, `sql`.
pub fn built_in(set: &str) -> Vec<Rule> {
    let mut r = vec![
        rule("error", r"(?i)\b(error|errors|fail(ed|ure)?|fatal|panic|denied|refused|critical)\b", 9),
        rule("warning", r"(?i)\b(warn(ing)?s?|deprecated|timeout|timed out)\b", 11),
        rule("good", r"(?i)\b(ok|success(ful(ly)?)?|passed|done|active|running|up)\b", 10),
        rule("info", r"(?i)\b(info|notice|debug)\b", 12),
        rule("ipv4", r"\b\d{1,3}(\.\d{1,3}){3}(:\d+)?(/\d+)?\b", 13),
    ];
    match set {
        "standard" => {}
        "shell" => {
            r.push(rule("flag", r"(^|\s)--?[A-Za-z][\w-]*", 14));
            r.push(rule("path", r"(^|\s)(/[\w.+-]+){2,}", 12));
        }
        "network" => {
            r.push(rule("down", r"(?i)\b(administratively down|down|err-disabled|shutdown)\b", 9));
            r.push(rule(
                "port",
                r"\b(Gi|Te|Fa|Eth|Vlan|Lo|Po|GigabitEthernet|TenGigabitEthernet)[\d/.]+\b",
                14,
            ));
            let mac = r"\b([0-9a-fA-F]{4}\.){2}[0-9a-fA-F]{4}\b|\b([0-9a-fA-F]{2}[:-]){5}[0-9a-fA-F]{2}\b";
            r.push(rule("mac", mac, 13));
        }
        "log" => {
            let time = r"\b\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}:\d{2}(\.\d+)?\b|\b\d{2}:\d{2}:\d{2}\b";
            r.push(rule("time", time, 8));
        }
        "sql" => {
            let words = r"(?i)\b(select|insert|update|delete|from|where|join|left|inner|group by|order by|create|drop|alter|table|values|and|or|null)\b";
            r = vec![rule("keyword", words, 12)];
        }
        _ => r.clear(),
    }
    r
}

/// The most memory one rule's compiled pattern may take.
const SIZE_LIMIT: usize = 1 << 20;

impl Highlighter {
    /// Build from rules; bad patterns are skipped and their names returned.
    pub fn new(rules: &[Rule]) -> (Self, Vec<String>) {
        let mut ok = Vec::new();
        let mut pats = Vec::new();
        let mut bad = Vec::new();
        for r in rules {
            match regex::RegexBuilder::new(&r.pattern).size_limit(SIZE_LIMIT).build() {
                Ok(rx) => {
                    ok.push((rx, r.color.min(15)));
                    pats.push(r.pattern.clone());
                }
                Err(_) => bad.push(r.name.clone()),
            }
        }
        // Each rule within the same limit as on its own.
        let limit = SIZE_LIMIT.saturating_mul(pats.len().max(1));
        let any = regex::RegexSetBuilder::new(&pats).size_limit(limit).build().ok();
        (Self { rules: ok, any }, bad)
    }
    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }
    /// Character spans of a line and the palette colour for each; earlier rules win.
    pub fn spans(&self, line: &str) -> Vec<(std::ops::Range<usize>, u8)> {
        if self.rules.is_empty()
            || line.is_empty()
            || line.len() > 2000
            || self.any.as_ref().is_some_and(|any| !any.is_match(line))
        {
            return Vec::new();
        }
        let matching: Vec<usize> = match &self.any {
            Some(any) => any.matches(line).into_iter().collect(),
            None => (0..self.rules.len()).collect(),
        };
        let mut out: Vec<(std::ops::Range<usize>, u8)> = Vec::new();
        for i in matching {
            let Some((rx, color)) = self.rules.get(i) else { continue };
            for m in rx.find_iter(line) {
                let start = line.get(..m.start()).map_or(0, |s| s.chars().count());
                let r = start..start + m.as_str().chars().count();
                if !out.iter().any(|(o, _)| o.start < r.end && r.start < o.end) {
                    out.push((r, *color));
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn marks_errors_and_addresses_once() {
        let (h, bad) = Highlighter::new(&built_in("standard"));
        assert!(bad.is_empty());
        assert_eq!(h.spans("é ERROR at 10.0.0.1:22"), [(2..7, 9), (11..22, 13)]);
        assert!(h.spans("nothing here").is_empty());
        assert!(h.spans("terrors").is_empty());
    }
    #[test]
    fn bad_rules_are_reported_not_fatal() {
        let (h, bad) = Highlighter::new(&[rule("x", "(", 1), rule("y", "b", 2)]);
        assert_eq!(bad, ["x"]);
        assert_eq!(h.spans("abc"), [(1..2, 2)]);
    }
    #[test]
    fn without_the_set_each_rule_is_tried_on_its_own() {
        let (h, _) = Highlighter::new(&built_in("standard"));
        assert!(h.any.is_some());
        let alone = Highlighter { any: None, ..h.clone() };
        for line in ["é ERROR at 10.0.0.1:22", "nothing here", "warning: x failed"] {
            assert_eq!(alone.spans(line), h.spans(line), "{line}");
        }
    }
    #[test]
    fn every_set_compiles() {
        for s in ["none", "standard", "shell", "network", "log", "sql"] {
            assert!(Highlighter::new(&built_in(s)).1.is_empty(), "{s}");
        }
    }
}
