// SPDX-License-Identifier: GPL-3.0-only
//! Language services: completion, signature help, hover, diagnostics, go to definition, symbols, code actions
//! and formatting.
//!
//! The shapes follow the Language Server Protocol, so an LSP client can later be plugged in as one more
//! provider without changing the editor, but nothing here needs an external server. Positions and ranges are
//! `char` indices into the document, like everywhere else in the editor; [`to_lsp_position`] and
//! [`from_lsp_position`] convert to and from LSP's line and UTF-16 column.
//!
//! Each provider trait has a default that returns nothing, so a provider implements only what it supports.
//! [`LanguageServices`] holds the providers per language and merges their answers.
//!
//! Providers read untrusted document text: they never log it and never execute anything.

use crate::text::{Text, is_word_char};
use std::collections::HashSet;
use std::ops::Range;
use std::sync::Arc;

/// A replacement of a range of the document by new text.
pub type TextEdit = (Range<usize>, String);

/// How serious a diagnostic is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    Error,
    Warning,
    Information,
    Hint,
}

/// A problem found in the document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub range: Range<usize>,
    pub severity: Severity,
    pub message: String,
    /// What found it, such as `json`.
    pub source: Option<String>,
    pub code: Option<String>,
}

/// What a completion item is, for its icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CompletionItemKind {
    Text,
    Method,
    Function,
    Constructor,
    Field,
    Variable,
    Class,
    Interface,
    Module,
    Property,
    Unit,
    Value,
    Enum,
    Keyword,
    Snippet,
    Color,
    File,
    Reference,
    Folder,
    EnumMember,
    Constant,
    Struct,
    Event,
    Operator,
    Type,
}

/// One completion proposal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompletionItem {
    pub label: String,
    pub kind: CompletionItemKind,
    /// A short line next to the label, such as a signature.
    pub detail: Option<String>,
    /// Plain text or Markdown.
    pub documentation: Option<String>,
    pub insert_text: String,
    /// Sorts the list; the label when absent.
    pub sort_text: Option<String>,
    /// What the insert text replaces (usually the word typed so far); the cursor alone when absent.
    pub replace: Option<Range<usize>>,
}

impl CompletionItem {
    /// An item that inserts its label.
    pub fn new(label: &str, kind: CompletionItemKind) -> Self {
        Self {
            label: label.to_string(),
            kind,
            detail: None,
            documentation: None,
            insert_text: label.to_string(),
            sort_text: None,
            replace: None,
        }
    }

    fn sort_key(&self) -> &str {
        self.sort_text.as_deref().unwrap_or(&self.label)
    }
}

/// One parameter of a signature.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParameterInfo {
    pub label: String,
    pub documentation: Option<String>,
}

/// One signature of a callable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignatureInfo {
    pub label: String,
    pub documentation: Option<String>,
    pub parameters: Vec<ParameterInfo>,
}

/// The signatures of the call the cursor is in, and which parameter it is at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignatureHelp {
    pub signatures: Vec<SignatureInfo>,
    pub active_signature: usize,
    pub active_parameter: usize,
}

/// What to show when the pointer rests on something.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hover {
    /// Plain text or Markdown.
    pub contents: String,
    /// The range the hover is about.
    pub range: Option<Range<usize>>,
}

/// A place in this document or another one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    /// The other document, or `None` for this one.
    pub uri: Option<String>,
    pub range: Range<usize>,
}

/// What a symbol is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SymbolKind {
    File,
    Module,
    Namespace,
    Package,
    Class,
    Method,
    Property,
    Field,
    Constructor,
    Enum,
    Interface,
    Function,
    Variable,
    Constant,
    String,
    Number,
    Boolean,
    Array,
    Object,
    Key,
    Null,
    EnumMember,
    Struct,
    Event,
    Operator,
    TypeParameter,
}

/// A named thing in the document, for the outline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Symbol {
    pub name: String,
    pub kind: SymbolKind,
    pub range: Range<usize>,
    pub children: Vec<Symbol>,
}

/// A fix or refactoring offered for a range.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeAction {
    pub id: String,
    pub title: String,
    pub edits: Vec<TextEdit>,
}

/// The document a request is about.
#[derive(Clone, Copy, Debug)]
pub struct DocumentContext<'a> {
    pub text: &'a Text,
    /// Such as `json` or `lua`.
    pub language_id: &'a str,
    pub uri: Option<&'a str>,
    /// Goes up with every change, as LSP's document version.
    pub version: u64,
}

