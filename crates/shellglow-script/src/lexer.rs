// SPDX-License-Identifier: GPL-3.0-only
//! Just enough of Lua's lexer to tell code from comments and text: names, text literals and single signs.
//! It looks for calls in a script without running it; it never decides what a script may do.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Token<'a> {
    Name(&'a str),
    /// What stands between the quotes, escapes as they were written.
    Text(&'a str),
    Sign(char),
}

/// The tokens of a source with their lines, counted from 1. Comments are left out.
pub(crate) struct Tokens<'a> {
    rest: &'a str,
    line: u32,
}

pub(crate) fn tokens(source: &str) -> Tokens<'_> {
    // As Lua does, a first line starting with '#' is skipped.
    let rest =
        if source.starts_with('#') { source.find('\n').map_or("", |i| from(source, i)) } else { source };
    Tokens { rest, line: 1 }
}

fn from(s: &str, i: usize) -> &str {
    s.get(i..).unwrap_or("")
}

/// How many `=` a long bracket (`[[`, `[==[`) at the start of `s` has.
pub(crate) fn long_bracket(s: &str) -> Option<usize> {
    let inner = s.strip_prefix('[')?;
    let level = inner.len() - inner.trim_start_matches('=').len();
    from(inner, level).starts_with('[').then_some(level)
}

impl<'a> Tokens<'a> {
    /// Moves on by `n` bytes and returns them.
    fn take(&mut self, n: usize) -> &'a str {
        let (a, b) = self.rest.split_at_checked(n).unwrap_or((self.rest, ""));
        self.line += u32::try_from(a.matches('\n').count()).unwrap_or(0);
        self.rest = b;
        a
    }

    /// The inside of a long bracket, which ends with the source if nothing closes it.
    fn long(&mut self, level: usize) -> &'a str {
        self.take(level + 2);
        let close = format!("]{}]", "=".repeat(level));
        let text = self.take(self.rest.find(&close).unwrap_or(self.rest.len()));
        self.take(close.len());
        text
    }

    fn quoted(&mut self, quote: char) -> &'a str {
        self.take(1);
        let mut escaped = false;
        let end = self.rest.find(|c: char| {
            let stop = !escaped && (c == quote || c == '\n');
            escaped = !escaped && c == '\\';
            stop
        });
        let text = self.take(end.unwrap_or(self.rest.len()));
        if self.rest.starts_with(quote) {
            self.take(1);
        }
        text
    }
}

impl<'a> Iterator for Tokens<'a> {
    type Item = (u32, Token<'a>);

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            self.take(self.rest.len() - self.rest.trim_start().len());
            let Some(comment) = self.rest.strip_prefix("--") else { break };
            match long_bracket(comment) {
                Some(level) => {
                    self.take(2);
                    self.long(level);
                }
                None => {
                    self.take(self.rest.find('\n').unwrap_or(self.rest.len()));
                }
            }
        }
        let (line, c) = (self.line, self.rest.chars().next()?);
        let token = if c.is_ascii_alphanumeric() || c == '_' {
            let end = self.rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '_');
            Token::Name(self.take(end.unwrap_or(self.rest.len())))
        } else if c == '"' || c == '\'' {
            Token::Text(self.quoted(c))
        } else if let Some(level) = long_bracket(self.rest) {
            Token::Text(self.long(level))
        } else {
            self.take(c.len_utf8());
            Token::Sign(c)
        };
        Some((line, token))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    #[test]
    fn code_comments_and_text_are_told_apart() {
        let src = "#!/x\na -- b\n--[==[ c\n]] ]==] \"d\\\"\" 'e' [[f\n]] --[g]\n h";
        let found: Vec<_> = tokens(src).collect();
        use Token::*;
        assert_eq!(
            found,
            [(2, Name("a")), (4, Text("d\\\"")), (4, Text("e")), (4, Text("f\n")), (6, Name("h"))]
        );
        // Text nothing closes ends with the source or its line, never in a loop.
        for s in ["\"abc", "[[abc", "--[[abc", "'", "é", "\"\\", "[=", "--"] {
            assert!(tokens(s).count() <= 2, "{s}");
        }
    }
}
