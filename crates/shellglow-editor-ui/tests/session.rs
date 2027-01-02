// SPDX-License-Identifier: GPL-3.0-only
//! A session without a window: what a person does goes in, and what they and the application see comes out.
// A test fails by panicking.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use shellglow_editor::config::{EditorConfig, LargeFileLimits};
use shellglow_editor::diff::{DiffOptions, Side};
use shellglow_editor::document::{Document, OpenOptions, ReadOnlyReason};
use shellglow_editor::hex::ByteSource;
use shellglow_editor::language::{
    CompletionItem, CompletionItemKind, CompletionProvider, DocumentContext, LanguageServices, ParameterInfo,
    SignatureHelp, SignatureInfo, SignatureProvider, WordCompletionProvider,
};
use shellglow_editor::provider::{
    Capabilities, DocumentProvider, Loaded, LocalFileProvider, MemoryProvider, Metadata, MockRemoteProvider,
    ProviderError, RemoteFault, VersionToken,
};
use shellglow_editor::recovery::RecoveryStore;
use shellglow_editor_ui::clipboard::{Clipboard, ClipboardError, MemoryClipboard};
use shellglow_editor_ui::diff_session::{DiffSession, DiffSide};
use shellglow_editor_ui::hex_session::HexSession;
use shellglow_editor_ui::keys::KeyPress;
use shellglow_editor_ui::session::{EditorSession, RecoveryStatus, SessionEvent, SessionOptions};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Memory that takes its time to read and to write, as a far server does.
struct Slow(MemoryProvider, Duration);

impl DocumentProvider for Slow {
    fn metadata(&self) -> Result<Metadata, ProviderError> {
        self.0.metadata()
    }
    fn capabilities(&self) -> Capabilities {
        self.0.capabilities()
    }
    fn load(&self) -> Result<Loaded, ProviderError> {
        let read = self.0.load();
        std::thread::sleep(self.1);
        read
    }
    fn read_range(&self, offset: u64, len: usize) -> Result<Vec<u8>, ProviderError> {
        self.0.read_range(offset, len)
    }
    fn save(
        &self,
        bytes: &[u8],
        expected: Option<&VersionToken>,
    ) -> Result<Option<VersionToken>, ProviderError> {
        self.0.save(bytes, expected)
    }
}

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
    let order: Vec<_> = kinds(&mut s).into_iter().filter(|k| matches!(*k, "clean" | "saved")).collect();
    assert_eq!(order, ["clean", "saved"]);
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
    assert!(kinds(&mut s).contains(&"text"), "the application hears of it");
    let before = text(&s);
    press(&mut s, "x");
    s.type_text("y");
    assert_eq!(text(&s), before, "it can't be typed in");
    // Stopped, nothing more comes in, not even what was already being read.
    log.append_externally(b"three\n");
    s.pump();
    s.set_follow(false);
    for _ in 0..50 {
        std::thread::sleep(Duration::from_millis(5));
        s.pump();
    }
    assert_eq!(text(&s), before);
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
    let drawn: Vec<usize> = s.render().iter().map(|r| r.row).collect();
    assert!(drawn.contains(&0) && drawn.len() <= 2, "a typed letter draws its own row: {drawn:?}");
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

