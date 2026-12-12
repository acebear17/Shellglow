// SPDX-License-Identifier: GPL-3.0-only
//! Syntax highlighting: a small, data-driven, incremental highlighter (no tree-sitter, no syntect; ADR 0055).
//!
//! Each [`Language`] is a plain value: its file names, editing hints and a [`Lexical`] spec. One generic line
//! scanner ([`lex_line`]) reads that spec and turns a line into [`Span`]s; a compact [`State`] carried from the
//! end of one line to the start of the next covers block comments, multi-line strings, heredocs, Markdown fences
//! and the like. [`Highlighter`] caches the start state of every line and the spans of recently drawn lines, and
//! re-lexes only from an edit until the states converge again. Nothing in a document is ever executed.
//!
//! # Token categories
//!
//! Every span has a [`TokenKind`]. The UI maps each to a colour of the Shellglow theme; gaps between spans are
//! [`TokenKind::Plain`].
//!
//! | Kind          | Id            | Used for |
//! |---------------|---------------|----------|
//! | `Plain`       | `plain`       | Ordinary text, identifiers with no other meaning. |
//! | `Keyword`     | `keyword`     | Language keywords (`if`, `local`, `FROM`), commands in device configs, block directives (nginx `server`). |
//! | `Type`        | `type`        | Type names, class/struct names, YAML tags, Cisco interface names. |
//! | `Function`    | `function`    | Called or defined functions, macros, cmdlets. |
//! | `Builtin`     | `builtin`     | Standard library names and shell builtins (`print`, `echo`), Ansible modules. |
//! | `String`      | `string`      | String literals, heredoc bodies, Markdown code, attribute values. |
//! | `Escape`      | `escape`      | Escapes inside strings (`\n`, `\x41`), XML/HTML entities, Markdown backslash escapes. |
//! | `Number`      | `number`      | Numbers (hex, floats, underscores, units), IP addresses, colours like `#fff`. |
//! | `Constant`    | `constant`    | `true`, `false`, `nil`, `null`, `yes`/`no` and similar literals. |
//! | `Comment`     | `comment`     | Line and block comments. |
//! | `Operator`    | `operator`    | Operators (`+`, `==`, `-eq`), the `=` of a key/value line. |
//! | `Punctuation` | `punctuation` | Brackets, separators, Markdown list and quote markers, tag brackets. |
//! | `Variable`    | `variable`    | Sigil variables (`$x`, `${x}`, `$env:X`, `%VAR%`, `@x`), YAML anchors, template expressions. |
//! | `Property`    | `property`    | Keys: config keys, JSON keys, CSS properties, `key=` arguments. |
//! | `Tag`         | `tag`         | XML/HTML element names, Apache `<VirtualHost>` sections. |
//! | `Attribute`   | `attribute`   | XML/HTML attributes, decorators, Rust `#[...]` attributes. |
//! | `Heading`     | `heading`     | Markdown headings. |
//! | `Emphasis`    | `emphasis`    | Markdown `*emphasis*` and `**strong**`. |
//! | `Link`        | `link`        | Markdown links and URLs. |
//! | `Section`     | `section`     | `[section]` headers, ssh `Host`/`Match`, RouterOS `/ip address` paths. |
//! | `Regex`       | `regex`       | Regular expression literals. |
//! | `Error`       | `error`       | Log levels ERROR, FATAL, CRIT, panic. |
//! | `Warning`     | `warning`     | Log level WARN. |
//! | `Info`        | `info`        | Log levels INFO, DEBUG, TRACE. |
//! | `Timestamp`   | `timestamp`   | Dates and times at the start of a log line. |
//! | `Invalid`     | `invalid`     | Text that is malformed for the language. |

pub mod highlight;
pub mod languages;
pub mod lexer;

pub use highlight::Highlighter;
pub use lexer::{Lexical, Mode, State, StringRule, lex_line};

/// What a span of text is, for colouring.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TokenKind {
    Plain,
    Keyword,
    Type,
    Function,
    Builtin,
    String,
    Escape,
    Number,
    Constant,
    Comment,
    Operator,
    Punctuation,
    Variable,
    Property,
    Tag,
    Attribute,
    Heading,
    Emphasis,
    Link,
    Section,
    Regex,
    Error,
    Warning,
    Info,
    Timestamp,
    Invalid,
}