impl<'a> DocumentContext<'a> {
    pub fn new(text: &'a Text, language_id: &'a str) -> Self {
        Self { text, language_id, uri: None, version: 0 }
    }
}

pub trait CompletionProvider: Send + Sync {
    /// Characters that open the completion list when typed, such as `.`.
    fn trigger_characters(&self) -> &[char] {
        &[]
    }

    fn completions(&self, _ctx: &DocumentContext<'_>, _pos: usize) -> Vec<CompletionItem> {
        Vec::new()
    }
}

pub trait SignatureProvider: Send + Sync {
    /// Characters that open signature help when typed, such as `(` and `,`.
    fn signature_trigger_characters(&self) -> &[char] {
        &[]
    }

    fn signature_help(&self, _ctx: &DocumentContext<'_>, _pos: usize) -> Option<SignatureHelp> {
        None
    }
}

pub trait HoverProvider: Send + Sync {
    fn hover(&self, _ctx: &DocumentContext<'_>, _pos: usize) -> Option<Hover> {
        None
    }
}

pub trait DiagnosticsProvider: Send + Sync {
    fn diagnostics(&self, _ctx: &DocumentContext<'_>) -> Vec<Diagnostic> {
        Vec::new()
    }
}

pub trait DefinitionProvider: Send + Sync {
    fn definition(&self, _ctx: &DocumentContext<'_>, _pos: usize) -> Vec<Location> {
        Vec::new()
    }
}

pub trait SymbolProvider: Send + Sync {
    fn symbols(&self, _ctx: &DocumentContext<'_>) -> Vec<Symbol> {
        Vec::new()
    }
}

pub trait CodeActionProvider: Send + Sync {
    fn actions(&self, _ctx: &DocumentContext<'_>, _range: Range<usize>) -> Vec<CodeAction> {
        Vec::new()
    }
}

pub trait FormattingProvider: Send + Sync {
    /// The edits that format the whole document, or `None` if this provider cannot format it.
    fn format(&self, _ctx: &DocumentContext<'_>) -> Option<Vec<TextEdit>> {
        None
    }
}

/// The language id that registers a provider for every language.
pub const ANY_LANGUAGE: &str = "*";

/// Providers registered for one language id (or [`ANY_LANGUAGE`]), in registration order.
struct Registered<P: ?Sized> {
    language: String,
    provider: Arc<P>,
}

fn applies(language: &str, id: &str) -> bool {
    language == ANY_LANGUAGE || language.eq_ignore_ascii_case(id)
}

fn for_language<'a, P: ?Sized>(
    list: &'a [Registered<P>],
    id: &'a str,
) -> impl Iterator<Item = &'a Arc<P>> + 'a {
    list.iter().filter(move |r| applies(&r.language, id)).map(|r| &r.provider)
}

/// The language services of the editor: providers per language, and their merged answers.
#[derive(Default)]
pub struct LanguageServices {
    completion: Vec<Registered<dyn CompletionProvider>>,
    signature: Vec<Registered<dyn SignatureProvider>>,
    hover: Vec<Registered<dyn HoverProvider>>,
    diagnostics: Vec<Registered<dyn DiagnosticsProvider>>,
    definition: Vec<Registered<dyn DefinitionProvider>>,
    symbols: Vec<Registered<dyn SymbolProvider>>,
    code_actions: Vec<Registered<dyn CodeActionProvider>>,
    formatting: Vec<Registered<dyn FormattingProvider>>,
}

impl std::fmt::Debug for LanguageServices {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LanguageServices")
            .field("completion", &self.completion.len())
            .field("signature", &self.signature.len())
            .field("hover", &self.hover.len())
            .field("diagnostics", &self.diagnostics.len())
            .field("definition", &self.definition.len())
            .field("symbols", &self.symbols.len())
            .field("code_actions", &self.code_actions.len())
            .field("formatting", &self.formatting.len())
            .finish()
    }
}

impl LanguageServices {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register_completion(&mut self, language: &str, provider: Arc<dyn CompletionProvider>) {
        self.completion.push(Registered { language: language.to_string(), provider });
    }

    pub fn register_signature(&mut self, language: &str, provider: Arc<dyn SignatureProvider>) {
        self.signature.push(Registered { language: language.to_string(), provider });
    }

    pub fn register_hover(&mut self, language: &str, provider: Arc<dyn HoverProvider>) {
        self.hover.push(Registered { language: language.to_string(), provider });
    }

