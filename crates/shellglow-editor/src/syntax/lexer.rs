// SPDX-License-Identifier: GPL-3.0-only
//! The line lexer: one generic scanner, driven by a language's [`Lexical`] spec.
//!
//! [`lex_line`] reads one line (without its break) and the [`State`] the previous line ended in, writes the
//! line's spans and returns the state the line ends in. It never panics, runs in time linear in the line's
//! length, and counts columns in `char`s.

use super::{Language, Span, TokenKind};

/// The overall shape of a language's lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    /// Programming languages and shells: tokens anywhere.
    Code,
    /// `[section]` headers and `key = value` lines (INI, TOML, systemd, gitconfig).
    Ini,
    /// YAML: `key:` mappings, `- ` items, block scalars.
    Yaml,
    /// The first word of each statement is a directive (nginx, Apache, ssh_config, Dockerfile, Cisco IOS).
    Directive,
    /// XML and HTML.
    Markup,
    /// Markdown.
    Markdown,
    /// Log files: timestamps, levels, numbers.
    Log,
    /// No highlighting.
    Plain,
}

/// A kind of string literal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StringRule {
    pub open: &'static str,
    pub close: &'static str,
    /// The escape character, if the string has escapes.
    pub escape: Option<char>,
    /// Whether the string may continue on the next line.
    pub multiline: bool,
    /// Whether `$x` and `${...}` inside are variables.
    pub interpolate: bool,
}

impl StringRule {
    /// A single-line string with backslash escapes.
    pub const fn new(open: &'static str, close: &'static str) -> Self {
        Self { open, close, escape: Some('\\'), multiline: false, interpolate: false }
    }

    /// Without escapes.
    pub const fn raw(mut self) -> Self {
        self.escape = None;
        self
    }

    /// With another escape character.
    pub const fn escape(mut self, c: char) -> Self {
        self.escape = Some(c);
        self
    }

    pub const fn multiline(mut self) -> Self {
        self.multiline = true;
        self
    }

    pub const fn interpolate(mut self) -> Self {
        self.interpolate = true;
        self
    }
}

/// Word lists, each with the kind its words get.
pub type WordGroups = &'static [(TokenKind, &'static [&'static str])];

/// What a language's lexer needs to know. Start from [`Lexical::DEFAULT`] and set what differs.
#[derive(Clone, Copy, Debug)]
pub struct Lexical {
    pub mode: Mode,
    /// Words match regardless of ASCII case.
    pub ignore_case: bool,
    /// Known words anywhere: keywords, types, builtins, constants, log levels.
    pub words: WordGroups,
    /// Known words as the first word of a statement ([`Mode::Directive`], checked before `words`) or as a
    /// mapping key ([`Mode::Yaml`]).
    pub first_words: WordGroups,
    /// The kind of any other first word of a statement ([`Mode::Directive`]).
    pub first_word_kind: Option<TokenKind>,
    /// First words after which the rest of the line is a string (Cisco `description`).
    pub rest_is_string: &'static [&'static str],
    /// Punctuation after which a new statement starts ([`Mode::Directive`]).
    pub statement_separators: &'static str,
    /// Line comment openers.
    pub line_comments: &'static [&'static str],
    /// Line comment openers that count only as the first thing on a line.
    pub line_start_comments: &'static [&'static str],
    /// A line comment opener must start the line or follow whitespace (`#` in shells).
    pub comment_needs_space: bool,
    /// Block comment open/close pairs.
    pub block_comments: &'static [(&'static str, &'static str)],
    /// Block comments nest (Rust).
    pub nested_comments: bool,
    /// String literals, longest opener first.
    pub strings: &'static [StringRule],
    /// Identifiers that may prefix a string (`r`, `b`, `f`); one containing `r` makes the string raw.
    pub string_prefixes: &'static [&'static str],
    /// A quote right after a word is an apostrophe, not a string (`don't` in configs).
    pub quotes_start_words: bool,
    /// Extra characters that may start an identifier.
    pub ident_start: &'static str,
    /// Extra characters that may continue an identifier.
    pub ident_chars: &'static str,
    pub operators: &'static str,
    pub punctuation: &'static str,
    /// Keywords after which the next identifier names a function (`def`, `function`).
    pub function_def: &'static [&'static str],
    /// Keywords after which the next identifier names a type (`class`, `struct`).
    pub type_def: &'static [&'static str],
    /// An identifier followed by `(` is a function.
    pub function_calls: bool,
    /// A capitalised identifier is a type.
    pub capitalized_types: bool,
    /// `Type` words also match as prefixes followed by a digit (Cisco `GigabitEthernet0/1`).
    pub type_prefixes: bool,
    /// A string followed by `:` is a key (JSON).
    pub string_keys: bool,
    /// An identifier directly followed by `=` is a property (`key=value`).
    pub assign_property: bool,
    /// Spaces may stand between that identifier and its `=` (Terraform).
    pub assign_spaces: bool,
    /// An identifier followed by `:` is a property (CSS).
    pub colon_property: bool,
    /// `name!` is a macro call.
    pub macro_bang: bool,
    /// `'a` is a lifetime, `'a'` a character.
    pub lifetimes: bool,
    /// `#[...]` and `#![...]` are attributes.
    pub hash_attributes: bool,
    /// `/.../flags` where a value may start is a regular expression.
    pub regex_literals: bool,
    /// `-word` is an operator (`-eq`, `-and`).
    pub dash_operators: bool,
    /// An identifier with a `-` inside is a function (PowerShell cmdlets).
    pub dashed_functions: bool,
    /// `#fff` is a number.
    pub hash_colors: bool,
    /// Numbers may contain `.`, `:` and `-` (IP addresses, dates, times).
    pub loose_numbers: bool,
    /// `{{ ... }}` and `{% ... %}` are variables, also inside strings.
    pub jinja: bool,
    /// Lua `[[...]]`, `[==[...]==]` strings and `--[[...]]` comments.
    pub lua_long_brackets: bool,
    /// Heredocs: `<<EOF`, `<<-'EOF'`.
    pub heredocs: bool,
    /// `<<-` lets spaces stand before the closing word too (Terraform), not only tabs (shells).
    pub heredoc_spaces: bool,
    /// `r#"..."#` with any number of `#` (Rust).
    pub raw_hashes: bool,
    /// `$x`, `${x}`, `$1`, `$?`.
    pub dollar_vars: bool,
    /// `$env:NAME` (PowerShell scopes).
    pub dollar_scope: bool,
    /// `%NAME%`.
    pub percent_vars: bool,
    /// `%h`, `%i` (ssh and systemd specifiers).
    pub percent_tokens: bool,
    /// What `@name` is: a variable (SQL), a keyword (CSS `@media`) or an attribute (decorators).
    pub at_words: Option<TokenKind>,
    /// `:name` is a keyword (RouterOS `:local`).
    pub colon_keywords: bool,
    /// YAML anchors `&a`, aliases `*a` and tags `!t`.
    pub yaml_nodes: bool,
    /// A line starting with `/` names a menu path (RouterOS `/ip address`).
    pub slash_paths: bool,
    /// `<Name ...>` sections (Apache).
    pub angle_sections: bool,
}

