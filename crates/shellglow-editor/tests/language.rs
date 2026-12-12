// SPDX-License-Identifier: GPL-3.0-only
//! Language services and API catalogs, through the public interface.

use shellglow_editor::catalog::{ApiCatalog, CatalogError, CatalogProvider};
use shellglow_editor::language::{
    ANY_LANGUAGE, BracketDiagnostics, CompletionItem, CompletionItemKind, CompletionProvider,
    DiagnosticsProvider, DocumentContext, HoverProvider, JsonDiagnostics, LanguageServices, Severity,
    SignatureProvider, WordCompletionProvider, from_lsp_position, to_lsp_position,
};
use shellglow_editor::text::{LineCol, Text};
use std::sync::Arc;

const EXAMPLE: &str = include_str!("../examples/lua-api.example.json");

fn example() -> CatalogProvider {
    let mut provider = CatalogProvider::new();
    if let Ok(catalog) = ApiCatalog::from_json(EXAMPLE) {
        provider.add(catalog);
    }
    provider
}

/// The text without its `|`, and where that was.
fn at_cursor(marked: &str) -> (Text, usize) {
    let pos = marked.chars().take_while(|&c| c != '|').count();
    (Text::from(marked.replacen('|', "", 1)), pos)
}

fn labels(items: &[CompletionItem]) -> Vec<&str> {
    items.iter().map(|i| i.label.as_str()).collect()
}

fn complete(provider: &dyn CompletionProvider, language: &str, marked: &str) -> Vec<CompletionItem> {
    let (text, pos) = at_cursor(marked);
    provider.completions(&DocumentContext::new(&text, language), pos)
}

#[test]
fn words_near_the_cursor_complete() {
    let items =
        complete(&WordCompletionProvider::default(), "text", "help helmet\nHello he\nhel|\nhelium hello");
    let labels = labels(&items);
    for word in ["help", "helmet", "Hello", "helium", "hello"] {
        assert!(labels.contains(&word), "{word} missing from {labels:?}");
    }
    assert!(!labels.contains(&"hel"), "the word being typed is not proposed");
    assert!(!labels.contains(&"he"), "too short");
    let item = items.iter().find(|i| i.label == "help").unwrap();
    assert_eq!(item.replace, Some(21..24));
    assert_eq!(item.kind, CompletionItemKind::Text);
}

#[test]
fn a_word_completed_from_its_middle_is_replaced_whole() {
    let items = complete(&WordCompletionProvider::default(), "text", "helmet hel|p");
    assert_eq!(items[0].label, "helmet");
    assert_eq!(items[0].replace, Some(7..11));
}

#[test]
fn the_word_being_typed_is_left_out_even_from_its_middle() {
    assert!(complete(&WordCompletionProvider::default(), "text", "val|ue").is_empty());
    assert!(complete(&WordCompletionProvider::default(), "text", "value |").is_empty());
}

#[test]
fn word_completion_reads_a_bounded_number_of_lines() {
    let far = format!("farword\n{}far|", "x\n".repeat(6_000));
    assert!(complete(&WordCompletionProvider::default(), "text", &far).is_empty());
    let near = format!("farword\n{}far|", "x\n".repeat(100));
    assert_eq!(labels(&complete(&WordCompletionProvider::default(), "text", &near)), vec!["farword"]);
}

#[test]
fn json_errors_are_placed_where_they_are() {
    let text = Text::from("{\r\n  \"ä\": 1,\r\n  \"b\" 2\r\n}");
    let found = JsonDiagnostics::default().diagnostics(&DocumentContext::new(&text, "json"));
    assert_eq!(found.len(), 1);
    let d = &found[0];
    assert_eq!(text.to_line_col(d.range.start), LineCol::new(2, 6));
    assert_eq!(text.slice_string(d.range.clone()), "2");
    assert_eq!(d.severity, Severity::Error);
    assert_eq!(d.message, "expected `:`");

    // A column after a non-ASCII character counts chars, not bytes.
    let text = Text::from("[\"é\" 1]");
    let found = JsonDiagnostics::default().diagnostics(&DocumentContext::new(&text, "json"));
    assert_eq!(text.slice_string(found[0].range.clone()), "1");

    let valid = Text::from("{\"a\": [1, 2]}");
    assert!(JsonDiagnostics::default().diagnostics(&DocumentContext::new(&valid, "json")).is_empty());
}

#[test]
fn large_json_is_not_parsed() {
    let text = Text::from(format!("[{}", " ".repeat(5 * 1024 * 1024)));
    assert!(JsonDiagnostics::default().diagnostics(&DocumentContext::new(&text, "json")).is_empty());
}

