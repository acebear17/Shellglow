// SPDX-License-Identifier: GPL-3.0-only
//! Editing held against simple rules, over many made-up documents and many made-up runs of keys.
// A test fails by panicking.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use proptest::prelude::*;
use shellglow_editor::actions::{ids, run_editing};
use shellglow_editor::config::EditorConfig;
use shellglow_editor::document::{Document, OpenOptions};
use shellglow_editor::editor::{Editor, Movement};
use shellglow_editor::encoding::{Encoding, Format, LineEnding, encode};
use shellglow_editor::provider::MemoryProvider;
use shellglow_editor::text::Text;
use std::sync::Arc;

/// Pieces that are hard to edit: joined emoji, combining marks, wide characters, right-to-left text, tabs,
/// brackets, and every way to end a line.
const PIECES: &[&str] = &[
    "a",
    "b ",
    "word",
    "  ",
    "\t",
    "\n",
    "\r\n",
    "\r",
    "é",
    "e\u{301}",
    "日本",
    "👩‍🚀",
    "🇵🇹",
    "👍🏽",
    "שלום",
    "(",
    ")",
    "{",
    "}",
    "\"",
    "'",
    "-- ",
    "\u{200b}",
    "\u{feff}",
    "0",
];

fn text() -> impl Strategy<Value = String> {
    proptest::collection::vec(0..PIECES.len(), 0..40).prop_map(|v| v.into_iter().map(|i| PIECES[i]).collect())
}

#[derive(Clone, Debug)]
enum Step {
    Type(usize),
    Newline,
    Back,
    Delete,
    Move(usize, bool),
    Click(usize, bool, bool),
    Block(usize, usize),
    Run(usize),
    Undo,
    Redo,
}

const MOVES: &[Movement] = &[
    Movement::Left,
    Movement::Right,
    Movement::Up,
    Movement::Down,
    Movement::WordLeft,
    Movement::WordRight,
    Movement::LineStart,
    Movement::LineEnd,
    Movement::DocStart,
    Movement::DocEnd,
];

const RUNS: &[&str] = &[
    ids::SELECT_ALL,
    ids::SELECT_LINE,
    ids::SELECT_WORD,
    ids::SELECT_NEXT,
    ids::SELECT_ALL_OCCURRENCES,
    ids::CURSOR_ABOVE,
    ids::CURSOR_BELOW,
    ids::DUPLICATE_LINE,
    ids::DELETE_LINE,
    ids::MOVE_LINE_UP,
    ids::MOVE_LINE_DOWN,
    ids::TOGGLE_COMMENT,
    ids::INDENT,
    ids::OUTDENT,
    ids::INDENT_TO_SPACES,
    ids::INDENT_TO_TABS,
    ids::TRIM_WHITESPACE,
];

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        4 => (0..PIECES.len()).prop_map(Step::Type),
        1 => Just(Step::Newline),
        2 => Just(Step::Back),
        1 => Just(Step::Delete),
        3 => (0..MOVES.len(), any::<bool>()).prop_map(|(m, e)| Step::Move(m, e)),
        2 => (0..200usize, any::<bool>(), any::<bool>()).prop_map(|(p, e, a)| Step::Click(p, e, a)),
        1 => (0..200usize, 0..200usize).prop_map(|(a, b)| Step::Block(a, b)),
        3 => (0..RUNS.len()).prop_map(Step::Run),
        1 => Just(Step::Undo),
        1 => Just(Step::Redo),
    ]
}

fn take(e: &mut Editor, s: &Step) {
    let len = e.text().len_chars();
    match s {
        Step::Type(i) => {
            e.insert_text(PIECES[*i]);
        }
        Step::Newline => {
            e.newline();
        }
        Step::Back => {
            e.backspace();
        }
        Step::Delete => {
            e.delete_forward();
        }
        Step::Move(m, extend) => e.move_cursors(MOVES[*m], *extend),
        Step::Click(p, extend, add) => e.click(*p % (len + 1), *extend, *add),
        Step::Block(a, b) => e.block_select(*a % (len + 1), *b % (len + 1)),
        Step::Run(i) => {
            run_editing(e, RUNS[*i]);
        }
        Step::Undo => {
            e.undo();
        }
        Step::Redo => {
            e.redo();
        }
    }
}

