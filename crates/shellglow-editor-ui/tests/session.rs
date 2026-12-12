// SPDX-License-Identifier: GPL-3.0-only
//! A session without a window: what a person does goes in, and what they and the application see comes out.
// A test fails by panicking.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use shellglow_editor::config::{EditorConfig, LargeFileLimits};
use shellglow_editor::document::{Document, OpenOptions};
use shellglow_editor::language::{LanguageServices, WordCompletionProvider};
use shellglow_editor::provider::{
    DocumentProvider, LocalFileProvider, MemoryProvider, MockRemoteProvider, RemoteFault,
};
use shellglow_editor::recovery::RecoveryStore;
use shellglow_editor_ui::clipboard::MemoryClipboard;
use shellglow_editor_ui::keys::KeyPress;
use shellglow_editor_ui::session::{EditorSession, SessionEvent, SessionOptions};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn options() -> SessionOptions {
    SessionOptions { clipboard: Box::new(MemoryClipboard::default()), ..SessionOptions::default() }
}

fn session(doc: Document, options: SessionOptions) -> EditorSession {
    let mut s = EditorSession::new(doc, options).unwrap();
    s.resize(800.0, 400.0, 1.0);
    s.set_focused(true);
    s.render();
    s
}

fn until(s: &mut EditorSession, what: &str, f: impl Fn(&EditorSession) -> bool) {
    let from = Instant::now();
    while !f(s) {
        assert!(from.elapsed() < Duration::from_secs(20), "never: {what}");
        std::thread::sleep(Duration::from_millis(3));
        s.pump();
        s.render();
    }
}

fn opened(provider: Arc<dyn DocumentProvider>, options: SessionOptions) -> EditorSession {
    let mut s = session(Document::untitled(""), options);
    s.open(provider, OpenOptions::default());
    until(&mut s, "it opens", |s| !s.busy());
    s
}

fn text(s: &EditorSession) -> String {
    s.document().text().to_string()
}

fn press(s: &mut EditorSession, k: &str) -> bool {
    let r = s.key(&KeyPress::parse(k).unwrap());
    s.render();
    r
}

fn kinds(s: &mut EditorSession) -> Vec<&'static str> {
    s.take_events()
        .iter()
        .map(|e| match e {
            SessionEvent::DirtyChanged(true) => "dirty",
            SessionEvent::DirtyChanged(false) => "clean",
            SessionEvent::TextChanged(_) => "text",
            SessionEvent::Saved => "saved",
            SessionEvent::Opened => "opened",
            SessionEvent::CloseRequested => "close",
            SessionEvent::CloseCancelled => "stay",
            SessionEvent::SaveAsRequested => "save-as",
            SessionEvent::HexRequested(_) => "hex",
            SessionEvent::Action(_) => "action",
            _ => "other",
        })
        .collect()
}

/// A folder of its own for a test, emptied first.
fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("shellglow-editor-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn the_application_hears_what_happens_in_order() {
    let store = MemoryProvider::new("a.txt", "one\n");
    let mut s = opened(Arc::new(store.clone()), options());
    assert_eq!(kinds(&mut s), ["text", "opened"]);
    s.type_text("x");
    assert_eq!(kinds(&mut s), ["dirty", "text"]);
    press(&mut s, "Ctrl+S");
    until(&mut s, "saved", |s| !s.busy());
    let k = kinds(&mut s);
    assert!(k.contains(&"clean") && k.contains(&"saved"), "{k:?}");
    assert_eq!(store.bytes(), b"xone\n");
    s.request_close();
    assert_eq!(kinds(&mut s), ["close"], "nothing to lose, nothing to ask");
}

