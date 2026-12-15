// SPDX-License-Identifier: GPL-3.0-only
//! Snippets: saved commands with blanks to fill in, sorted into packages, run on one host or many.

use crate::model::{Host, Id, Snippet};
use crate::palette::Pattern;
use crate::{Error, Result};
use std::collections::{BTreeMap, HashSet};

/// A blank in a script: `{{name}}` or `{{name:default}}`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Variable {
    pub name: String,
    pub default: Option<String>,
}

/// How a person's answers are put into a script. Shellglow itself puts them in as typed ([`Quote::None`]):
/// people answer with flags and paths, on their own session (ADR 0029). An AI program never gives answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quote {
    /// Exactly as given.
    None,
    /// As one word of a POSIX shell, whatever it holds.
    Shell,
}

/// A file's name as a local shell takes it; none when it can't be written safely.
pub fn dropped_name(path: &str) -> Option<String> {
    if path.chars().any(char::is_control) {
        return None;
    }
    if !cfg!(windows) {
        return Some(format!("{} ", shell_quote(path)));
    }
    // These mean something even between quotes, to one shell or the other.
    let plain = !path.contains(['%', '$', '`', '"', '“', '”', '„']);
    plain.then(|| format!("\"{path}\" "))
}

/// Write `text` as one word of a POSIX shell.
pub fn shell_quote(text: &str) -> String {
    let safe = |c: char| c.is_ascii_alphanumeric() || "-_./:=@%+,".contains(c);
    if !text.is_empty() && text.chars().all(safe) {
        return text.to_string();
    }
    format!("'{}'", text.replace('\'', r"'\''"))
}

enum Piece<'a> {
    Plain(&'a str),
    Blank { name: &'a str, default: Option<&'a str> },
}

/// Cut a script into plain text and blanks. `\{{` is a plain `{{`, and braces that do not hold a name (such as
/// `{{.Names}}`) are plain too.
fn pieces(script: &str) -> Vec<Piece<'_>> {
    let mut out = Vec::new();
    let (mut from, mut search) = (0, 0);
    let text = |range: std::ops::Range<usize>| script.get(range).unwrap_or_default();
    while let Some(at) = script.get(search..).and_then(|s| s.find("{{")).map(|n| n + search) {
        if text(0..at).ends_with('\\') {
            out.push(Piece::Plain(text(from..at - 1)));
            (from, search) = (at, at + 2);
            continue;
        }
        let inside = text(at + 2..script.len());
        let blank = inside.find("}}").and_then(|end| {
            let (name, default) = match inside.get(..end)?.split_once(':') {
                Some((name, default)) => (name, Some(default)),
                None => (inside.get(..end)?, None),
            };
            let name = name.trim();
            let first = name.chars().next()?;
            let fits = (first.is_alphabetic() || first == '_')
                && name.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '-'));
            (fits && !default.is_some_and(|d| d.contains('\n'))).then_some((name, default, at + 2 + end + 2))
        });
        match blank {
            Some((name, default, end)) => {
                out.push(Piece::Plain(text(from..at)));
                out.push(Piece::Blank { name, default });
                (from, search) = (end, end);
            }
            None => search = at + 2,
        }
    }
    out.push(Piece::Plain(text(from..script.len())));
    out
}

/// The blanks in a script, each once, in order. The first default given counts everywhere.
pub fn variables(script: &str) -> Vec<Variable> {
    let mut found: Vec<Variable> = Vec::new();
    for piece in pieces(script) {
        let Piece::Blank { name, default } = piece else { continue };
        match found.iter_mut().find(|v| v.name == name) {
            Some(known) => known.default = known.default.take().or(default.map(String::from)),
            None => found.push(Variable { name: name.into(), default: default.map(String::from) }),
        }
    }
    found
}

/// The variables Shellglow fills in by itself from the server a snippet runs on, never asking for them:
/// the saved host's name, the address it was reached at, the user signed in, and, read on the server as the
/// snippet runs, its own host name and how long it has been up.
pub const BUILT_INS: [&str; 5] = ["host", "address", "user", "hostname", "uptime"];

/// Whether Shellglow fills this variable in by itself.
pub fn is_built_in(name: &str) -> bool {
    BUILT_INS.contains(&name)
}

/// Whether a variable's name says its value is a secret, so that a summary of a run doesn't show it.
pub fn looks_secret(name: &str) -> bool {
    let name = name.to_lowercase();
    let whole = ["password", "passwd", "passphrase", "secret", "token", "apikey", "credential"];
    let word = ["pass", "pwd", "pin", "key"];
    whole.iter().any(|w| name.contains(w))
        || name.split(|c: char| !c.is_alphanumeric()).any(|p| word.contains(&p))
}

/// The variables a person is asked for: every one in the script but the built-in ones.
pub fn asked(script: &str) -> Vec<Variable> {
    variables(script).into_iter().filter(|v| !is_built_in(&v.name)).collect()
}

/// The variables only a person can answer: those asked for without a suggested answer.
pub fn unanswered(script: &str) -> Vec<String> {
    asked(script).into_iter().filter(|v| v.default.is_none()).map(|v| v.name).collect()
}

/// What Shellglow knows about the server a snippet runs on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Here {
    /// The saved host's name; empty when the session isn't a saved host.
    pub name: String,
    /// The address it was reached at; empty when unknown.
    pub address: String,
    /// The user signed in; none when unknown.
    pub user: Option<String>,
    /// The server is known not to run a POSIX shell (a Windows or network-device server), where the built-in
    /// variables can't be set.
    pub not_posix: bool,
}

/// Whether a server whose detected system is `os` is known not to run a POSIX shell.
pub fn not_posix(os: &str) -> bool {
    let os = os.to_lowercase();
    os.contains("windows") || os.contains("cisco")
}

