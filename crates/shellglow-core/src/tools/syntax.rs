// SPDX-License-Identifier: GPL-3.0-only
//! Simple syntax colouring: which parts of a text are comments, strings, keywords and so on.

use std::ops::Range;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
    #[default]
    Plain,
    Shell,
    Python,
    Json,
    Yaml,
    Toml,
    Ini,
    Rust,
    Sql,
    /// `sshd_config`, `nginx.conf` and the like: a word, then its value.
    Conf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Comment,
    Text,
    Number,
    Keyword,
    /// `true`, `None`, `NULL`...
    Constant,
    Key,
    Section,
    Variable,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Comment => "comment",
            Self::Text => "text",
            Self::Number => "number",
            Self::Keyword => "keyword",
            Self::Constant => "constant",
            Self::Key => "key",
            Self::Section => "section",
            Self::Variable => "variable",
        }
    }
}

/// A coloured stretch of bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub range: Range<usize>,
    pub kind: Kind,
}

impl Language {
    /// Guess from the file's name, then from its first line.
    pub fn detect(name: &str, first_line: &str) -> Self {
        let name = name.rsplit(['/', '\\']).next().unwrap_or_default().to_ascii_lowercase();
        let ending = name.rsplit_once('.').map_or("", |(_, ending)| ending);
        match ending {
            "sh" | "bash" | "zsh" | "ksh" | "profile" | "bashrc" | "zshrc" => return Self::Shell,
            "py" | "pyw" => return Self::Python,
            "json" | "jsonc" => return Self::Json,
            "yml" | "yaml" => return Self::Yaml,
            "toml" => return Self::Toml,
            "ini" | "cfg" | "service" | "timer" | "socket" | "desktop" | "properties" | "env"
            | "editorconfig" => {
                return Self::Ini;
            }
            "rs" => return Self::Rust,
            "sql" => return Self::Sql,
            "conf" => return Self::Conf,
            _ => {}
        }
        if name.ends_with("_config") || matches!(name.as_str(), "config" | "hosts" | "fstab" | "known_hosts")
        {
            return Self::Conf;
        }
        if let Some(program) = first_line.strip_prefix("#!") {
            if program.contains("python") {
                return Self::Python;
            }
            if program.contains("sh") {
                return Self::Shell;
            }
        }
        Self::Plain
    }