#[test]
fn two_documents_without_a_name_keep_a_copy_each() {
    let dir = folder("two");
    let store = Arc::new(RecoveryStore::new(dir.clone()));
    let with = || SessionOptions { recovery: Some(store.clone()), ..options() };
    let mut a = session(Document::untitled("untitled"), with());
    let mut b = session(Document::untitled("untitled"), with());
    a.type_text("first");
    b.type_text("second");
    until(&mut a, "the first copy", |_| store.list().len() == 1);
    until(&mut b, "the second copy", |_| store.list().len() == 2);
    let mut kept: Vec<String> = store.list().iter().map(|e| store.read(e).unwrap()).collect();
    kept.sort();
    assert_eq!(kept, ["first", "second"]);

    // Let go of, or undone to what it was, a document leaves no copy.
    a.request_close();
    a.answer_close("discard");
    assert_eq!(store.list().len(), 1);
    while b.document().can_undo() {
        press(&mut b, "Ctrl+Z");
    }
    assert!(store.list().is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn trying_again_opens_what_did_not_open() {
    let mut s = opened(Arc::new(MemoryProvider::new("here.txt", "here\n")), options());
    let remote = MockRemoteProvider::new("host", "/etc/there.conf", "there\n");
    remote.set_fault(Some(RemoteFault::Unreachable));
    s.open(Arc::new(remote.clone()), OpenOptions::default());
    until(&mut s, "the failure is said", |s| s.banner().is_some());
    assert_eq!(text(&s), "here\n", "what was open stays");
    remote.set_fault(None);
    s.answer_banner("retry");
    until(&mut s, "it opens", |s| !s.busy());
    assert_eq!(text(&s), "there\n");
}

#[test]
fn reading_again_asks_before_it_drops_what_was_typed() {
    let store = MemoryProvider::new("a.txt", "one\n");
    let mut s = opened(Arc::new(store.clone()), options());
    store.replace_externally("two\n");
    s.check_external();
    until(&mut s, "the change is said", |s| s.banner().is_some());
    assert_eq!(s.banner().unwrap().code, "changed");
    // Typed after it was said that nothing would be lost.
    s.type_text("mine ");
    s.answer_banner("reload");
    assert_eq!(s.banner().unwrap().code, "reload-dirty");
    assert_eq!(text(&s), "mine one\n");
    s.answer_banner("reload");
    until(&mut s, "it is read again", |s| !s.busy());
    assert_eq!(text(&s), "two\n");
    assert!(!s.document().is_dirty());
}

/// Whoever looks at the other program that changed the file, and comes back, can still say what to do.
#[test]
fn a_conflict_stays_said_when_the_window_comes_back() {
    let store = MemoryProvider::new("a.conf", "one\n");
    let mut s = opened(Arc::new(store.clone()), options());
    s.type_text("x");
    store.replace_externally("two\n");
    s.save(false);
    until(&mut s, "the conflict", |s| s.banner().is_some_and(|b| b.code == "conflict"));
    s.set_focused(false);
    s.set_focused(true);
    // A check in flight keeps the session awake. Consume its answer before requesting another one.
    until(&mut s, "the focus check finishes", |s| {
        assert_eq!(s.banner().map(|b| b.code), Some("conflict"));
        s.next_wake().is_none()
    });
    assert!(s.banner().unwrap().actions.contains(&"overwrite"));
    assert_eq!(text(&s), "xone\n");
    assert_eq!(store.bytes(), b"two\n");
    // That it is gone by now is something else, and said.
    store.delete_externally();
    s.check_external();
    until(&mut s, "it is gone", |s| s.banner().is_some_and(|b| b.code == "deleted"));
    store.replace_externally("three\n");
    s.save(false);
    until(&mut s, "the conflict again", |s| s.banner().is_some_and(|b| b.code == "conflict"));
    s.answer_banner("overwrite");
    until(&mut s, "saved", |s| !s.busy());
    assert_eq!(store.bytes(), b"xone\n");
}

#[test]
fn what_is_typed_while_a_file_is_read_is_not_dropped_unasked() {
    let store = MemoryProvider::new("a.txt", "one\n");
    let slow = Arc::new(Slow(store.clone(), Duration::from_millis(300)));
    let mut s = opened(slow, options());
    s.reload();
    s.type_text("mine ");
    until(&mut s, "it is asked", |s| !s.busy());
    assert_eq!(text(&s), "mine one\n");
    assert_eq!(s.banner().unwrap().code, "reload-dirty");
    s.answer_banner("reload");
    until(&mut s, "it is read again", |s| !s.busy());
    assert_eq!(text(&s), "one\n");
    assert!(s.banner().is_none());

    // The same when another document is opened.
    let other = Arc::new(Slow(MemoryProvider::new("b.txt", "two\n"), Duration::from_millis(300)));
    s.open(other, OpenOptions::default());
    s.type_text("mine ");
    until(&mut s, "it is asked", |s| !s.busy());
    assert_eq!((text(&s).as_str(), s.banner().unwrap().code), ("one\nmine ", "open-dirty"));
    s.answer_banner("open");
    until(&mut s, "it opens", |s| !s.busy());
    assert_eq!(text(&s), "two\n");
}

#[test]
fn a_document_set_while_another_is_read_stays() {
    let store = MemoryProvider::new("a.txt", "one\n");
    let mut s = opened(Arc::new(Slow(store, Duration::from_millis(100))), options());
    s.reload();
    s.set_document(Document::from_text("new", "another"));
    let from = Instant::now();
    while from.elapsed() < Duration::from_millis(400) {
        std::thread::sleep(Duration::from_millis(5));
        s.pump();
    }
    assert_eq!(text(&s), "another");
}

#[test]
fn a_save_while_the_file_is_read_is_what_is_shown() {
    let store = MemoryProvider::new("a.txt", "one\n");
    let mut s = opened(Arc::new(Slow(store.clone(), Duration::from_millis(300))), options());
    s.type_text("x");
    s.reload();
    std::thread::sleep(Duration::from_millis(100));
    s.save(false);
    until(&mut s, "both are done", |s| !s.busy());
    assert_eq!(text(&s), "xone\n");
    s.type_text("y");
    s.save(false);
    until(&mut s, "saved", |s| !s.busy());
    assert_eq!(store.bytes(), text(&s).as_bytes(), "and it isn't taken for a conflict");
}

#[test]
fn reading_again_keeps_the_limits_and_the_reading_only() {
    let dir = folder("limits");
    let path = dir.join("b.txt");
    let mut s = session(Document::untitled(""), options());
    let limits = LargeFileLimits { read_only_bytes: 3, ..LargeFileLimits::default() };
    s.open(
        Arc::new(MemoryProvider::new("a.txt", "one two\n")),
        OpenOptions { limits, ..OpenOptions::default() },
    );
    until(&mut s, "it opens", |s| !s.busy());
    s.save_as(Arc::new(LocalFileProvider::new(path.clone())), &path.to_string_lossy());
    until(&mut s, "written", |s| !s.busy());
    s.reload();
    until(&mut s, "it is read again", |s| !s.busy());
    assert_eq!(s.document().read_only(), Some(ReadOnlyReason::TooLarge));

    s.open(
        Arc::new(LocalFileProvider::new(path.clone())),
        OpenOptions { read_only: true, ..Default::default() },
    );
    until(&mut s, "it opens", |s| !s.busy());
    let other = dir.join("c.txt");
    s.save_as(Arc::new(LocalFileProvider::new(other.clone())), &other.to_string_lossy());
    until(&mut s, "written", |s| !s.busy());
    s.reload();
    until(&mut s, "it is read again", |s| !s.busy());
    assert_eq!(s.document().read_only(), Some(ReadOnlyReason::Viewer));

    // One that was only followed can be changed once it is read again.
    s.open(Arc::new(MemoryProvider::new("a.log", "one\n")), OpenOptions::default());
    until(&mut s, "it opens", |s| !s.busy());
    s.set_follow(true);
    s.set_follow(false);
    assert_eq!(s.document().read_only(), Some(ReadOnlyReason::Viewer));
    s.reload();
    until(&mut s, "it is read again", |s| !s.busy());
    assert_eq!(s.document().read_only(), None);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn typing_without_a_rest_is_kept_too() {
    let dir = folder("recovery-typing");
    let store = Arc::new(RecoveryStore::new(dir.clone()));
    let o = SessionOptions {
        recovery: Some(store.clone()),
        // More than the rest after which a copy is kept anyway (2 s), so only this limit can make one below.
        recover_at_most: Duration::from_secs(3),
        ..options()
    };
    let slow = Arc::new(Slow(MemoryProvider::new("a.txt", "a\n"), Duration::from_millis(50)));
    let mut s = opened(slow, o);
    s.type_text("x");
    until(&mut s, "a copy is kept", |_| !store.list().is_empty());
    // Typed on during a save: there is a copy of that right after it.
    s.save(false);
    s.type_text("y");
    until(&mut s, "saved", |s| !s.busy());
    let newer = |_: &EditorSession| {
        store.list().first().is_some_and(|e| store.read(e).is_ok_and(|t| t.starts_with("xy")))
    };
    let from = Instant::now();
    until(&mut s, "a copy of what was typed since", newer);
    assert!(from.elapsed() < Duration::from_millis(1500), "it waited for typing to rest");
    // Never resting doesn't put it off for ever.
    let from = Instant::now();
    while !store.list().first().is_some_and(|e| store.read(e).is_ok_and(|t| t.contains("zz"))) {
        assert!(from.elapsed() < Duration::from_secs(30), "no copy while typing goes on");
        s.type_text("z");
        s.pump();
        std::thread::sleep(Duration::from_millis(100));
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// What was said about recovery copies since this was last asked.
fn heard_of_recovery(s: &mut EditorSession) -> Vec<(String, RecoveryStatus)> {
    let said = |e| match e {
        SessionEvent::RecoveryChanged { key, status } => Some((key, status)),
        _ => None,
    };
    s.take_events().into_iter().filter_map(said).collect()
}

#[test]
fn a_recovery_copy_that_cannot_be_written_is_said_until_one_is() {
    let dir = folder("recovery-unwritable");
    // A file where the folder should be.
    let place = dir.join("copies");
    std::fs::write(&place, "").unwrap();
    let store = Arc::new(RecoveryStore::new(place.clone()));
    let o = SessionOptions { recovery: Some(store.clone()), ..options() };
    let mut s = opened(Arc::new(MemoryProvider::new("a.txt", "a\n")), o);
    assert_eq!(s.recovery_status(), &RecoveryStatus::None);
    s.type_text("x");
    until(&mut s, "the failure is said", |s| matches!(s.recovery_status(), RecoveryStatus::NotKept(_)));
    let heard = heard_of_recovery(&mut s);
    assert!(
        matches!(&heard[..], [(_, RecoveryStatus::Pending), (_, RecoveryStatus::NotKept(_))]),
        "{heard:?}"
    );
    assert_eq!(text(&s), "xa\n", "editing goes on");
    store.discard("none").expect("there is nothing to remove");

    std::fs::remove_file(&place).unwrap();
    s.retry_recovery();
    assert_eq!(s.recovery_status(), &RecoveryStatus::Pending);
    until(&mut s, "a copy is kept", |s| s.recovery_status() == &RecoveryStatus::Kept);
    assert_eq!(store.read(&store.list()[0]).unwrap(), "xa\n");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_recovery_copy_that_cannot_be_removed_is_said_and_tried_again() {
    let dir = folder("recovery-stuck");
    let store = Arc::new(RecoveryStore::new(dir.clone()));
    let o = SessionOptions { recovery: Some(store.clone()), ..options() };
    let mut s = opened(Arc::new(MemoryProvider::new("a.txt", "a\n")), o);
    let kept = |s: &EditorSession| s.recovery_status() == &RecoveryStatus::Kept;
    // A folder in the copy's place can't be removed as a file.
    let block = || {
        let copy = std::fs::read_dir(&dir).unwrap().next().unwrap().unwrap().path();
        std::fs::remove_file(&copy).unwrap();
        std::fs::create_dir(&copy).unwrap();
        copy
    };
    s.type_text("x");
    until(&mut s, "a copy is kept", kept);
    let copy = block();
    press(&mut s, "Ctrl+S");
    until(&mut s, "saved", |s| !s.busy());
    assert!(matches!(s.recovery_status(), RecoveryStatus::NotRemoved(_)));
    std::fs::remove_dir(&copy).unwrap();
    s.type_text("y");
    press(&mut s, "Ctrl+S");
    until(&mut s, "saved", |s| !s.busy());
    assert_eq!(s.recovery_status(), &RecoveryStatus::None, "a later save clears it");

    // Of a document no longer shown it is said under its own key, and says nothing about the next one.
    s.type_text("z");
    until(&mut s, "a copy is kept", kept);
    let copy = block();
    heard_of_recovery(&mut s);
    s.set_document(Document::from_text("b.txt", "b\n"));
    assert_eq!(s.recovery_status(), &RecoveryStatus::None);
    let heard = heard_of_recovery(&mut s);
    let [(key, RecoveryStatus::NotRemoved(_))] = &heard[..] else { panic!("{heard:?}") };
    assert!(store.discard(key).is_err());
    std::fs::remove_dir(&copy).unwrap();
    store.discard(key).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_late_recovery_answer_says_nothing_about_the_next_document() {
    let dir = folder("recovery-late");
    let place = dir.join("copies");
    std::fs::write(&place, "").unwrap();
    let store = Arc::new(RecoveryStore::new(place));
    let o = SessionOptions { recovery: Some(store), ..options() };
    let mut s = opened(Arc::new(MemoryProvider::new("a.txt", "a\n")), o);
    s.type_text("x");
    until(&mut s, "a first answer", |s| matches!(s.recovery_status(), RecoveryStatus::NotKept(_)));
    s.retry_recovery();
    // Its answer is still to come, or waits unread.
    assert_eq!(s.recovery_status(), &RecoveryStatus::Pending);
    s.set_document(Document::from_text("b.txt", "b\n"));
    heard_of_recovery(&mut s);
    let from = Instant::now();
    while from.elapsed() < Duration::from_millis(300) {
        std::thread::sleep(Duration::from_millis(10));
        s.pump();
    }
    assert_eq!(s.recovery_status(), &RecoveryStatus::None);
    assert!(heard_of_recovery(&mut s).is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}

struct NoClipboard;
impl Clipboard for NoClipboard {
    fn get(&mut self) -> Option<String> {
        None
    }
    fn set(&mut self, _: &str) -> Result<(), ClipboardError> {
        Err(ClipboardError("held by another program".into()))
    }
}

#[test]
fn cutting_takes_nothing_out_that_was_not_copied() {
    let o = SessionOptions { clipboard: Box::new(NoClipboard), ..options() };
    let mut s = session(Document::from_text("a.txt", "keep me"), o);
    press(&mut s, "Ctrl+A");
    press(&mut s, "Ctrl+X");
    assert_eq!(text(&s), "keep me");
    assert_eq!(s.banner().unwrap().code, "not-copied");
    assert_eq!(s.banner().unwrap().detail, "held by another program");
}

#[test]
fn suggestions_put_away_stay_away() {
    let mut services = LanguageServices::new();
    services.register_completion("plain", Arc::new(WordCompletionProvider::default()));
    let o = SessionOptions { services: Arc::new(services), ..options() };
    let mut s = session(Document::from_text("a.txt", "writer reader wrong\n\n"), o);
    s.select(21..21);
    s.type_text("w");
    s.complete();
    // Escape before the answer is here.
    press(&mut s, "Esc");
    for _ in 0..60 {
        std::thread::sleep(Duration::from_millis(5));
        s.pump();
    }
    assert!(s.view().completion.is_none());
}

/// Suggests `value`, in place of everything between the quotes.
struct InQuotes;
impl CompletionProvider for InQuotes {
    fn completions(&self, ctx: &DocumentContext<'_>, pos: usize) -> Vec<CompletionItem> {
        let t = ctx.text.to_string();
        let start = t.find('"').unwrap() + 1;
        let end = t.rfind('"').unwrap();
        assert!(start <= pos && pos <= end);
        vec![CompletionItem {
            replace: Some(start..end),
            ..CompletionItem::new("value", CompletionItemKind::Value)
        }]
    }
}

#[test]
fn a_suggestion_replaces_what_follows_the_cursor_too() {
    let mut services = LanguageServices::new();
    services.register_completion("plain", Arc::new(InQuotes));
    let o = SessionOptions { services: Arc::new(services), ..options() };
    let mut s = session(Document::from_text("a.txt", "\"vOLD\" end"), o);
    s.select(2..2);
    s.complete();
    until(&mut s, "suggestions", |s| s.view().completion.is_some());
    s.type_text("a");
    press(&mut s, "Enter");
    assert_eq!(text(&s), "\"value\" end");
}

/// A call whose second parameter's name is part of the first one's.
struct Call;
impl SignatureProvider for Call {
    fn signature_trigger_characters(&self) -> &[char] {
        &['(', ',']
    }
    fn signature_help(&self, _: &DocumentContext<'_>, _: usize) -> Option<SignatureHelp> {
        let p = |label: &str| ParameterInfo { label: label.into(), documentation: None };
        Some(SignatureHelp {
            signatures: vec![SignatureInfo {
                label: "path(pathname, path)".into(),
                documentation: None,
                parameters: vec![p("pathname"), p("path")],
            }],
            active_signature: 0,
            active_parameter: 1,
        })
    }
}

#[test]
fn the_parameter_shown_is_the_one_meant() {
    let mut services = LanguageServices::new();
    services.register_signature("plain", Arc::new(Call));
    let o = SessionOptions { services: Arc::new(services), ..options() };
    let mut s = session(Document::untitled("a"), o);
    s.type_text("path(a,");
    until(&mut s, "the call", |s| s.view().signature.is_some());
    let v = s.view().signature.unwrap();
    assert_eq!((v.before.as_str(), v.current.as_str(), v.after.as_str()), ("path(pathname, ", "path", ")"));
}

#[test]
fn replacing_all_does_what_was_asked_when_it_was_asked() {
    let mut s = session(Document::from_text("a.txt", &"old new\n".repeat(100)), options());
    press(&mut s, "Ctrl+H");
    s.act("find-text", "old", 0);
    s.act("replace-text", "NEW", 0);
    s.act("replace-all", "", 0);
    // The bar already says something else.
    s.act("find-text", "new", 0);
    s.act("replace-text", "wrong", 0);
    until(&mut s, "replaced", |s| !s.view().find.replacing_all);
    assert_eq!(text(&s), "NEW new\n".repeat(100));
}

#[test]
fn a_replace_all_that_is_ready_changes_nothing_until_it_is_taken_in() {
    let mut s = opened(Arc::new(MemoryProvider::new("a.txt", "old\n")), options());
    assert!(!s.replace_all_ready() && !s.document().is_dirty());
    s.act("find-text", "old", 0);
    s.act("replace-text", "new", 0);
    s.act("replace-all", "", 0);
    let from = Instant::now();
    while !s.replace_all_ready() {
        assert!(from.elapsed() < Duration::from_secs(30), "never ready");
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(text(&s), "old\n");
    assert!(s.view().find.replacing_all && !s.document().is_dirty());
    s.pump();
    assert_eq!(text(&s), "new\n");
    assert!(!s.replace_all_ready() && s.document().is_dirty());
}

#[test]
fn a_search_in_a_part_stays_in_it() {
    let mut s = session(Document::from_text("a.txt", "x x\nx x\n"), options());
    s.select(0..3);
    press(&mut s, "Ctrl+F");
    s.act("find-option", "selection", 0);
    s.act("find-text", "x", 0);
    assert_eq!(s.view().find.count, 2);
    // Typed right after the part: it isn't part of it.
    s.select(3..3);
    s.type_text("x");
    s.act("find-text", "x", 0);
    until(&mut s, "found", |s| !s.view().find.busy);
    assert_eq!(s.view().find.count, 2);
}

#[test]
fn listed_matches_move_with_their_text() {
    let mut s = session(Document::from_text("a.txt", "one\nhere\nhere\n"), options());
    press(&mut s, "Ctrl+F");
    s.act("find-text", "here", 0);
    s.list_matches();
    s.close_find();
    s.select(0..0);
    s.type_text("a line\n");
    let panel = s.view().panel.unwrap();
    assert_eq!(panel.lines.len(), 2);
    s.open_panel_line(1);
    assert_eq!(s.editor().copy().unwrap(), "here");
    assert_eq!(s.editor().selection().primary().span(), 16..20);
}

fn compared(old: DiffSide, new: DiffSide) -> DiffSession {
    let mut s = DiffSession::new(
        old,
        new,
        DiffOptions::default(),
        &EditorConfig::default(),
        "plain",
        &shellglow_editor::syntax::LanguageRegistry::builtin(),
        Box::new(MemoryClipboard::default()),
    )
    .unwrap();
    s.resize(400.0, 400.0, 1.0);
    settle(&mut s);
    s
}

fn settle(s: &mut DiffSession) {
    let from = Instant::now();
    while s.busy() {
        assert!(from.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(2));
        s.pump();
    }
}

#[test]
fn an_old_comparison_is_not_acted_on() {
    let mut s = compared(DiffSide::read_only("a", "one\nTwo\n"), DiffSide::editable("b", "one\ntwo\n"));
    assert_eq!(s.result().hunks.len(), 1);
    assert!(s.unified_text().unwrap().contains("-Two\n+two\n"));
    // Turned over and back before the first answer: the last of them counts.
    s.toggle("case");
    s.toggle("case");
    s.toggle("case");
    assert!(!s.is_current());
    assert!(s.unified_text().is_none() && s.hunk_text(0, Side::Old).is_none());
    assert!(!s.apply(0, Side::New));
    settle(&mut s);
    assert!(s.view().identical, "case is ignored");
    s.toggle("case");
    settle(&mut s);
    assert!(s.apply(0, Side::New));
    settle(&mut s);
    assert_eq!(s.document(Side::New).text().to_string(), "one\nTwo\n");
    // The side that can't be changed has nothing to take back.
    s.undo(Side::Old);
    assert!(s.is_current());
    s.undo(Side::New);
    settle(&mut s);
    assert_eq!(s.document(Side::New).text().to_string(), "one\ntwo\n");
}

/// Bytes that can be cut short while they are shown.
struct Shrinking(std::sync::Mutex<usize>);
impl ByteSource for Shrinking {
    fn len(&self) -> std::io::Result<u64> {
        Ok(*self.0.lock().unwrap() as u64)
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = (*self.0.lock().unwrap()).saturating_sub(offset as usize).min(buf.len());
        buf[..n].fill(7);
        Ok(n)
    }
}

#[test]
fn bytes_cut_short_are_not_asked_for_for_ever() {
    let source = Arc::new(Shrinking(std::sync::Mutex::new(2 * 1024 * 1024)));
    let mut s = HexSession::new("a", source.clone(), &EditorConfig::default()).unwrap();
    s.resize(800.0, 400.0, 1.0);
    let quiet = |s: &mut HexSession| {
        let from = Instant::now();
        while s.next_wake().is_some() {
            assert!(from.elapsed() < Duration::from_secs(20), "it never settles");
            std::thread::sleep(Duration::from_millis(2));
            s.pump();
        }
    };
    quiet(&mut s);
    *source.0.lock().unwrap() = 1_000;
    s.scroll_to(1.0);
    quiet(&mut s);
    assert_eq!(s.view().size, shellglow_editor_ui::view_model::size_text(1_000));
    assert!((s.view().top - 1.0).abs() < 0.01, "at its new end");

    // Stopped, a search says nothing more, whatever its thread still answers.
    s.find("07");
    s.cancel_find();
    let top = s.view().top;
    quiet(&mut s);
    assert!(!s.view().busy);
    assert_eq!((s.view().note, s.view().top), ("", top));
    s.find("ff");
    quiet(&mut s);
    assert_eq!(s.view().note, "not-found");
}

#[test]
fn a_shifted_digit_finds_its_shortcut() {
    // Ctrl+Shift+0 arrives as what Shift makes of the key.
    let k = shellglow_editor_ui::keys::from_window(")", true, false, true, false).unwrap();
    let zero = KeyPress::parse("Ctrl+Shift+0").unwrap().chords();
    assert!(k.chords().iter().any(|c| zero.contains(c)), "{:?}", k.chords());
}