    pub fn register_diagnostics(&mut self, language: &str, provider: Arc<dyn DiagnosticsProvider>) {
        self.diagnostics.push(Registered { language: language.to_string(), provider });
    }

    pub fn register_definition(&mut self, language: &str, provider: Arc<dyn DefinitionProvider>) {
        self.definition.push(Registered { language: language.to_string(), provider });
    }

    pub fn register_symbols(&mut self, language: &str, provider: Arc<dyn SymbolProvider>) {
        self.symbols.push(Registered { language: language.to_string(), provider });
    }

    pub fn register_code_actions(&mut self, language: &str, provider: Arc<dyn CodeActionProvider>) {
        self.code_actions.push(Registered { language: language.to_string(), provider });
    }

    pub fn register_formatting(&mut self, language: &str, provider: Arc<dyn FormattingProvider>) {
        self.formatting.push(Registered { language: language.to_string(), provider });
    }

    pub fn has_completion(&self, language: &str) -> bool {
        for_language(&self.completion, language).next().is_some()
    }

    pub fn has_signature(&self, language: &str) -> bool {
        for_language(&self.signature, language).next().is_some()
    }

    pub fn has_hover(&self, language: &str) -> bool {
        for_language(&self.hover, language).next().is_some()
    }

    pub fn has_diagnostics(&self, language: &str) -> bool {
        for_language(&self.diagnostics, language).next().is_some()
    }

    pub fn has_definition(&self, language: &str) -> bool {
        for_language(&self.definition, language).next().is_some()
    }

    pub fn has_symbols(&self, language: &str) -> bool {
        for_language(&self.symbols, language).next().is_some()
    }

    pub fn has_code_actions(&self, language: &str) -> bool {
        for_language(&self.code_actions, language).next().is_some()
    }

    pub fn has_formatting(&self, language: &str) -> bool {
        for_language(&self.formatting, language).next().is_some()
    }

