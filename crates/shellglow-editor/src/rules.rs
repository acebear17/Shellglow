// SPDX-License-Identifier: GPL-3.0-only
//! What the editing commands need to know about a language: how it comments, which brackets pair, what is typed
//! in pairs and what indents. Filled from a syntax definition, or by hand by an embedding application.

/// Editing rules for one language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanguageRules {
    pub line_comment: Option<String>,
    pub block_comment: Option<(String, String)>,
    pub brackets: Vec<(char, char)>,
    /// Pairs typed together (the closing one is added after the cursor).
    pub auto_close: Vec<(char, char)>,
    /// After a line ending in one of these (or whose last word is one), the next line indents one level.
    pub indent_after: Vec<String>,
    /// A line starting with one of these goes back one level when typed.
    pub dedent_words: Vec<String>,
    /// What text in quotes is in: a comment sign inside is no comment.
    pub quotes: Vec<char>,
    /// A comment starts the line or follows a space (`#` in shells).
    pub comment_needs_space: bool,
    /// `'` starts a character only when one follows and it is closed; otherwise it is a lifetime (Rust).
    pub lifetimes: bool,
    /// `[[...]]` and `[=[...]=]` are strings (Lua).
    pub long_brackets: bool,
}

impl Default for LanguageRules {
    fn default() -> Self {
        Self {
            line_comment: None,
            block_comment: None,
            brackets: vec![('(', ')'), ('[', ']'), ('{', '}')],
            auto_close: vec![('(', ')'), ('[', ']'), ('{', '}'), ('"', '"'), ('\'', '\'')],
            indent_after: vec!["{".into(), "(".into(), "[".into()],
            dedent_words: vec!["}".into(), ")".into(), "]".into()],
            quotes: vec!['"', '\''],
            comment_needs_space: false,
            lifetimes: false,
            long_brackets: false,
        }
    }
}

impl From<&crate::syntax::Language> for LanguageRules {
    fn from(l: &crate::syntax::Language) -> Self {
        let all = |words: &[&str]| words.iter().map(|w| (*w).to_string()).collect();
        Self {
            line_comment: l.line_comment.map(String::from),
            block_comment: l.block_comment.map(|(a, b)| (a.to_string(), b.to_string())),
            brackets: l.brackets.to_vec(),
            auto_close: l.auto_close.to_vec(),
            indent_after: all(l.indent_after),
            dedent_words: all(l.dedent_words),
            quotes: l.lexical.strings.iter().filter_map(|s| s.open.parse().ok()).collect(),
            comment_needs_space: l.lexical.comment_needs_space,
            lifetimes: l.lexical.lifetimes,
            long_brackets: l.id == "lua",
        }
    }
}

/// What follows `[[` or `[=[` at the start of `s`, and what closes it.
pub(crate) fn long_bracket(s: &str) -> Option<(&str, String)> {
    let rest = s.strip_prefix('[')?;
    let text = rest.trim_start_matches('=');
    let level = rest.len() - text.len();
    Some((text.strip_prefix('[')?, format!("]{}]", "=".repeat(level))))
}

impl LanguageRules {
    /// The bracket that pairs with `c`, and whether `c` opens.
    pub fn partner(&self, c: char) -> Option<(char, bool)> {
        self.brackets.iter().find_map(|&(o, cl)| {
            if c == o {
                Some((cl, true))
            } else if c == cl {
                Some((o, false))
            } else {
                None
            }
        })
    }

    /// The closing character typed with `c`.
    pub fn closer_of(&self, c: char) -> Option<char> {
        self.auto_close.iter().find(|&&(o, _)| o == c).map(|&(_, cl)| cl)
    }

    pub fn is_auto_closer(&self, c: char) -> bool {
        self.auto_close.iter().any(|&(_, cl)| cl == c)
    }

    /// Where the comment at the end of a line starts.
    fn comment_start(&self, line: &str) -> Option<usize> {
        let sign = self.line_comment.as_deref().filter(|s| !s.is_empty())?;
        let mut past = 0;
        let mut last = ' ';
        for (i, c) in line.char_indices() {
            let before = std::mem::replace(&mut last, c);
            if i < past {
                continue;
            }
            let rest = line.get(i..)?;
            if rest.starts_with(sign) && (!self.comment_needs_space || before.is_whitespace()) {
                return Some(i);
            }
            if self.long_brackets
                && let Some((body, close)) = long_bracket(rest)
            {
                // One that isn't closed goes on past the line: nothing after it is a comment.
                let end = body.find(&close)?;
                past = line.len() - body.len() + end + close.len();
                continue;
            }
            if c == '\'' && self.lifetimes {
                let mut after = rest.chars().skip(1);
                let one = after.next().is_some_and(|x| x != '\\') && after.next() == Some('\'');
                if !one && !rest.starts_with("'\\") {
                    continue;
                }
            }
            if self.quotes.contains(&c) {
                // One that isn't closed is an apostrophe.
                let mut escaped = true;
                let close = rest.char_indices().find(|&(_, x)| {
                    let here = x == c && !escaped;
                    escaped = x == '\\' && !escaped;
                    here
                });
                past = close.map_or(0, |(n, _)| i + n + 1);
            }
        }
        None
    }

    /// Whether a line (without its indentation) asks the next line to indent.
    pub fn indents_after(&self, line: &str) -> bool {
        let t = line.trim_end();
        let t = t.get(..self.comment_start(t).unwrap_or(t.len())).unwrap_or(t).trim_end();
        if t.is_empty() {
            return false;
        }
        let last_word = t.rsplit(|c: char| !crate::text::is_word_char(c)).next().unwrap_or("");
        self.indent_after.iter().any(|w| {
            if w.chars().all(crate::text::is_word_char) {
                last_word == w || t == w
            } else {
                t.ends_with(w.as_str())
            }
        })
    }

    /// Whether a line's text (without indentation) starts with something that dedents.
    pub fn dedents(&self, trimmed: &str) -> bool {
        self.dedent_words.iter().any(|w| {
            trimmed.starts_with(w.as_str())
                && (!w.chars().all(crate::text::is_word_char)
                    || !trimmed
                        .get(w.len()..)
                        .and_then(|r| r.chars().next())
                        .is_some_and(crate::text::is_word_char))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_and_lifetimes_do_not_hide_what_a_line_asks() {
        let lua = LanguageRules::from(&crate::syntax::languages::LUA);
        assert!(lua.indents_after("f([[ -- ]], function()") == lua.indents_after("f(x, function()"));
        assert!(lua.indents_after("if x == [=[ -- ]] ]=] then"));
        assert!(lua.indents_after("if t[a[1]] then -- why"));
        assert!(!lua.indents_after("x = 1 --[[ then"));
        let rust = LanguageRules::from(&crate::syntax::languages::RUST);
        for line in ["impl Foo<'a> { // don't", "if c == '/' { // it's", r"if c == '\'' { // it's", "{ // 'a"]
        {
            assert!(rust.indents_after(line), "{line}");
        }
        assert!(!rust.indents_after("let a: &'a str; // isn't {"));
    }

    #[test]
    fn a_comment_sign_in_quotes_is_text() {
        let r = LanguageRules::from(&crate::syntax::languages::PYTHON);
        for line in [r##"if x == "#":"##, "if x: # why", r##"if x == "\"#": # it's"##, "if x == '#':"] {
            assert!(r.indents_after(line), "{line}");
        }
        assert!(!r.indents_after("x = 1 # if:"));
        let sh = LanguageRules::from(&crate::syntax::languages::BASH);
        assert!(sh.indents_after("if [ $# -eq 0 ]; then"));
    }
}