impl Here {
    /// Each built-in variable, in [`BUILT_INS`]' order: the shell variable it is kept in, and the shell text
    /// that sets it. What Shellglow knows is quoted as one word, so whatever it holds can't run as a command;
    /// what only the server knows is a command the server's shell runs.
    /// The last part is the value when Shellglow knows it, none when the server's shell reads it.
    fn assignments(&self) -> [(&'static str, &'static str, String, Option<String>); 5] {
        let known = |text: &str, ask: &str| {
            if text.is_empty() {
                (ask.to_string(), None)
            } else {
                (shell_quote(text), Some(text.to_string()))
            }
        };
        let user = self.user.as_deref().unwrap_or_default();
        let [(host, host_v), (address, address_v), (user, user_v)] =
            [known(&self.name, HOSTNAME), known(&self.address, ADDRESS), known(user, WHOAMI)];
        [
            ("host", "SG_HOST", host, host_v),
            ("address", "SG_ADDRESS", address, address_v),
            ("user", "SG_USER", user, user_v),
            ("hostname", "SG_HOSTNAME", HOSTNAME.into(), None),
            ("uptime", "SG_UPTIME", UPTIME.into(), None),
        ]
    }
}

/// Where a blank sits in the shell text before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Context {
    /// Outside quotes, as a word of the script itself.
    Plain,
    /// Outside quotes inside `$(…)`, backquotes, a subshell or arithmetic: read as [`Context::Plain`], but text
    /// handed on from there is often read again.
    Nested,
    /// After a `case` inside `$(…)` or a subshell, whose `pat)` this reader can't tell from the closing `)`.
    Unsure,
    /// Inside double quotes.
    Double,
    /// Inside single quotes.
    Single,
    /// Inside `$'…'`.
    Ansi,
    /// Inside a here-document's text; `quoted` when its end word was quoted, so nothing in it is expanded.
    Here { quoted: bool },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Frame {
    Paren,
    /// `((…))` or `$((…))`, with how many plain `(` are open inside it.
    Arith(u32),
    Back,
    Double,
    Single,
    Ansi,
}

struct HereDoc {
    end: String,
    tabs: bool,
    quoted: bool,
}

/// Read a here-document's end word from `chars` at `at`: the word without its quotes, whether it had any, and
/// where it ends.
fn here_word(chars: &[char], mut at: usize) -> (String, bool, usize) {
    while chars.get(at).is_some_and(|c| matches!(c, ' ' | '\t')) {
        at += 1;
    }
    let (mut word, mut quoted, mut quote) = (String::new(), false, None);
    while let Some(&c) = chars.get(at) {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => word.push(c),
            (None, '\'' | '"') => (quote, quoted) = (Some(c), true),
            (None, '\\') => {
                quoted = true;
                at += 1;
                if let Some(&next) = chars.get(at) {
                    word.push(next);
                }
            }
            (None, c) if c.is_whitespace() || ";&|<>()".contains(c) => break,
            (None, c) => word.push(c),
        }
        at += 1;
    }
    (word, quoted, at)
}

/// Where the end of `text` sits, read as a POSIX shell reads it: quotes, backslashes, `$(…)`, backquotes,
/// comments and here-documents.
fn context(text: &str) -> Context {
    let chars: Vec<char> = text.chars().collect();
    let mut stack: Vec<Frame> = Vec::new();
    let mut pending: std::collections::VecDeque<HereDoc> = std::collections::VecDeque::new();
    let mut body: Option<HereDoc> = None;
    let (mut at, mut word_start, mut unsure) = (0, true, false);
    let next = |at: usize| chars.get(at + 1).copied();
    let unsure_or = |unsure: bool, context: Context| if unsure { Context::Unsure } else { context };
    while let Some(&c) = chars.get(at) {
        if let Some(doc) = &body {
            let Some(end) = chars.get(at..).and_then(|rest| rest.iter().position(|&c| c == '\n')) else {
                return unsure_or(unsure, Context::Here { quoted: doc.quoted });
            };
            let line: String = chars.get(at..at + end).unwrap_or_default().iter().collect();
            let line = if doc.tabs { line.trim_start_matches('\t') } else { &line };
            if line == doc.end {
                body = pending.pop_front();
            }
            (at, word_start) = (at + end + 1, true);
            continue;
        }
        match stack.last() {
            Some(Frame::Single) => {
                if c == '\'' {
                    stack.pop();
                }
            }
            Some(Frame::Ansi) => match c {
                '\\' => at += 1,
                '\'' => _ = stack.pop(),
                _ => {}
            },
            Some(&Frame::Arith(open)) => match c {
                '(' => _ = stack.last_mut().map(|f| *f = Frame::Arith(open + 1)),
                ')' if open > 0 => _ = stack.last_mut().map(|f| *f = Frame::Arith(open - 1)),
                ')' => {
                    stack.pop();
                    at += usize::from(next(at) == Some(')'));
                }
                // This reader doesn't follow quotes or commands inside arithmetic; a shell does.
                '\'' | '"' | '`' => unsure = true,
                '$' if next(at) == Some('(') => unsure = true,
                _ => {}
            },
            Some(Frame::Double) => match c {
                '\\' => at += 1,
                '"' => _ = stack.pop(),
                '`' => {
                    stack.push(Frame::Back);
                    (at, word_start) = (at + 1, true);
                    continue;
                }
                '$' if next(at) == Some('(') && chars.get(at + 2) == Some(&'(') => {
                    stack.push(Frame::Arith(0));
                    at += 2;
                }
                '$' if next(at) == Some('(') => {
                    stack.push(Frame::Paren);
                    (at, word_start) = (at + 2, true);
                    continue;
                }
                _ => {}
            },
            top @ (None | Some(Frame::Paren | Frame::Back)) => {
                let top = top.copied();
                let word = |w: &str| {
                    let n = w.chars().count();
                    chars.get(at..at + n).is_some_and(|got| got.iter().copied().eq(w.chars()))
                        && chars.get(at + n).is_none_or(|c| c.is_whitespace() || ";&|()".contains(*c))
                };
                if word_start && !stack.is_empty() && word("case") {
                    unsure = true;
                }
                match c {
                    '\\' => at += 1,
                    '\'' => stack.push(Frame::Single),
                    '"' => stack.push(Frame::Double),
                    '$' if next(at) == Some('\'') => {
                        stack.push(Frame::Ansi);
                        at += 1;
                    }
                    '$' if next(at) == Some('(') && chars.get(at + 2) == Some(&'(') => {
                        stack.push(Frame::Arith(0));
                        at += 2;
                    }
                    // What follows `$(` starts a command.
                    '$' if next(at) == Some('(') => {
                        stack.push(Frame::Paren);
                        (at, word_start) = (at + 2, true);
                        continue;
                    }
                    '(' if word_start && next(at) == Some('(') => {
                        stack.push(Frame::Arith(0));
                        at += 1;
                    }
                    '`' if top == Some(Frame::Back) => _ = stack.pop(),
                    '`' => {
                        stack.push(Frame::Back);
                        (at, word_start) = (at + 1, true);
                        continue;
                    }
                    '(' => stack.push(Frame::Paren),
                    ')' if top == Some(Frame::Paren) => _ = stack.pop(),
                    '#' if word_start => {
                        while chars.get(at + 1).is_some_and(|&c| c != '\n') {
                            at += 1;
                        }
                    }
                    '\n' => body = pending.pop_front(),
                    // A here-string: a word, not a here-document.
                    '<' if next(at) == Some('<') && chars.get(at + 2) == Some(&'<') => {
                        (at, word_start) = (at + 3, false);
                        continue;
                    }
                    '<' if next(at) == Some('<') => {
                        let tabs = chars.get(at + 2) == Some(&'-');
                        let (end, quoted, after) = here_word(&chars, at + 2 + usize::from(tabs));
                        pending.push_back(HereDoc { end, tabs, quoted });
                        at = after;
                        word_start = false;
                        continue;
                    }
                    _ => {}
                }
                // `{` and `}` are words of their own, not marks: `a{#b` is one word.
                word_start = c.is_whitespace() || ";&|()".contains(c);
                at += 1;
                continue;
            }
        }
        word_start = false;
        at += 1;
    }
    let context = match (&body, stack.last()) {
        (Some(doc), _) => Context::Here { quoted: doc.quoted },
        (None, Some(Frame::Double)) => Context::Double,
        (None, Some(Frame::Single)) => Context::Single,
        (None, Some(Frame::Ansi)) => Context::Ansi,
        (None, Some(Frame::Paren | Frame::Back | Frame::Arith(_))) => Context::Nested,
        (None, None) => Context::Plain,
    };
    unsure_or(unsure, context)
}