    fn rules(self) -> Rules {
        let plain = Rules::default();
        match self {
            Self::Plain => plain,
            Self::Shell => Rules {
                comments: &["#"],
                comment_after_space: true,
                strings: &[("\"", true, true), ("'", false, true), ("`", true, true)],
                variables: true,
                keywords: &[
                    "if", "then", "else", "elif", "fi", "for", "while", "until", "do", "done", "case",
                    "esac", "in", "function", "return", "exit", "break", "continue", "local", "export",
                    "readonly", "declare", "set", "unset", "source", "shift", "trap", "select", "time",
                ],
                constants: &["true", "false"],
                ..plain
            },
            Self::Python => Rules {
                comments: &["#"],
                strings: &[
                    ("\"\"\"", true, true),
                    ("'''", true, true),
                    ("\"", true, false),
                    ("'", true, false),
                ],
                keywords: &[
                    "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del",
                    "elif", "else", "except", "finally", "for", "from", "global", "if", "import", "in", "is",
                    "lambda", "match", "nonlocal", "not", "or", "pass", "raise", "return", "try", "while",
                    "with", "yield",
                ],
                constants: &["True", "False", "None", "self"],
                ..plain
            },
            Self::Json => Rules {
                strings: &[("\"", true, false)],
                keys: Keys::Json,
                constants: &["true", "false", "null"],
                ..plain
            },
            Self::Yaml => Rules {
                comments: &["#"],
                comment_after_space: true,
                strings: &[("\"", true, true), ("'", false, true)],
                keys: Keys::Before(':'),
                constants: &["true", "false", "null", "yes", "no", "on", "off"],
                ignore_case: true,
                ..plain
            },
            Self::Toml => Rules {
                comments: &["#"],
                strings: &[
                    ("\"\"\"", true, true),
                    ("'''", false, true),
                    ("\"", true, false),
                    ("'", false, false),
                ],
                keys: Keys::Before('='),
                sections: true,
                constants: &["true", "false", "inf", "nan"],
                ..plain
            },
            Self::Ini => Rules {
                comments: &["#", ";"],
                comment_at_line_start: true,
                strings: &[("\"", true, false)],
                keys: Keys::Before('='),
                sections: true,
                constants: &["true", "false", "yes", "no", "on", "off"],
                ignore_case: true,
                ..plain
            },
            Self::Rust => Rules {
                comments: &["//"],
                block: Some(("/*", "*/")),
                block_nests: true,
                strings: &[("\"", true, true)],
                rust: true,
                keywords: &[
                    "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum",
                    "extern", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut",
                    "pub", "ref", "return", "static", "struct", "super", "trait", "type", "union", "unsafe",
                    "use", "where", "while",
                ],
                constants: &["true", "false", "self", "Self", "None", "Some", "Ok", "Err"],
                ..plain
            },
            Self::Sql => Rules {
                comments: &["--"],
                block: Some(("/*", "*/")),
                strings: &[("'", false, true), ("\"", false, true), ("`", false, true)],
                ignore_case: true,
                keywords: &[
                    "add",
                    "all",
                    "alter",
                    "and",
                    "any",
                    "as",
                    "asc",
                    "begin",
                    "between",
                    "by",
                    "case",
                    "check",
                    "column",
                    "commit",
                    "constraint",
                    "create",
                    "cross",
                    "database",
                    "default",
                    "delete",
                    "desc",
                    "distinct",
                    "drop",
                    "else",
                    "end",
                    "except",
                    "exists",
                    "foreign",
                    "from",
                    "full",
                    "grant",
                    "group",
                    "having",
                    "if",
                    "in",
                    "index",
                    "inner",
                    "insert",
                    "intersect",
                    "into",
                    "is",
                    "join",
                    "key",
                    "left",
                    "like",
                    "limit",
                    "not",
                    "offset",
                    "on",
                    "or",
                    "order",
                    "outer",
                    "over",
                    "partition",
                    "primary",
                    "references",
                    "replace",
                    "returning",
                    "revoke",
                    "right",
                    "rollback",
                    "select",
                    "set",
                    "table",
                    "then",
                    "to",
                    "transaction",
                    "trigger",
                    "truncate",
                    "union",
                    "unique",
                    "update",
                    "using",
                    "values",
                    "view",
                    "when",
                    "where",
                    "with",
                ],
                constants: &["null", "true", "false"],
                ..plain
            },
            Self::Conf => Rules {
                comments: &["#"],
                comment_after_space: true,
                strings: &[("\"", true, false), ("'", false, false)],
                keys: Keys::FirstWord,
                variables: true,
                constants: &["yes", "no", "on", "off", "true", "false", "none"],
                ignore_case: true,
                ..plain
            },
        }
    }
}

#[derive(Clone, Copy, Default)]
enum Keys {
    #[default]
    None,
    /// A string followed by `:`.
    Json,
    /// Everything before this sign at the start of a line.
    Before(char),
    FirstWord,
}

#[derive(Clone, Copy, Default)]
struct Rules {
    comments: &'static [&'static str],
    /// The comment sign counts only at the start of a word.
    comment_after_space: bool,
    /// The comment sign counts only at the start of a line.
    comment_at_line_start: bool,
    block: Option<(&'static str, &'static str)>,
    block_nests: bool,
    /// Quote, whether `\` escapes, whether it may span lines. Longer quotes first.
    strings: &'static [(&'static str, bool, bool)],
    keywords: &'static [&'static str],
    constants: &'static [&'static str],
    ignore_case: bool,
    variables: bool,
    keys: Keys,
    sections: bool,
    rust: bool,
}