#[test]
fn unmatched_brackets_are_errors() {
    let text = Text::from("(a [b) \"(\" don't {}\n'{'");
    let found = BracketDiagnostics::default().diagnostics(&DocumentContext::new(&text, "text"));
    let places: Vec<(usize, &str)> = found.iter().map(|d| (d.range.start, d.message.as_str())).collect();
    assert_eq!(places, vec![(0, "Unclosed '('"), (3, "Unclosed '['"), (5, "Unmatched ')'")]);
    let fine = Text::from("f(a[1], {b = \")\"})");
    assert!(BracketDiagnostics::default().diagnostics(&DocumentContext::new(&fine, "text")).is_empty());
}

#[test]
fn lsp_positions_round_trip_with_emoji() {
    let text = Text::from("a😀b\r\n😀👩‍👧x\n漢e\u{301}");
    assert_eq!(to_lsp_position(&text, 2), (0, 3));
    assert_eq!(from_lsp_position(&text, 0, 3), 2);
    for pos in 0..=text.len_chars() {
        let (line, col) = to_lsp_position(&text, pos);
        let back = from_lsp_position(&text, line, col);
        // A position inside a line break maps to the end of the line's text.
        let line_end = text.line_end(text.line_of(pos));
        assert_eq!(back, pos.min(line_end), "at {pos}");
    }
    assert_eq!(from_lsp_position(&text, 99, 99), text.len_chars());
}

#[test]
fn the_example_catalog_loads_and_round_trips() {
    let catalog = ApiCatalog::from_json(EXAMPLE).unwrap();
    assert_eq!(catalog.language, "lua");
    assert_eq!(catalog.modules.len(), 2);
    let json = serde_json::to_string(&catalog).unwrap();
    assert_eq!(ApiCatalog::from_json(&json).unwrap(), catalog);
}

#[test]
fn catalogs_are_checked_but_forward_compatible() {
    let future = r#"{"format": 1, "language": "lua", "name": "x", "new_field": {"a": 1},
        "modules": [{"name": "m", "icon": "z", "functions": [{"name": "f", "params": [{"name": "p", "kind": 3}]}]}]}"#;
    let catalog = ApiCatalog::from_json(future).unwrap();
    assert_eq!(catalog.modules[0].functions[0].params[0].ty, None);
    let newer = r#"{"format": 2, "language": "lua", "name": "x"}"#;
    assert_eq!(ApiCatalog::from_json(newer), Err(CatalogError::UnsupportedFormat(2)));
    assert!(matches!(ApiCatalog::from_json("{"), Err(CatalogError::Parse(_))));
    assert!(matches!(ApiCatalog::from_json(r#"{"format": 1}"#), Err(CatalogError::Parse(_))));
    let huge = " ".repeat(9 * 1024 * 1024);
    assert!(matches!(ApiCatalog::from_json(&huge), Err(CatalogError::TooLarge { .. })));
}

#[test]
fn catalog_members_complete_after_a_dot() {
    let items = complete(&example(), "lua", "local s = example.fs.|");
    assert_eq!(labels(&items), vec!["read", "write", "remove", "readall", "SEPARATOR"]);
    let read = &items[0];
    assert_eq!(read.kind, CompletionItemKind::Function);
    assert_eq!(read.detail.as_deref(), Some("example.fs.read(path: string, encoding?: string) -> string"));
    assert_eq!(read.insert_text, "read");

    let items = complete(&example(), "lua", "example.fs.re|");
    assert_eq!(labels(&items), vec!["read", "remove", "readall"]);
    assert_eq!(items[0].replace, Some(11..13));

    // From the middle of a name, all of it goes.
    let items = complete(&example(), "lua", "example.fs.re|ad(x)");
    assert_eq!(items[0].replace, Some(11..15));
}

#[test]
fn module_roots_and_globals_complete_at_top_level() {
    let items = complete(&example(), "lua", "exa|");
    assert_eq!(labels(&items), vec!["example", "example_version"]);
    assert_eq!(items[0].kind, CompletionItemKind::Module);
    let items = complete(&example(), "lua", "example.|");
    assert_eq!(labels(&items), vec!["fs", "log"]);
    assert!(complete(&example(), "python", "example.fs.|").is_empty());
}

#[test]
fn signature_help_finds_the_call_and_the_parameter() {
    let provider = example();
    let help = |marked: &str| {
        let (text, pos) = at_cursor(marked);
        provider.signature_help(&DocumentContext::new(&text, "lua"), pos)
    };
    let h = help("example.fs.write(\"a,b\", {1, 2}, |").unwrap();
    assert_eq!(h.active_parameter, 2);
    assert_eq!(
        h.signatures[0].label,
        "example.fs.write(path: string, contents: string, options?: table) -> boolean"
    );
    assert_eq!(h.signatures[0].parameters[2].label, "options?: table");
    assert_eq!(help("example.fs.write(|").unwrap().active_parameter, 0);
    assert_eq!(help("example.fs.write(\n  path,\n  |").unwrap().active_parameter, 1);
    assert_eq!(help("example.log.info(example.fs.read(a, |").unwrap().signatures[0].parameters.len(), 2);
    assert_eq!(help("example.log.info(example.fs.read(a), |").unwrap().active_parameter, 0);
    assert!(help("example.fs.write(a)|").is_none());
    let long = help("example.fs.write([[a, (b]], [=[ ]], ]=], |").unwrap();
    assert_eq!((long.active_parameter, long.signatures[0].parameters.len()), (2, 3));
    assert_eq!(help("example.fs.write(a, --[[ b, ( ]] |").unwrap().active_parameter, 1);
    assert_eq!(help("example.fs.write(t[i], |").unwrap().active_parameter, 1);
    assert!(help("unknown(|").is_none());
}

#[test]
fn hover_shows_the_signature_and_the_documentation() {
    let provider = example();
    let hover = |marked: &str| {
        let (text, pos) = at_cursor(marked);
        provider.hover(&DocumentContext::new(&text, "lua"), pos)
    };
    let h = hover("local s = example.fs.re|ad(p)").unwrap();
    assert!(
        h.contents.starts_with("```lua\nexample.fs.read(path: string, encoding?: string) -> string\n```")
    );
    assert!(h.contents.contains("Reads a whole file as text."));
    assert_eq!(h.range, Some(10..25));
    assert!(hover("example.f|s.read").unwrap().contents.contains("module example.fs"));
    assert!(hover("example.fs.read|all").unwrap().contents.contains("**Deprecated.** Use example.fs.read"));
    assert!(hover("example.fs.SEP|ARATOR").unwrap().contents.contains("SEPARATOR: string = \"/\""));
    assert!(hover("other.th|ing").is_none());
}

#[test]
fn several_catalogs_merge_modules() {
    let mut provider = example();
    let extra = r#"{"format": 1, "language": "lua", "name": "More", "modules": [
        {"name": "example.fs", "functions": [{"name": "stat"}]}, {"name": "example.net"}]}"#;
    provider.add(ApiCatalog::from_json(extra).unwrap());
    assert!(labels(&complete(&provider, "lua", "example.fs.|")).contains(&"stat"));
    assert_eq!(labels(&complete(&provider, "lua", "example.|")), vec!["fs", "log", "net"]);
    assert_eq!(provider.languages(), vec!["lua"]);
}