    /// Every character that opens the completion list in `language`.
    pub fn completion_triggers(&self, language: &str) -> Vec<char> {
        let mut out: Vec<char> = for_language(&self.completion, language)
            .flat_map(|p| p.trigger_characters().iter().copied())
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Every character that opens signature help in `language`.
    pub fn signature_triggers(&self, language: &str) -> Vec<char> {
        let mut out: Vec<char> = for_language(&self.signature, language)
            .flat_map(|p| p.signature_trigger_characters().iter().copied())
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Every provider's items, one per label (the first provider registered wins), sorted by sort text then
    /// label.
    pub fn completions(&self, ctx: &DocumentContext<'_>, pos: usize) -> Vec<CompletionItem> {
        let mut seen = HashSet::new();
        let mut items: Vec<CompletionItem> = for_language(&self.completion, ctx.language_id)
            .flat_map(|p| p.completions(ctx, pos))
            .filter(|item| seen.insert(item.label.clone()))
            .collect();
        items.sort_by(|a, b| a.sort_key().cmp(b.sort_key()).then_with(|| a.label.cmp(&b.label)));
        items
    }

    /// The first provider's signature help.
    pub fn signature_help(&self, ctx: &DocumentContext<'_>, pos: usize) -> Option<SignatureHelp> {
        for_language(&self.signature, ctx.language_id).find_map(|p| p.signature_help(ctx, pos))
    }

    /// The first provider's hover.
    pub fn hover(&self, ctx: &DocumentContext<'_>, pos: usize) -> Option<Hover> {
        for_language(&self.hover, ctx.language_id).find_map(|p| p.hover(ctx, pos))
    }

    /// Every provider's diagnostics, in registration order.
    pub fn diagnostics(&self, ctx: &DocumentContext<'_>) -> Vec<Diagnostic> {
        for_language(&self.diagnostics, ctx.language_id).flat_map(|p| p.diagnostics(ctx)).collect()
    }

    /// Every provider's definitions.
    pub fn definition(&self, ctx: &DocumentContext<'_>, pos: usize) -> Vec<Location> {
        for_language(&self.definition, ctx.language_id).flat_map(|p| p.definition(ctx, pos)).collect()
    }

    /// The first provider's symbols that has any.
    pub fn symbols(&self, ctx: &DocumentContext<'_>) -> Vec<Symbol> {
        for_language(&self.symbols, ctx.language_id)
            .map(|p| p.symbols(ctx))
            .find(|s| !s.is_empty())
            .unwrap_or_default()
    }

    /// Every provider's code actions.
    pub fn code_actions(&self, ctx: &DocumentContext<'_>, range: Range<usize>) -> Vec<CodeAction> {
        for_language(&self.code_actions, ctx.language_id)
            .flat_map(|p| p.actions(ctx, range.clone()))
            .collect()
    }

    /// The first provider's formatting edits.
    pub fn format(&self, ctx: &DocumentContext<'_>) -> Option<Vec<TextEdit>> {
        for_language(&self.formatting, ctx.language_id).find_map(|p| p.format(ctx))
    }
}

/// LSP's position of `pos`: the line and the column in UTF-16 code units, both from zero.
pub fn to_lsp_position(text: &Text, pos: usize) -> (u32, u32) {
    let line = u32::try_from(text.line_of(pos)).unwrap_or(u32::MAX);
    let col = u32::try_from(text.utf16_col(pos)).unwrap_or(u32::MAX);
    (line, col)
}

/// The position of LSP's line and UTF-16 column (clamped to the text).
pub fn from_lsp_position(text: &Text, line: u32, utf16_col: u32) -> usize {
    text.from_utf16(line as usize, utf16_col as usize)
}

/// The longest word or dotted name looked at around the cursor, in chars: a minified line can be one huge word.
pub(crate) const MAX_WORD: usize = 1_024;

/// The word characters just before `pos` (at most 1024), and where they start.
pub fn word_prefix(text: &Text, pos: usize) -> (usize, String) {
    let pos = pos.min(text.len_chars());
    let mut start = pos;
    let mut chars = text.rope().chars_at(pos);
    let mut rev = Vec::new();
    while let Some(c) = chars.prev() {
        if !is_word_char(c) || rev.len() >= MAX_WORD {
            break;
        }
        rev.push(c);
        start -= 1;
    }
    (start, rev.into_iter().rev().collect())
}

/// Completes words found in the document near the cursor.
#[derive(Clone, Debug)]
pub struct WordCompletionProvider {
    /// Shorter words are not proposed.
    pub min_len: usize,
    /// How many lines around the cursor are read.
    pub max_lines: usize,
    /// How many chars of one line are read (minified files have huge lines).
    pub max_line_chars: usize,
    pub max_items: usize,
}

impl Default for WordCompletionProvider {
    fn default() -> Self {
        Self { min_len: 3, max_lines: 5_000, max_line_chars: 10_000, max_items: 200 }
    }
}

impl CompletionProvider for WordCompletionProvider {
    fn completions(&self, ctx: &DocumentContext<'_>, pos: usize) -> Vec<CompletionItem> {
        let text = ctx.text;
        let pos = pos.min(text.len_chars());
        let (start, prefix) = word_prefix(text, pos);
        if prefix.is_empty() {
            return Vec::new();
        }
        // The whole word being typed, including any part after the cursor.
        let rest: String =
            text.rope().chars_at(pos).take(MAX_WORD).take_while(|&c| is_word_char(c)).collect();
        let end = pos + rest.chars().count();
        let typed = format!("{prefix}{rest}");
        let prefix_lower = prefix.to_lowercase();
        let here = text.line_of(pos);
        let half = self.max_lines / 2;
        let first = here.saturating_sub(half);
        let last = here.saturating_add(half).min(text.len_lines().saturating_sub(1));
        // The nearest line a word is on, by distance from the cursor's line.
        let mut found: Vec<(usize, String)> = Vec::new();
        let mut seen = HashSet::new();
        let mut lines: Vec<usize> = (first..=last).collect();
        lines.sort_by_key(|&l| l.abs_diff(here));
        for line in lines {
            let s: String = text.line(line).chars().take(self.max_line_chars).collect();
            for word in s.split(|c: char| !is_word_char(c)) {
                if word.chars().count() < self.min_len || word == typed || word == prefix {
                    continue;
                }
                if !word.to_lowercase().starts_with(&prefix_lower) || !seen.insert(word.to_string()) {
                    continue;
                }
                found.push((line.abs_diff(here), word.to_string()));
                if found.len() >= self.max_items {
                    break;
                }
            }
            if found.len() >= self.max_items {
                break;
            }
        }
        found
            .into_iter()
            .map(|(distance, word)| CompletionItem {
                sort_text: Some(format!("{distance:010}{word}")),
                replace: Some(start..end),
                ..CompletionItem::new(&word, CompletionItemKind::Text)
            })
            .collect()
    }
}

/// Reports brackets that are never closed or never opened, as errors. Brackets inside quotes on the same line
/// are ignored, a cheap heuristic that works for most languages. The codes are `unmatched-bracket` and
/// `unclosed-bracket`, with the bracket where the range is, for a window to say it in the person's language.
#[derive(Clone, Debug)]
pub struct BracketDiagnostics {
    /// Larger documents are not checked.
    pub max_bytes: usize,
    pub max_diagnostics: usize,
}

impl Default for BracketDiagnostics {
    fn default() -> Self {
        Self { max_bytes: 5 * 1024 * 1024, max_diagnostics: 100 }
    }
}

fn bracket_error(at: usize, message: String, code: &str) -> Diagnostic {
    Diagnostic {
        range: at..at + 1,
        severity: Severity::Error,
        message,
        source: Some("brackets".to_string()),
        code: Some(code.to_string()),
    }
}

impl DiagnosticsProvider for BracketDiagnostics {
    fn diagnostics(&self, ctx: &DocumentContext<'_>) -> Vec<Diagnostic> {
        if ctx.text.len_bytes() > self.max_bytes {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut open: Vec<(char, usize)> = Vec::new();
        let mut quote: Option<char> = None;
        let mut escaped = false;
        let mut prev: Option<char> = None;
        for (pos, c) in ctx.text.rope().chars().enumerate() {
            if out.len() >= self.max_diagnostics {
                return out;
            }
            if c == '\n' || c == '\r' {
                (quote, escaped) = (None, false);
            } else if let Some(q) = quote {
                if escaped {
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else if c == q {
                    quote = None;
                }
            } else {
                match c {
                    '"' | '`' => quote = Some(c),
                    // An apostrophe inside a word (don't) is not a quote.
                    '\'' if !prev.is_some_and(is_word_char) => quote = Some(c),
                    '(' | '[' | '{' => open.push((c, pos)),
                    ')' | ']' | '}' => {
                        let opener = match c {
                            ')' => '(',
                            ']' => '[',
                            _ => '{',
                        };
                        if open.last().is_some_and(|&(o, _)| o == opener) {
                            open.pop();
                        } else {
                            out.push(bracket_error(pos, format!("Unmatched '{c}'"), "unmatched-bracket"));
                        }
                    }
                    _ => {}
                }
            }
            prev = Some(c);
        }
        for (c, pos) in open.into_iter().take(self.max_diagnostics.saturating_sub(out.len())) {
            out.push(bracket_error(pos, format!("Unclosed '{c}'"), "unclosed-bracket"));
        }
        out.sort_by_key(|d| d.range.start);
        out
    }
}

/// Reports the first JSON syntax error.
#[derive(Clone, Debug)]
pub struct JsonDiagnostics {
    /// Larger documents are not checked.
    pub max_bytes: usize,
}

impl Default for JsonDiagnostics {
    fn default() -> Self {
        Self { max_bytes: 5 * 1024 * 1024 }
    }
}

impl DiagnosticsProvider for JsonDiagnostics {
    fn diagnostics(&self, ctx: &DocumentContext<'_>) -> Vec<Diagnostic> {
        if ctx.text.len_bytes() > self.max_bytes {
            return Vec::new();
        }
        let s = ctx.text.to_string();
        let Err(e) = serde_json::from_str::<serde::de::IgnoredAny>(&s) else { return Vec::new() };
        // serde_json counts lines by `\n` from 1 and columns in bytes from 1.
        let mut line_start = 0;
        let mut line = 1;
        for (i, b) in s.bytes().enumerate() {
            if line >= e.line() {
                break;
            }
            if b == b'\n' {
                line += 1;
                line_start = i + 1;
            }
        }
        let mut byte = (line_start + e.column().saturating_sub(1)).min(s.len());
        while !s.is_char_boundary(byte) {
            byte -= 1;
        }
        let pos = ctx.text.rope().byte_to_char(byte);
        let end = (pos + 1).min(ctx.text.len_chars());
        let full = e.to_string();
        let suffix = format!(" at line {} column {}", e.line(), e.column());
        let message = full.strip_suffix(&suffix).unwrap_or(&full).to_string();
        vec![Diagnostic {
            range: pos..end.max(pos),
            severity: Severity::Error,
            message,
            source: Some("json".to_string()),
            code: None,
        }]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_prefix_stops_at_non_word() {
        let t = Text::from("a.foo_b");
        assert_eq!(word_prefix(&t, 7), (2, "foo_b".to_string()));
        assert_eq!(word_prefix(&t, 2), (2, String::new()));
    }
}