/// Whether a value looks like a host name, an address or a user, and so can go into a script: ASCII letters,
/// digits and `. _ : @ -`, not starting with `-`, and `%` only after a `:` (an IPv6 address's zone,
/// `fe80::1%eth0`). No spaces, no `/`, never empty. A value Shellglow knows that isn't one is refused anywhere
/// in a script: where it lands, a program may read it again as code (`eval`, `sh -c`, `awk '…'`, `printf -v`),
/// and no reader of shell text can tell every such program apart.
pub(crate) fn host_like(value: &str) -> bool {
    let mut colon = false;
    !value.is_empty()
        && !value.starts_with('-')
        && value.chars().all(|c| {
            colon |= c == ':';
            c.is_ascii_alphanumeric() || "._:@-".contains(c) || c == '%' && colon
        })
}

/// What a built-in variable Shellglow knows the value of stands for, in a refusal.
fn known_as(name: &str) -> &'static str {
    match name {
        "address" => "saved address",
        "user" => "user",
        _ => "saved name",
    }
}

/// How the script reads built-in variable `var` at a blank in `context`. `known` is the value when Shellglow
/// knows it; it must look like a host name ([`host_like`]) wherever the blank is.
fn read_as(name: &str, var: &str, context: Context, known: Option<&str>) -> Result<String> {
    if context == Context::Unsure {
        return Err(Error::Invalid(format!(
            "{{{{{name}}}}} comes after a `case` inside `$(…)` or a subshell, or after quotes or a command \
             inside `$((…))`, where Shellglow can't tell the quotes apart; move {{{{{name}}}}} before it"
        )));
    }
    if context == (Context::Here { quoted: true }) {
        return Err(Error::Invalid(format!(
            "{{{{{name}}}}} is inside a here-document whose end word is quoted, where nothing is filled in; \
             leave the end word unquoted"
        )));
    }
    if !known.is_none_or(host_like) {
        let what = known_as(name);
        return Err(Error::Invalid(format!(
            "{{{{{name}}}}} stands for the {what}, which has characters that can't go safely into a script \
             (only letters, digits and . _ : @ - can); rename the host, or type the value into the snippet \
             instead"
        )));
    }
    Ok(match context {
        Context::Plain | Context::Nested | Context::Unsure => format!("\"${var}\""),
        Context::Double | Context::Here { .. } => format!("${{{var}}}"),
        Context::Single => format!("'\"${var}\"'"),
        Context::Ansi => format!("'\"${var}\"$'"),
    })
}

/// The server's own host name, read by its shell. Some minimal systems have no `hostname`; `uname -n` is POSIX.
const HOSTNAME: &str = r#""$(hostname 2>/dev/null || uname -n)""#;
/// The server's address, read by its shell: the one its default route goes out from (`ip route get`, on Linux),
/// else the first `hostname -I` lists (Linux only: elsewhere `-I` can mean something else, such as setting the
/// name), else its host name, from `uname -n` where there is no `hostname`. Plain POSIX shell and `sed`.
const ADDRESS: &str = r#""$(a=$(ip route get 1.1.1.1 2>/dev/null | sed -n 's/.* src \([^ ]*\).*/\1/p'); [ -n "$a" ] || a=$([ "$(uname -s)" = Linux ] && hostname -I 2>/dev/null | cut -d' ' -f1); echo "${a:-$(hostname 2>/dev/null || uname -n)}")""#;
/// The user signed in, read by the server's shell.
const WHOAMI: &str = r#""$(id -un)""#;
/// How long the server has been up, read by its shell: the short form where there is one.
const UPTIME: &str = r#""$(uptime -p 2>/dev/null || uptime)""#;

/// Fill in the blanks. A blank with no value and no default is an error naming it.
pub fn fill(script: &str, values: &BTreeMap<String, String>, quote: Quote) -> Result<String> {
    fill_on(script, values, quote, None)
}

/// Fill in the blanks for one server: the person's answers first, then the built-in variables from `here`.
///
/// A built-in variable's value is never put into the script itself, where the script's own quotes (`'{{host}}'`,
/// a here-document, backquotes) could change how it is read. It is set once, quoted as one word, in front of the
/// script (`SG_HOST=web-1; `), and the script reads the variable in the way that fits the quotes around the
/// blank: `"$SG_HOST"` outside quotes, `${SG_HOST}` inside double quotes or a here-document, and `'"$SG_HOST"'`
/// (close, read, open again) inside single quotes. Either way the value is text, never code, to the server's
/// shell. But a program the script hands it to may read it again as code (`eval`, `sh -c "…"`, `awk '…'`,
/// `sudo bash <<EOF`), so a value Shellglow knows goes in only when it looks like a host name ([`host_like`]);
/// anything else is refused, wherever the blank is. What the server's shell reads itself is allowed anywhere.
///
/// The variables are plain shell variables, not exported: they need sh, bash or zsh on the server, and a shell
/// the script starts (`sudo sh -c`) doesn't see them, but text the script hands it does.
pub fn fill_here(
    script: &str,
    values: &BTreeMap<String, String>,
    quote: Quote,
    here: &Here,
) -> Result<String> {
    fill_on(script, values, quote, Some(here))
}