struct Fixed(&'static [&'static str]);

impl CompletionProvider for Fixed {
    fn trigger_characters(&self) -> &[char] {
        &[':', '.']
    }

    fn completions(&self, _: &DocumentContext<'_>, _: usize) -> Vec<CompletionItem> {
        self.0.iter().map(|l| CompletionItem::new(l, CompletionItemKind::Keyword)).collect()
    }
}

#[test]
fn services_merge_sort_and_deduplicate() {
    let catalog = Arc::new(example());
    let mut services = LanguageServices::new();
    assert!(!services.has_completion("lua"));
    services.register_completion("lua", catalog.clone());
    services.register_signature("lua", catalog.clone());
    services.register_hover("lua", catalog);
    services.register_completion(ANY_LANGUAGE, Arc::new(Fixed(&["zeta", "example", "alpha"])));
    services.register_diagnostics("json", Arc::new(JsonDiagnostics::default()));
    services.register_diagnostics(ANY_LANGUAGE, Arc::new(BracketDiagnostics::default()));

    let (text, pos) = at_cursor("|");
    let ctx = DocumentContext::new(&text, "lua");
    let items = services.completions(&ctx, pos);
    // Sorted by sort text, else label; "example" once, from the provider registered first.
    assert_eq!(labels(&items), vec!["example", "example_version", "alpha", "zeta"]);
    assert_eq!(items[0].kind, CompletionItemKind::Module);
    assert_eq!(services.completion_triggers("lua"), vec!['.', ':']);

    assert!(services.has_signature("LUA") && services.has_hover("lua") && services.has_completion("toml"));
    assert!(
        !services.has_signature("toml") && !services.has_formatting("lua") && !services.has_definition("lua")
    );
    assert!(!services.has_symbols("lua") && !services.has_code_actions("lua"));

    // Diagnostics of every provider that applies are put together.
    let (text, _) = at_cursor("[1, 2|");
    let found = services.diagnostics(&DocumentContext::new(&text, "json"));
    let sources: Vec<_> = found.iter().filter_map(|d| d.source.as_deref()).collect();
    assert_eq!(sources, vec!["json", "brackets"]);
    assert_eq!(services.diagnostics(&DocumentContext::new(&text, "lua")).len(), 1);
    assert!(services.format(&DocumentContext::new(&text, "lua")).is_none());
}
