// SPDX-License-Identifier: GPL-3.0-only
//! Colours words a person looks for in output: errors, warnings, addresses (ADR 0038).
//!
//! Only how rows are drawn changes: the terminal's text, what is copied, what is recorded and what search finds
//! stay as the program wrote them. Rules are compiled once, when a profile is chosen, never per frame; a
//! [`RegexSet`] finds in one pass which rules can match a line, and only those are run.

pub mod builtin;
pub mod profiles;

pub use builtin::built_in;

use regex::RegexSet;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A colour a rule gives: one of the terminal theme's 256 (0-15 follow the theme), or an exact one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Colour {
    Palette(u8),
    Rgb(u8, u8, u8),
}

impl Colour {
    /// `#rrggbb`, or a palette number.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim();
        if let Some(hex) = s.strip_prefix('#') {
            if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            let v = u32::from_str_radix(hex, 16).ok()?;
            return Some(Self::Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8));
        }
        s.parse::<u8>().ok().map(Self::Palette)
    }
}

impl std::fmt::Display for Colour {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Palette(i) => write!(f, "{i}"),
            Self::Rgb(r, g, b) => write!(f, "#{r:02x}{g:02x}{b:02x}"),
        }
    }
}

// A palette colour is kept as a number, as rules always were; an exact one as `#rrggbb`.
impl Serialize for Colour {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Palette(i) => s.serialize_u8(*i),
            Self::Rgb(..) => s.serialize_str(&self.to_string()),
        }
    }
}

impl<'de> Deserialize<'de> for Colour {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            N(u64),
            S(String),
        }
        let bad = || serde::de::Error::custom("a colour is a number from 0 to 255 or #rrggbb");
        match Raw::deserialize(d).map_err(|_| bad())? {
            Raw::N(n) => u8::try_from(n).map(Self::Palette).map_err(|_| bad()),
            Raw::S(s) => Self::parse(&s).ok_or_else(bad),
        }
    }
}

/// How a rule's pattern is read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// A regular expression (Rust `regex` syntax: no look-around, no back-references, so no slow cases).
    #[default]
    Regex,
    /// The exact text.
    Literal,
}

fn yes() -> bool {
    true
}
fn is_true(b: &bool) -> bool {
    *b
}
fn is_false(b: &bool) -> bool {
    !*b
}
fn is_zero(n: &u8) -> bool {
    *n == 0
}
fn is_regex(m: &Mode) -> bool {
    *m == Mode::Regex
}

/// A rule: what to look for and how its matches are drawn. Only `name`, `pattern` and `color` were kept before
/// ADR 0038; every field added since has a default that reads such a rule the way it always worked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    pub pattern: String,
    #[serde(default, skip_serializing_if = "is_regex")]
    pub mode: Mode,
    /// Only where the match is a whole word: no letter, digit or `_` just before or after it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub whole_word: bool,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub case_sensitive: bool,
    /// Which capture group is coloured: 0 for the whole match.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub group: u8,
    /// The text's colour; none leaves it as it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<Colour>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<Colour>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub bold: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub italic: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub underline: bool,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub enabled: bool,
    /// Text a program coloured itself keeps its colours: the rule only colours plain text. Off, the rule
    /// colours over the program's colours too (never over reversed text, which is how programs draw bars).
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub keep_program_colours: bool,
}

impl Rule {
    /// A regular expression rule that colours its matches with a palette colour, as built-in rules do.
    #[must_use]
    pub fn new(name: &str, pattern: &str, color: u8) -> Self {
        Self {
            name: name.into(),
            description: String::new(),
            pattern: pattern.into(),
            mode: Mode::Regex,
            whole_word: false,
            case_sensitive: true,
            group: 0,
            color: Some(Colour::Palette(color)),
            background: None,
            bold: false,
            italic: false,
            underline: false,
            enabled: true,
            keep_program_colours: true,
        }
    }
    fn style(&self) -> Style {
        Style {
            fg: self.color,
            bg: self.background,
            bold: self.bold,
            italic: self.italic,
            underline: self.underline,
            keep: self.keep_program_colours,
        }
    }
    /// The pattern as compiled: the text escaped, the word edges and the case added. A literal's word edges
    /// are checked on each match instead (see [`Highlighter::spans`]), so `-v` or `C++` can be whole words.
    fn compiled_pattern(&self) -> String {
        let p = match self.mode {
            Mode::Regex if self.whole_word => format!(r"\b(?:{})\b", self.pattern),
            Mode::Regex => self.pattern.clone(),
            Mode::Literal => regex::escape(&self.pattern),
        };
        if self.case_sensitive { p } else { format!("(?i){p}") }
    }
    /// Why the rule can't be used, if it can't: shown beside it, never fatal.
    pub fn check(&self) -> Result<(), String> {
        compile(self).map(|_| ())
    }
}