/// What must hold whatever was done.
fn sound(e: &Editor, after: &Step) {
    let (t, sel) = (e.text(), e.selection());
    assert!(!sel.ranges().is_empty(), "{after:?}: there is always a cursor");
    let mut last: Option<usize> = None;
    for r in sel.ranges() {
        assert!(r.end() <= t.len_chars(), "{after:?}: {r:?} is past the end");
        for p in [r.anchor, r.head] {
            assert!(t.is_grapheme_boundary(p), "{after:?}: {p} is inside a character of {:?}", t.to_string());
        }
        assert!(last.is_none_or(|l| l <= r.start()), "{after:?}: cursors overlap or are out of order");
        last = Some(r.end());
    }
    let s = e.status();
    assert!(s.line >= 1 && s.line <= s.lines, "{after:?}");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    #[test]
    fn cursors_stay_sound_and_undo_goes_all_the_way_back(
        start in text(),
        steps in proptest::collection::vec(step(), 1..40),
    ) {
        let doc = Document::from_text("t", &start);
        let mut e = Editor::new(doc, EditorConfig::default());
        for s in &steps {
            take(&mut e, s);
            sound(&e, s);
        }
        let end = e.text().to_string();
        while e.document().can_redo() {
            e.redo();
        }
        let newest = e.text().to_string();
        let mut back = 0;
        while e.undo() {
            back += 1;
            sound(&e, &Step::Undo);
            prop_assert!(back < 1_000);
        }
        prop_assert_eq!(e.text().to_string(), start);
        while e.redo() {
            sound(&e, &Step::Redo);
        }
        prop_assert_eq!(e.text().to_string(), newest);
        let _ = end;
    }

    #[test]
    fn typing_and_deleting_match_a_plain_string(
        start in text(),
        steps in proptest::collection::vec((0..4usize, 0..200usize, 0..PIECES.len()), 1..30),
    ) {
        let config = EditorConfig { auto_close_brackets: false, auto_indent: false, ..EditorConfig::default() };
        let mut e = Editor::new(Document::from_text("t", &start), config);
        let mut model: Vec<char> = start.chars().collect();
        for (what, at, piece) in steps {
            let p = e.text().snap(at % (model.len() + 1));
            e.click(p, false, false);
            match what {
                0 | 1 => {
                    let s = PIECES[piece];
                    if s == ")" || s == "}" || s == "\"" || s == "'" {
                        continue; // Typed over a matching one already there: tried elsewhere.
                    }
                    e.paste(s);
                    let s: Vec<char> = s.chars().collect();
                    // Pasted line breaks take the document's own kind.
                    let pasted: Vec<char> = if s.contains(&'\n') || s.contains(&'\r') {
                        e.document().line_ending().as_str().chars().collect()
                    } else {
                        s
                    };
                    model.splice(p..p, pasted);
                }
                2 => {
                    // In the indentation, back to the last tab stop; elsewhere one whole character.
                    let spaces = model[..p].iter().rev().take_while(|c| **c == ' ').count();
                    let at_start = p == spaces || matches!(model[p - spaces - 1], '\n' | '\r');
                    let from = if spaces > 0 && at_start && e.config.insert_spaces {
                        p - ((spaces - 1) % e.config.tab_width + 1)
                    } else {
                        e.text().prev_grapheme(p)
                    };
                    e.backspace();
                    model.drain(from..p);
                }
                _ => {
                    let to = e.text().next_grapheme(p);
                    e.delete_forward();
                    model.drain(p..to);
                }
            }
            prop_assert_eq!(e.text().to_string(), model.iter().collect::<String>());
        }
    }

    #[test]
    fn opening_and_saving_changes_no_byte(
        t in text(),
        encoding in prop_oneof![Just(Encoding::Utf8), Just(Encoding::Utf16Le), Just(Encoding::Utf16Be)],
        bom in any::<bool>(),
    ) {
        // Without a mark, UTF-16 can only be guessed at; that has tests of its own.
        let format = Format { encoding, bom: bom || encoding != Encoding::Utf8 };
        // A mark typed as the first character can't be told from the file's own.
        let t = t.trim_start_matches('\u{feff}').to_string();
        let bytes = encode(&Text::from(t.as_str()), format).unwrap();
        let store = MemoryProvider::new("f.txt", bytes.clone());
        let doc = Document::open(Arc::new(store.clone()), &OpenOptions::default()).unwrap();
        prop_assert_eq!(doc.text().to_string(), t.clone());
        prop_assert_eq!(doc.encode().unwrap(), bytes.clone());
        // And after an edit is made and taken back, saved for real.
        let mut e = Editor::new(doc, EditorConfig::default());
        e.paste("x");
        e.undo();
        prop_assert!(!e.document().is_dirty());
        e.paste("x");
        e.document_mut().save(false).unwrap();
        let mut want = encode(&Text::from(format!("x{t}").as_str()), format).unwrap();
        prop_assert_eq!(store.bytes(), std::mem::take(&mut want));
    }
}

