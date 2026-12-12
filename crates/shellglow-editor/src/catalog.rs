// SPDX-License-Identifier: GPL-3.0-only
//! API catalogs: machine-readable descriptions of a scripting API (modules, functions, constants), generated
//! by the runtime that provides the API, and the language services built on them.
//!
//! The editor hardcodes no API. A runtime (such as the Lua runtime) generates a catalog in the JSON format of
//! `docs/lua-api-catalog.md`, loads it with [`ApiCatalog::from_json`], adds it to a [`CatalogProvider`] and
//! registers the provider with [`crate::language::LanguageServices`] for completion, signature help and
//! hover. Several catalogs can be loaded into one provider: modules with the same name are merged.

use crate::language::{
    CompletionItem, CompletionItemKind, CompletionProvider, DocumentContext, Hover, HoverProvider, MAX_WORD,
    ParameterInfo, SignatureHelp, SignatureInfo, SignatureProvider,
};
use crate::text::{Text, is_word_char};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::ops::Range;

/// The catalog format this editor reads.
pub const CATALOG_FORMAT: u32 = 1;
/// The largest catalog accepted, in bytes.
pub const MAX_CATALOG_BYTES: usize = 8 * 1024 * 1024;
/// How far back signature help looks for the call the cursor is in, in lines.
const SIGNATURE_LINES: usize = 20;
/// ... and in chars.
const SIGNATURE_CHARS: usize = 8_000;

/// Why a catalog cannot be loaded.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CatalogError {
    #[error("the API catalog is larger than {limit} bytes")]
    TooLarge { limit: usize },
    #[error("the API catalog has format {0}, but only format 1 is supported")]
    UnsupportedFormat(u32),
    #[error("the API catalog is not valid: {0}")]
    Parse(String),
}

/// A description of one scripting API.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiCatalog {
    /// The catalog format, [`CATALOG_FORMAT`].
    pub format: u32,
    /// The language id it applies to, such as `lua`.
    pub language: String,
    /// What the API is called.
    pub name: String,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub modules: Vec<ApiModule>,
    /// Functions outside any module.
    #[serde(default)]
    pub globals: Vec<ApiFunction>,
}

