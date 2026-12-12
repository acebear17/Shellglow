// SPDX-License-Identifier: GPL-3.0-only
//! Splitting one configuration line the way OpenSSH's `readconf.c` does: a keyword, then arguments split by
//! `argv_split` (quotes, the few escapes it knows, and a `#` that starts a word ending the line).

/// One line that holds a directive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// The keyword in lower case, as OpenSSH compares it.
    pub key: String,
    /// The keyword as written.
    pub name: String,
    /// The arguments, unquoted and unescaped.
    pub args: Vec<String>,
    /// The arguments as written, without a trailing comment.
    pub raw: String,
}

/// Why a line could not be read. OpenSSH refuses the whole file for either.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LexError {
    /// A quote is never closed.
    Quotes,
    /// A keyword with nothing after it.
    NoArgument,
}

/// A line to its directive; `None` for a blank line or a comment.
pub fn split(line: &str) -> Result<Option<Line>, LexError> {
    // Trailing white space, a form feed and the CR of a CRLF file go.
    let line = line.trim_end_matches([' ', '\t', '\r', '\n', '\x0c']);
    let line = line.trim_start_matches([' ', '\t']);
    if line.is_empty() || line.starts_with('#') {
        return Ok(None);
    }
    // The keyword ends at white space or `=` (a quote is part of it, and makes it no keyword at all); then white space and at most one `=` are skipped.
    let end = line.find([' ', '\t', '=']).unwrap_or(line.len());
    let (name, rest) = line.split_at_checked(end).unwrap_or((line, ""));
    if name.is_empty() {
        // A line that starts with `=` or a quote has no keyword OpenSSH can read.
        return Err(LexError::NoArgument);
    }
    let mut rest = rest;
    let mut equals = false;
    if let Some(after) = rest.strip_prefix('=') {
        rest = after;
        equals = true;
    }
    rest = rest.trim_start_matches([' ', '\t']);
    if !equals && let Some(after) = rest.strip_prefix('=') {
        rest = after.trim_start_matches([' ', '\t']);
    }
    let args = argv_split(rest)?;
    if args.is_empty() {
        return Err(LexError::NoArgument);
    }
    Ok(Some(Line { key: name.to_lowercase(), name: name.to_string(), args, raw: without_comment(rest) }))
}

/// OpenSSH's `argv_split` with `terminate_on_comment`.
pub fn argv_split(text: &str) -> Result<Vec<String>, LexError> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        if c == ' ' || c == '\t' {
            i += 1;
            continue;
        }
        if c == '#' {
            break;
        }
        let mut arg = String::new();
        let mut quote: Option<char> = None;
        loop {
            let Some(&c) = chars.get(i) else {
                if quote.is_some() {
                    return Err(LexError::Quotes);
                }
                break;
            };
            match (c, quote) {
                ('\\', _) => match chars.get(i + 1) {
                    Some(&n) if escapes(n, quote.is_some()) => {
                        arg.push(n);
                        i += 1;
                    }
                    _ => arg.push('\\'),
                },
                (' ' | '\t', None) => break,
                ('"' | '\'', None) => quote = Some(c),
                (c, Some(q)) if c == q => quote = None,
                (c, _) => arg.push(c),
            }
            i += 1;
        }
        out.push(arg);
    }
    Ok(out)
}

/// Whether a backslash before `next` stands for `next` itself.
fn escapes(next: char, quoted: bool) -> bool {
    matches!(next, '\'' | '"' | '\\') || (!quoted && next == ' ')
}

/// The arguments as written, up to a `#` that starts a word outside quotes.
fn without_comment(text: &str) -> String {
    let mut quote: Option<char> = None;
    let mut previous_blank = true;
    let mut escaped = false;
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        if escaped {
            escaped = false;
            previous_blank = false;
            continue;
        }
        match (c, quote) {
            ('\\', _) => escaped = chars.peek().is_some_and(|(_, n)| escapes(*n, quote.is_some())),
            ('#', None) if previous_blank => return text.get(..at).unwrap_or(text).trim_end().to_string(),
            ('"' | '\'', None) => quote = Some(c),
            (c, Some(q)) if c == q => quote = None,
            _ => {}
        }
        previous_blank = quote.is_none() && (c == ' ' || c == '\t');
    }
    text.trim_end().to_string()
}

/// One argument written so that [`argv_split`] reads it back unchanged. Control characters are dropped, so
/// a value can never start a line of its own.
pub fn quote(arg: &str) -> String {
    let arg: String = arg.chars().filter(|c| !c.is_control()).collect();
    let plain = !arg.is_empty()
        && !arg.starts_with(['#', '='])
        && !arg.chars().any(|c| c.is_whitespace() || c == '"' || c == '\'' || c == '\\');
    if plain {
        return arg;
    }
    let mut out = String::from("\"");
    for c in arg.chars() {
        if c == '"' || c == '\\' || c == '\'' {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    out
}