/// The coloured parts of `text`, in order and without overlaps. Everything else is plain.
pub fn highlight(text: &str, language: Language) -> Vec<Span> {
    if language == Language::Plain {
        return Vec::new();
    }
    let mut scan = Scan { text, at: 0, spans: Vec::new(), rules: language.rules() };
    scan.run();
    scan.spans
}

/// Spans cut at line ends: one list per line, with ranges counted from the start of that line.
pub fn by_line(text: &str, spans: &[Span]) -> Vec<Vec<Span>> {
    let mut lines = Vec::new();
    let mut spans = spans.iter().peekable();
    let mut start = 0;
    for line in text.split('\n') {
        let end = start + line.len();
        let mut here = Vec::new();
        while let Some(span) = spans.peek().filter(|s| s.range.start < end) {
            let range = span.range.start.max(start) - start..span.range.end.min(end) - start;
            if !range.is_empty() {
                here.push(Span { range, kind: span.kind });
            }
            if span.range.end > end {
                break;
            }
            spans.next();
        }
        lines.push(here);
        start = end + 1;
    }
    lines
}

struct Scan<'a> {
    text: &'a str,
    at: usize,
    spans: Vec<Span>,
    rules: Rules,
}

fn in_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

impl<'a> Scan<'a> {
    fn rest(&self) -> &'a str {
        self.text.get(self.at..).unwrap_or_default()
    }
    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }
    /// Colour up to `end` and go on from there.
    fn add(&mut self, end: usize, kind: Kind) {
        if end > self.at {
            self.spans.push(Span { range: self.at..end, kind });
            self.at = end;
        }
    }
    fn line_end(&self) -> usize {
        self.rest().find('\n').map_or(self.text.len(), |n| self.at + n)
    }
    fn skip_space(&mut self) {
        let rest = self.rest();
        self.at += rest.len() - rest.trim_start_matches([' ', '\t', '\r']).len();
    }

    fn run(&mut self) {
        let mut line_start = true;
        let mut previous = '\n';
        while self.at < self.text.len() {
            if line_start {
                line_start = false;
                self.skip_space();
                if self.start_of_line() {
                    previous = ' ';
                    continue;
                }
                previous = '\n';
            }
            let Some(c) = self.peek() else { break };
            let from = self.at;
            if c == '\n' {
                self.at += 1;
                line_start = true;
            } else if !(self.comment(previous)
                || self.string()
                || self.variable(c)
                || (!in_word(previous) && (self.number(c) || self.word(c))))
            {
                self.at += c.len_utf8();
            }
            previous = self.text.get(from..self.at).and_then(|t| t.chars().next_back()).unwrap_or(c);
        }
    }

    /// Sections and keys. True when something was coloured.
    fn start_of_line(&mut self) -> bool {
        let line = self.text.get(self.at..self.line_end()).unwrap_or_default();
        if self.rules.sections && line.starts_with('[') {
            let end = line.rfind(']').map_or(line.len(), |n| n + 1);
            self.add(self.at + end, Kind::Section);
            return true;
        }
        let starts_comment = self.rules.comments.iter().any(|c| line.starts_with(c));
        match self.rules.keys {
            Keys::Before(sign) if !starts_comment => {
                let mut rest = line;
                // YAML list items may start with a key.
                while sign == ':' && rest.starts_with("- ") {
                    rest = rest.get(2..).unwrap_or_default().trim_start();
                }
                let skip = line.len() - rest.len();
                let after_sign = |n: usize| rest.get(n + 1..).and_then(|r| r.chars().next());
                let found = rest
                    .match_indices(sign)
                    .map(|(n, _)| n)
                    .find(|n| sign != ':' || after_sign(*n).is_none_or(char::is_whitespace));
                let key = found.and_then(|n| rest.get(..n)).map(str::trim_end).unwrap_or_default();
                let quoted = key.starts_with(['"', '\'']);
                if key.is_empty() || key.contains(['{', '[', '#']) || (!quoted && key.contains(['"', '\''])) {
                    return false;
                }
                self.at += skip;
                self.add(self.at + key.len(), Kind::Key);
                true
            }
            Keys::FirstWord if !starts_comment => {
                let end = line.find(|c: char| !in_word(c) && c != '-' && c != '.').unwrap_or(line.len());
                self.add(self.at + end, Kind::Key);
                end > 0
            }
            _ => false,
        }
    }

    fn comment(&mut self, previous: char) -> bool {
        let rest = self.rest();
        if let Some((open, close)) = self.rules.block
            && rest.starts_with(open)
        {
            let mut depth = 0usize;
            let mut at = 0;
            let end = loop {
                let Some(here) = rest.get(at..).filter(|h| !h.is_empty()) else { break rest.len() };
                if here.starts_with(open) && (depth == 0 || self.rules.block_nests) {
                    depth += 1;
                    at += open.len();
                } else if here.starts_with(close) {
                    depth -= 1;
                    at += close.len();
                    if depth == 0 {
                        break at;
                    }
                } else {
                    at += here.chars().next().map_or(1, char::len_utf8);
                }
            };
            self.add(self.at + end, Kind::Comment);
            return true;
        }
        let allowed = match () {
            () if self.rules.comment_at_line_start => previous == '\n',
            () if self.rules.comment_after_space => previous.is_whitespace() || previous == ';',
            () => true,
        };
        if allowed && self.rules.comments.iter().any(|c| rest.starts_with(c)) {
            self.add(self.line_end(), Kind::Comment);
            return true;
        }
        false
    }

    fn string(&mut self) -> bool {
        let rest = self.rest();
        if self.rules.rust && self.rust_quote(rest) {
            return true;
        }
        let Some((quote, escapes, lines)) =
            self.rules.strings.iter().copied().find(|(q, ..)| rest.starts_with(q))
        else {
            return false;
        };
        let mut at = quote.len();
        let end = loop {
            let Some(here) = rest.get(at..).filter(|h| !h.is_empty()) else { break rest.len() };
            if here.starts_with(quote) {
                break at + quote.len();
            }
            let mut chars = here.chars();
            match chars.next() {
                Some('\n') if !lines => break at,
                Some('\\') if escapes => at += 1 + chars.next().map_or(0, char::len_utf8),
                c => at += c.map_or(1, char::len_utf8),
            }
        };
        let end = end.min(rest.len());
        let after = rest.get(end..).unwrap_or_default().trim_start();
        let key = matches!(self.rules.keys, Keys::Json) && after.starts_with(':');
        self.add(self.at + end, if key { Kind::Key } else { Kind::Text });
        true
    }

    /// Letters in quotes, lifetimes and raw strings.
    fn rust_quote(&mut self, rest: &str) -> bool {
        if let Some(inner) = rest.strip_prefix('\'') {
            let mut chars = inner.char_indices();
            let closes = match chars.next() {
                Some((_, '\\')) => chars.nth(1).and_then(|_| inner.get(2..)?.find('\'')).map(|n| n + 3),
                Some((_, c)) => chars.next().filter(|(_, c)| *c == '\'').map(|_| c.len_utf8() + 1),
                None => None,
            };
            let letters = inner.find(|c: char| !in_word(c)).unwrap_or(inner.len());
            match closes {
                Some(n) => self.add(self.at + 1 + n, Kind::Text),
                None => self.add(self.at + 1 + letters, Kind::Variable),
            }
            return true;
        }
        let raw = rest.strip_prefix('b').unwrap_or(rest);
        let Some(raw) = raw.strip_prefix('r') else { return false };
        let hashes = raw.len() - raw.trim_start_matches('#').len();
        let Some(body) = raw.get(hashes..).and_then(|r| r.strip_prefix('"')) else { return false };
        let before = self.text.get(..self.at).and_then(|t| t.chars().next_back());
        if before.is_some_and(in_word) {
            return false;
        }
        let close = format!("\"{}", "#".repeat(hashes));
        let start = rest.len() - body.len();
        let end = body.find(&close).map_or(rest.len(), |n| start + n + close.len());
        self.add(self.at + end, Kind::Text);
        true
    }

    fn variable(&mut self, c: char) -> bool {
        if !self.rules.variables || c != '$' {
            return false;
        }
        let after = self.rest().get(1..).unwrap_or_default();
        let size = match after.chars().next() {
            Some('{') => after.find(['}', '\n']).map_or(after.len(), |n| n + 1),
            Some(c) if c.is_ascii_digit() || "?$!#@*-".contains(c) => 1,
            Some(c) if in_word(c) => after.find(|c| !in_word(c)).unwrap_or(after.len()),
            _ => return false,
        };
        self.add(self.at + 1 + size, Kind::Variable);
        true
    }

    fn number(&mut self, c: char) -> bool {
        if !c.is_ascii_digit() {
            return false;
        }
        let rest = self.rest();
        let mut chars = rest.char_indices().peekable();
        let mut end = rest.len();
        while let Some((n, c)) = chars.next() {
            let next_digit = chars.peek().is_some_and(|(_, c)| c.is_ascii_digit());
            // A dot counts only before a digit, so `0..9` is two numbers.
            if !(in_word(c) || (c == '.' && next_digit)) {
                end = n;
                break;
            }
        }
        self.add(self.at + end, Kind::Number);
        true
    }

    fn word(&mut self, c: char) -> bool {
        if !in_word(c) {
            return false;
        }
        let rest = self.rest();
        let end = rest.find(|c| !in_word(c)).unwrap_or(rest.len());
        let word = rest.get(..end).unwrap_or_default();
        let has = |list: &[&str]| {
            list.iter()
                .any(|w| if self.rules.ignore_case { w.eq_ignore_ascii_case(word) } else { *w == word })
        };
        let kind = if has(self.rules.keywords) {
            Kind::Keyword
        } else if has(self.rules.constants) {
            Kind::Constant
        } else {
            self.at += end;
            return true;
        };
        self.add(self.at + end, kind);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(text: &str, language: Language) -> Vec<(&str, &'static str)> {
        let spans = highlight(text, language);
        let mut at = 0;
        for span in &spans {
            assert!(span.range.start >= at && !span.range.is_empty(), "{spans:?}");
            at = span.range.end;
        }
        spans.into_iter().map(|s| (&text[s.range], s.kind.name())).collect()
    }

    #[test]
    fn languages_are_guessed() {
        for (name, first, want) in [
            ("/etc/ssh/sshd_config", "", Language::Conf),
            ("C:\\x\\Main.RS", "", Language::Rust),
            (".bashrc", "", Language::Shell),
            ("run", "#!/usr/bin/env python3", Language::Python),
            ("run", "#!/bin/sh", Language::Shell),
            ("unit.service", "", Language::Ini),
            ("notes", "hello", Language::Plain),
            ("compose.yml", "", Language::Yaml),
        ] {
            assert_eq!(Language::detect(name, first), want, "{name}");
        }
    }

    #[test]
    fn shell() {
        assert_eq!(
            show("if [ \"$a\" ]; then # yes\n echo $HOME ${X:-1} a#b 'it' $? 12\nfi", Language::Shell),
            [
                ("if", "keyword"),
                ("\"$a\"", "text"),
                ("then", "keyword"),
                ("# yes", "comment"),
                ("$HOME", "variable"),
                ("${X:-1}", "variable"),
                ("'it'", "text"),
                ("$?", "variable"),
                ("12", "number"),
                ("fi", "keyword"),
            ]
        );
    }

    #[test]
    fn python() {
        assert_eq!(
            show(
                "def f(x):\n  \"\"\"doc\n 'x' \"\"\"\n  return None, 'a\\'b', 1.5e3 # end",
                Language::Python
            ),
            [
                ("def", "keyword"),
                ("\"\"\"doc\n 'x' \"\"\"", "text"),
                ("return", "keyword"),
                ("None", "constant"),
                ("'a\\'b'", "text"),
                ("1.5e3", "number"),
                ("# end", "comment"),
            ]
        );
    }

    #[test]
    fn data_files() {
        assert_eq!(
            show("{\"a\" : [1, \"b\\\"\", true]}", Language::Json),
            [("\"a\"", "key"), ("1", "number"), ("\"b\\\"\"", "text"), ("true", "constant")]
        );
        assert_eq!(
            show("- name: web#a # c\n  url: http://x:80\n  \"q\": 'z'\n# all: x\n", Language::Yaml),
            [
                ("name", "key"),
                ("# c", "comment"),
                ("url", "key"),
                ("80", "number"),
                ("\"q\"", "key"),
                ("'z'", "text"),
                ("# all: x", "comment"),
            ]
        );
        assert_eq!(
            show("[a.b]\nx = \"1#2\" # c\n", Language::Toml),
            [("[a.b]", "section"), ("x", "key"), ("\"1#2\"", "text"), ("# c", "comment")]
        );
        assert_eq!(
            show("; c\n[Unit]\nAfter = net#x\nBad=Yes", Language::Ini),
            [
                ("; c", "comment"),
                ("[Unit]", "section"),
                ("After", "key"),
                ("Bad", "key"),
                ("Yes", "constant")
            ]
        );
    }

    #[test]
    fn rust() {
        assert_eq!(
            show(
                "fn f<'a>(c: char) { c == 'x' || c == '\\''; for i in 0..9 {} r#\"a\"b\"# /* /* */ é */ }",
                Language::Rust
            ),
            [
                ("fn", "keyword"),
                ("'a", "variable"),
                ("'x'", "text"),
                ("'\\''", "text"),
                ("for", "keyword"),
                ("in", "keyword"),
                ("0", "number"),
                ("9", "number"),
                ("r#\"a\"b\"#", "text"),
                ("/* /* */ é */", "comment"),
            ]
        );
    }

    #[test]
    fn sql_and_conf() {
        assert_eq!(
            show("SELECT a1 FROM t WHERE x = 'it''s' AND y IS NULL -- c", Language::Sql),
            [
                ("SELECT", "keyword"),
                ("FROM", "keyword"),
                ("WHERE", "keyword"),
                ("'it'", "text"),
                ("'s'", "text"),
                ("AND", "keyword"),
                ("IS", "keyword"),
                ("NULL", "constant"),
                ("-- c", "comment"),
            ]
        );
        assert_eq!(
            show("# top\nPermitRootLogin no\nlog_format $host \"x\";", Language::Conf),
            [
                ("# top", "comment"),
                ("PermitRootLogin", "key"),
                ("no", "constant"),
                ("log_format", "key"),
                ("$host", "variable"),
                ("\"x\"", "text"),
            ]
        );
    }

    #[test]
    fn unfinished_and_odd_text_is_fine() {
        for text in
            ["\"", "'", "/*", "r#\"", "$", "${", "'\\", "\\", "é'", "\"\\", "[", "a:", "=", "\"\"\"é", "'é"]
        {
            for language in [
                Language::Shell,
                Language::Python,
                Language::Json,
                Language::Yaml,
                Language::Toml,
                Language::Ini,
                Language::Rust,
                Language::Sql,
                Language::Conf,
                Language::Plain,
            ] {
                show(text, language);
            }
        }
    }

    #[test]
    fn spans_are_cut_into_lines() {
        let text = "x\n\"\"\"a\nbc\"\"\" # d\n";
        let lines = by_line(text, &highlight(text, Language::Python));
        assert_eq!(lines.len(), 4);
        assert!(lines[0].is_empty() && lines[3].is_empty());
        assert_eq!(lines[1], [Span { range: 0..4, kind: Kind::Text }]);
        assert_eq!(
            lines[2],
            [Span { range: 0..5, kind: Kind::Text }, Span { range: 6..9, kind: Kind::Comment }]
        );
    }
}