#[test]
fn an_untitled_document_asks_for_a_place() {
    let mut s = session(Document::untitled("untitled"), options());
    s.type_text("hello");
    s.take_events();
    press(&mut s, "Ctrl+S");
    assert!(kinds(&mut s).contains(&"save-as"));
    let dir = folder("place");
    let path = dir.join("new.lua");
    s.save_as(Arc::new(LocalFileProvider::new(path.clone())), &path.to_string_lossy());
    until(&mut s, "written", |s| !s.busy());
    assert_eq!(std::fs::read(&path).unwrap(), b"hello");
    assert_eq!(s.document().name(), "new.lua");
    assert_eq!(s.language(), "lua", "its new name says what it is");
    assert!(!s.document().is_dirty());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_dropped_connection_keeps_the_changes() {
    let remote = MockRemoteProvider::new("host", "/etc/a.conf", "a\n");
    let mut s = opened(Arc::new(remote.clone()), options());
    s.type_text("x");
    remote.set_fault(Some(RemoteFault::DropOnSave));
    press(&mut s, "Ctrl+S");
    until(&mut s, "the failure is said", |s| s.banner().is_some());
    assert_eq!(s.banner().unwrap().level, 2);
    assert!(s.document().is_dirty());
    assert_eq!(remote.server().bytes(), b"a\n");
    remote.set_fault(None);
    s.answer_banner("retry");
    until(&mut s, "saved", |s| !s.busy() && !s.document().is_dirty());
    assert_eq!(remote.server().bytes(), b"xa\n");
}

#[test]
fn characters_an_encoding_lacks_are_never_replaced() {
    let store = MemoryProvider::new("a.txt", b"caf\xe9\n".to_vec());
    let mut s = session(Document::untitled(""), options());
    let latin = OpenOptions {
        encoding: shellglow_editor::encoding::Encoding::from_id("latin1")
            .or_else(|| shellglow_editor::encoding::Encoding::from_id("iso-8859-1")),
        ..OpenOptions::default()
    };
    assert!(latin.encoding.is_some());
    s.open(Arc::new(store.clone()), latin);
    until(&mut s, "it opens", |s| !s.busy());
    assert_eq!(text(&s), "café\n");
    s.type_text("日");
    press(&mut s, "Ctrl+S");
    until(&mut s, "the refusal", |s| s.banner().is_some());
    assert_eq!(s.banner().unwrap().code, "cannot-encode");
    assert_eq!(store.bytes(), b"caf\xe9\n", "nothing was written");
    assert_eq!(text(&s), "日café\n", "nothing was replaced");
}

#[test]
fn bytes_that_are_not_text_go_to_the_hex_viewer() {
    let mut s = session(Document::untitled(""), options());
    s.open(Arc::new(MemoryProvider::new("a.bin", vec![0u8; 400])), OpenOptions::default());
    until(&mut s, "it is said", |s| s.banner().is_some());
    assert_eq!(s.banner().unwrap().code, "binary");
    s.take_events();
    s.answer_banner("hex");
    assert!(kinds(&mut s).contains(&"hex"));
}

#[test]
fn a_log_is_followed_to_its_end() {
    let log = MemoryProvider::new("a.log", "one\n");
    let mut s = session(Document::untitled(""), options());
    s.open(Arc::new(log.clone()), OpenOptions { read_only: true, ..OpenOptions::default() });
    s.set_follow(true);
    until(&mut s, "it opens", |s| !s.busy() && s.following());
    log.append_externally("two\n".repeat(100).as_bytes());
    until(&mut s, "it grows", |s| text(s).ends_with("two\ntwo\n"));
    let v = s.view();
    assert!(v.following && v.caret_on, "the end is in view");
    assert!(!press(&mut s, "x") || text(&s).starts_with("one\n"), "it can't be typed in");
}

#[test]
fn unsaved_work_is_kept_for_ordinary_documents_only() {
    let dir = folder("recovery");
    let store = Arc::new(RecoveryStore::new(dir.clone()));
    let with = || SessionOptions { recovery: Some(store.clone()), ..options() };
    let mut s = opened(Arc::new(MemoryProvider::new("a.txt", "a\n")), with());
    s.type_text("kept ");
    until(&mut s, "a copy is kept", |_| !store.list().is_empty());
    assert_eq!(store.read(&store.list()[0]).unwrap(), "kept a\n");
    press(&mut s, "Ctrl+S");
    until(&mut s, "saved", |s| !s.busy());
    assert!(store.list().is_empty(), "a saved document needs no copy");

    // What is remote is taken to be sensitive: nothing of it is written to this disk.
    let mut s = opened(Arc::new(MockRemoteProvider::new("host", "/etc/shadow", "secret\n")), with());
    s.type_text("x");
    let from = Instant::now();
    while from.elapsed() < Duration::from_secs(4) {
        std::thread::sleep(Duration::from_millis(20));
        s.pump();
    }
    assert!(store.list().is_empty());
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
    s.clear_sensitive();
    assert_eq!(text(&s), "");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_mouse_selects_as_everywhere_else() {
    let mut s = session(Document::from_text("a.txt", "alpha beta\ngamma beta\n"), options());
    let v = s.view();
    let at = |col: f32, row: f32| (v.caret_x as f32 + col * v.cell_w as f32, (row + 0.5) * v.cell_h as f32);
    let selected = |s: &EditorSession| s.editor().copy().unwrap_or_default();
    // A drag.
    let (a, b) = (at(0.1, 0.0), at(5.1, 0.0));
    s.mouse_down(a.0, a.1, false, false, false);
    s.mouse_drag(b.0, b.1);
    s.mouse_up();
    assert_eq!(selected(&s), "alpha");
    // Twice: a word.
    let w = at(7.4, 0.0);
    for _ in 0..2 {
        s.mouse_down(w.0, w.1, false, false, false);
        s.mouse_up();
    }
    assert_eq!(selected(&s), "beta");
    // The next one like it, then typing over both.
    press(&mut s, "Ctrl+D");
    s.type_text("X");
    assert_eq!(text(&s), "alpha X\ngamma X\n");
    s.render();
    // Alt puts a second cursor.
    let (a, b) = (at(0.1, 0.0), at(0.1, 1.0));
    s.mouse_down(a.0, a.1, false, false, false);
    s.mouse_up();
    s.mouse_down(b.0, b.1, false, true, false);
    s.mouse_up();
    s.type_text("-");
    assert_eq!(text(&s), "-alpha X\n-gamma X\n");
}

#[test]
fn letters_that_need_altgr_are_typed() {
    let mut s = session(Document::untitled("a"), options());
    // A Portuguese or German keyboard: AltGr arrives as Ctrl+Alt.
    for (t, shift) in [("@", false), ("{", false), ("€", false), ("ß", false), ("Ä", true)] {
        let k = shellglow_editor_ui::keys::from_window(
            t,
            t != "ß" && t != "Ä",
            t != "ß" && t != "Ä",
            shift,
            false,
        );
        assert!(s.key(&k.unwrap()), "{t}");
    }
    assert!(text(&s).starts_with("@{€ßÄ"), "{}", text(&s));
}

#[test]
fn a_huge_file_is_read_only_and_says_so() {
    let large_files =
        LargeFileLimits { reduced_bytes: 32, read_only_bytes: 64, ..LargeFileLimits::default() };
    let config = EditorConfig { large_files, ..EditorConfig::default() };
    let mut s = session(Document::untitled(""), SessionOptions { config, ..options() });
    s.open(
        Arc::new(MemoryProvider::new("a.txt", "x".repeat(100))),
        OpenOptions { limits: large_files, ..OpenOptions::default() },
    );
    until(&mut s, "it opens", |s| !s.busy());
    assert_eq!(s.view().read_only, "too-large");
    assert_eq!(s.banner().unwrap().code, "large-read-only");
    s.type_text("y");
    assert_eq!(text(&s).len(), 100);
}

#[test]
fn what_is_printed_of_a_document_never_has_its_text() {
    let d = Document::from_text("a.txt", "hunter2 is the password");
    assert!(!format!("{d:?}").contains("hunter2"));
}

#[test]
fn only_changed_rows_are_drawn_again() {
    let mut s = session(Document::from_text("a.txt", &"line\n".repeat(200)), options());
    s.render();
    assert!(s.render().is_empty(), "nothing changed, nothing is drawn");
    s.type_text("x");
    assert!(s.render().len() <= 2, "a typed letter draws its own row");
}

/// Typing goes on while suggestions are looked up: Enter before the new ones are there replaces all that was
/// typed, not just what was typed when the list came.
#[test]
fn a_suggestion_taken_in_haste_replaces_the_whole_word() {
    let mut services = LanguageServices::new();
    services.register_completion("plain", Arc::new(WordCompletionProvider::default()));
    let o = SessionOptions { services: Arc::new(services), ..options() };
    let mut s = session(Document::from_text("a.txt", "writer reader wrong\n\n"), o);
    s.select(21..21);
    s.type_text("w");
    s.complete();
    until(&mut s, "suggestions", |s| s.view().completion.is_some());
    // No turn of the window from here on: the list is the one for "w".
    s.type_text("rit");
    assert!(press(&mut s, "Enter"));
    assert_eq!(text(&s), "writer reader wrong\n\nwriter");

    s.type_text("\nw");
    s.complete();
    until(&mut s, "suggestions", |s| s.view().completion.is_some());
    s.type_text("x");
    press(&mut s, "Enter");
    assert!(text(&s).ends_with("\nwx\n"), "nothing fits, so Enter is Enter: {:?}", text(&s));
}