/// The most memory one rule's compiled pattern may take.
pub const SIZE_LIMIT: usize = 1 << 20;
/// The longest pattern a rule may have, in characters.
pub const MAX_PATTERN: usize = 1000;
/// How deeply groups and repeats may nest in a pattern.
const NEST_LIMIT: u32 = 64;
/// Longer lines are left plain: a minified file or a base64 blob is not worth a frame.
pub const MAX_LINE: usize = 2000;

fn compile(r: &Rule) -> Result<Compiled, String> {
    if r.pattern.is_empty() {
        return Err("the pattern is empty".into());
    }
    if r.pattern.chars().count() > MAX_PATTERN {
        return Err(format!("the pattern is longer than {MAX_PATTERN} characters"));
    }
    let rx = regex::RegexBuilder::new(&r.compiled_pattern())
        .size_limit(SIZE_LIMIT)
        .nest_limit(NEST_LIMIT)
        .build()
        .map_err(|e| match e {
            regex::Error::CompiledTooBig(_) => "the pattern is too large".to_string(),
            regex::Error::Syntax(s) => s
                .lines()
                .last()
                .unwrap_or("the pattern can't be read")
                .trim()
                .trim_start_matches("error: ")
                .to_string(),
            _ => "the pattern can't be read".to_string(),
        })?;
    let group = usize::from(r.group);
    if group >= rx.captures_len() {
        return Err(format!("the pattern has no group {}", r.group));
    }
    if rx.is_match("") {
        return Err("the pattern matches nothing at all".into());
    }
    Ok(Compiled { rx, group, edges: r.whole_word && r.mode == Mode::Literal, style: r.style() })
}

/// How a match is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub fg: Option<Colour>,
    pub bg: Option<Colour>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    /// Leave text a program coloured itself as it is.
    pub keep: bool,
}

#[derive(Clone)]
struct Compiled {
    rx: regex::Regex,
    group: usize,
    /// A match counts only with no word character just before and after it.
    edges: bool,
    style: Style,
}

fn word_char(c: Option<char>) -> bool {
    c.is_some_and(|c| c.is_alphanumeric() || c == '_')
}

#[derive(Clone)]
pub struct Highlighter {
    rules: Vec<Compiled>,
    /// Which rules can match a line, found in one pass; `None` when the set couldn't be built, and each rule
    /// is tried on its own instead.
    any: Option<RegexSet>,
}