impl TokenKind {
    /// Every kind, in declaration order.
    pub const ALL: [TokenKind; 26] = [
        TokenKind::Plain,
        TokenKind::Keyword,
        TokenKind::Type,
        TokenKind::Function,
        TokenKind::Builtin,
        TokenKind::String,
        TokenKind::Escape,
        TokenKind::Number,
        TokenKind::Constant,
        TokenKind::Comment,
        TokenKind::Operator,
        TokenKind::Punctuation,
        TokenKind::Variable,
        TokenKind::Property,
        TokenKind::Tag,
        TokenKind::Attribute,
        TokenKind::Heading,
        TokenKind::Emphasis,
        TokenKind::Link,
        TokenKind::Section,
        TokenKind::Regex,
        TokenKind::Error,
        TokenKind::Warning,
        TokenKind::Info,
        TokenKind::Timestamp,
        TokenKind::Invalid,
    ];

    /// A stable lower-case id, for themes and settings.
    pub const fn name(self) -> &'static str {
        match self {
            TokenKind::Plain => "plain",
            TokenKind::Keyword => "keyword",
            TokenKind::Type => "type",
            TokenKind::Function => "function",
            TokenKind::Builtin => "builtin",
            TokenKind::String => "string",
            TokenKind::Escape => "escape",
            TokenKind::Number => "number",
            TokenKind::Constant => "constant",
            TokenKind::Comment => "comment",
            TokenKind::Operator => "operator",
            TokenKind::Punctuation => "punctuation",
            TokenKind::Variable => "variable",
            TokenKind::Property => "property",
            TokenKind::Tag => "tag",
            TokenKind::Attribute => "attribute",
            TokenKind::Heading => "heading",
            TokenKind::Emphasis => "emphasis",
            TokenKind::Link => "link",
            TokenKind::Section => "section",
            TokenKind::Regex => "regex",
            TokenKind::Error => "error",
            TokenKind::Warning => "warning",
            TokenKind::Info => "info",
            TokenKind::Timestamp => "timestamp",
            TokenKind::Invalid => "invalid",
        }
    }

    /// The kind with this id.
    pub fn from_name(name: &str) -> Option<TokenKind> {
        TokenKind::ALL.into_iter().find(|k| k.name() == name)
    }
}

/// A run of one kind within one line: `start..end` in `char` columns. A line's spans are sorted and never
/// overlap; text between them is plain.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub kind: TokenKind,
}

impl Span {
    pub const fn new(start: usize, end: usize, kind: TokenKind) -> Self {
        Self { start, end, kind }
    }
}

/// A language: how to recognise its files, how to edit it and how to lex it. Every field is static data, so a
/// language is cheap to clone and easy to define (see [`languages`]).
#[derive(Clone, Debug)]
pub struct Language {
    /// Stable lower-case id, e.g. `"lua"`, `"ssh_config"`.
    pub id: &'static str,
    /// Display name, e.g. `"OpenSSH config"`.
    pub name: &'static str,
    /// File extensions without the dot, matched case-insensitively.
    pub extensions: &'static [&'static str],
    /// Exact file names, matched case-insensitively, e.g. `"Dockerfile"`.
    pub filenames: &'static [&'static str],
    /// Interpreter names in a `#!` line, e.g. `"python3"`.
    pub shebangs: &'static [&'static str],
    /// What "toggle comment" inserts at the start of a line.
    pub line_comment: Option<&'static str>,
    /// What "toggle block comment" wraps a selection in.
    pub block_comment: Option<(&'static str, &'static str)>,
    /// Bracket pairs, for matching and indentation.
    pub brackets: &'static [(char, char)],
    /// Pairs typed together: typing the first inserts the second.
    pub auto_close: &'static [(char, char)],
    /// Line endings or words after which the next line is indented.
    pub indent_after: &'static [&'static str],
    /// Words or closers that dedent the line they start.
    pub dedent_words: &'static [&'static str],
    /// How to lex it.
    pub lexical: Lexical,
}

/// The known languages, built-in and registered.
#[derive(Clone, Debug)]
pub struct LanguageRegistry {
    languages: Vec<Language>,
}

static PLAIN: Language = languages::PLAIN;

impl Default for LanguageRegistry {
    fn default() -> Self {
        Self::builtin()
    }
}

impl LanguageRegistry {
    /// A registry with no languages; [`plain`](Self::plain) still works.
    pub fn empty() -> Self {
        Self { languages: Vec::new() }
    }

    /// Every built-in language.
    pub fn builtin() -> Self {
        Self { languages: languages::builtin() }
    }

    /// Adds a language; one with the same id is replaced.
    pub fn register(&mut self, language: Language) {
        match self.languages.iter_mut().find(|l| l.id == language.id) {
            Some(slot) => *slot = language,
            None => self.languages.push(language),
        }
    }