impl Lexical {
    pub const DEFAULT: Lexical = Lexical {
        mode: Mode::Code,
        ignore_case: false,
        words: &[],
        first_words: &[],
        first_word_kind: None,
        rest_is_string: &[],
        statement_separators: "",
        line_comments: &[],
        line_start_comments: &[],
        comment_needs_space: false,
        block_comments: &[],
        nested_comments: false,
        strings: &[],
        string_prefixes: &[],
        quotes_start_words: false,
        ident_start: "",
        ident_chars: "",
        operators: "",
        punctuation: "",
        function_def: &[],
        type_def: &[],
        function_calls: false,
        capitalized_types: false,
        type_prefixes: false,
        string_keys: false,
        assign_property: false,
        assign_spaces: false,
        colon_property: false,
        macro_bang: false,
        lifetimes: false,
        hash_attributes: false,
        regex_literals: false,
        dash_operators: false,
        dashed_functions: false,
        hash_colors: false,
        loose_numbers: false,
        jinja: false,
        lua_long_brackets: false,
        heredocs: false,
        heredoc_spaces: false,
        raw_hashes: false,
        dollar_vars: false,
        dollar_scope: false,
        percent_vars: false,
        percent_tokens: false,
        at_words: None,
        colon_keywords: false,
        yaml_nodes: false,
        slash_paths: false,
        angle_sections: false,
    };
}

impl Default for Lexical {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// What is still open at the end of a line: the lexer's state between lines. At most eight bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct State(Inner);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
enum Inner {
    #[default]
    Normal,
    /// Inside block comment rule `rule`, `depth` levels deep beyond the first.
    Comment { rule: u8, depth: u32 },
    /// Inside a Lua long bracket of `level` `=` signs.
    LongBracket { level: u8, comment: bool },
    /// Inside multi-line string rule `rule`.
    Str { rule: u8, raw: bool },
    /// Inside a Rust raw string closed by a quote and `hashes` `#`.
    RawStr { hashes: u8 },
    /// Inside a heredoc whose delimiter hashes to `hash`.
    Heredoc { hash: u32, strip: Strip, raw: bool },
    /// Inside an XML/HTML tag, among its attributes.
    Tag,
    /// Inside `<![CDATA[`.
    Cdata,
    /// Inside a Markdown fenced code block.
    Fence { tick: bool, len: u8 },
    /// Inside a YAML block scalar whose parent sits at column `indent`.
    YamlBlock { indent: u16 },
}

/// What may stand before a heredoc's closing word.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Strip {
    Nothing,
    Tabs,
    Blanks,
}

impl State {
    /// The state at the start of a document.
    pub const INITIAL: State = State(Inner::Normal);

    /// Whether nothing is open.
    pub fn is_initial(self) -> bool {
        self.0 == Inner::Normal
    }
}

/// Lexes one line (without its line break) that starts in `state`. Clears `out` and fills it with the line's
/// spans, sorted and non-overlapping, in `char` columns. Returns the state the line ends in.
pub fn lex_line(lang: &Language, line: &str, state: State, out: &mut Vec<Span>) -> State {
    out.clear();
    if lang.lexical.mode == Mode::Plain {
        return State::INITIAL;
    }
    let mut scanner = Scanner {
        lex: &lang.lexical,
        s: line.chars().collect(),
        i: 0,
        out,
        after_value: false,
        seen: false,
        stmt: false,
        fn_next: false,
        type_next: false,
        heredoc: None,
        arithmetic: false,
        regex_failed: false,
        jinja_failed: [false; 2],
        finds: Vec::new(),
    };
    State(scanner.run(state.0))
}

/// 32-bit FNV-1a, for heredoc delimiters.
fn fnv(s: &str) -> u32 {
    s.bytes().fold(0x811c_9dc5, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193))
}

fn nchars(s: &str) -> usize {
    s.chars().count()
}

fn to_u8(n: usize) -> u8 {
    u8::try_from(n).unwrap_or(u8::MAX)
}

fn word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn word_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

/// `Some` when a construct is still open, which ends the line.
fn still_open(st: Inner) -> Option<Inner> {
    (st != Inner::Normal).then_some(st)
}

const MONTHS: [&str; 12] =
    ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

struct Scanner<'a> {
    lex: &'a Lexical,
    s: Vec<char>,
    i: usize,
    out: &'a mut Vec<Span>,
    /// The last token was a value, so a `/` divides and a `*` is not a YAML alias.
    after_value: bool,
    /// A token has been seen on this line.
    seen: bool,
    /// At the start of a statement ([`Mode::Directive`]).
    stmt: bool,
    fn_next: bool,
    type_next: bool,
    /// A heredoc opened on this line; its body starts on the next.
    heredoc: Option<Inner>,
    /// Inside a shell's `(( ... ))`, where `<<` shifts.
    arithmetic: bool,
    /// Nothing further on this line closes a regular expression, or a `{{` or `{%`: don't search again.
    regex_failed: bool,
    jinja_failed: [bool; 2],
    /// The last position found for a character (`None`: there is no more), so searches for closers stay linear.
    finds: Vec<(char, Option<usize>)>,
}