fn fill_on(
    script: &str,
    values: &BTreeMap<String, String>,
    quote: Quote,
    here: Option<&Here>,
) -> Result<String> {
    let known = variables(script);
    let built = here.map(Here::assignments);
    let mut used = [false; BUILT_INS.len()];
    let mut out = String::new();
    for piece in pieces(script) {
        match piece {
            Piece::Plain(text) => out.push_str(text),
            Piece::Blank { name, .. } => {
                let found = built.iter().flatten().zip(used.iter_mut()).find(|((n, ..), _)| *n == name);
                if !values.contains_key(name)
                    && let Some(((_, var, _, known), used)) = found
                {
                    if here.is_some_and(|h| h.not_posix) {
                        return Err(Error::Invalid(format!(
                            "{{{{{name}}}}} needs a POSIX shell (sh, bash or zsh) on the server, and this server \
                             doesn't run one"
                        )));
                    }
                    // Set in front, read here.
                    *used = true;
                    out.push_str(&read_as(name, var, context(&out), known.as_deref())?);
                    continue;
                }
                let default = known.iter().find(|v| v.name == name).and_then(|v| v.default.as_ref());
                let value = values.get(name).or(default);
                let value = value.ok_or_else(|| Error::Invalid(format!("\"{name}\" has no value")))?;
                match quote {
                    Quote::None => out.push_str(value),
                    Quote::Shell => out.push_str(&shell_quote(value)),
                }
            }
        }
    }
    let set: Vec<String> = built
        .iter()
        .flatten()
        .zip(used)
        .filter(|(_, used)| *used)
        .map(|((_, var, value, _), _)| format!("{var}={value}"))
        .collect();
    if set.is_empty() {
        return Ok(out);
    }
    Ok(format!("{}; {out}", set.join(" ")))
}

/// A package and what is in it. The top has no name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Package {
    pub name: String,
    /// `web/nginx`
    pub path: String,
    /// Sorted by name.
    pub packages: Vec<Package>,
    /// Sorted by label.
    pub snippets: Vec<Id>,
}

/// Sort snippets into the tree their `package` names (`web/nginx`) describe.
pub fn tree(snippets: &[Snippet]) -> Package {
    let mut sorted: Vec<&Snippet> = snippets.iter().collect();
    sorted.sort_by_key(|s| (s.label.to_lowercase(), s.id.clone()));
    let mut top = Package::default();
    for snippet in sorted {
        let mut here = &mut top;
        for name in snippet.package.split('/').map(str::trim).filter(|n| !n.is_empty()) {
            let key = |p: &Package| (p.name.to_lowercase(), p.name.clone());
            let want = (name.to_lowercase(), name.to_string());
            let place = match here.packages.binary_search_by_key(&want, key) {
                Ok(place) => place,
                Err(place) => {
                    let path =
                        if here.path.is_empty() { name.into() } else { format!("{}/{name}", here.path) };
                    here.packages.insert(place, Package { name: name.into(), path, ..Package::default() });
                    place
                }
            };
            let Some(next) = here.packages.get_mut(place) else { break };
            here = next;
        }
        here.snippets.push(snippet.id.clone());
    }
    top
}

/// Snippets that fit the query, best first. Names count most, then tags and packages, then the script itself.
pub fn search<'a>(snippets: &'a [Snippet], query: &str) -> Vec<&'a Snippet> {
    let pattern = Pattern::new(query);
    let needle = query.trim().to_lowercase();
    let mut found: Vec<(i64, &Snippet)> = snippets
        .iter()
        .filter_map(|s| {
            let label = pattern.score(&s.label).map(|n| 1000 + n);
            let words = || s.tags.iter().chain([&s.package]).filter_map(|t| pattern.score(t)).max();
            let script = || s.script.to_lowercase().contains(&needle).then_some(0);
            Some((label.or_else(words).or_else(script)?, s))
        })
        .collect();
    found
        .sort_by(|(a, x), (b, y)| b.cmp(a).then_with(|| x.label.to_lowercase().cmp(&y.label.to_lowercase())));
    found.into_iter().map(|(_, s)| s).collect()
}

/// One host's part of a run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunItem {
    pub host: Id,
    pub label: String,
    /// What to run there, with every blank filled in.
    pub script: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunPlan {
    /// Hosts in one batch run at the same time; batches follow each other.
    pub batches: Vec<Vec<RunItem>>,
    /// Targets that no longer exist.
    pub missing: Vec<Id>,
}