    pub fn get(&self, id: &str) -> Option<&Language> {
        self.languages.iter().find(|l| l.id == id)
    }

    /// The plain-text language.
    pub fn plain(&self) -> &Language {
        self.get("plain").unwrap_or(&PLAIN)
    }

    pub fn all(&self) -> impl Iterator<Item = &Language> {
        self.languages.iter()
    }

    /// The language of a file, from its name or path (either separator) and its first line. In order: exact
    /// file name, special path patterns, extension, `#!` interpreter, a cheap look at the content (`<?xml`),
    /// then plain text.
    pub fn detect(&self, file_name: Option<&str>, first_line: &str) -> &Language {
        if let Some(l) = file_name.and_then(|path| self.detect_path(path)) {
            return l;
        }
        if let Some(l) = self.detect_shebang(first_line) {
            return l;
        }
        let head = first_line.trim_start_matches('\u{feff}').trim_start();
        let sniffed = if head.starts_with("<?xml") {
            self.get("xml")
        } else if head.get(..14).is_some_and(|h| h.eq_ignore_ascii_case("<!doctype html")) {
            self.get("html")
        } else {
            None
        };
        sniffed.unwrap_or_else(|| self.plain())
    }

    fn detect_path(&self, path: &str) -> Option<&Language> {
        let norm = path.replace('\\', "/");
        let mut parts = norm.rsplit('/');
        let base = parts.next().unwrap_or("");
        let parent = parts.next().unwrap_or("");
        let lower = norm.to_ascii_lowercase();
        let base_lower = base.to_ascii_lowercase();
        // ".bashrc" has no extension; "x.tar.gz" has "gz".
        let ext = base.trim_start_matches('.').rsplit_once('.').map(|(_, e)| e);

        if let Some(l) =
            self.languages.iter().find(|l| l.filenames.iter().any(|f| f.eq_ignore_ascii_case(base)))
        {
            return Some(l);
        }
        let ext_is = |want: &[&str]| ext.is_some_and(|e| want.iter().any(|w| w.eq_ignore_ascii_case(e)));
        let special = if base_lower == "config" && parent.eq_ignore_ascii_case(".ssh") {
            Some("ssh_config")
        } else if base_lower == "config" && parent.eq_ignore_ascii_case(".git") {
            Some("gitconfig")
        } else if base_lower.starts_with("dockerfile.") || base_lower.starts_with("containerfile.") {
            Some("dockerfile")
        } else if ext_is(&["yml", "yaml"])
            && (lower.starts_with("playbooks/")
                || lower.starts_with("roles/")
                || lower.contains("/playbooks/")
                || lower.contains("/roles/")
                || base_lower.starts_with("playbook")
                || base_lower == "site.yml"
                || base_lower == "site.yaml")
        {
            Some("ansible")
        } else if ext_is(&["conf"]) && lower.contains("nginx") {
            Some("nginx")
        } else if ext_is(&["conf"]) && (lower.contains("apache") || lower.contains("httpd")) {
            Some("apache")
        } else {
            None
        };
        if let Some(l) = special.and_then(|id| self.get(id)) {
            return Some(l);
        }
        let ext = ext?;
        self.languages.iter().find(|l| l.extensions.iter().any(|e| e.eq_ignore_ascii_case(ext)))
    }

    fn detect_shebang(&self, first_line: &str) -> Option<&Language> {
        let rest = first_line.strip_prefix("#!")?;
        let mut words = rest.split_whitespace();
        let mut interp = words.next()?.rsplit('/').next()?;
        if interp == "env" {
            let w = words.find(|w| !w.starts_with('-') && !w.contains('='))?;
            interp = w.rsplit('/').next()?;
        }
        let find = |name: &str| self.languages.iter().find(|l| l.shebangs.contains(&name));
        find(interp).or_else(|| find(interp.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.')))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_unique_and_round_trip() {
        for k in TokenKind::ALL {
            assert_eq!(TokenKind::from_name(k.name()), Some(k));
        }
        let mut names: Vec<_> = TokenKind::ALL.iter().map(|k| k.name()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), TokenKind::ALL.len());
    }

    #[test]
    fn register_replaces_same_id() {
        let mut reg = LanguageRegistry::builtin();
        let n = reg.all().count();
        let mut lua = reg.get("lua").cloned().unwrap();
        lua.name = "Lua 5.4";
        reg.register(lua);
        assert_eq!(reg.all().count(), n);
        assert_eq!(reg.get("lua").unwrap().name, "Lua 5.4");
        assert_eq!(LanguageRegistry::empty().plain().id, "plain");
    }
}
