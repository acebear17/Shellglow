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
        }
    }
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

    /// Whether a line (without its indentation) asks the next line to indent.
    pub fn indents_after(&self, line: &str) -> bool {
        let t = line.trim_end();
        let t = match &self.line_comment {
            Some(c) => match t.find(c.as_str()) {
                Some(i) => t.get(..i).unwrap_or(t).trim_end(),
                None => t,
            },
            None => t,
        };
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