/// Plan running a snippet on several hosts, at most `at_once` at a time (0 means all).
///
/// The built-in variables are filled in for each host unless `values` has them.
pub fn plan(
    snippet: &Snippet,
    targets: &[Id],
    hosts: &[Host],
    values: &BTreeMap<String, String>,
    quote: Quote,
    at_once: usize,
) -> Result<RunPlan> {
    let mut items = Vec::new();
    let mut missing = Vec::new();
    let mut seen = HashSet::new();
    for id in targets.iter().filter(|id| seen.insert(*id)) {
        let Some(host) = hosts.iter().find(|h| h.id == *id) else {
            missing.push(id.clone());
            continue;
        };
        let here = Here {
            name: host.label.clone(),
            address: host.address.clone(),
            user: host.options.username.clone(),
            not_posix: not_posix(&host.os),
        };
        let script = fill_here(&snippet.script, values, quote, &here)?;
        items.push(RunItem { host: host.id.clone(), label: host.label.clone(), script });
    }
    let size = if at_once == 0 { items.len().max(1) } else { at_once };
    Ok(RunPlan { batches: items.chunks(size).map(<[RunItem]>::to_vec).collect(), missing })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(list: &[(&str, &str)]) -> BTreeMap<String, String> {
        list.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn only_variables_without_a_suggested_answer_need_a_person() {
        let script =
            "cd {{folder:/tmp}} && echo {{host}} {{service}} {{when}} {{service}} {{.Names}} {{note:}}";
        assert_eq!(unanswered(script), ["service", "when"]);
        assert!(unanswered("uptime").is_empty());
    }

    #[test]
    fn names_of_secrets_are_told_apart_from_ordinary_ones() {
        for name in ["password", "DB_PASSWORD", "api-token", "client_secret", "pin", "ssh_key", "pass"] {
            assert!(looks_secret(name), "{name}");
        }
        for name in ["service", "path", "keyboard", "compass", "pinned", "dir"] {
            assert!(!looks_secret(name), "{name}");
        }
    }
    fn snippet(id: &str, label: &str, package: &str, script: &str) -> Snippet {
        Snippet {
            id: id.into(),
            label: label.into(),
            package: package.into(),
            script: script.into(),
            ..Snippet::default()
        }
    }

    #[test]
    fn blanks_are_found_once_with_their_default() {
        let found = variables("cp {{ file }} {{dir:/tmp}}/{{file:a.txt}} {{dir:/x}} {{é_1}}");
        let got: Vec<_> = found.iter().map(|v| (v.name.as_str(), v.default.as_deref())).collect();
        assert_eq!(got, [("file", Some("a.txt")), ("dir", Some("/tmp")), ("é_1", None)]);
    }

    #[test]
    fn other_braces_are_left_alone() {
        let script = "docker ps --format '{{.Names}}' {{ }} {{1x}} {{ \\{{name}} {{a b}} {{open";
        assert!(variables(script).is_empty());
        let filled = fill(script, &values(&[("name", "x")]), Quote::None).unwrap();
        assert_eq!(filled, script.replace("\\{{", "{{"));
    }

    #[test]
    fn values_are_quoted_for_the_shell() {
        let v = values(&[("a", "it's; rm $x"), ("b", "plain-1.txt"), ("c", "")]);
        assert_eq!(
            fill("echo {{a}} {{b}} {{c}}", &v, Quote::Shell).unwrap(),
            r"echo 'it'\''s; rm $x' plain-1.txt ''"
        );
        assert_eq!(fill("{{a}}", &v, Quote::None).unwrap(), "it's; rm $x");
        assert_eq!(fill("{{n:80}}{{n}}", &v, Quote::Shell).unwrap(), "8080");
        assert_eq!(fill("{{n:}}x", &v, Quote::None).unwrap(), "x");
        let problem = fill("{{who}}", &v, Quote::Shell).unwrap_err().to_string();
        assert!(problem.contains("who"), "{problem}");
        assert_eq!(fill("{{a}}", &values(&[("a", "{{b}}"), ("b", "no")]), Quote::None).unwrap(), "{{b}}");
    }

    #[test]
    fn built_ins_are_never_asked_for() {
        let script = "echo {{host}} {{address}} {{user}} {{hostname}} {{uptime}} {{service:nginx}} {{dir}}";
        let names: Vec<_> = asked(script).into_iter().map(|v| v.name).collect();
        assert_eq!(names, ["service", "dir"]);
        assert!(BUILT_INS.iter().all(|b| is_built_in(b)) && !is_built_in("service"));
    }

    #[test]
    fn built_ins_come_from_the_server() {
        let here = Here {
            name: "web-1".into(),
            address: "10.0.0.5".into(),
            user: Some("ana".into()),
            ..Here::default()
        };
        let got = fill_here(
            "echo {{host}}|{{address}}|{{user}}|{{hostname}}|{{uptime}}|{{dir}}",
            &values(&[("dir", "/srv")]),
            Quote::None,
            &here,
        )
        .unwrap();
        assert_eq!(
            got,
            r#"SG_HOST=web-1 SG_ADDRESS=10.0.0.5 SG_USER=ana SG_HOSTNAME="$(hostname 2>/dev/null || uname -n)" SG_UPTIME="$(uptime -p 2>/dev/null || uptime)"; echo "$SG_HOST"|"$SG_ADDRESS"|"$SG_USER"|"$SG_HOSTNAME"|"$SG_UPTIME"|/srv"#
        );
        // Nothing known: the server's shell is asked, for an address first.
        let none = fill_here("{{host}} {{address}} {{user}}", &values(&[]), Quote::None, &Here::default());
        assert_eq!(
            none.unwrap(),
            format!(
                r#"SG_HOST="$(hostname 2>/dev/null || uname -n)" SG_ADDRESS={ADDRESS} SG_USER="$(id -un)"; "$SG_HOST" "$SG_ADDRESS" "$SG_USER""#
            )
        );
        assert!(ADDRESS.contains("hostname -I") && ADDRESS.contains(":-$(hostname 2>/dev/null || uname -n)"));
        // The address the server goes out from comes first; `hostname -I` lists addresses in no useful order.
        let route = ADDRESS.find("ip route get 1.1.1.1 2>/dev/null").unwrap();
        assert!(route < ADDRESS.find("hostname -I").unwrap(), "{ADDRESS}");
        // Only the ones used are set, once each; none used, nothing is added.
        assert_eq!(
            fill_here("{{user}} {{user}}", &values(&[]), Quote::None, &here).unwrap(),
            r#"SG_USER=ana; "$SG_USER" "$SG_USER""#
        );
        assert_eq!(fill_here("df -h", &values(&[]), Quote::None, &here).unwrap(), "df -h");
        // A person's answer still wins, and other blanks still need one.
        assert_eq!(fill_here("{{user}}", &values(&[("user", "bo")]), Quote::None, &here).unwrap(), "bo");
        assert!(fill_here("{{dir}}", &values(&[]), Quote::None, &here).is_err());
        // Plain fill knows nothing about the server.
        assert!(fill("{{host}}", &values(&[]), Quote::None).is_err());
    }

    #[test]
    fn a_known_value_that_isnt_host_like_is_refused_wherever_it_goes() {
        let evil = Here { name: "a';rm -rf ~;'\"`id`$(id)\nEOF".into(), ..Here::default() };
        let spaced = Here { name: "web 1".into(), ..Here::default() };
        let places = [
            // Plain words of the script itself, whatever program gets them.
            "echo {{host}}",
            "printf '%s\\n' {{host}}",
            "printf %s {{host}}",
            "[ {{host}} = x ]",
            "test -n {{host}}",
            "echo {{host}} | sh",
            "printf '%s\\n' {{host}} | sh",
            "echo hi > {{host}}",
            "echo hi >> /tmp/{{host}}",
            "cat < {{host}}",
            "ping -c 1 {{host}}",
            "grep {{host}} /etc/hosts",
            "eval echo {{host}}",
            "sudo sh -c echo {{host}}",
            "printf -v {{host}} x",
            "{{host}}",
            // Anywhere else.
            "echo '{{host}}'",
            "sh -c 'echo {{host}}'",
            "echo $'{{host}}'",
            "echo \"{{host}}\"",
            "sh -c \"echo {{host}}\"",
            "sudo bash <<EOF\necho {{host}}\nEOF",
            "echo `echo {{host}}`",
            "echo $(echo {{host}})",
            "echo $(echo \"{{host}}\")",
            "echo $((1+{{host}}))",
            "(echo {{host}})",
        ];
        for here in [&evil, &spaced] {
            for script in places {
                let problem = fill_here(script, &values(&[]), Quote::None, here).unwrap_err().to_string();
                assert!(problem.contains("can't go safely into a script"), "{script:?} {here:?}: {problem}");
                assert!(problem.contains("rename the host"), "{problem}");
            }
        }
        // The message says which value is at fault; the address and the user are held to the same rule.
        let at = Here { address: "a b".into(), user: Some("u$(id)".into()), ..Here::default() };
        for (script, what) in [
            ("echo {{address}}", "{{address}} stands for the saved address,"),
            ("echo {{user}}", "{{user}} stands for the user,"),
        ] {
            let problem = fill_here(script, &values(&[]), Quote::None, &at).unwrap_err().to_string();
            assert!(problem.contains(what), "{problem}");
        }
        let problem = fill_here("echo {{host}}", &values(&[]), Quote::None, &spaced).unwrap_err().to_string();
        assert!(problem.contains("{{host}} stands for the saved name,"), "{problem}");
        // A quoted here-document fills nothing in, whatever the value.
        let web = Here { name: "web-1".into(), ..Here::default() };
        assert!(fill_here("cat <<'EOF'\n{{host}}\nEOF", &values(&[]), Quote::None, &web).is_err());
        // The person's own answer is theirs to give, as typed.
        let mine = fill_here("echo {{host}}", &values(&[("host", "web 1")]), Quote::None, &spaced).unwrap();
        assert_eq!(mine, "echo web 1");
        // A host-like name goes anywhere, and what the server reads itself is its own.
        for script in places {
            assert!(fill_here(script, &values(&[]), Quote::None, &web).is_ok(), "{script:?}");
            let read = script.replace("{{host}}", "{{hostname}}");
            assert!(fill_here(&read, &values(&[]), Quote::None, &Here::default()).is_ok(), "{read:?}");
        }
    }

    #[test]
    fn built_ins_fit_the_quotes_around_them() {
        let here = Here { name: "web-1".into(), ..Here::default() };
        let body = |script: &str| {
            let got = fill_here(script, &values(&[]), Quote::None, &here).unwrap();
            got.split_once("; ").unwrap().1.to_string()
        };
        for (script, want) in [
            ("echo {{host}}", r#"echo "$SG_HOST""#),
            ("echo \"on {{host}}\"", r#"echo "on ${SG_HOST}""#),
            ("awk '/{{host}}/'", r#"awk '/'"$SG_HOST"'/'"#),
            ("echo $'a\\'{{host}}'", r#"echo $'a\''"$SG_HOST"$''"#),
            ("echo \"it's {{host}}\"", r#"echo "it's ${SG_HOST}""#),
            ("echo 'say \"{{host}}\"'", r#"echo 'say "'"$SG_HOST"'"'"#),
            ("echo \\\"{{host}}", r#"echo \""$SG_HOST""#),
            ("echo \"a\\\"{{host}}\"", r#"echo "a\"${SG_HOST}""#),
            ("echo 'a'\\''{{host}}'", r#"echo 'a'\'''"$SG_HOST"''"#),
            ("# it's\necho {{host}}", "# it's\necho \"$SG_HOST\""),
            ("echo x#'\necho '{{host}}'", "echo x#'\necho '\"$SG_HOST\"'"),
            ("echo \"$(echo {{host}})\"", r#"echo "$(echo "$SG_HOST")""#),
            ("echo \"`echo {{host}}`\"", r#"echo "`echo "$SG_HOST"`""#),
            ("cat <<EOF\non {{host}}\nEOF", "cat <<EOF\non ${SG_HOST}\nEOF"),
            ("cat <<-EOF\n\tEOF\necho {{host}}", "cat <<-EOF\n\tEOF\necho \"$SG_HOST\""),
            ("cat <<EOF; echo 'x'\nit's {{host}}\nEOF", "cat <<EOF; echo 'x'\nit's ${SG_HOST}\nEOF"),
        ] {
            assert_eq!(body(script), want, "{script}");
        }
        // The person's own answer, put in as typed, counts too.
        let got = fill_here("echo {{a}} {{host}}'", &values(&[("a", "'x")]), Quote::None, &here).unwrap();
        assert!(got.ends_with(r#"echo 'x '"$SG_HOST"''"#), "{got}");
    }

    #[test]
    fn host_like_is_letters_digits_and_a_few_marks() {
        for ok in ["web-1.eu", "10.0.0.5", "fe80::1%eth0", "ana@web", "a_b", "WEB:22"] {
            assert!(host_like(ok), "{ok}");
        }
        for bad in
            ["", "-x", "a b", "a/b", "a%b", "%:x", "a,b", "a+b", "a=b", "é", "a'b", "a;b", "a$b", "a\nb"]
        {
            assert!(!host_like(bad), "{bad:?}");
        }
        // Every host-like value is one word to a shell as it is.
        for ok in ["web-1.eu", "fe80::1%eth0", "ana@db_3", "WEB:22"] {
            assert_eq!(shell_quote(ok), ok);
        }
    }

    #[test]
    fn the_reader_knows_here_strings_arithmetic_case_and_braces() {
        // A here-string is a word, not a here-document.
        assert_eq!(context("cat <<< word\necho "), Context::Plain);
        assert_eq!(context("cat <<<'x'; echo '"), Context::Single);
        // `<<` in arithmetic is a shift.
        assert_eq!(context("echo $((1<<2))\necho "), Context::Plain);
        assert_eq!(context("((x = 1 << 2))\necho "), Context::Plain);
        assert_eq!(context("echo $(( (1<<2) + 1 ))\necho '"), Context::Single);
        assert_eq!(context("echo $((1<<2"), Context::Nested);
        assert_eq!(context("echo $(( (1) << 2 ))\necho "), Context::Plain);
        // A `case` inside `$(…)` or a subshell can't be read; a built-in after it is refused.
        assert_eq!(context("x=$(case a in a) echo "), Context::Unsure);
        assert_eq!(context("(case a in a) echo "), Context::Unsure);
        assert_eq!(context("echo \"$(case a in a) echo "), Context::Unsure);
        assert_eq!(context("echo `case a in a) echo "), Context::Unsure);
        assert_eq!(context("echo \"`case a in a) echo "), Context::Unsure);
        assert_eq!(context("echo \"$((1<<2))\"\necho "), Context::Plain);
        assert_eq!(context("case a in a) echo "), Context::Plain);
        assert_eq!(context("x=$(echo casey) "), Context::Plain);
        let web = Here { name: "web".into(), ..Here::default() };
        assert!(
            fill_here("x=$(case a in a) echo {{host}};; esac)", &values(&[]), Quote::None, &web).is_err()
        );
        // `{` and `}` don't start a word, so `#` after them is no comment.
        assert_eq!(context("echo a{#'b\n"), Context::Single);
        assert_eq!(context("echo }#'b\n"), Context::Single);
        assert_eq!(context("echo { #'b\n"), Context::Plain);
    }

    #[test]
    fn quotes_or_commands_inside_arithmetic_make_the_reader_unsure() {
        // The reader doesn't follow quotes inside `$((…))`; a shell does, so what follows can't be trusted.
        let attack = "$(( $(echo \"))'\") )); sh -c \"echo '{{host}}\"";
        for name in ["web", "x'; reboot; '"] {
            let here = Here { name: name.into(), ..Here::default() };
            let problem = fill_here(attack, &values(&[]), Quote::None, &here).unwrap_err().to_string();
            assert!(problem.contains("can't tell"), "{name}: {problem}");
        }
        // Also in a here-document after it.
        assert_eq!(context("echo $(( 'a' )); cat <<EOF\non "), Context::Unsure);
        for start in ["echo $(( 'a' ", "echo $(( \"a\" ", "echo $(( `a` ", "echo $(( $(a) ", "(( $(a) )) "] {
            assert_eq!(context(start), Context::Unsure, "{start}");
        }
        // Plain arithmetic, and a variable in it, are read as before.
        assert_eq!(context("echo $(( $x + 1 ))\necho "), Context::Plain);
        assert_eq!(context("echo $(( (1) + 2 )) "), Context::Plain);
    }

    #[test]
    fn built_ins_are_refused_where_there_is_no_posix_shell() {
        assert!(not_posix("windows") && not_posix("Windows Server") && not_posix("cisco"));
        assert!(!not_posix("ubuntu") && !not_posix("") && !not_posix("macos"));
        let here = Here { name: "w".into(), not_posix: true, ..Here::default() };
        let problem = fill_here("echo {{host}}", &values(&[]), Quote::None, &here).unwrap_err().to_string();
        assert!(problem.contains("POSIX"), "{problem}");
        // Nothing built in, nothing in the way.
        assert_eq!(fill_here("dir {{d}}", &values(&[("d", "C:")]), Quote::None, &here).unwrap(), "dir C:");
    }

    /// A POSIX shell to try scripts in: `sh` on the path, or the one Git for Windows brings.
    fn real_sh() -> Option<std::path::PathBuf> {
        let works = |p: &std::path::Path| {
            std::process::Command::new(p).args(["-c", "exit 0"]).output().is_ok_and(|o| o.status.success())
        };
        ["sh", r"C:\Program Files\Git\usr\bin\sh.exe", r"C:\Program Files\Git\bin\sh.exe"]
            .into_iter()
            .map(std::path::PathBuf::from)
            .find(|p| works(p))
    }

    #[test]
    fn host_like_values_stay_text_in_a_real_shell() {
        let Some(sh) = real_sh() else {
            eprintln!("no POSIX shell here; skipped");
            return;
        };
        let run = |script: &str| {
            let out = std::process::Command::new(&sh).args(["-c", script]).output().unwrap();
            assert!(out.status.success(), "{script}: {}", String::from_utf8_lossy(&out.stderr));
            String::from_utf8(out.stdout).unwrap()
        };
        // A value that isn't host-like never reaches the shell at all.
        let hostile = [
            "web 1",
            "a  *  b",
            "it's \"quoted\"",
            "x;rm -rf ~;echo pwned",
            "$(echo pwned)",
            "`echo pwned`",
            "line 1\nline 2",
            "back\\slash ${HOME}",
        ];
        for name in hostile {
            let here = Here { name: name.into(), ..Here::default() };
            assert!(
                fill_here("printf '%s|' {{host}}", &values(&[]), Quote::None, &here).is_err(),
                "{name:?}"
            );
        }
        // In every quoting form, the host-like values a shell reads back as they are.
        for name in ["web-1", "rack-2.eu", "fe80::1%eth0", "ana@db_3", "WEB:22"] {
            let here = Here { name: name.into(), ..Here::default() };
            for (script, want) in [
                ("printf '%s|' {{host}}", format!("{name}|")),
                ("[ {{host}} = '{name}' ] && printf ok", "ok".to_string()),
                ("printf '%s|' {{host}} | cat", format!("{name}|")),
                ("printf 'printf \"%%s|\" %s' {{host}} | sh", format!("{name}|")),
                ("printf '%s|' \"on {{host}}\"", format!("on {name}|")),
                ("printf '%s|' \"$(printf '%s' {{host}})\"", format!("{name}|")),
                ("printf '%s|' `printf '%s' {{host}}`", format!("{name}|")),
                ("cat <<EOF\non {{host}}\nEOF", format!("on {name}\n")),
                ("printf '%s|' 'on {{host}}!'", format!("on {name}!|")),
                ("sh -c 'printf \"%s|\" \"{{host}}\"'", format!("{name}|")),
                ("sh -c \"printf '%s|' {{host}}\"", format!("{name}|")),
            ] {
                let script = script.replace("{name}", name);
                let filled = fill_here(&script, &values(&[]), Quote::None, &here).unwrap();
                assert_eq!(run(&filled), want, "{script} with {name:?}");
            }
        }
        // The address read on the server is the one its default route goes out from.
        let dir = std::env::temp_dir().join(format!("shellglow-route-{}", crate::model::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ip = dir.join("ip");
        std::fs::write(&ip, "#!/bin/sh\necho '1.1.1.1 via 10.0.0.1 dev eth0 src 10.9.8.7 uid 1000'\n")
            .unwrap();
        let bin = dir.to_string_lossy().replace('\\', "/");
        let filled =
            fill_here("printf '%s' {{address}}", &values(&[]), Quote::None, &Here::default()).unwrap();
        let routed = format!("chmod +x '{bin}/ip'; PATH=\"$(cd '{bin}' && pwd):$PATH\"; {filled}");
        let got = run(&routed);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(got, "10.9.8.7", "{routed}");
        // An address read on the server is never empty.
        let filled =
            fill_here("printf '%s' {{address}}", &values(&[]), Quote::None, &Here::default()).unwrap();
        assert!(!run(&filled).trim().is_empty(), "{filled}");
    }

    #[test]
    fn hostname_dash_i_is_only_asked_of_linux() {
        let Some(sh) = real_sh() else {
            eprintln!("no POSIX shell here; skipped");
            return;
        };
        let filled =
            fill_here("printf '%s' {{address}}", &values(&[]), Quote::None, &Here::default()).unwrap();
        for (kernel, want) in [("FreeBSD", "bsdbox"), ("Linux", "9.9.9.9")] {
            let dir = std::env::temp_dir().join(format!("shellglow-uname-{}", crate::model::new_id()));
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("ip"), "#!/bin/sh\nexit 1\n").unwrap();
            std::fs::write(dir.join("uname"), format!("#!/bin/sh\necho {kernel}\n")).unwrap();
            std::fs::write(
                dir.join("hostname"),
                "#!/bin/sh\nif [ \"$1\" = -I ]; then echo 9.9.9.9 >\"$(dirname \"$0\")/asked\"; echo 9.9.9.9; \
                 else echo bsdbox; fi\n",
            )
            .unwrap();
            let bin = dir.to_string_lossy().replace('\\', "/");
            let script =
                format!("cd '{bin}' && chmod +x ip uname hostname && PATH=\"$(pwd):$PATH\" && {filled}");
            let out = std::process::Command::new(&sh).args(["-c", &script]).output().unwrap();
            let asked = dir.join("asked").exists();
            let _ = std::fs::remove_dir_all(&dir);
            assert_eq!(String::from_utf8_lossy(&out.stdout), want, "{kernel}");
            assert_eq!(asked, kernel == "Linux", "{kernel}");
        }
    }

    #[test]
    fn packages_form_a_tree() {
        let top = tree(&[
            snippet("1", "restart", "web/nginx", ""),
            snippet("2", "Reload", "web / nginx/", ""),
            snippet("3", "disk", "", ""),
            snippet("4", "dump", "Db", ""),
            snippet("5", "logs", "web", ""),
        ]);
        assert_eq!(top.snippets, ["3"]);
        assert_eq!(top.packages.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Db", "web"]);
        let web = &top.packages[1];
        assert_eq!(
            (web.snippets.clone(), web.packages[0].path.as_str()),
            (vec!["5".to_string()], "web/nginx")
        );
        assert_eq!(web.packages[0].snippets, ["2", "1"]);
    }

    #[test]
    fn search_prefers_names() {
        let mut tagged = snippet("3", "cleanup", "", "apt clean");
        tagged.tags = vec!["disk".into()];
        let all = [snippet("1", "other", "", "du -sh disk"), tagged, snippet("2", "Disk usage", "", "df -h")];
        let ids = |q| search(&all, q).iter().map(|s| s.id.as_str()).collect::<Vec<_>>();
        assert_eq!(ids("disk"), ["2", "3", "1"]);
        assert_eq!(ids("zzz"), Vec::<&str>::new());
        assert_eq!(ids("").len(), 3);
    }

    #[test]
    fn runs_are_planned_in_batches() {
        let host = |id: &str, user: Option<&str>| {
            let mut h = Host {
                id: id.into(),
                label: format!("h-{id}"),
                address: "10.0.0.1".into(),
                ..Host::default()
            };
            h.options.username = user.map(String::from);
            h
        };
        let hosts = [host("a", Some("ana")), host("b", None), host("c", None)];
        let s = snippet("1", "x", "", "echo {{user:root}} {{host}} {{address}} {{n}}");
        let targets = ["a", "gone", "b", "a", "c"].map(String::from);
        let plan2 = plan(&s, &targets, &hosts, &values(&[("n", "7")]), Quote::Shell, 2).unwrap();
        assert_eq!(plan2.missing, ["gone"]);
        assert_eq!(plan2.batches.iter().map(Vec::len).collect::<Vec<_>>(), [2, 1]);
        assert_eq!(
            plan2.batches[0][0].script,
            r#"SG_HOST=h-a SG_ADDRESS=10.0.0.1 SG_USER=ana; echo "$SG_USER" "$SG_HOST" "$SG_ADDRESS" 7"#
        );
        // A user Shellglow doesn't know is read on the server, not taken from the suggested answer.
        assert_eq!(
            plan2.batches[0][1].script,
            r#"SG_HOST=h-b SG_ADDRESS=10.0.0.1 SG_USER="$(id -un)"; echo "$SG_USER" "$SG_HOST" "$SG_ADDRESS" 7"#
        );
        let mine =
            plan(&s, &targets, &hosts, &values(&[("n", "7"), ("host", "x y")]), Quote::Shell, 0).unwrap();
        assert_eq!(
            mine.batches[0][0].script,
            r#"SG_ADDRESS=10.0.0.1 SG_USER=ana; echo "$SG_USER" 'x y' "$SG_ADDRESS" 7"#,
            "the person's answer wins"
        );
        assert_eq!(
            plan(&s, &targets, &hosts, &values(&[("n", "7")]), Quote::None, 0).unwrap().batches.len(),
            1
        );
        assert!(plan(&s, &targets, &hosts, &values(&[]), Quote::None, 0).is_err());
        assert!(plan(&s, &[], &hosts, &values(&[]), Quote::None, 0).unwrap().batches.is_empty());
    }
}