impl Scanner<'_> {
    // ----- helpers -------------------------------------------------------------------------------------------

    fn len(&self) -> usize {
        self.s.len()
    }

    fn c(&self, j: usize) -> Option<char> {
        self.s.get(j).copied()
    }

    fn cur(&self) -> Option<char> {
        self.c(self.i)
    }

    /// The character before `j`.
    fn before(&self, j: usize) -> Option<char> {
        j.checked_sub(1).and_then(|p| self.c(p))
    }

    fn is(&self, j: usize, want: char) -> bool {
        self.c(j) == Some(want)
    }

    fn ws_at(&self, j: usize) -> bool {
        self.c(j).is_some_and(char::is_whitespace)
    }

    /// Whether `j` is whitespace or the end of the line.
    fn gap_at(&self, j: usize) -> bool {
        self.c(j).is_none_or(char::is_whitespace)
    }

    /// Whether `pat` occurs at `j`.
    fn at(&self, j: usize, pat: &str) -> bool {
        pat.chars().zip(j..).all(|(p, k)| self.is(k, p))
    }

    /// The first position from `j` whose character fails `ok`.
    fn skip(&self, j: usize, ok: impl Fn(char) -> bool) -> usize {
        let mut k = j;
        while self.c(k).is_some_and(&ok) {
            k += 1;
        }
        k
    }

    /// Like [`skip`](Self::skip), over at most `max` characters.
    fn skip_max(&self, j: usize, max: usize, ok: impl Fn(char) -> bool) -> usize {
        let mut k = j;
        while k - j < max && self.c(k).is_some_and(&ok) {
            k += 1;
        }
        k
    }

    fn skip_ws(&self, j: usize) -> usize {
        self.skip(j, char::is_whitespace)
    }

    fn eat_ws(&mut self) {
        self.i = self.skip_ws(self.i);
    }

    /// `end` without the whitespace before it, but not before `start`.
    fn trim_end(&self, start: usize, end: usize) -> usize {
        let mut k = end;
        while k > start && self.ws_at(k - 1) {
            k -= 1;
        }
        k
    }

    fn push(&mut self, start: usize, end: usize, kind: TokenKind) {
        let end = end.min(self.s.len());
        let start = start.max(self.out.last().map_or(0, |l| l.end));
        if start >= end || kind == TokenKind::Plain {
            return;
        }
        match self.out.last_mut() {
            Some(last) if last.end == start && last.kind == kind => last.end = end,
            _ => self.out.push(Span { start, end, kind }),
        }
    }

    /// Marks a token from the cursor to `end` and moves past it.
    fn token(&mut self, end: usize, kind: TokenKind) {
        self.push(self.i, end, kind);
        self.i = end;
    }

    /// Marks everything from `start` to the end of the line.
    fn rest(&mut self, start: usize, kind: TokenKind) {
        let n = self.len();
        self.push(start, n, kind);
        self.i = n;
    }

    fn ident_start(&self, c: char) -> bool {
        word_start(c) || self.lex.ident_start.contains(c)
    }

    fn ident_char(&self, c: char) -> bool {
        word_char(c) || self.lex.ident_chars.contains(c)
    }

    fn collect(&self, start: usize, end: usize) -> String {
        self.s.get(start..end).unwrap_or_default().iter().collect()
    }

    /// The next `ch` from `from`. Searches for one character must not go backwards.
    fn find_char(&mut self, ch: char, from: usize) -> Option<usize> {
        let known = self.finds.iter().find(|(c, _)| *c == ch).map(|(_, p)| *p);
        match known {
            Some(None) => return None,
            Some(Some(p)) if p >= from => return Some(p),
            _ => {}
        }
        let found = (from..self.len()).find(|&k| self.is(k, ch));
        self.finds.retain(|(c, _)| *c != ch);
        self.finds.push((ch, found));
        found
    }

    fn eq_word(&self, a: &str, b: &str) -> bool {
        if self.lex.ignore_case { a.eq_ignore_ascii_case(b) } else { a == b }
    }

    fn in_list(&self, list: &[&str], word: &str) -> bool {
        list.iter().any(|w| self.eq_word(w, word))
    }

    fn lookup(&self, groups: WordGroups, word: &str) -> Option<TokenKind> {
        let numbered = |prefix: &&str| {
            word.strip_prefix(*prefix).is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit()))
        };
        groups
            .iter()
            .find(|(kind, list)| {
                self.in_list(list, word)
                    || (self.lex.type_prefixes && *kind == TokenKind::Type && list.iter().any(numbered))
            })
            .map(|(kind, _)| *kind)
    }

    // ----- driver --------------------------------------------------------------------------------------------

    fn run(&mut self, st: Inner) -> Inner {
        let end = match self.lex.mode {
            Mode::Plain => Inner::Normal,
            Mode::Markup => self.markup(st),
            Mode::Markdown => self.markdown(st),
            Mode::Yaml => self.yaml(st),
            Mode::Code | Mode::Ini | Mode::Directive | Mode::Log => {
                let continued = st != Inner::Normal;
                let st = self.resume(st);
                if st != Inner::Normal {
                    return st;
                }
                // What follows the end of a construct from an earlier line is ordinary code.
                match self.lex.mode {
                    Mode::Ini if !continued => self.ini(),
                    Mode::Directive if !continued => {
                        self.stmt = true;
                        self.code()
                    }
                    Mode::Log => {
                        self.timestamp();
                        self.code()
                    }
                    _ => self.code(),
                }
            }
        };
        match self.heredoc {
            Some(h) if end == Inner::Normal => h,
            _ => end,
        }
    }

    /// Continues a construct left open by the previous line. `Normal` once it closes on this line.
    fn resume(&mut self, st: Inner) -> Inner {
        self.seen = st != Inner::Normal;
        match st {
            Inner::Comment { rule, depth } => self.block_comment(rule, depth, 0),
            Inner::LongBracket { level, comment } => self.long_bracket(level, comment, 0),
            Inner::Str { rule, raw } => {
                let Some(r) = self.lex.strings.get(usize::from(rule)) else { return Inner::Normal };
                if self.string_body(r, 0, raw) {
                    self.after_value = true;
                    Inner::Normal
                } else {
                    st
                }
            }
            Inner::RawStr { hashes } => self.raw_string(hashes, 0),
            Inner::Heredoc { hash, strip, raw } => self.heredoc_line(hash, strip, raw),
            _ => Inner::Normal,
        }
    }

    // ----- generic tokens ------------------------------------------------------------------------------------

    fn code(&mut self) -> Inner {
        while self.i < self.len() {
            let start = self.i;
            if let Some(st) = self.step() {
                return st;
            }
            self.i = self.i.max(start + 1);
        }
        Inner::Normal
    }

    /// Lexes one token at the cursor. `Some(state)` ends the line in that state.
    fn step(&mut self) -> Option<Inner> {
        let lex = self.lex;
        let i = self.i;
        let c = self.cur()?;
        if c.is_whitespace() {
            self.i += 1;
            return None;
        }
        let first = !std::mem::replace(&mut self.seen, true);
        let stmt = std::mem::take(&mut self.stmt);

        // Comments first: long brackets before `--`, so `--[[` opens a block.
        if lex.lua_long_brackets {
            let comment = self.at(i, "--");
            let bracket = if comment { i + 2 } else { i };
            if let Some((level, end)) = self.long_bracket_at(bracket) {
                self.i = end;
                self.after_value = !comment;
                return still_open(self.long_bracket(level, comment, i));
            }
        }
        if self.line_comment_at(i, first) {
            self.rest(i, TokenKind::Comment);
            return None;
        }
        let blocks = lex.block_comments;
        if let Some((rule, (open, _))) = blocks.iter().enumerate().find(|(_, (o, _))| self.at(i, o)) {
            self.i = i + nchars(open);
            return still_open(self.block_comment(to_u8(rule), 0, i));
        }

        // Constructs that start with a character that could also be an operator or a quote.
        if let Some(end) = self.jinja_end(i) {
            self.token(end, TokenKind::Variable);
            self.after_value = true;
            return None;
        }
        if lex.hash_attributes && (self.at(i, "#[") || self.at(i, "#![")) {
            self.token(self.attribute_end(i), TokenKind::Attribute);
            return None;
        }
        if lex.heredocs && self.heredoc_start(i) {
            return None;
        }
        if lex.lifetimes && c == '\'' && self.c(i + 1).is_some_and(word_start) && !self.is(i + 2, '\'') {
            self.token(self.skip(i + 1, word_char), TokenKind::Variable);
            self.after_value = true;
            return None;
        }
        let apostrophe = lex.quotes_start_words && self.before(i).is_some_and(word_char);
        if !apostrophe && let Some((rule, r)) = self.string_rule_at(i) {
            self.i = i + nchars(r.open);
            return self.string(rule, r, i, false);
        }
        if let Some((end, kind)) = self.sigil(c, i) {
            self.token(end, kind);
            self.after_value = true;
            return None;
        }
        if lex.hash_colors && c == '#' {
            let end = self.skip_max(i + 1, 9, |c| c.is_ascii_hexdigit());
            if matches!(end - i - 1, 3 | 4 | 6 | 8) && !self.c(end).is_some_and(|c| self.ident_char(c)) {
                self.token(end, TokenKind::Number);
                return None;
            }
        }
        if lex.slash_paths && first && c == '/' {
            self.token(self.slash_path_end(i), TokenKind::Section);
            return None;
        }
        if lex.angle_sections && c == '<' {
            let name = if self.is(i + 1, '/') { i + 2 } else { i + 1 };
            if self.c(name).is_some_and(char::is_alphabetic) {
                self.token(name, TokenKind::Punctuation);
                self.token(self.skip(name, word_char), TokenKind::Tag);
                return None;
            }
        }

        if let Some(end) = self.number_end(c, i) {
            self.token(end, TokenKind::Number);
            self.after_value = true;
            return None;
        }
        if lex.dash_operators
            && c == '-'
            && self.c(i + 1).is_some_and(char::is_alphabetic)
            && !self.before(i).is_some_and(word_char)
        {
            self.token(self.skip(i + 1, word_char), TokenKind::Operator);
            self.after_value = false;
            return None;
        }
        if self.ident_start(c) {
            return self.ident(stmt);
        }
        if lex.regex_literals
            && c == '/'
            && !self.after_value
            && let Some(end) = self.regex_end(i)
        {
            self.token(end, TokenKind::Regex);
            self.after_value = true;
            return None;
        }
        if lex.operators.contains(c) {
            self.token(i + 1, TokenKind::Operator);
            self.after_value = false;
        } else if lex.punctuation.contains(c) {
            self.token(i + 1, TokenKind::Punctuation);
            self.after_value = ")]}".contains(c);
            self.stmt = lex.statement_separators.contains(c);
            if self.at(i, "((") {
                self.arithmetic = true;
            } else if self.at(i, "))") {
                self.arithmetic = false;
            }
        } else {
            self.i += 1;
        }
        None
    }

    fn line_comment_at(&self, i: usize, first: bool) -> bool {
        let lex = self.lex;
        let opens = |list: &[&str]| list.iter().any(|p| !p.is_empty() && self.at(i, p));
        let free = !lex.comment_needs_space || self.before(i).is_none_or(char::is_whitespace);
        (free && opens(lex.line_comments)) || (first && opens(lex.line_start_comments))
    }

    /// Scans a block comment from the cursor, marking from `start`.
    fn block_comment(&mut self, rule: u8, depth: u32, start: usize) -> Inner {
        let Some((open, close)) = self.lex.block_comments.get(usize::from(rule)) else {
            return Inner::Normal;
        };
        let mut depth = depth;
        while self.i < self.len() {
            if self.at(self.i, close) {
                self.i += nchars(close);
                if depth == 0 {
                    self.push(start, self.i, TokenKind::Comment);
                    return Inner::Normal;
                }
                depth -= 1;
            } else if self.lex.nested_comments && self.at(self.i, open) {
                self.i += nchars(open).max(1);
                depth = depth.saturating_add(1);
            } else {
                self.i += 1;
            }
        }
        self.rest(start, TokenKind::Comment);
        Inner::Comment { rule, depth }
    }

    /// Scans to just past `pat`, marking from `start`. False when the line ends first.
    fn until(&mut self, pat: &str, start: usize, kind: TokenKind) -> bool {
        match (self.i..self.len()).find(|&k| self.at(k, pat)) {
            Some(k) => {
                self.i = k + nchars(pat);
                self.push(start, self.i, kind);
                true
            }
            None => {
                self.rest(start, kind);
                false
            }
        }
    }

    /// A Lua long bracket at `j`: its level and where its text starts.
    fn long_bracket_at(&self, j: usize) -> Option<(u8, usize)> {
        if !self.is(j, '[') {
            return None;
        }
        let k = self.skip(j + 1, |c| c == '=');
        let level = u8::try_from(k - j - 1).ok()?;
        self.is(k, '[').then_some((level, k + 1))
    }

    fn long_bracket(&mut self, level: u8, comment: bool, start: usize) -> Inner {
        let kind = if comment { TokenKind::Comment } else { TokenKind::String };
        while self.i < self.len() {
            if self.is(self.i, ']') {
                let k = self.skip(self.i + 1, |c| c == '=');
                if k - self.i - 1 == usize::from(level) && self.is(k, ']') {
                    self.i = k + 1;
                    self.push(start, self.i, kind);
                    return Inner::Normal;
                }
            }
            self.i += 1;
        }
        self.rest(start, kind);
        Inner::LongBracket { level, comment }
    }

    /// Scans a Rust raw string's text from the cursor, marking from `start`.
    fn raw_string(&mut self, hashes: u8, start: usize) -> Inner {
        self.after_value = true;
        match self.raw_string_end(self.i, usize::from(hashes)) {
            Some(end) => {
                self.i = end;
                self.push(start, end, TokenKind::String);
                Inner::Normal
            }
            None => {
                self.rest(start, TokenKind::String);
                Inner::RawStr { hashes }
            }
        }
    }

    /// Just past the quote and `hashes` `#` that close a raw string whose text starts at `j`.
    fn raw_string_end(&self, j: usize, hashes: usize) -> Option<usize> {
        let mut k = j;
        while k < self.len() {
            if !self.is(k, '"') {
                k += 1;
                continue;
            }
            let end = self.skip_max(k + 1, hashes, |c| c == '#');
            if end - k - 1 == hashes {
                return Some(end);
            }
            k = end;
        }
        None
    }

    fn string_rule_at(&self, j: usize) -> Option<(u8, &'static StringRule)> {
        let strings: &'static [StringRule] = self.lex.strings;
        let found = strings.iter().enumerate().find(|(_, r)| !r.open.is_empty() && self.at(j, r.open));
        found.map(|(k, r)| (to_u8(k), r))
    }

    /// A string that started at `start` and whose text starts at the cursor.
    fn string(&mut self, rule: u8, r: &StringRule, start: usize, raw: bool) -> Option<Inner> {
        let mark = self.out.len();
        let closed = self.string_body(r, start, raw);
        self.after_value = true;
        if !closed {
            return r.multiline.then_some(Inner::Str { rule, raw });
        }
        if self.lex.string_keys && self.is(self.skip_ws(self.i), ':') {
            for s in self.out.iter_mut().skip(mark).filter(|s| s.kind == TokenKind::String) {
                s.kind = TokenKind::Property;
            }
        }
        None
    }

    /// Scans a string's text from the cursor up to and including its closer. True if it closes on this line.
    fn string_body(&mut self, r: &StringRule, start: usize, raw: bool) -> bool {
        let escape = if raw { None } else { r.escape };
        let mut seg = start;
        while let Some(c) = self.cur() {
            if self.at(self.i, r.close) {
                self.i += nchars(r.close);
                self.push(seg, self.i, TokenKind::String);
                return true;
            }
            let special = if Some(c) == escape {
                Some((self.escape_end(self.i), TokenKind::Escape))
            } else if r.interpolate && c == '$' {
                self.var_end(self.i).map(|e| (e, TokenKind::Variable))
            } else {
                self.jinja_end(self.i).map(|e| (e, TokenKind::Variable))
            };
            if let Some((end, kind)) = special {
                self.push(seg, self.i, TokenKind::String);
                self.token(end, kind);
                seg = end;
            } else {
                self.i += 1;
            }
        }
        self.rest(seg, TokenKind::String);
        false
    }

    /// The end of the escape sequence at `j`.
    fn escape_end(&self, j: usize) -> usize {
        let hex = |c: char| c.is_ascii_hexdigit();
        let k = j + 2;
        match self.c(j + 1) {
            None => j + 1,
            Some('x') => self.skip_max(k, 2, hex),
            Some('u') if self.is(k, '{') => {
                let e = self.skip_max(k + 1, 8, hex);
                if self.is(e, '}') { e + 1 } else { e }
            }
            Some('u') => self.skip_max(k, 4, hex),
            Some('U') => self.skip_max(k, 8, hex),
            Some('0'..='7') => self.skip_max(k, 2, |c| ('0'..='7').contains(&c)),
            Some(_) => k,
        }
    }

    /// The end of the `{{ ... }}` or `{% ... %}` at `j`, if it closes on this line.
    fn jinja_end(&mut self, j: usize) -> Option<usize> {
        if !self.lex.jinja || !self.is(j, '{') {
            return None;
        }
        let (close, block) = match self.c(j + 1) {
            Some('{') => ("}}", false),
            Some('%') => ("%}", true),
            _ => return None,
        };
        let [value_failed, block_failed] = self.jinja_failed;
        if if block { block_failed } else { value_failed } {
            return None;
        }
        let end = (j + 2..self.len()).find(|&k| self.at(k, close)).map(|k| k + 2);
        if end.is_none() {
            self.jinja_failed = [value_failed || !block, block_failed || block];
        }
        end
    }

    /// The end of the `$` variable at `j`, if there is one.
    fn var_end(&self, j: usize) -> Option<usize> {
        let n = self.c(j + 1)?;
        if n == '{' {
            return Some((self.skip(j + 2, |c| c != '}') + 1).min(self.len()));
        }
        if !self.lex.dollar_vars {
            return None;
        }
        if !word_start(n) {
            return (n.is_ascii_digit() || "@*#?$!-".contains(n)).then_some(j + 2);
        }
        let k = self.skip(j + 1, word_char);
        let scoped = self.lex.dollar_scope && self.is(k, ':') && self.c(k + 1).is_some_and(word_start);
        Some(if scoped { self.skip(k + 1, word_char) } else { k })
    }

    /// Words with a sigil: `$x`, `%X%`, `%h`, `@x`, `:x`, YAML `&a`, `*a` and `!t`.
    fn sigil(&self, c: char, i: usize) -> Option<(usize, TokenKind)> {
        let lex = self.lex;
        let next = self.c(i + 1);
        match c {
            '$' if lex.dollar_vars => self.var_end(i).map(|e| (e, TokenKind::Variable)),
            '%' => {
                let end = self.skip(i + 1, word_char);
                if lex.percent_vars && end > i + 1 && self.is(end, '%') {
                    Some((end + 1, TokenKind::Variable))
                } else if lex.percent_tokens && next.is_some_and(|n| n.is_alphabetic() || n == '%') {
                    Some((i + 2, TokenKind::Variable))
                } else {
                    None
                }
            }
            '@' => {
                let kind = lex.at_words?;
                let name = if self.is(i + 1, '@') { i + 2 } else { i + 1 };
                let dots = kind == TokenKind::Attribute;
                self.c(name)
                    .is_some_and(word_start)
                    .then(|| (self.skip(name, |c| self.ident_char(c) || (dots && c == '.')), kind))
            }
            ':' if lex.colon_keywords && next.is_some_and(char::is_alphabetic) => {
                Some((self.skip(i + 1, |c| self.ident_char(c)), TokenKind::Keyword))
            }
            '&' | '*' | '!'
                if lex.yaml_nodes && !self.after_value && self.before(i).is_none_or(|p| !word_char(p)) =>
            {
                let end = self.skip(i + 1, |c| !c.is_whitespace() && !",[]{}".contains(c));
                let kind = if c == '!' { TokenKind::Type } else { TokenKind::Variable };
                (end > i + 1).then_some((end, kind))
            }
            _ => None,
        }
    }

    /// The end of the number at `i`, if one starts there.
    fn number_end(&self, c: char, i: usize) -> Option<usize> {
        let before = self.before(i);
        let digit = |c: char| c.is_ascii_digit() || c == '_';
        let digit_at = |k: usize| self.c(k).is_some_and(|c| c.is_ascii_digit());
        let fraction = c == '.' && digit_at(i + 1) && before != Some('.');
        if !(c.is_ascii_digit() || fraction) || before.is_some_and(word_char) {
            return None;
        }
        let mut j = self.skip(i, digit);
        if self.is(j, '.') && digit_at(j + 1) {
            j = self.skip(j + 1, digit);
        }
        if matches!(self.c(j), Some('e' | 'E')) && matches!(self.c(j + 1), Some('+' | '-')) && digit_at(j + 2)
        {
            j = self.skip(j + 2, digit);
        }
        // Hex digits, exponents, suffixes and units: 0xff, 1e9, 10u32, 12px.
        j = self.skip(j, word_char);
        if self.lex.loose_numbers {
            while self.c(j).is_some_and(|c| ".:-".contains(c)) && self.c(j + 1).is_some_and(word_char) {
                j = self.skip(j + 1, word_char);
            }
            // The zone of a timestamp: 12:00:00+02:00.
            if self.is(j, '+') && digit_at(j + 1) {
                j = self.skip(j + 1, |c| digit(c) || c == ':');
            }
        }
        Some(j)
    }

    fn ident(&mut self, stmt: bool) -> Option<Inner> {
        let lex = self.lex;
        let start = self.i;
        let end = self.skip(start + 1, |c| self.ident_char(c));
        let word = self.collect(start, end);

        if lex.raw_hashes && matches!(word.as_str(), "r" | "br" | "cr") {
            let quote = self.skip(end, |c| c == '#');
            if self.is(quote, '"')
                && let Ok(hashes) = u8::try_from(quote - end)
            {
                self.i = quote + 1;
                return still_open(self.raw_string(hashes, start));
            }
        }
        if lex.string_prefixes.iter().any(|p| p.eq_ignore_ascii_case(&word))
            && let Some((rule, r)) = self.string_rule_at(end)
        {
            self.i = end + nchars(r.open);
            return self.string(rule, r, start, word.contains(['r', 'R']));
        }
        if stmt {
            let known = self.lookup(lex.first_words, &word).or_else(|| self.lookup(lex.words, &word));
            self.token(end, known.or(lex.first_word_kind).unwrap_or(TokenKind::Plain));
            self.after_value = true;
            if self.in_list(lex.rest_is_string, &word) {
                self.rest(self.skip_ws(end), TokenKind::String);
            }
            return None;
        }
        if lex.macro_bang && self.is(end, '!') && !self.is(end + 1, '=') {
            self.token(end + 1, TokenKind::Function);
            self.after_value = true;
            return None;
        }

        let fn_next = std::mem::take(&mut self.fn_next);
        let type_next = std::mem::take(&mut self.type_next);
        let next = self.skip_ws(end);
        let assigned = lex.assign_property
            && self.is(next, '=')
            && (next == end || lex.assign_spaces)
            && !matches!(self.c(next + 1), Some('=' | '>' | '~'));
        let mut chars = word.chars();
        let capitalized = chars.next().is_some_and(char::is_uppercase) && chars.any(char::is_lowercase);
        let kind = if fn_next {
            TokenKind::Function
        } else if type_next {
            TokenKind::Type
        } else if let Some(kind) = self.lookup(lex.words, &word) {
            kind
        } else if assigned || (lex.colon_property && self.is(next, ':') && !self.is(next + 1, ':')) {
            TokenKind::Property
        } else if (lex.function_calls && self.is(next, '(')) || (lex.dashed_functions && word.contains('-')) {
            TokenKind::Function
        } else if lex.capitalized_types && capitalized {
            TokenKind::Type
        } else {
            TokenKind::Plain
        };
        self.token(end, kind);
        // A value may start after a keyword (`return /x/`), not after a name.
        self.after_value = kind != TokenKind::Keyword;
        if kind == TokenKind::Keyword {
            self.fn_next = self.in_list(lex.function_def, &word);
            self.type_next = self.in_list(lex.type_def, &word);
        }
        None
    }

    /// The end of the `#[...]` at `i`.
    fn attribute_end(&self, i: usize) -> usize {
        let mut depth = 0usize;
        let mut j = i;
        while let Some(c) = self.c(j) {
            j += 1;
            match c {
                '"' => j = self.quoted_end(j),
                // A character, `']'`, and not a lifetime.
                '\'' if self.is(j, '\\') => j = self.skip(j + 2, |c| c != '\'') + 1,
                '\'' if self.is(j + 1, '\'') => j += 2,
                '[' => depth += 1,
                ']' if depth <= 1 => break,
                ']' => depth -= 1,
                _ => {}
            }
        }
        j.min(self.len())
    }

    /// Where the Rust string whose text starts at `j` ends, raw or not.
    fn quoted_end(&self, j: usize) -> usize {
        let quote = j - 1;
        let mut hashes = 0;
        while hashes < quote && self.is(quote - hashes - 1, '#') {
            hashes += 1;
        }
        if self.before(quote - hashes) == Some('r') {
            return self.raw_string_end(j, hashes).unwrap_or(self.len());
        }
        let mut k = j;
        while let Some(c) = self.c(k) {
            k += match c {
                '"' => return k + 1,
                '\\' => 2,
                _ => 1,
            };
        }
        self.len()
    }

    /// The end of the regular expression at `i`, if it closes on this line.
    fn regex_end(&mut self, i: usize) -> Option<usize> {
        if self.regex_failed {
            return None;
        }
        let mut j = i + 1;
        let mut class = false;
        loop {
            match self.c(j) {
                None => {
                    self.regex_failed = true;
                    return None;
                }
                Some('/') if !class => return Some(self.skip(j + 1, |c| c.is_ascii_alphabetic())),
                Some('\\') => j += 1,
                Some('[') => class = true,
                Some(']') => class = false,
                Some(_) => {}
            }
            j += 1;
        }
    }

    /// `<<EOF`, `<<-EOF`, `<<'EOF'` at `i`: marks it and remembers the body that starts on the next line.
    fn heredoc_start(&mut self, i: usize) -> bool {
        // `<<<` takes a string from the same line.
        if self.arithmetic || !self.at(i, "<<") || self.is(i + 2, '<') || self.before(i) == Some('<') {
            return false;
        }
        let strip = match self.c(i + 2) {
            Some('-') if self.lex.heredoc_spaces => Strip::Blanks,
            Some('-') => Strip::Tabs,
            Some('~') => Strip::Blanks,
            _ => Strip::Nothing,
        };
        let op_end = if strip == Strip::Nothing { i + 2 } else { i + 3 };
        let open = self.skip_ws(op_end);
        let quote = self.c(open).filter(|c| matches!(c, '\'' | '"'));
        let name = if quote.is_some() { open + 1 } else { open };
        if !self.c(name).is_some_and(word_start) {
            return false;
        }
        let name_end = self.skip(name, word_char);
        if quote.is_some() && self.c(name_end) != quote {
            return false;
        }
        let hash = fnv(&self.collect(name, name_end));
        self.token(op_end, TokenKind::Operator);
        self.i = open;
        self.token(if quote.is_some() { name_end + 1 } else { name_end }, TokenKind::String);
        self.after_value = true;
        // One body per line: with several heredocs on a line, the first is followed.
        self.heredoc.get_or_insert(Inner::Heredoc { hash, strip, raw: quote.is_some() });
        true
    }

    fn heredoc_line(&mut self, hash: u32, strip: Strip, raw: bool) -> Inner {
        let start = match strip {
            Strip::Nothing => 0,
            Strip::Tabs => self.skip(0, |c| c == '\t'),
            Strip::Blanks => self.skip_ws(0),
        };
        // The closing word is the whole line: with a space after it, it is text.
        let end = self.len();
        if end > start && fnv(&self.collect(start, end)) == hash {
            self.rest(0, TokenKind::String);
            return Inner::Normal;
        }
        let body = StringRule { open: "", close: "\0", escape: None, multiline: true, interpolate: !raw };
        // Never closes by itself: only the delimiter line ends a heredoc.
        while self.i < self.len() {
            let from = self.i;
            self.string_body(&body, from, true);
        }
        Inner::Heredoc { hash, strip, raw }
    }

    /// The end of the RouterOS menu path at `start`: `/ip firewall filter` up to the first command or argument.
    fn slash_path_end(&self, start: usize) -> usize {
        let path_char = |c: char| word_char(c) || c == '-' || c == '/';
        let mut end = self.skip(start, path_char);
        loop {
            let from = self.skip_ws(end);
            let to = self.skip(from, path_char);
            let word = self.collect(from, to);
            if to == from
                || !self.gap_at(to)
                || word.starts_with(|c: char| c.is_ascii_digit())
                || self.lookup(self.lex.words, &word).is_some()
            {
                return end;
            }
            end = to;
        }
    }

    // ----- INI, TOML, systemd, gitconfig ---------------------------------------------------------------------

    fn ini(&mut self) -> Inner {
        self.eat_ws();
        let i = self.i;
        if self.is(i, '[') {
            let close = self.skip(i, |c| c != ']');
            let end = if self.at(i, "[[") && self.at(close, "]]") { close + 2 } else { close + 1 };
            let after = self.skip_ws(end);
            // `[1, 2],` inside a TOML array is not a header.
            if end <= self.len() && (self.c(after).is_none() || self.line_comment_at(after, true)) {
                self.token(end, TokenKind::Section);
                self.i = after;
            }
        } else if let Some(eq) = self.ini_key(i) {
            self.token(self.trim_end(i, eq), TokenKind::Property);
            self.i = eq;
            self.token(eq + 1, TokenKind::Operator);
            self.seen = true;
        }
        self.code()
    }

    /// Where the `=` after a key at `i` is, if the line starts with a key.
    fn ini_key(&self, i: usize) -> Option<usize> {
        let mut quote = None;
        for j in i..self.len() {
            let c = self.c(j)?;
            match quote {
                Some(q) if c == q => quote = None,
                Some(_) => {}
                None if matches!(c, '"' | '\'') => quote = Some(c),
                None if c == '=' => return (j > i).then_some(j),
                None if "[{#;".contains(c) => return None,
                None => {}
            }
        }
        None
    }

    // ----- logs ----------------------------------------------------------------------------------------------

    /// Between `min` and `max` digits at `j`: where they end.
    fn digits(&self, j: usize, min: usize, max: usize) -> Option<usize> {
        let k = self.skip_max(j, max, |c| c.is_ascii_digit());
        (k - j >= min).then_some(k)
    }

    /// `2026-12-11` or `2026/12/11`.
    fn date(&self, j: usize) -> Option<usize> {
        let k = self.digits(j, 4, 4)?;
        let sep = self.c(k).filter(|c| matches!(c, '-' | '/'))?;
        let k = self.digits(k + 1, 2, 2)?;
        if self.is(k, sep) { self.digits(k + 1, 2, 2) } else { None }
    }

    /// `12:34`, `12:34:56.789`, `12:34:56Z`, `12:34:56+02:00`.
    fn time(&self, j: usize) -> Option<usize> {
        let colon = self.digits(j, 1, 2).filter(|&k| self.is(k, ':'))?;
        let mut k = self.digits(colon + 1, 2, 2)?;
        if self.is(k, ':') {
            k = self.digits(k + 1, 2, 2)?;
        }
        if matches!(self.c(k), Some('.' | ',')) {
            k = self.digits(k + 1, 1, 9).unwrap_or(k);
        }
        match self.c(k) {
            Some('Z') => Some(k + 1),
            Some('+' | '-') => {
                let Some(h) = self.digits(k + 1, 2, 2) else { return Some(k) };
                let m = if self.is(h, ':') { h + 1 } else { h };
                Some(self.digits(m, 2, 2).unwrap_or(h))
            }
            _ => Some(k),
        }
    }

    /// `Dec 11 12:34:56`.
    fn syslog_date(&self, j: usize) -> Option<usize> {
        if !MONTHS.iter().any(|m| self.at(j, m)) || !self.is(j + 3, ' ') {
            return None;
        }
        let k = self.digits(self.skip_ws(j + 3), 1, 2)?;
        if self.is(k, ' ') { self.time(k + 1) } else { None }
    }

    fn timestamp(&mut self) {
        self.eat_ws();
        let start = self.i;
        let j = if self.is(start, '[') { start + 1 } else { start };
        let dated = self.date(j).map(|d| {
            let time = if matches!(self.c(d), Some('T' | ' ')) { self.time(d + 1) } else { None };
            time.unwrap_or(d)
        });
        if let Some(end) = dated.or_else(|| self.syslog_date(j)).or_else(|| self.time(j)) {
            self.token(if j > start && self.is(end, ']') { end + 1 } else { end }, TokenKind::Timestamp);
            self.seen = true;
        }
    }

    // ----- YAML ----------------------------------------------------------------------------------------------

    fn yaml(&mut self, st: Inner) -> Inner {
        let indent = self.skip_ws(0);
        if let Inner::YamlBlock { indent: parent } = st {
            if indent == self.len() {
                return st;
            }
            if indent > usize::from(parent) {
                self.yaml_block_line(indent);
                return st;
            }
        } else if st != Inner::Normal {
            let r = self.resume(st);
            return if r == Inner::Normal { self.code() } else { r };
        }
        if (self.at(0, "---") || self.at(0, "...")) && self.gap_at(3) {
            self.token(3, TokenKind::Punctuation);
            return self.code();
        }
        self.i = indent;
        // The column a block scalar's text must be indented beyond.
        let mut parent = indent;
        while matches!(self.cur(), Some('-' | '?')) && self.gap_at(self.i + 1) {
            parent = self.i;
            self.token(self.i + 1, TokenKind::Punctuation);
            self.eat_ws();
        }
        if let Some((key_end, colon)) = self.yaml_key(self.i) {
            parent = self.i;
            let key = self.collect(self.i, key_end);
            // `ansible.builtin.copy` is the module `copy`.
            let short = key.rsplit('.').next().unwrap_or(&key);
            let kind = self.lookup(self.lex.first_words, short).unwrap_or(TokenKind::Property);
            self.token(key_end, kind);
            self.i = colon;
            self.token(colon + 1, TokenKind::Punctuation);
            self.seen = true;
        }
        self.eat_ws();
        if matches!(self.cur(), Some('|' | '>')) {
            let end = self.skip(self.i + 1, |c| matches!(c, '+' | '-' | '0'..='9'));
            let after = self.skip_ws(end);
            if self.c(after).is_none() || (after > end && self.is(after, '#')) {
                self.token(end, TokenKind::Operator);
                self.rest(after, TokenKind::Comment);
                return Inner::YamlBlock { indent: u16::try_from(parent).unwrap_or(u16::MAX) };
            }
        }
        self.code()
    }

    /// A line of a block scalar: text, with templates.
    fn yaml_block_line(&mut self, indent: usize) {
        let mut seg = indent;
        self.i = indent;
        while self.i < self.len() {
            if let Some(end) = self.jinja_end(self.i) {
                self.push(seg, self.i, TokenKind::String);
                self.token(end, TokenKind::Variable);
                seg = end;
            } else {
                self.i += 1;
            }
        }
        self.rest(seg, TokenKind::String);
    }

    /// A mapping key at `i`: where it ends, and where its `:` is.
    fn yaml_key(&self, i: usize) -> Option<(usize, usize)> {
        let c0 = self.c(i)?;
        if matches!(c0, '"' | '\'') {
            let mut j = i + 1;
            while self.c(j)? != c0 {
                j += if c0 == '"' && self.is(j, '\\') { 2 } else { 1 };
            }
            let colon = self.skip_ws(j + 1);
            return (self.is(colon, ':') && self.gap_at(colon + 1)).then_some((j + 1, colon));
        }
        if "[]{}&*!|>%@`#,".contains(c0) {
            return None;
        }
        for j in i..self.len() {
            match self.c(j)? {
                ':' if self.gap_at(j + 1) => return Some((self.trim_end(i, j), j)),
                '#' if self.ws_at(j.saturating_sub(1)) => return None,
                _ => {}
            }
        }
        None
    }

    // ----- XML and HTML --------------------------------------------------------------------------------------

    fn markup(&mut self, st: Inner) -> Inner {
        match st {
            Inner::Comment { rule, depth } => {
                let r = self.block_comment(rule, depth, 0);
                if r != Inner::Normal {
                    return r;
                }
            }
            Inner::Cdata if !self.until("]]>", 0, TokenKind::String) => return st,
            Inner::Tag if !self.tag_body() => return st,
            _ => {}
        }
        while let Some(c) = self.cur() {
            let i = self.i;
            if c == '&' {
                match self.entity_end(i) {
                    Some(end) => self.token(end, TokenKind::Escape),
                    None => self.i += 1,
                }
                continue;
            }
            if c != '<' {
                self.i += 1;
                continue;
            }
            if self.at(i, "<!--") {
                self.i = i + 4;
                let r = self.block_comment(0, 0, i);
                if r != Inner::Normal {
                    return r;
                }
                continue;
            }
            if self.at(i, "<![CDATA[") {
                self.i = i + 9;
                if !self.until("]]>", i, TokenKind::String) {
                    return Inner::Cdata;
                }
                continue;
            }
            let special = matches!(self.c(i + 1), Some('!' | '?'));
            let name = if special || self.is(i + 1, '/') { i + 2 } else { i + 1 };
            if !self.c(name).is_some_and(word_start) {
                self.i += 1;
                continue;
            }
            self.token(name, TokenKind::Punctuation);
            let end = self.skip(name, |c| word_char(c) || "-:.".contains(c));
            self.token(end, if special { TokenKind::Keyword } else { TokenKind::Tag });
            if !self.tag_body() {
                return Inner::Tag;
            }
        }
        Inner::Normal
    }

    /// The attributes of a tag up to its `>`. False when the line ends first.
    fn tag_body(&mut self) -> bool {
        let mut after_eq = false;
        while let Some(c) = self.cur() {
            let i = self.i;
            let closes = |k: usize| matches!(self.c(k), Some('/' | '?')) && self.is(k + 1, '>');
            if c.is_whitespace() {
                self.i += 1;
            } else if c == '>' || closes(i) {
                self.token(if c == '>' { i + 1 } else { i + 2 }, TokenKind::Punctuation);
                return true;
            } else if c == '<' {
                // Malformed: another tag starts.
                return true;
            } else if matches!(c, '"' | '\'') {
                let end = (self.skip(i + 1, |q| q != c) + 1).min(self.len());
                self.token(end, TokenKind::String);
                after_eq = false;
            } else if c == '=' {
                self.token(i + 1, TokenKind::Operator);
                after_eq = true;
            } else {
                let mut end = i + 1;
                while self.c(end).is_some_and(|c| !c.is_whitespace() && !"=>\"'<".contains(c)) && !closes(end)
                {
                    end += 1;
                }
                self.token(end, if after_eq { TokenKind::String } else { TokenKind::Attribute });
                after_eq = false;
            }
        }
        false
    }

    /// The end of an entity like `&amp;` or `&#x41;` at `i`.
    fn entity_end(&self, i: usize) -> Option<usize> {
        let body = if self.is(i + 1, '#') { i + 2 } else { i + 1 };
        let end = self.skip_max(body, 32, |c| c.is_ascii_alphanumeric());
        (end > body && self.is(end, ';')).then_some(end + 1)
    }

    // ----- Markdown ------------------------------------------------------------------------------------------

    fn markdown(&mut self, st: Inner) -> Inner {
        let indent = self.skip_ws(0);
        match st {
            Inner::Fence { tick, len } => {
                let mark = if tick { '`' } else { '~' };
                let end = self.skip(indent, |c| c == mark);
                if end - indent >= usize::from(len) && self.skip_ws(end) == self.len() {
                    self.push(indent, end, TokenKind::Punctuation);
                    return Inner::Normal;
                }
                self.rest(0, TokenKind::String);
                return st;
            }
            Inner::Comment { rule, depth } => {
                let r = self.block_comment(rule, depth, 0);
                return if r == Inner::Normal { self.inline() } else { r };
            }
            _ => {}
        }
        self.i = indent;
        let Some(c) = self.cur() else { return Inner::Normal };
        let run = self.skip(indent, |x| x == c);
        let n = run - indent;
        // A backtick fence has no backtick after it; "```x```" is a code span.
        if n >= 3 && (c == '~' || (c == '`' && self.skip(run, |x| x != '`') == self.len())) {
            self.token(run, TokenKind::Punctuation);
            self.rest(self.skip_ws(run), TokenKind::Type);
            return Inner::Fence { tick: c == '`', len: to_u8(n) };
        }
        if c == '#' && n <= 6 && self.gap_at(run) {
            self.rest(indent, TokenKind::Heading);
            return Inner::Normal;
        }
        // Rules (`---`, `* * *`) and the `===` under a heading.
        if "-*_=".contains(c)
            && self.s.iter().filter(|x| **x == c).count() >= 3
            && self.s.iter().all(|x| *x == c || x.is_whitespace())
        {
            self.rest(indent, if c == '=' { TokenKind::Heading } else { TokenKind::Punctuation });
            return Inner::Normal;
        }
        while self.is(self.i, '>') {
            self.token(self.i + 1, TokenKind::Punctuation);
            self.eat_ws();
        }
        let marker = match self.cur() {
            Some('-' | '*' | '+') => Some(self.i + 1),
            _ => self.digits(self.i, 1, 9).filter(|&d| matches!(self.c(d), Some('.' | ')'))).map(|d| d + 1),
        };
        if let Some(end) = marker.filter(|&m| self.gap_at(m)) {
            self.token(end, TokenKind::Punctuation);
        }
        self.inline()
    }

    fn inline(&mut self) -> Inner {
        while let Some(c) = self.cur() {
            let i = self.i;
            let found = match c {
                '\\' if self.c(i + 1).is_some_and(|n| n.is_ascii_punctuation()) => {
                    Some((i + 2, TokenKind::Escape))
                }
                '|' => Some((i + 1, TokenKind::Punctuation)),
                '[' => self.link_end(i).map(|e| (e, TokenKind::Link)),
                '!' if self.is(i + 1, '[') => self.link_end(i + 1).map(|e| (e, TokenKind::Link)),
                '<' if self.at(i, "<!--") => {
                    self.i = i + 4;
                    let r = self.block_comment(0, 0, i);
                    if r != Inner::Normal {
                        return r;
                    }
                    continue;
                }
                '<' if self.at(i, "<http") || self.at(i, "<mailto:") => {
                    self.find_char('>', i).map(|e| (e + 1, TokenKind::Link))
                }
                'h' if (self.at(i, "http://") || self.at(i, "https://"))
                    && !self.before(i).is_some_and(char::is_alphanumeric) =>
                {
                    Some((self.skip(i, |c| !c.is_whitespace() && !"<>)".contains(c)), TokenKind::Link))
                }
                '`' | '*' | '_' => {
                    // Also steps over the whole run when it opens nothing.
                    let run = self.skip(i, |x| x == c);
                    let kind = if c == '`' { TokenKind::String } else { TokenKind::Emphasis };
                    Some(self.delimited_end(c, i, run).map_or((run, TokenKind::Plain), |e| (e, kind)))
                }
                _ => None,
            };
            match found {
                Some((end, kind)) => self.token(end, kind),
                None => self.i += 1,
            }
        }
        Inner::Normal
    }

    /// The end of the code span or emphasis opened by the run of `ch` at `i..run`.
    fn delimited_end(&mut self, ch: char, i: usize, run: usize) -> Option<usize> {
        let emphasis = ch != '`';
        if emphasis && (self.gap_at(run) || (ch == '_' && self.before(i).is_some_and(char::is_alphanumeric)))
        {
            return None;
        }
        let close = self.find_char(ch, run)?;
        let end = self.skip(close, |x| x == ch);
        let inside_word = ch == '_' && self.c(end).is_some_and(char::is_alphanumeric);
        let ok = end - close == run - i && !(emphasis && (self.ws_at(close - 1) || inside_word));
        ok.then_some(end)
    }

    /// The end of the link `[text](url)` or `[text][ref]` whose `[` is at `i`.
    fn link_end(&mut self, i: usize) -> Option<usize> {
        let close = self.find_char(']', i + 1)?;
        match self.c(close + 1) {
            Some('(') => self.find_char(')', close + 2).map(|e| e + 1),
            Some('[') => {
                let end = self.skip(close + 2, |c| c != ']' && c != '[');
                self.is(end, ']').then_some(end + 1)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syntax::LanguageRegistry;

    #[test]
    fn state_is_small() {
        assert!(size_of::<State>() <= 8);
    }

    #[test]
    fn long_lines_of_openers_stay_linear() {
        // Each of these would be quadratic if every opener searched the whole line for its closer.
        let reg = LanguageRegistry::builtin();
        let mut out = Vec::new();
        let started = std::time::Instant::now();
        for (id, unit) in [
            ("markdown", "*a "),
            ("markdown", "[a "),
            ("markdown", "`` "),
            ("markdown", "[a][b"),
            ("javascript", "= / "),
            ("ansible", "{{ a "),
            ("lua", "[= ]= "),
            ("xml", "&a "),
            ("ini", "%a "),
        ] {
            let lang = reg.get(id).unwrap_or(reg.plain());
            lex_line(lang, &unit.repeat(100_000), State::INITIAL, &mut out);
        }
        assert!(started.elapsed().as_secs() < 20);
    }
}