/// A module (a table of functions in Lua), named with dots, such as `example.fs`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiModule {
    pub name: String,
    #[serde(default)]
    pub doc: Option<String>,
    #[serde(default)]
    pub functions: Vec<ApiFunction>,
    #[serde(default)]
    pub constants: Vec<ApiConstant>,
    #[serde(default)]
    pub types: Vec<ApiType>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiFunction {
    pub name: String,
    #[serde(default)]
    pub doc: Option<String>,
    #[serde(default)]
    pub params: Vec<ApiParam>,
    #[serde(default)]
    pub returns: Vec<ApiReturn>,
    /// Why it is deprecated and what to use instead.
    #[serde(default)]
    pub deprecated: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiParam {
    pub name: String,
    #[serde(default, rename = "type")]
    pub ty: Option<String>,
    #[serde(default)]
    pub doc: Option<String>,
    #[serde(default)]
    pub optional: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiReturn {
    #[serde(default, rename = "type")]
    pub ty: Option<String>,
    #[serde(default)]
    pub doc: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiConstant {
    pub name: String,
    #[serde(default, rename = "type")]
    pub ty: Option<String>,
    #[serde(default)]
    pub doc: Option<String>,
    /// The value as source text, for display.
    #[serde(default)]
    pub value: Option<String>,
}

/// A type a module returns or accepts, such as a file handle, with its fields and methods.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiType {
    pub name: String,
    #[serde(default)]
    pub doc: Option<String>,
    #[serde(default)]
    pub fields: Vec<ApiField>,
    #[serde(default)]
    pub methods: Vec<ApiFunction>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiField {
    pub name: String,
    #[serde(default, rename = "type")]
    pub ty: Option<String>,
    #[serde(default)]
    pub doc: Option<String>,
}

impl ApiCatalog {
    /// Reads a catalog. Unknown fields are ignored, so newer catalogs of the same format still load.
    pub fn from_json(json: &str) -> Result<Self, CatalogError> {
        #[derive(Deserialize)]
        struct Header {
            format: u32,
        }
        if json.len() > MAX_CATALOG_BYTES {
            return Err(CatalogError::TooLarge { limit: MAX_CATALOG_BYTES });
        }
        let header: Header = serde_json::from_str(json).map_err(|e| CatalogError::Parse(e.to_string()))?;
        if header.format != CATALOG_FORMAT {
            return Err(CatalogError::UnsupportedFormat(header.format));
        }
        serde_json::from_str(json).map_err(|e| CatalogError::Parse(e.to_string()))
    }
}

impl ApiFunction {
    /// The signature as one line, such as `example.fs.read(path: string, opts?: table) -> string`.
    pub fn signature(&self, qualified: &str) -> String {
        let params: Vec<String> = self.params.iter().map(ApiParam::label).collect();
        let mut out = format!("{qualified}({})", params.join(", "));
        let returns: Vec<&str> = self.returns.iter().map(|r| r.ty.as_deref().unwrap_or("any")).collect();
        if !returns.is_empty() {
            out.push_str(" -> ");
            out.push_str(&returns.join(", "));
        }
        out
    }
}

impl ApiParam {
    /// Such as `opts?: table`.
    pub fn label(&self) -> String {
        let opt = if self.optional { "?" } else { "" };
        match &self.ty {
            Some(ty) => format!("{}{opt}: {ty}", self.name),
            None => format!("{}{opt}", self.name),
        }
    }
}

/// What a dotted name resolves to.
enum Entry<'a> {
    Module(&'a ApiModule),
    Function(String, &'a ApiFunction),
    Constant(String, &'a ApiConstant),
}

/// Completion, signature help and hover from loaded API catalogs.
#[derive(Clone, Debug, Default)]
pub struct CatalogProvider {
    catalogs: Vec<ApiCatalog>,
}

impl CatalogProvider {
    pub fn new() -> Self {
        Self::default()
    }

    /// A provider with one catalog.
    pub fn with(catalog: ApiCatalog) -> Self {
        Self { catalogs: vec![catalog] }
    }

    /// Adds a catalog. Modules with a name already loaded are merged with it.
    pub fn add(&mut self, catalog: ApiCatalog) {
        self.catalogs.push(catalog);
    }

    pub fn catalogs(&self) -> &[ApiCatalog] {
        &self.catalogs
    }

    /// The languages any catalog applies to.
    pub fn languages(&self) -> Vec<String> {
        let mut out: Vec<String> = self.catalogs.iter().map(|c| c.language.to_ascii_lowercase()).collect();
        out.sort();
        out.dedup();
        out
    }

    fn for_language<'a>(&'a self, language: &'a str) -> impl Iterator<Item = &'a ApiCatalog> + 'a {
        self.catalogs.iter().filter(move |c| c.language.eq_ignore_ascii_case(language))
    }

    fn modules<'a>(&'a self, language: &'a str) -> impl Iterator<Item = &'a ApiModule> + 'a {
        self.for_language(language).flat_map(|c| c.modules.iter())
    }

    fn globals<'a>(&'a self, language: &'a str) -> impl Iterator<Item = &'a ApiFunction> + 'a {
        self.for_language(language).flat_map(|c| c.globals.iter())
    }

    /// What `name` (such as `example.fs` or `example.fs.read`) refers to.
    fn resolve<'a>(&'a self, language: &'a str, name: &str) -> Option<Entry<'a>> {
        if let Some(m) = self.modules(language).find(|m| m.name == name) {
            return Some(Entry::Module(m));
        }
        match name.rsplit_once('.') {
            Some((module, member)) => {
                let mut modules = self.modules(language).filter(|m| m.name == module);
                modules.find_map(|m| {
                    if let Some(f) = m.functions.iter().find(|f| f.name == member) {
                        return Some(Entry::Function(name.to_string(), f));
                    }
                    m.constants
                        .iter()
                        .find(|c| c.name == member)
                        .map(|c| Entry::Constant(name.to_string(), c))
                })
            }
            None => {
                self.globals(language).find(|f| f.name == name).map(|f| Entry::Function(name.to_string(), f))
            }
        }
    }
}

fn is_name_char(c: char) -> bool {
    is_word_char(c) || c == '.'
}

/// The dotted name ending at `pos`, and where it starts.
fn dotted_before(text: &Text, pos: usize) -> (usize, String) {
    let pos = pos.min(text.len_chars());
    let mut start = pos;
    let mut chars = text.rope().chars_at(pos);
    let mut rev = Vec::new();
    while let Some(c) = chars.prev() {
        if !is_name_char(c) || rev.len() >= MAX_WORD {
            break;
        }
        rev.push(c);
        start -= 1;
    }
    (start, rev.into_iter().rev().collect())
}

fn function_item(qualified: &str, f: &ApiFunction, kind: CompletionItemKind) -> CompletionItem {
    let mut detail = f.signature(qualified);
    if f.deprecated.is_some() {
        detail.push_str(" (deprecated)");
    }
    CompletionItem {
        detail: Some(detail),
        documentation: f.doc.clone(),
        // Deprecated functions sort last.
        sort_text: Some(format!("{}{}", if f.deprecated.is_some() { "1" } else { "0" }, f.name)),
        ..CompletionItem::new(&f.name, kind)
    }
}

fn starts_with_ignore_case(s: &str, prefix: &str) -> bool {
    s.to_lowercase().starts_with(&prefix.to_lowercase())
}

impl CompletionProvider for CatalogProvider {
    fn trigger_characters(&self) -> &[char] {
        &['.']
    }

    fn completions(&self, ctx: &DocumentContext<'_>, pos: usize) -> Vec<CompletionItem> {
        let lang = ctx.language_id;
        if self.for_language(lang).next().is_none() {
            return Vec::new();
        }
        let pos = pos.min(ctx.text.len_chars());
        let (start, name) = dotted_before(ctx.text, pos);
        let (qualifier, partial) = match name.rsplit_once('.') {
            Some((q, p)) => (q, p),
            None => ("", name.as_str()),
        };
        // All of this part of the name, also what is after the cursor.
        let rest = ctx.text.rope().chars_at(pos).take(MAX_WORD).take_while(|&c| is_word_char(c)).count();
        let replace = Some(start + name.chars().count() - partial.chars().count()..pos + rest);
        let mut items = Vec::new();
        let mut seen = HashSet::new();
        let mut docs: HashMap<&str, Option<&String>> = HashMap::new();
        for m in self.modules(lang) {
            docs.entry(m.name.as_str()).or_insert(m.doc.as_ref());
        }
        // Modules below the qualifier, one segment at a time.
        let below = if qualifier.is_empty() { String::new() } else { format!("{qualifier}.") };
        for m in self.modules(lang) {
            let Some(rest) = m.name.strip_prefix(&below) else { continue };
            let segment = rest.split('.').next().unwrap_or(rest);
            if segment.is_empty()
                || !starts_with_ignore_case(segment, partial)
                || !seen.insert(segment.to_string())
            {
                continue;
            }
            let module_name = format!("{below}{segment}");
            let doc = docs.get(module_name.as_str()).copied().flatten().cloned();
            items.push(CompletionItem {
                documentation: doc,
                sort_text: Some(format!("0{segment}")),
                ..CompletionItem::new(segment, CompletionItemKind::Module)
            });
        }
        if qualifier.is_empty() {
            for f in self.globals(lang) {
                if starts_with_ignore_case(&f.name, partial) && seen.insert(f.name.clone()) {
                    items.push(function_item(&f.name, f, CompletionItemKind::Function));
                }
            }
        } else {
            for m in self.modules(lang).filter(|m| m.name == qualifier) {
                for f in &m.functions {
                    if starts_with_ignore_case(&f.name, partial) && seen.insert(f.name.clone()) {
                        let qualified = format!("{qualifier}.{}", f.name);
                        items.push(function_item(&qualified, f, CompletionItemKind::Function));
                    }
                }
                for c in &m.constants {
                    if starts_with_ignore_case(&c.name, partial) && seen.insert(c.name.clone()) {
                        items.push(CompletionItem {
                            detail: c.ty.clone(),
                            documentation: c.doc.clone(),
                            ..CompletionItem::new(&c.name, CompletionItemKind::Constant)
                        });
                    }
                }
            }
        }
        for item in &mut items {
            item.replace.clone_from(&replace);
        }
        items
    }
}

/// What follows `[[` or `[=[` at the start of `s`, and what closes it.
fn long_bracket(s: &str) -> Option<(&str, String)> {
    let rest = s.strip_prefix('[')?;
    let text = rest.trim_start_matches('=');
    let level = rest.len() - text.len();
    Some((text.strip_prefix('[')?, format!("]{}]", "=".repeat(level))))
}

/// The innermost unclosed `(` before the end of `s` (its byte offset), and how many commas directly inside it
/// precede the end. Strings (`"..."`, `'...'`) and `--` comments are skipped, and in Lua `[[...]]` ones; brackets
/// nest.
fn open_call(s: &str, lua: bool) -> Option<(usize, usize)> {
    // (byte offset of the bracket, the bracket, commas seen directly inside it)
    let mut stack: Vec<(usize, char, usize)> = Vec::new();
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut comment = false;
    let mut prev = '\0';
    let mut past = 0;
    for (i, c) in s.char_indices() {
        if i < past {
            continue;
        }
        let code = quote.is_none() && !comment;
        // `--[[` too: a comment over several lines.
        let long = if lua && code { s.get(i..).map(|r| r.strip_prefix("--").unwrap_or(r)) } else { None };
        if let Some((body, close)) = long.and_then(long_bracket) {
            match body.find(&close) {
                Some(end) => past = s.len() - body.len() + end + close.len(),
                // The end of `s` is inside it.
                None => break,
            }
            prev = ']';
            continue;
        }
        if c == '\n' || c == '\r' {
            (quote, escaped, comment) = (None, false, false);
        } else if comment {
            // The rest of the line is a comment.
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
                '"' | '\'' => quote = Some(c),
                '-' if prev == '-' => comment = true,
                '(' | '[' | '{' => stack.push((i, c, 0)),
                ')' | ']' | '}' => {
                    stack.pop();
                }
                ',' => {
                    if let Some(top) = stack.last_mut() {
                        top.2 += 1;
                    }
                }
                _ => {}
            }
        }
        prev = c;
    }
    let &(at, bracket, commas) = stack.last()?;
    (bracket == '(').then_some((at, commas))
}

impl SignatureProvider for CatalogProvider {
    fn signature_trigger_characters(&self) -> &[char] {
        &['(', ',']
    }

    fn signature_help(&self, ctx: &DocumentContext<'_>, pos: usize) -> Option<SignatureHelp> {
        let lang = ctx.language_id;
        self.for_language(lang).next()?;
        let text = ctx.text;
        let pos = pos.min(text.len_chars());
        let line = text.line_of(pos);
        let from =
            text.line_start(line.saturating_sub(SIGNATURE_LINES)).max(pos.saturating_sub(SIGNATURE_CHARS));
        let before = text.slice_string(from..pos);
        let (paren, commas) = open_call(&before, lang.eq_ignore_ascii_case("lua"))?;
        let callee = before.get(..paren)?.trim_end();
        let name_start = callee.rfind(|c: char| !is_name_char(c)).map_or(0, |i| i + 1);
        let name = callee.get(name_start..)?;
        let Some(Entry::Function(qualified, f)) = self.resolve(lang, name) else { return None };
        let parameters = f
            .params
            .iter()
            .map(|p| ParameterInfo { label: p.label(), documentation: p.doc.clone() })
            .collect::<Vec<_>>();
        let active_parameter = commas.min(parameters.len().saturating_sub(1));
        Some(SignatureHelp {
            signatures: vec![SignatureInfo {
                label: f.signature(&qualified),
                documentation: f.doc.clone(),
                parameters,
            }],
            active_signature: 0,
            active_parameter,
        })
    }
}

fn hover_markdown(signature: &str, doc: Option<&str>, deprecated: Option<&str>, language: &str) -> String {
    let mut out = format!("```{language}\n{signature}\n```");
    if let Some(why) = deprecated {
        out.push_str("\n\n**Deprecated.** ");
        out.push_str(why);
    }
    if let Some(doc) = doc {
        out.push_str("\n\n");
        out.push_str(doc);
    }
    out
}

impl HoverProvider for CatalogProvider {
    fn hover(&self, ctx: &DocumentContext<'_>, pos: usize) -> Option<Hover> {
        let lang = ctx.language_id;
        self.for_language(lang).next()?;
        let text = ctx.text;
        let pos = pos.min(text.len_chars());
        // The dotted name up to the end of the segment under the cursor.
        let end = pos + text.rope().chars_at(pos).take(MAX_WORD).take_while(|&c| is_word_char(c)).count();
        let (start, name) = dotted_before(text, end);
        let name = name.trim_matches('.');
        if name.is_empty() {
            return None;
        }
        let range: Range<usize> = start..end;
        let contents = match self.resolve(lang, name)? {
            Entry::Module(m) => hover_markdown(&format!("module {}", m.name), m.doc.as_deref(), None, lang),
            Entry::Function(q, f) => {
                hover_markdown(&f.signature(&q), f.doc.as_deref(), f.deprecated.as_deref(), lang)
            }
            Entry::Constant(q, c) => {
                let mut sig = q;
                if let Some(ty) = &c.ty {
                    sig.push_str(": ");
                    sig.push_str(ty);
                }
                if let Some(v) = &c.value {
                    sig.push_str(" = ");
                    sig.push_str(v);
                }
                hover_markdown(&sig, c.doc.as_deref(), None, lang)
            }
        };
        Some(Hover { contents, range: Some(range) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_call_counts_top_level_commas() {
        assert_eq!(open_call("f(a, {1, 2}, \"x,y\", ", true), Some((1, 3)));
        assert_eq!(open_call("f(a) ", true), None);
        assert_eq!(open_call("f(g(1, 2), ", true), Some((1, 1)));
        assert_eq!(open_call("f(a, -- b, c\n", true), Some((1, 1)));
    }
}