impl Highlighter {
    /// Build from rules, in order: earlier rules win. Rules turned off are left out; bad ones are skipped and
    /// their names returned, and the others still work.
    pub fn new(rules: &[Rule]) -> (Self, Vec<String>) {
        let mut ok = Vec::new();
        let mut pats = Vec::new();
        let mut bad = Vec::new();
        for r in rules.iter().filter(|r| r.enabled) {
            match compile(r) {
                Ok(c) => {
                    pats.push(c.rx.as_str().to_string());
                    ok.push(c);
                }
                Err(_) => bad.push(r.name.clone()),
            }
        }
        // Each rule within the same limit as on its own.
        let limit = SIZE_LIMIT.saturating_mul(pats.len().max(1));
        let any = regex::RegexSetBuilder::new(&pats).size_limit(limit).nest_limit(NEST_LIMIT).build().ok();
        (Self { rules: ok, any }, bad)
    }
    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }
    /// Character spans of a line and how each is drawn; earlier rules win where two overlap.
    pub fn spans(&self, line: &str) -> Vec<(std::ops::Range<usize>, Style)> {
        if self.rules.is_empty()
            || line.is_empty()
            || line.len() > MAX_LINE
            || self.any.as_ref().is_some_and(|any| !any.is_match(line))
        {
            return Vec::new();
        }
        let matching: Vec<usize> = match &self.any {
            Some(any) => any.matches(line).into_iter().collect(),
            None => (0..self.rules.len()).collect(),
        };
        let mut out: Vec<(std::ops::Range<usize>, Style)> = Vec::new();
        for i in matching {
            let Some(c) = self.rules.get(i) else { continue };
            // Byte offsets become character counts, counted on from the last one rather than from the start.
            let (mut byte, mut chars) = (0usize, 0usize);
            let mut to_chars = |at: usize| {
                if at < byte {
                    (byte, chars) = (0, 0);
                }
                chars += line.get(byte..at).map_or(0, |s| s.chars().count());
                byte = at;
                chars
            };
            let mut add = |m: regex::Match<'_>, out: &mut Vec<(std::ops::Range<usize>, Style)>| {
                if m.is_empty()
                    || (c.edges
                        && (word_char(line.get(..m.start()).and_then(|s| s.chars().next_back()))
                            || word_char(line.get(m.end()..).and_then(|s| s.chars().next()))))
                {
                    return;
                }
                let start = to_chars(m.start());
                let r = start..to_chars(m.end());
                if !out.iter().any(|(o, _)| o.start < r.end && r.start < o.end) {
                    out.push((r, c.style));
                }
            };
            if c.group == 0 {
                for m in c.rx.find_iter(line) {
                    add(m, &mut out);
                }
            } else {
                for caps in c.rx.captures_iter(line) {
                    if let Some(m) = caps.get(c.group) {
                        add(m, &mut out);
                    }
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn colours(h: &Highlighter, line: &str) -> Vec<(std::ops::Range<usize>, u8)> {
        h.spans(line)
            .into_iter()
            .map(|(r, s)| {
                let c = match s.fg {
                    Some(Colour::Palette(c)) => c,
                    _ => 255,
                };
                (r, c)
            })
            .collect()
    }
    #[test]
    fn marks_errors_and_addresses_once() {
        let (h, bad) = Highlighter::new(&built_in("standard"));
        assert!(bad.is_empty());
        assert_eq!(colours(&h, "é ERROR at 10.0.0.1:22"), [(2..7, 9), (11..22, 13)]);
        assert!(h.spans("nothing here").is_empty());
        assert!(h.spans("terrors").is_empty());
    }
    #[test]
    fn bad_rules_are_reported_not_fatal() {
        let (h, bad) = Highlighter::new(&[Rule::new("x", "(", 1), Rule::new("y", "b", 2)]);
        assert_eq!(bad, ["x"]);
        assert_eq!(colours(&h, "abc"), [(1..2, 2)]);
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

    #[test]
    fn a_rule_kept_before_its_new_fields_reads_as_it_always_worked() {
        let old = r#"{"name":"error","pattern":"(?i)\\berror\\b","color":9}"#;
        let rule: Rule = serde_json::from_str(old).unwrap();
        assert_eq!(rule, Rule::new("error", r"(?i)\berror\b", 9));
        // And is written back the same way: nothing it didn't have.
        assert_eq!(serde_json::to_string(&rule).unwrap(), old);
    }
    #[test]
    fn colours_are_a_palette_number_or_an_exact_colour() {
        let j = r##"{"name":"x","pattern":"x","color":"#FF8000","background":200}"##;
        let r: Rule = serde_json::from_str(j).unwrap();
        assert_eq!((r.color, r.background), (Some(Colour::Rgb(255, 128, 0)), Some(Colour::Palette(200))));
        assert!(serde_json::to_string(&r).unwrap().contains(r##""color":"#ff8000""##));
        for bad in ["256", r##""#12345""##, r#""red""#, "-1", "true"] {
            let j = format!(r#"{{"name":"x","pattern":"x","color":{bad}}}"#);
            assert!(serde_json::from_str::<Rule>(&j).is_err(), "{bad}");
        }
        // A rule can't carry anything that isn't one of its fields: no scripts, no commands.
        assert!(serde_json::from_str::<Rule>(r#"{"name":"x","pattern":"x","run":"rm -rf /"}"#).is_err());
    }
    #[test]
    fn literal_text_whole_words_and_case() {
        let mut r = Rule::new("lit", "a.b", 1);
        r.mode = Mode::Literal;
        assert_eq!(colours(&Highlighter::new(std::slice::from_ref(&r)).0, "axb a.b"), [(4..7, 1)]);
        r.pattern = "err".into();
        r.whole_word = true;
        assert_eq!(
            colours(&Highlighter::new(std::slice::from_ref(&r)).0, "error err xerr err_x"),
            [(6..9, 1)]
        );
        r.case_sensitive = false;
        assert_eq!(colours(&Highlighter::new(std::slice::from_ref(&r)).0, "ERR Err"), [(0..3, 1), (4..7, 1)]);
        // A sign at the edge: still a word of its own, and only the text is coloured.
        r.pattern = "-v".into();
        assert_eq!(
            colours(&Highlighter::new(std::slice::from_ref(&r)).0, "ls -v x-v -vv -v"),
            [(3..5, 1), (14..16, 1)]
        );
        r.pattern = "C++".into();
        assert_eq!(colours(&Highlighter::new(&[r]).0, "C++ and C++x"), [(0..3, 1)]);
        // A pattern made a whole word.
        let mut w = Rule::new("w", "up|down", 2);
        w.whole_word = true;
        assert_eq!(colours(&Highlighter::new(&[w]).0, "up upper down"), [(0..2, 2), (9..13, 2)]);
    }
    #[test]
    fn only_the_capture_group_is_coloured() {
        let mut r = Rule::new("user", r"user=(\w+)", 3);
        r.group = 1;
        assert_eq!(
            colours(&Highlighter::new(std::slice::from_ref(&r)).0, "x user=ana user=bo"),
            [(7..10, 3), (16..18, 3)]
        );
        r.group = 2;
        assert_eq!(r.check(), Err("the pattern has no group 2".into()));
        // A group that took no part in a match colours nothing.
        let mut o = Rule::new("opt", r"a(b)?", 4);
        o.group = 1;
        assert_eq!(colours(&Highlighter::new(&[o]).0, "a ab"), [(3..4, 4)]);
    }
    #[test]
    fn overlapping_rules_go_by_order() {
        let (first, second) = (Rule::new("a", "abc", 1), Rule::new("b", "bcd", 2));
        let both = [first.clone(), second.clone()];
        assert_eq!(colours(&Highlighter::new(&both).0, "abcd bcd"), [(0..3, 1), (5..8, 2)]);
        assert_eq!(colours(&Highlighter::new(&[second, first]).0, "abcd bcd"), [(1..4, 2), (5..8, 2)]);
    }
    #[test]
    fn rules_turned_off_and_bad_patterns_leave_the_others_working() {
        let mut off = Rule::new("off", "a", 1);
        off.enabled = false;
        let (h, bad) = Highlighter::new(&[off, Rule::new("bad", "(?<", 2), Rule::new("ok", "c", 3)]);
        assert_eq!(bad, ["bad"]);
        assert_eq!(colours(&h, "abc"), [(2..3, 3)]);
        for (pattern, why) in [
            ("", "the pattern is empty"),
            ("x*", "the pattern matches nothing at all"),
            (r"\w{1000}{1000}", "the pattern is too large"),
        ] {
            assert_eq!(Rule::new("r", pattern, 1).check(), Err(why.into()), "{pattern}");
        }
        assert!(Rule::new("r", &"a".repeat(MAX_PATTERN + 1), 1).check().is_err());
        assert!(Rule::new("r", &format!("{}a{}", "(".repeat(70), ")".repeat(70)), 1).check().is_err());
        assert!(Rule::new("r", "(unclosed", 1).check().unwrap_err().contains("unclosed"));
    }
    #[test]
    fn styles_travel_with_the_span() {
        let mut r = Rule::new("s", "x", 1);
        (r.background, r.bold, r.italic, r.underline, r.keep_program_colours) =
            (Some(Colour::Rgb(1, 2, 3)), true, true, true, false);
        let s = Highlighter::new(&[r]).0.spans("x").first().unwrap().1;
        let want = Style {
            fg: Some(Colour::Palette(1)),
            bg: Some(Colour::Rgb(1, 2, 3)),
            bold: true,
            italic: true,
            underline: true,
            keep: false,
        };
        assert_eq!(s, want);
    }
    #[test]
    fn spans_count_characters_not_bytes() {
        let (h, _) = Highlighter::new(&[Rule::new("x", "ok", 2)]);
        assert_eq!(colours(&h, "漢字 ok é ok 🙂 ok"), [(3..5, 2), (8..10, 2), (13..15, 2)]);
        assert!(h.spans(&"ok ".repeat(MAX_LINE)).is_empty());
    }
}