fn open(bytes: &[u8]) -> (MemoryProvider, Editor) {
    let store = MemoryProvider::new("f.txt", bytes.to_vec());
    let doc = Document::open(Arc::new(store.clone()), &OpenOptions::default()).unwrap();
    (store, Editor::new(doc, EditorConfig::default()))
}

#[test]
fn another_encoding_is_an_unsaved_change() {
    let (store, mut e) = open("é\n".as_bytes());
    assert!(!e.document().is_dirty());
    e.document_mut().set_encoding(Encoding::Utf16Le, true).unwrap();
    assert!(e.document().is_dirty(), "the file would be written differently");
    e.document_mut().save(false).unwrap();
    assert!(!e.document().is_dirty());
    assert_eq!(store.bytes(), b"\xff\xfe\xe9\x00\n\x00");
    e.document_mut().set_encoding(Encoding::Utf8, false).unwrap();
    assert!(e.document().is_dirty());
    e.document_mut().set_encoding(Encoding::Utf16Le, true).unwrap();
    assert!(!e.document().is_dirty(), "back to what is saved");
}

#[test]
fn line_endings_are_all_changed_in_one_step() {
    let (_, mut e) = open(b"a\r\nb\nc\r\n");
    assert!(e.document().mixed_line_endings());
    assert!(e.set_line_ending(LineEnding::Lf));
    assert_eq!(e.text().to_string(), "a\nb\nc\n");
    e.click(1, false, false);
    e.newline();
    assert_eq!(e.text().to_string(), "a\n\nb\nc\n", "new lines end the same way");
    e.undo();
    e.undo();
    assert_eq!(e.text().to_string(), "a\r\nb\nc\r\n");
}

#[test]
fn saving_elsewhere_moves_the_document_there() {
    let (old, mut e) = open(b"a\n");
    e.paste("x");
    let job = {
        let d = e.document();
        d.prepare_save_as(d.provider().unwrap().clone(), "g.txt").unwrap()
    };
    let done = job.run();
    // Typed while it was being written: still unsaved.
    e.paste("y");
    e.document_mut().finish_save_as(&job, done).unwrap();
    assert!(e.document().is_dirty());
    assert_eq!(old.bytes(), b"a\n", "the first file is as it was");
    assert_eq!(e.document().provider().unwrap().load().unwrap().bytes, b"xa\n");
    e.document_mut().save(false).unwrap();
    assert_eq!(e.document().provider().unwrap().load().unwrap().bytes, b"xya\n");
}

#[test]
fn bytes_shown_as_text_can_never_be_saved_over() {
    let raw = b"\x00\x01\xff\xfeabc\x00";
    let store = MemoryProvider::new("f.bin", raw.to_vec());
    let options = OpenOptions { force_text: true, ..OpenOptions::default() };
    let doc = Document::open(Arc::new(store.clone()), &options).unwrap();
    let mut e = Editor::new(doc, EditorConfig::default());
    assert!(e.is_read_only());
    assert!(!e.insert_text("x"));
    assert!(e.document_mut().save(true).is_err());
    assert_eq!(store.bytes(), raw);
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 48,
        rng_seed: proptest::test_runner::RngSeed::Fixed(0x5e11),
        ..ProptestConfig::default()
    })]
    #[test]
    fn external_change_preserves_both_the_new_file_and_the_undo_history(
        body in text(), suffix in text()
    ) {
        let original = format!("base\r\n{body}");
        let (store,mut editor) = open(original.as_bytes());
        let before = editor.text().to_string();
        prop_assert!(editor.insert_text("東京🦀"));
        let edited = editor.text().to_string();
        let other = format!("external\n{suffix}");
        store.replace_externally(other.as_bytes().to_vec());
        prop_assert!(editor.document_mut().save(false).is_err());
        prop_assert!(editor.document().is_dirty());
        prop_assert_eq!(editor.text().to_string(), edited.clone());
        prop_assert!(editor.undo());
        prop_assert_eq!(editor.text().to_string(),before);
        prop_assert!(editor.redo());
        prop_assert_eq!(editor.text().to_string(),edited);
        prop_assert_eq!(store.bytes(),other.as_bytes());
    }
}
