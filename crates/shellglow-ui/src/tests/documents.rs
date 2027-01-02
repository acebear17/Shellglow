// SPDX-License-Identifier: GPL-3.0-only
//! Documents in tabs (doc.rs, docfs.rs): files of this computer and of servers opened to change, to read, as
//! bytes and side by side; saved under the rules every other use of those files is held to; and never closed
//! with changes nobody was asked about. Every file here is in a folder made for the test and gone with it, and
//! every server is that folder reached the way a server's files are.

use super::{
    MASTER, World, connected, goes_on, has_keyboard, own_window, put_in, tab_of, world, world_at, world_with,
};
use crate::content::{Closing, Content};
use crate::doc::{Doc, FileRef, Open, View};
use crate::docfs::FsProvider;
use shellglow_core::fs::{BoxFuture, Capabilities, Entry, EntryKind, FileSystem, VersionToken};
use shellglow_core::live::Live;
use shellglow_core::model::Host;
use shellglow_core::{Error, Result};
use shellglow_editor::provider::{DocumentProvider, ExternalChange, ProviderError, Sensitivity};
use slint::Model;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// A folder of its own for a test, gone with it.
struct Folder(PathBuf);
impl Folder {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("sy-docs-{}", shellglow_core::model::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    /// Writes a file in it and says where, as this computer names it.
    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, bytes).unwrap();
        path
    }
    /// Where a file of it is, as a server's files name it.
    fn at(&self, name: &str) -> String {
        self.0.join(name).to_string_lossy().replace('\\', "/")
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// This computer's files reached as a server's are: not this computer's, under a name of their own, and able
/// to stop taking what is written to them.
struct Far {
    inner: Arc<dyn FileSystem>,
    name: String,
    refuses: AtomicBool,
    /// Its connection is gone: nothing is read or written through it any more.
    closed: AtomicBool,
    /// It takes its time: nothing that is read of it or written to it arrives until this is over.
    waits: AtomicBool,
    /// Something was to be written to it and had to wait for that.
    writing: AtomicBool,
}
impl Far {
    fn new(w: &World, name: &str) -> Arc<Self> {
        Arc::new(Self {
            inner: w.ui.core.local_files(),
            name: name.into(),
            refuses: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            waits: AtomicBool::new(false),
            writing: AtomicBool::new(false),
        })
    }
    fn hold(self: &Arc<Self>) -> Hold {
        self.waits.store(true, Ordering::SeqCst);
        Hold(self.clone())
    }
    fn gone<T: Send + 'static>(&self) -> Option<BoxFuture<'static, Result<T>>> {
        self.closed
            .load(Ordering::SeqCst)
            .then(|| Box::pin(async { Err(Error::Connect("the connection is closed".into())) }) as _)
    }
    fn file(self: &Arc<Self>, dir: &Folder, name: &str) -> FileRef {
        FileRef::there(None, self.clone(), &self.name, &dir.at(name))
    }
}
impl FileSystem for Far {
    fn label(&self) -> String {
        self.name.clone()
    }
    fn identity(&self) -> String {
        format!("far:{}", self.name)
    }
    fn protocol(&self) -> &'static str {
        "sftp"
    }
    fn is_this_computer(&self) -> bool {
        false
    }
    fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }
    fn ignores_case(&self) -> bool {
        self.inner.ignores_case()
    }
    fn real_path<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<String>> {
        self.inner.real_path(path)
    }
    fn writes_in_place<'a>(&'a self, path: &'a str) -> BoxFuture<'a, bool> {
        self.inner.writes_in_place(path)
    }
    fn staged<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Option<String>>> {
        self.inner.staged(path)
    }
    fn home(&self) -> BoxFuture<'_, Result<String>> {
        self.inner.home()
    }
    fn list<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Vec<Entry>>> {
        self.inner.list(path)
    }
    fn stat<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Entry>> {
        if let Some(gone) = self.gone() {
            return gone;
        }
        self.inner.stat(path)
    }
    fn stat_link<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Entry>> {
        self.inner.stat_link(path)
    }
    fn read<'a>(&'a self, path: &'a str, offset: u64, len: usize) -> BoxFuture<'a, Result<Vec<u8>>> {
        if let Some(gone) = self.gone() {
            return gone;
        }
        Box::pin(async move {
            while self.waits.load(Ordering::SeqCst) {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
            self.inner.read(path, offset, len).await
        })
    }
    fn done_reading<'a>(&'a self, path: &'a str) -> BoxFuture<'a, ()> {
        self.inner.done_reading(path)
    }
    fn write<'a>(&'a self, path: &'a str, offset: u64, data: &'a [u8]) -> BoxFuture<'a, Result<()>> {
        if self.refuses.load(Ordering::SeqCst) {
            return Box::pin(async { Err(Error::Denied("the server takes nothing now".into())) });
        }
        if let Some(gone) = self.gone() {
            return gone;
        }
        Box::pin(async move {
            while self.waits.load(Ordering::SeqCst) {
                self.writing.store(true, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
            self.inner.write(path, offset, data).await
        })
    }
    fn finish<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<()>> {
        self.inner.finish(path)
    }
    fn finish_new<'a>(&'a self, path: &'a str, mode: Option<u32>) -> BoxFuture<'a, Result<()>> {
        self.inner.finish_new(path, mode)
    }
    fn discard_unfinished<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<()>> {
        self.inner.discard_unfinished(path)
    }
    fn mkdir<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<()>> {
        self.inner.mkdir(path)
    }
    fn rename<'a>(&'a self, from: &'a str, to: &'a str) -> BoxFuture<'a, Result<()>> {
        self.inner.rename(from, to)
    }
    fn rename_new<'a>(&'a self, from: &'a str, to: &'a str) -> BoxFuture<'a, Result<()>> {
        self.inner.rename_new(from, to)
    }
    fn remove<'a>(&'a self, path: &'a str, is_folder: bool) -> BoxFuture<'a, Result<()>> {
        self.inner.remove(path, is_folder)
    }
    fn chmod<'a>(&'a self, path: &'a str, mode: u32) -> BoxFuture<'a, Result<()>> {
        self.inner.chmod(path, mode)
    }
    fn set_modified<'a>(&'a self, path: &'a str, seconds: i64) -> BoxFuture<'a, Result<()>> {
        self.inner.set_modified(path, seconds)
    }
    fn capabilities(&self) -> Capabilities {
        self.inner.capabilities()
    }
    fn version<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<VersionToken>> {
        if let Some(gone) = self.gone() {
            return gone;
        }
        self.inner.version(path)
    }
}

/// Its files take their time for as long as this is there. It goes with a test that fails too, so that no save is
/// left waiting for good.
struct Hold(Arc<Far>);
impl Drop for Hold {
    fn drop(&mut self) {
        self.0.waits.store(false, Ordering::SeqCst);
    }
}

/// What an organisation set, by key: 0 is off.
struct Rules(&'static [(&'static str, u32)]);
impl shellglow_policy::Source for Rules {
    fn read(
        &self,
        layer: shellglow_policy::Layer,
    ) -> std::collections::BTreeMap<String, shellglow_policy::RawValue> {
        if layer != shellglow_policy::Layer::MachineManaged {
            return Default::default();
        }
        self.0.iter().map(|(key, on)| ((*key).to_string(), shellglow_policy::RawValue::Dword(*on))).collect()
    }
}
fn ruled(rules: &'static [(&'static str, u32)]) -> World {
    world_with(shellglow_policy::Policy::load(&Rules(rules)))
}

/// Waits for `done`, taking in what the documents' background work finished meanwhile: there are no timers
/// to do it here.
fn until(w: &World, what: &str, done: impl Fn() -> bool) {
    let from = Instant::now();
    loop {
        w.ui.documents_take_in();
        if done() {
            return;
        }
        assert!(from.elapsed() < Duration::from_secs(30), "never: {what}");
        std::thread::sleep(Duration::from_millis(4));
    }
}

/// Gives background work that should come to nothing the time to come to something.
fn a_while(w: &World) {
    for _ in 0..40 {
        w.ui.documents_take_in();
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn ids(w: &World) -> Vec<String> {
    w.ui.documents_open().iter().map(|d| d.id().to_string()).collect()
}

/// The document that wasn't open `before`, once it shows what it was opened for.
fn fresh(w: &World, before: &[String]) -> Rc<Doc> {
    let new: Vec<Rc<Doc>> =
        w.ui.documents_open().into_iter().filter(|d| !before.contains(&d.id().to_string())).collect();
    assert_eq!(new.len(), 1, "one document opens");
    let doc = new.into_iter().next().unwrap();
    settled(w, &doc);
    doc
}

/// Waits until a document shows what it was opened for: its file is read, or its two files are compared.
fn settled(w: &World, doc: &Rc<Doc>) {
    until(w, "the document shows its file", || match doc.view() {
        View::Text => doc.with_editor(&w.ui, |e| !e.busy()).unwrap_or(false),
        View::Compare => {
            !doc.is_reading()
                && (!doc.said().is_empty() || doc.with_diff(&w.ui, |d| !d.busy()).unwrap_or(false))
        }
        View::Bytes => doc.with_hex(&w.ui, |h| !h.view().busy).unwrap_or(false),
    });
}

fn open(w: &World, file: FileRef, how: Open) -> Rc<Doc> {
    let before = ids(w);
    w.ui.open_document(file, how);
    fresh(w, &before)
}

fn text(w: &World, doc: &Doc) -> String {
    doc.with_editor(&w.ui, |e| e.document().text().to_string()).expect("a window has the editor")
}

/// Types at the cursor, which is at the start of a file just opened.
fn type_in(w: &World, doc: &Doc, typed: &str) {
    doc.with_editor(&w.ui, |e| e.type_text(typed)).expect("a window has the editor");
    w.ui.documents_take_in();
}

/// Replaces every `one` with `two`, and comes back once that has been worked out and nothing has taken in what it
/// did. The editor is out of every window meanwhile, as behind the lock: a window takes in whatever has finished
/// each time its editor is used.
fn replace_all_unseen(w: &World, doc: &Doc) {
    let ui = &w.ui;
    doc.locked(ui, true);
    doc.with_editor_kept(ui, |e| {
        e.set_find_text("one");
        e.set_replacement("two");
        e.replace_all();
    })
    .expect("the editor is kept");
    let from = Instant::now();
    while doc.with_editor_kept(ui, |e| e.replace_all_ready()) != Some(true) {
        assert!(from.elapsed() < Duration::from_secs(30), "never: it is worked out");
        std::thread::sleep(Duration::from_millis(4));
    }
    doc.locked(ui, false);
    // The text itself is asked: the mark on the tab would follow it only once the window had passed that on.
    assert!(matches!(doc.closing(ui), Closing::Free), "something took in what it did");
}

/// What the editor says above the text, and what it offers to do about it.
fn banner(w: &World, doc: &Doc) -> Option<(&'static str, Vec<&'static str>)> {
    doc.with_editor(&w.ui, |e| e.banner().map(|b| (b.code, b.actions.clone()))).flatten()
}

/// A file of this computer open in a tab, with something typed and not saved.
fn changed(w: &World, dir: &Folder, name: &str) -> (Rc<Doc>, PathBuf) {
    let path = dir.file(name, b"one\n");
    let doc = open(w, FileRef::here(&path), Open::Edit);
    type_in(w, &doc, "x");
    until(w, "the change is known", || doc.dirty());
    (doc, path)
}

fn tab_titles(w: &World) -> Vec<String> {
    w.ui.state.borrow().tabs.iter().map(|t| t.title.clone()).collect()
}

fn toasts(w: &World) -> Vec<String> {
    w.ui.state.borrow().toasts.iter().map(|t| t.1.clone()).collect()
}

fn menu(w: &World) -> Vec<String> {
    w.ui.api().get_menu().iter().map(|r| r.title.to_string()).collect()
}

/// The question on screen, by its title.
fn asked(w: &World) -> Option<String> {
    let a = w.ui.api();
    a.get_prompt_open().then(|| a.get_prompt_title().to_string())
}

/// The same, in that window.
fn asked_in(w: &World, win: u32) -> Option<String> {
    w.ui.within(win, || asked(w))
}

/// A window of its own with a connected terminal and a file with a change in it, each in a tab.
fn window_with_a_change(w: &World, dir: &Folder, name: &str) -> (u32, Arc<Live>, Rc<Doc>, PathBuf) {
    let one = connected(w, "one");
    let win = own_window(&w.ui, &one);
    let (doc, path) = changed(w, dir, name);
    put_in(&w.ui, doc.id(), win, false);
    assert_eq!(w.ui.pane_win(doc.id()), Some(win));
    (win, one, doc, path)
}

/// A window of its own with a connected terminal and a file nobody has changed, each in a tab.
fn window_with_a_file(w: &World, dir: &Folder, name: &str) -> (u32, Arc<Live>, Rc<Doc>, PathBuf) {
    let one = connected(w, "one");
    let win = own_window(&w.ui, &one);
    let path = dir.file(name, b"one\n");
    let doc = open(w, FileRef::here(&path), Open::Edit);
    put_in(&w.ui, doc.id(), win, false);
    assert_eq!(w.ui.pane_win(doc.id()), Some(win));
    (win, one, doc, path)
}

/// The right side of the Files page shows these files of a folder as `files` has them, the first `chosen`
/// of them chosen.
fn side(w: &World, folder: &str, files: Arc<dyn FileSystem>, names: &[&str], chosen: usize) {
    let mut state = w.ui.state.borrow_mut();
    let side = state.sides.entry(1).or_default();
    side.host = None;
    side.fs = Some(files);
    side.path = folder.into();
    side.busy = false;
    side.files = names
        .iter()
        .map(|n| Entry {
            name: (*n).into(),
            kind: EntryKind::File,
            size: 1,
            modified: None,
            mode: None,
            owner: None,
        })
        .collect();
    side.chosen = (0..chosen).collect();
}

// ---- opening, changing, saving ----

#[test]
fn a_file_opens_in_a_tab_is_changed_and_saved_where_it_is() {
    let w = world();
    let dir = Folder::new();
    let path = dir.file("notes.txt", b"one\n");
    let doc = open(&w, FileRef::here(&path), Open::Edit);
    assert_eq!(w.ui.api().get_page(), "terminal", "documents are tabs among the terminals");
    assert_eq!(doc.view(), View::Text);
    assert_eq!(text(&w, &doc), "one\n");
    assert_eq!(tab_titles(&w).last().unwrap(), "notes.txt");
    type_in(&w, &doc, "x");
    until(&w, "the change is known", || doc.dirty());
    assert_eq!(tab_titles(&w).last().unwrap(), "● notes.txt", "the tab says something isn't saved");
    assert_eq!(std::fs::read(&path).unwrap(), b"one\n", "nothing is written before it is saved");
    doc.act(&w.ui, "save");
    until(&w, "it is saved", || !doc.dirty());
    assert_eq!(std::fs::read(&path).unwrap(), b"xone\n");
    assert_eq!(tab_titles(&w).last().unwrap(), "notes.txt");
}

#[test]
fn a_file_is_open_once_however_often_it_is_opened() {
    let w = world();
    let dir = Folder::new();
    let path = dir.file("a.txt", b"a\n");
    let doc = open(&w, FileRef::here(&path), Open::Edit);
    let tabs = tab_titles(&w).len();
    w.ui.go("hosts");
    w.ui.open_document(FileRef::here(&path), Open::Edit);
    assert_eq!(ids(&w), [doc.id().to_string()], "the tab it is in is shown instead");
    assert_eq!(tab_titles(&w).len(), tabs);
    // The same file, written the way the other half of the system writes it.
    let other = PathBuf::from(path.to_string_lossy().replace('\\', "/"));
    w.ui.open_document(FileRef::here(&other), Open::Edit);
    assert_eq!(ids(&w).len(), 1);
    // Its bytes are another way to look at it, in a tab of their own, and that one is open once too.
    let bytes = open(&w, FileRef::here(&path), Open::Bytes);
    assert_eq!(bytes.view(), View::Bytes);
    w.ui.open_document(FileRef::here(&path), Open::Bytes);
    assert_eq!(ids(&w).len(), 2);
    // Only to read is a tab of its own too: asked for while the file is open to be changed, it isn't the
    // tab that could change it.
    let read = open(&w, FileRef::here(&path), Open::Read);
    assert_ne!(read.id(), doc.id());
    type_in(&w, &read, "x");
    assert_eq!(text(&w, &read), "a\n", "nothing is typed into it");
    w.ui.open_document(FileRef::here(&path), Open::Read);
    w.ui.open_document(FileRef::here(&path), Open::Edit);
    assert_eq!(ids(&w).len(), 3);
}

/// A save under another name that failed can be tried again for as long as the editor says so. Until then
/// the file it goes to is this document's to change, and nobody else's.
#[test]
fn a_file_a_document_is_being_saved_to_isn_t_opened_to_be_changed_in_another_tab() {
    let w = world();
    let dir = Folder::new();
    let (doc, _a) = changed(&w, &dir, "a.txt");
    // A place nothing can be written to as a file.
    let to = dir.0.join("taken");
    std::fs::create_dir_all(&to).unwrap();
    doc.save_here(&w.ui, &to);
    until(&w, "the failure is said", || banner(&w, &doc).is_some());
    assert!(banner(&w, &doc).unwrap().1.contains(&"retry"), "{:?}", banner(&w, &doc));
    let before = ids(&w);
    w.ui.open_document(FileRef::here(&to), Open::Edit);
    assert_eq!(ids(&w), before, "the tab that is saving there is shown");
    // Nor is it saved to from a third tab.
    let (other, _b) = changed(&w, &dir, "b.txt");
    other.save_here(&w.ui, &to);
    assert!(toasts(&w).iter().any(|t| t.contains("taken is open in another tab")), "{:?}", toasts(&w));
    // Put away, it is a place like any other again.
    doc.with_editor(&w.ui, |e| e.answer_banner("dismiss"));
    let before = ids(&w);
    w.ui.open_document(FileRef::here(&to), Open::Edit);
    assert_eq!(ids(&w).len(), before.len() + 1);
}

/// A name the system has and text can't write (`a\xFF.txt`) is not the file whose name looks the same once
/// it is shown (`a�.txt`): each is read and written as itself.
#[cfg(unix)]
#[test]
fn a_file_whose_name_isn_t_valid_text_is_read_and_saved_as_itself() {
    use std::os::unix::ffi::OsStrExt;
    let w = world();
    let dir = Folder::new();
    let odd = dir.0.join(std::ffi::OsStr::from_bytes(b"a\xFF.txt"));
    // Not every system keeps such a name.
    if std::fs::write(&odd, b"odd\n").is_err() {
        return;
    }
    let like = dir.file("a\u{FFFD}.txt", b"like\n");
    let doc = open(&w, FileRef::here(&odd), Open::Edit);
    assert_eq!(text(&w, &doc), "odd\n");
    let other = open(&w, FileRef::here(&like), Open::Edit);
    assert_eq!(text(&w, &other), "like\n", "a tab of its own, with its own file");
    type_in(&w, &doc, "x");
    until(&w, "the change is known", || doc.dirty());
    doc.act(&w.ui, "save");
    until(&w, "it is saved", || !doc.dirty());
    assert_eq!(std::fs::read(&odd).unwrap(), b"xodd\n");
    assert_eq!(std::fs::read(&like).unwrap(), b"like\n");
    // A workspace writes places down as text: it keeps none that would lead to another file.
    assert!(doc.save(&w.ui).is_none() && other.save(&w.ui).is_some());
    // Nor is anything saved under such a name, which the editor would have to name in text.
    other.save_here(&w.ui, &odd);
    a_while(&w);
    assert_eq!(std::fs::read(&odd).unwrap(), b"xodd\n");
}

#[test]
fn what_is_saved_is_byte_for_byte_what_was_read_with_the_change() {
    let w = world();
    let dir = Folder::new();
    let wide = |s: &str| -> Vec<u8> {
        let mut bytes = vec![0xFF, 0xFE];
        bytes.extend(s.encode_utf16().flat_map(u16::to_le_bytes));
        bytes
    };
    let cases: Vec<(&str, Vec<u8>, Vec<u8>)> = vec![
        ("unix.txt", b"one\ntwo\n".to_vec(), b"xone\ntwo\n".to_vec()),
        ("windows.txt", b"one\r\ntwo\r\n".to_vec(), b"xone\r\ntwo\r\n".to_vec()),
        ("no-last-line-end.txt", b"one\ntwo".to_vec(), b"xone\ntwo".to_vec()),
        ("marked.txt", b"\xEF\xBB\xBFone\n".to_vec(), b"\xEF\xBB\xBFxone\n".to_vec()),
        ("wide.txt", wide("one\r\ntwo"), wide("xone\r\ntwo")),
        ("accents.txt", "ação é\n".as_bytes().to_vec(), "xação é\n".as_bytes().to_vec()),
        ("spaces.txt", b"\tone  \n\n\n".to_vec(), b"x\tone  \n\n\n".to_vec()),
        ("mixed.txt", b"one\r\ntwo\nthree\r\n".to_vec(), b"xone\r\ntwo\nthree\r\n".to_vec()),
    ];
    for (name, was, wanted) in cases {
        let path = dir.file(name, &was);
        let doc = open(&w, FileRef::here(&path), Open::Edit);
        type_in(&w, &doc, "x");
        until(&w, "the change is known", || doc.dirty());
        doc.act(&w.ui, "save");
        until(&w, "it is saved", || !doc.dirty());
        assert_eq!(std::fs::read(&path).unwrap(), wanted, "{name}");
        // Read again from the disk, it is what the document holds: nothing was lost on the way back either.
        // With the file as it first was in between, so each reading is one that happened.
        let held = text(&w, &doc);
        std::fs::write(&path, &was).unwrap();
        doc.act(&w.ui, "reload");
        until(&w, "what is there now is read", || text(&w, &doc) != held);
        assert_eq!(std::fs::read(&path).unwrap(), was, "{name}: reading writes nothing");
        std::fs::write(&path, &wanted).unwrap();
        doc.act(&w.ui, "reload");
        until(&w, "it is read again", || text(&w, &doc) == held);
        assert_eq!(std::fs::read(&path).unwrap(), wanted, "{name}: reading writes nothing");
    }
}

#[test]
fn saving_under_another_name_makes_that_file_the_document_s() {
    let w = world();
    let dir = Folder::new();
    let (doc, a) = changed(&w, &dir, "a.txt");
    let b = dir.0.join("b.txt");
    doc.save_here(&w.ui, &b);
    until(&w, "it is saved", || !doc.dirty());
    assert_eq!(std::fs::read(&a).unwrap(), b"one\n", "the file it came from is as it was");
    assert_eq!(std::fs::read(&b).unwrap(), b"xone\n");
    assert_eq!(doc.file().unwrap().name(), "b.txt");
    assert_eq!(tab_titles(&w).last().unwrap(), "b.txt");
    // A file that is open in another tab is never written from this one.
    let c = dir.file("c.txt", b"theirs\n");
    let other = open(&w, FileRef::here(&c), Open::Edit);
    type_in(&w, &doc, "y");
    until(&w, "the change is known", || doc.dirty());
    doc.save_here(&w.ui, &c);
    a_while(&w);
    assert!(toasts(&w).iter().any(|t| t.contains("c.txt is open in another tab")), "{:?}", toasts(&w));
    assert_eq!(std::fs::read(&c).unwrap(), b"theirs\n");
    assert_eq!(doc.file().unwrap().name(), "b.txt");
    assert!(doc.dirty() && !other.dirty());
}

#[test]
fn a_place_given_while_the_document_is_still_read_is_said_to_be_too_soon() {
    let w = world();
    let dir = Folder::new();
    dir.file("a.txt", b"one\n");
    // Its server takes its time, for as long as is said here: how fast this computer is decides nothing.
    let far = Far::new(&w, "web1");
    far.waits.store(true, Ordering::SeqCst);
    let before = ids(&w);
    w.ui.open_document(far.file(&dir, "a.txt"), Open::Edit);
    let doc = w.ui.documents_open().into_iter().find(|d| !before.contains(&d.id().to_string())).unwrap();
    a_while(&w);
    assert_eq!(doc.with_editor(&w.ui, |e| e.busy()), Some(true), "it is still being read");
    let copy = dir.0.join("copy.txt");
    doc.save_here(&w.ui, &copy);
    assert!(
        toasts(&w).iter().any(|t| t == "a.txt · web1 is still being read or saved. Try again in a moment."),
        "{:?}",
        toasts(&w)
    );
    far.waits.store(false, Ordering::SeqCst);
    settled(&w, &doc);
    a_while(&w);
    assert!(!copy.exists(), "nothing was written");
    assert_eq!(doc.file().unwrap().name(), "a.txt");
    // Once it is read, the same place is taken.
    type_in(&w, &doc, "x");
    until(&w, "the change is known", || doc.dirty());
    doc.save_here(&w.ui, &copy);
    until(&w, "it is saved", || !doc.dirty());
    assert_eq!(std::fs::read(&copy).unwrap(), b"xone\n");
}

#[test]
fn a_new_document_has_no_file_until_it_is_given_one() {
    let w = world();
    let dir = Folder::new();
    let before = ids(&w);
    w.ui.new_document();
    let doc = fresh(&w, &before);
    let id = doc.id().to_string();
    assert_eq!(doc.title(&w.ui), "Untitled");
    assert!(doc.file().is_none());
    type_in(&w, &doc, "hello");
    until(&w, "the change is known", || doc.dirty());
    // Closing it asks, and saving asks where: the answer here is the one a person would give in the system's
    // own window.
    w.ui.close_tab(&id);
    assert_eq!(asked(&w).as_deref(), Some("Save the changes to Untitled?"));
    w.ui.prompt_done(true);
    a_while(&w);
    assert!(w.ui.document(&id).is_some(), "not closed before it has a place");
    let path = dir.0.join("new.txt");
    doc.save_here(&w.ui, &path);
    until(&w, "it is saved and closed", || w.ui.document(&id).is_none());
    assert_eq!(std::fs::read(&path).unwrap(), b"hello");
}

#[test]
fn a_file_opened_only_to_read_can_t_be_changed() {
    let w = world();
    let dir = Folder::new();
    let path = dir.file("log.txt", b"one\n");
    let doc = open(&w, FileRef::here(&path), Open::Read);
    type_in(&w, &doc, "x");
    assert_eq!(text(&w, &doc), "one\n");
    assert!(!doc.dirty());
    assert!(matches!(doc.closing(&w.ui), Closing::Free));
}

// ---- files of servers ----

#[test]
fn a_server_s_file_is_read_and_saved_through_its_files() {
    let w = world();
    let dir = Folder::new();
    let path = dir.file("app.conf", b"port = 1\n");
    let far = Far::new(&w, "web1");
    let doc = open(&w, far.file(&dir, "app.conf"), Open::Edit);
    assert_eq!(text(&w, &doc), "port = 1\n");
    assert_eq!(doc.title(&w.ui), "app.conf · web1", "whose file it is, is in its name");
    for wanted in [&b"xport = 1\n"[..], b"xxport = 1\n"] {
        type_in(&w, &doc, "x");
        until(&w, "the change is known", || doc.dirty());
        doc.act(&w.ui, "save");
        until(&w, "it is saved", || !doc.dirty());
        assert_eq!(std::fs::read(&path).unwrap(), wanted);
        assert_eq!(banner(&w, &doc), None, "its own save is never a change made elsewhere");
    }
}

#[test]
fn files_of_one_name_on_two_servers_are_told_apart() {
    let w = world();
    let dir = Folder::new();
    dir.file("a/app.conf", b"alpha\n");
    dir.file("b/app.conf", b"beta\n");
    let (one, two) = (Far::new(&w, "alpha"), Far::new(&w, "beta"));
    let a = open(&w, one.file(&dir, "a/app.conf"), Open::Edit);
    let b = open(&w, two.file(&dir, "b/app.conf"), Open::Edit);
    assert_eq!((a.title(&w.ui), b.title(&w.ui)), ("app.conf · alpha".into(), "app.conf · beta".into()));
    assert_ne!(a.file().unwrap().key(), b.file().unwrap().key());
    assert_eq!((text(&w, &a), text(&w, &b)), ("alpha\n".into(), "beta\n".into()));
    // A tab can be too narrow for the whole of its name: the document says whose it is as well.
    let named = |doc: &Doc| doc.with_editor(&w.ui, |e| e.view().name).unwrap();
    assert_eq!((named(&a), named(&b)), ("app.conf · alpha".into(), "app.conf · beta".into()));
    // One path on two servers is two files.
    let same = one.file(&dir, "a/app.conf");
    let elsewhere = FileRef::there(None, two, "beta", &same.path);
    assert_ne!(same.key(), elsewhere.key());
    assert_eq!(ids(&w).len(), 2);
    w.ui.open_document(same, Open::Edit);
    assert_eq!(ids(&w).len(), 2, "open already");
}

#[test]
fn a_file_changed_on_the_server_meanwhile_is_never_written_over_unasked() {
    let w = world();
    let dir = Folder::new();
    let path = dir.file("app.conf", b"one\n");
    let far = Far::new(&w, "web1");
    let doc = open(&w, far.file(&dir, "app.conf"), Open::Edit);
    type_in(&w, &doc, "x");
    until(&w, "the change is known", || doc.dirty());
    let theirs = b"what someone else wrote there meanwhile\n";
    std::fs::write(&path, theirs).unwrap();
    doc.act(&w.ui, "save");
    until(&w, "the conflict is said", || banner(&w, &doc).is_some_and(|b| b.0 == "conflict"));
    assert_eq!(std::fs::read(&path).unwrap(), theirs, "nothing was written");
    assert!(doc.dirty(), "and nothing is called saved");
    let offered = banner(&w, &doc).unwrap().1;
    for answer in ["overwrite", "reload", "compare"] {
        assert!(offered.contains(&answer), "{answer} is offered: {offered:?}");
    }
    // Comparing shows what is there beside what is here, in a tab, and changes neither.
    let before = ids(&w);
    doc.with_editor(&w.ui, |e| e.answer_banner("compare"));
    until(&w, "the comparison opens", || ids(&w).len() == before.len() + 1);
    let both = fresh(&w, &before);
    assert_eq!(both.view(), View::Compare);
    assert_eq!(both.said(), "");
    let shown = both.with_diff(&w.ui, |d| d.view()).unwrap();
    assert_eq!(shown.old_title, "app.conf · web1 as saved");
    assert_eq!(shown.new_title, "app.conf · web1 with your changes");
    assert!(!shown.identical && shown.hunks > 0);
    assert_eq!(std::fs::read(&path).unwrap(), theirs);
    assert!(banner(&w, &doc).is_some_and(|b| b.0 == "conflict"), "what can be done about it is still there");
    // Writing over it is something the person says.
    doc.with_editor(&w.ui, |e| e.answer_banner("overwrite"));
    until(&w, "it is saved", || !doc.dirty());
    assert_eq!(std::fs::read(&path).unwrap(), b"xone\n");
}

#[test]
fn reading_a_changed_file_again_takes_what_is_there() {
    let w = world();
    let dir = Folder::new();
    let path = dir.file("app.conf", b"one\n");
    let far = Far::new(&w, "web1");
    let doc = open(&w, far.file(&dir, "app.conf"), Open::Edit);
    std::fs::write(&path, b"changed on the server\n").unwrap();
    // Coming back to the tab looks.
    doc.focus(&w.ui, true);
    until(&w, "the change is said", || banner(&w, &doc).is_some());
    assert_eq!(text(&w, &doc), "one\n", "nothing is replaced unasked");
    doc.with_editor(&w.ui, |e| e.answer_banner("reload"));
    until(&w, "it is read again", || text(&w, &doc) == "changed on the server\n");
    assert!(!doc.dirty());
}

#[test]
fn a_save_the_server_refuses_keeps_the_changes_and_says_so() {
    let w = world();
    let dir = Folder::new();
    let path = dir.file("app.conf", b"one\n");
    let far = Far::new(&w, "web1");
    let doc = open(&w, far.file(&dir, "app.conf"), Open::Edit);
    type_in(&w, &doc, "x");
    until(&w, "the change is known", || doc.dirty());
    far.refuses.store(true, Ordering::SeqCst);
    doc.act(&w.ui, "save");
    until(&w, "the failure is said", || banner(&w, &doc).is_some());
    assert!(doc.dirty(), "not called saved");
    assert_eq!(text(&w, &doc), "xone\n");
    assert_eq!(std::fs::read(&path).unwrap(), b"one\n");
    // Once the server takes it, trying again saves.
    far.refuses.store(false, Ordering::SeqCst);
    doc.with_editor(&w.ui, |e| e.answer_banner("retry"));
    until(&w, "it is saved", || !doc.dirty());
    assert_eq!(std::fs::read(&path).unwrap(), b"xone\n");
}

fn provider(w: &World, far: &Arc<Far>, path: &str) -> FsProvider {
    FsProvider::new(w.ui.core.clone(), None, Some(far.clone()), &far.name, path, 1 << 20)
}

#[test]
fn a_save_goes_only_over_the_version_that_was_read() {
    let w = world();
    let dir = Folder::new();
    let path = dir.file("app.conf", b"one\n");
    let far = Far::new(&w, "web1");
    let p = provider(&w, &far, &dir.at("app.conf"));
    let read = p.load().unwrap();
    assert_eq!(read.bytes, b"one\n");
    let first = read.version.unwrap();
    let second = p.save(b"two\n", Some(&first)).unwrap().unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"two\n");
    assert!(matches!(p.check_external_changes(Some(&second)), Ok(ExternalChange::Unchanged)));
    // A save that finishes late, of a version that is no longer the one held, writes nothing and marks
    // nothing saved.
    let stale = shellglow_editor::provider::VersionToken("a version from before".into());
    assert!(matches!(p.save(b"late\n", Some(&stale)), Err(ProviderError::Conflict { .. })));
    assert_eq!(std::fs::read(&path).unwrap(), b"two\n");
    // Changed there by someone else: seen, and not written over.
    let theirs = b"what someone else wrote there meanwhile\n";
    std::fs::write(&path, theirs).unwrap();
    assert!(matches!(p.check_external_changes(Some(&second)), Ok(ExternalChange::Modified(_))));
    assert!(matches!(p.save(b"mine\n", Some(&second)), Err(ProviderError::Conflict { .. })));
    assert_eq!(std::fs::read(&path).unwrap(), theirs);
    // Only when no version is named, which is the person saying to write over it.
    let mine = p.save(b"mine\n", None).unwrap().unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"mine\n");
    // Asked about a version that is no longer the one held, the answer is that it changed: what the server
    // has is not what whoever asks is looking at. (A version of another length: two of one length written
    // within one tick of the clock can't be told apart by anyone.)
    assert!(matches!(p.check_external_changes(Some(&mine)), Ok(ExternalChange::Unchanged)));
    assert!(
        matches!(p.check_external_changes(Some(&second)), Ok(ExternalChange::Modified(Some(v))) if v == mine)
    );
    std::fs::remove_file(&path).unwrap();
    assert!(matches!(p.check_external_changes(None), Ok(ExternalChange::Deleted)));
}

#[test]
fn a_save_goes_on_through_the_connection_made_after_the_first_closed() {
    let w = world();
    let dir = Folder::new();
    let path = dir.file("app.conf", b"one\n");
    let far = Far::new(&w, "web1");
    let p = provider(&w, &far, &dir.at("app.conf"));
    let first = p.load().unwrap().version.unwrap();
    far.closed.store(true, Ordering::SeqCst);
    // Looking for changes is nothing anyone asked for: it never connects again by itself, and says nothing.
    assert!(matches!(p.check_external_changes(Some(&first)), Ok(ExternalChange::Unchanged)));
    // Nothing leads back to a server that isn't a saved host: the save says so, and nothing is written.
    assert!(p.save(b"two\n", Some(&first)).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"one\n");
    // Reached again, the save goes through the new connection, still only over the version that was read.
    p.reached_again(Far::new(&w, "web1"));
    let second = p.save(b"two\n", Some(&first)).unwrap().unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"two\n");
    std::fs::write(&path, b"what someone else wrote there meanwhile\n").unwrap();
    assert!(matches!(p.save(b"three\n", Some(&second)), Err(ProviderError::Conflict { .. })));
    p.save(b"three\n", None).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"three\n");
    // A server that answers as another one now holds a file nobody read: nothing is written over it until
    // the person says so, or reads it.
    let held = p.load().unwrap().version.unwrap();
    p.reached_again(Far::new(&w, "another server"));
    assert!(matches!(p.save(b"four\n", Some(&held)), Err(ProviderError::Conflict { .. })));
    assert_eq!(std::fs::read(&path).unwrap(), b"three\n");
    p.save(b"four\n", None).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"four\n");
    let read = p.load().unwrap();
    assert_eq!(read.bytes, b"four\n");
    p.save(b"five\n", read.version.as_ref()).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"five\n");
}

#[test]
fn a_server_s_file_saved_under_another_name_never_replaces_one() {
    let w = world();
    let dir = Folder::new();
    let path = dir.file("app.conf", b"one\n");
    let taken = dir.file("taken.conf", b"theirs\n");
    let far = Far::new(&w, "web1");
    let p = provider(&w, &far, &dir.at("app.conf"));
    p.load().unwrap();
    assert!(matches!(p.save_as(&dir.at("taken.conf"), b"mine\n"), Err(ProviderError::Conflict { .. })));
    assert_eq!(std::fs::read(&taken).unwrap(), b"theirs\n");
    let copy = p.save_as(&dir.at("new.conf"), b"mine\n").unwrap();
    assert_eq!(std::fs::read(dir.0.join("new.conf")).unwrap(), b"mine\n");
    assert_eq!(copy.provider.load().unwrap().bytes, b"mine\n");
    assert_eq!(std::fs::read(&path).unwrap(), b"one\n", "the file it came from is as it was");
}

#[test]
fn a_server_s_file_says_what_it_is_and_gives_its_parts() {
    let w = world();
    let dir = Folder::new();
    dir.file("app.conf", b"one two three\n");
    let far = Far::new(&w, "web1");
    let p = provider(&w, &far, &dir.at("app.conf"));
    let about = p.metadata().unwrap();
    assert_eq!(about.name, "app.conf · web1", "its name says whose it is");
    assert_eq!(about.location, format!("web1:{}", dir.at("app.conf")));
    assert_eq!(about.size, Some(14));
    assert!(!about.read_only);
    assert!(
        about.sensitivity == Sensitivity::Sensitive,
        "a server's file is never kept on this computer's disk"
    );
    assert_eq!(p.read_range(4, 3).unwrap(), b"two");
    assert_eq!(p.read_range(8, 100).unwrap(), b"three\n");
    // One that isn't there is said to be missing, in the editor's own words.
    let gone = provider(&w, &far, &dir.at("gone.conf"));
    assert!(matches!(gone.load(), Err(ProviderError::NotFound)));
    // One larger than documents may be is refused before it is read.
    let small = FsProvider::new(w.ui.core.clone(), None, Some(far.clone()), "web1", &dir.at("app.conf"), 4);
    assert!(matches!(small.load(), Err(ProviderError::TooLarge { .. })));
}

/// The record of transfers, kept where a test can read it.
#[derive(Default)]
struct Book(std::sync::Mutex<Vec<shellglow_core::transfer::queue::AuditRecord>>);
impl shellglow_core::transfer::queue::TransferAudit for Book {
    fn record(&self, record: shellglow_core::transfer::queue::AuditRecord) {
        self.0.lock().unwrap().push(record);
    }
}
impl Book {
    /// What was written down about a file: how many bytes, and whether it went well, one for each time.
    fn of(&self, name: &str) -> Vec<(u64, bool)> {
        let all = self.0.lock().unwrap();
        all.iter().filter(|r| r.from.ends_with(name)).map(|r| (r.bytes, r.error.is_none())).collect()
    }
}

#[test]
fn reading_a_server_s_file_is_written_down_once_for_each_time_it_is_read() {
    let w = world();
    let book = Arc::new(Book::default());
    w.ui.core.transfers.audit_to(book.clone());
    let dir = Folder::new();
    dir.file("app.conf", b"one two three\n");
    let far = Far::new(&w, "web1");
    // Text is looked at before it is read (is it text at all?): one download, of the whole file.
    let look = shellglow_editor::encoding::SNIFF_LEN;
    let text = provider(&w, &far, &dir.at("app.conf"));
    text.read_range(0, look).unwrap();
    assert_eq!(book.of("app.conf"), [], "not yet: the file itself follows");
    text.load().unwrap();
    assert_eq!(book.of("app.conf"), [(14, true)]);
    // Read again, it is one more.
    text.read_range(0, look).unwrap();
    text.load().unwrap();
    assert_eq!(book.of("app.conf"), [(14, true), (14, true)]);
    drop(text);
    assert_eq!(book.of("app.conf").len(), 2, "nothing is left to write down");
    // A file that turned out not to be text, and was looked at no further: what was read of it.
    dir.file("a.bin", b"0123456789");
    let looked = provider(&w, &far, &dir.at("a.bin"));
    looked.read_range(0, look).unwrap();
    assert_eq!(book.of("a.bin"), []);
    drop(looked);
    assert_eq!(book.of("a.bin"), [(10, true)]);
    // Its bytes shown after all: the look and the first of them are one reading, written down once.
    dir.file("b.bin", b"0123456789");
    let shown = provider(&w, &far, &dir.at("b.bin"));
    shown.read_range(0, look).unwrap();
    shown.read_range(0, 6).unwrap();
    assert_eq!(book.of("b.bin"), [(16, true)]);
    shown.read_range(6, 4).unwrap();
    drop(shown);
    assert_eq!(book.of("b.bin").len(), 1);
    // Any other part is shown to someone, and is written down as it is read.
    let part = provider(&w, &far, &dir.at("b.bin"));
    part.read_range(0, 6).unwrap();
    assert_eq!(book.of("b.bin"), [(16, true), (6, true)]);
    // Opened for its bytes, the first part read is written down at once.
    dir.file("c.bin", b"0123456789");
    let bytes = provider(&w, &far, &dir.at("c.bin")).for_bytes();
    bytes.read_range(0, 4).unwrap();
    assert_eq!(book.of("c.bin"), [(4, true)]);
    bytes.read_range(4, 4).unwrap();
    assert_eq!(book.of("c.bin"), [(4, true)]);
    // One that is too large for a document is said to be, and that is written down as a reading that failed.
    let small = FsProvider::new(w.ui.core.clone(), None, Some(far.clone()), "web1", &dir.at("c.bin"), 4);
    assert!(matches!(small.load(), Err(ProviderError::TooLarge { .. })));
    assert_eq!(book.of("c.bin"), [(4, true), (0, false)]);
}

// ---- what the organisation allows ----

#[test]
fn where_downloads_are_off_a_server_s_file_is_neither_opened_nor_compared() {
    let w = ruled(&[("transfer.allow_download", 0)]);
    let dir = Folder::new();
    let here = dir.file("here.txt", b"one\n");
    dir.file("app.conf", b"one\n");
    let far = Far::new(&w, "web1");
    for how in [Open::Edit, Open::Read, Open::Bytes] {
        w.ui.open_document(far.file(&dir, "app.conf"), how);
        assert!(ids(&w).is_empty(), "nothing opens");
    }
    assert!(!toasts(&w).is_empty(), "and it is said why");
    w.ui.compare_files(FileRef::here(&here), far.file(&dir, "app.conf"));
    assert!(ids(&w).is_empty());
    // Asked of the files themselves it is refused all the same: the rule isn't only the window's.
    let p = provider(&w, &far, &dir.at("app.conf"));
    assert!(p.load().is_err() && p.read_range(0, 2).is_err());
    // This computer's own files are no download.
    let doc = open(&w, FileRef::here(&here), Open::Edit);
    assert_eq!(text(&w, &doc), "one\n");
}

/// Under these rules a server's file can be read, and nothing is ever written to that server.
fn nothing_is_saved_under(rules: &'static [(&'static str, u32)]) {
    let w = ruled(rules);
    let dir = Folder::new();
    let path = dir.file("app.conf", b"one\n");
    let far = Far::new(&w, "web1");
    let p = provider(&w, &far, &dir.at("app.conf"));
    let read = p.load().unwrap();
    assert!(p.metadata().unwrap().read_only);
    assert!(p.save(b"mine\n", read.version.as_ref()).is_err());
    assert!(p.save(b"mine\n", None).is_err(), "not even when told to write over what is there");
    assert!(p.save_as(&dir.at("new.conf"), b"mine\n").is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"one\n");
    assert!(!dir.0.join("new.conf").exists());
    // In a tab it can be read, and what is typed never reaches the server.
    let doc = open(&w, far.file(&dir, "app.conf"), Open::Edit);
    assert_eq!(text(&w, &doc), "one\n");
    type_in(&w, &doc, "x");
    doc.act(&w.ui, "save");
    a_while(&w);
    assert_eq!(std::fs::read(&path).unwrap(), b"one\n");
}

#[test]
fn where_a_server_s_files_may_not_be_changed_nothing_is_saved_to_them() {
    nothing_is_saved_under(&[("transfer.allow_remote_modify", 0)]);
}

#[test]
fn where_uploads_are_off_nothing_is_saved_to_a_server() {
    nothing_is_saved_under(&[("transfer.allow_upload", 0)]);
}

#[test]
fn a_locked_app_shows_nothing_of_a_document_and_loses_nothing_of_it() {
    let vault = std::env::temp_dir().join("shellglow-ui-vault").join(shellglow_core::model::new_id());
    let w = world_at(Default::default(), shellglow_core::secrets::VaultPlace::pretend(&vault));
    let ui = &w.ui;
    ui.core.create_vault(&shellglow_core::secret::Secret::new(MASTER)).unwrap();
    ui.pin_offered.set(true);
    let dir = Folder::new();
    let (doc, path) = changed(&w, &dir, "a.txt");
    let id = doc.id().to_string();
    dir.file("app.conf", b"one\n");
    let far = Far::new(&w, "web1");
    let p = provider(&w, &far, &dir.at("app.conf"));
    let read = p.load().unwrap();
    ui.core.lock();
    ui.cover(true);
    assert!(doc.with_editor(ui, |_| ()).is_none(), "no window has it: nothing of it is drawn or reached");
    assert!(!ui.closing_loses_nothing());
    // Nothing unsaved is closed behind the lock, and nobody is asked.
    ui.close_tab(&id);
    assert!(ui.document(&id).is_some());
    assert_eq!(asked(&w), None);
    // Nothing opens behind it either, and nothing of a server is read or written.
    let other = dir.file("b.txt", b"b\n");
    ui.open_document(FileRef::here(&other), Open::Edit);
    ui.new_document();
    ui.compare_files(FileRef::here(&path), FileRef::here(&other));
    assert_eq!(ids(&w), std::slice::from_ref(&id));
    assert!(p.load().is_err() && p.read_range(0, 1).is_err());
    assert!(p.save(b"mine\n", read.version.as_ref()).is_err() && p.metadata().is_err());
    assert_eq!(std::fs::read(dir.0.join("app.conf")).unwrap(), b"one\n");
    // A place to save it, chosen in the system's own window just as the app locked, saves nothing.
    let late = dir.0.join("late.txt");
    doc.save_here(ui, &late);
    a_while(&w);
    assert!(!late.exists());
    // Leaving is asked for twice here, and the first time says what would be lost.
    ui.api().set_lock_quit(true);
    ui.lock_quit();
    assert!(ui.quit_armed.get(), "the first time only warns");
    assert_eq!(
        ui.api().get_lock_problem(),
        "1 document has changes that aren't saved. Unlock to save them, or select Quit Shellglow again to lose them."
    );
    // Back in, everything is as it was left.
    ui.api().invoke_unlock(MASTER.into());
    assert!(!ui.is_locked());
    until(&w, "the document is back", || doc.with_editor(ui, |_| ()).is_some());
    assert_eq!(text(&w, &doc), "xone\n");
    assert!(doc.dirty());
    assert_eq!(doc.file().unwrap().name(), "a.txt", "and it is still that file's");
    assert_eq!(std::fs::read(&path).unwrap(), b"one\n");
    // Closing it asks, and saves where it always did.
    ui.close_tab(&id);
    assert_eq!(asked(&w).as_deref(), Some("Save the changes to a.txt?"));
    ui.prompt_done(true);
    until(&w, "it is saved and closed", || ui.document(&id).is_none());
    assert_eq!(std::fs::read(&path).unwrap(), b"xone\n");
    let _ = std::fs::remove_dir_all(&vault);
}

// ---- bytes ----

#[test]
fn a_file_s_bytes_are_shown_and_never_changed() {
    let w = world();
    let dir = Folder::new();
    let bytes: Vec<u8> = (0..=255u8).cycle().take(700).collect();
    let path = dir.file("blob.bin", &bytes);
    let doc = open(&w, FileRef::here(&path), Open::Bytes);
    assert_eq!(doc.view(), View::Bytes);
    let shown = doc.with_hex(&w.ui, |h| h.view()).unwrap();
    assert_eq!(shown.title, "blob.bin");
    assert_eq!(shown.note, "", "{}", shown.detail);
    assert!(!doc.takes_text() && !doc.dirty());
    assert!(matches!(doc.closing(&w.ui), Closing::Free));
    let can: Vec<&str> = doc.actions(&w.ui).iter().map(|a| a.id).collect();
    assert_eq!(can, ["outside"], "nothing that changes the file");
    // A file that isn't text, opened to edit, says so and offers its bytes instead of guessing at text.
    let other = dir.file("other.bin", &[0u8; 400]);
    let doc = open(&w, FileRef::here(&other), Open::Edit);
    assert_eq!(banner(&w, &doc).map(|b| b.0), Some("binary"));
    doc.with_editor(&w.ui, |e| e.answer_banner("hex"));
    until(&w, "its bytes are shown", || doc.view() == View::Bytes);
    settled(&w, &doc);
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert_eq!(std::fs::read(&other).unwrap(), [0u8; 400]);
    // Where something was typed before the bytes were asked for, they open beside it and it is kept.
    let third = dir.file("third.bin", &[0u8; 400]);
    let typed = open(&w, FileRef::here(&third), Open::Edit);
    assert_eq!(banner(&w, &typed).map(|b| b.0), Some("binary"));
    type_in(&w, &typed, "a note");
    until(&w, "the change is known", || typed.dirty());
    let before = ids(&w);
    typed.with_editor(&w.ui, |e| e.answer_banner("hex"));
    until(&w, "its bytes open in a tab of their own", || ids(&w).len() == before.len() + 1);
    assert_eq!(fresh(&w, &before).view(), View::Bytes);
    assert_eq!(typed.view(), View::Text);
    assert_eq!(text(&w, &typed), "a note");
    assert!(typed.dirty());
    assert_eq!(std::fs::read(&third).unwrap(), [0u8; 400]);
    // A server's file is read in parts, through its files.
    dir.file("far.bin", &bytes);
    let far = Far::new(&w, "web1");
    let doc = open(&w, far.file(&dir, "far.bin"), Open::Bytes);
    let shown = doc.with_hex(&w.ui, |h| h.view()).unwrap();
    assert_eq!((shown.title.as_str(), shown.note), ("far.bin · web1", ""));
}

// ---- side by side ----

#[test]
fn two_files_are_shown_side_by_side_and_neither_is_changed() {
    let w = world();
    let dir = Folder::new();
    let a = dir.file("a.txt", b"one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\n");
    let b = dir.file("b.txt", b"one\n2\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten\n");
    let before = ids(&w);
    w.ui.compare_files(FileRef::here(&a), FileRef::here(&b));
    let both = fresh(&w, &before);
    assert_eq!(both.view(), View::Compare);
    assert_eq!(both.title(&w.ui), "a.txt ↔ b.txt");
    assert_eq!(w.ui.api().get_page(), "terminal");
    let view = || both.with_diff(&w.ui, |d| d.view()).unwrap();
    assert_eq!((view().old_title, view().new_title), ("a.txt".to_string(), "b.txt".to_string()));
    assert!(!view().identical);
    assert_eq!(view().hunks, 2, "a line changed, and a line more at the end");
    // From one difference to the next, and back.
    both.act(&w.ui, "previous");
    both.act(&w.ui, "previous");
    let first = view().current;
    both.act(&w.ui, "next");
    assert_eq!(view().current, first + 1);
    both.act(&w.ui, "previous");
    assert_eq!(view().current, first);
    // Turned around, the other file is the older one.
    both.act(&w.ui, "swap");
    settled(&w, &both);
    assert_eq!(both.title(&w.ui), "b.txt ↔ a.txt");
    assert_eq!((view().old_title, view().new_title), ("b.txt".to_string(), "a.txt".to_string()));
    // Read again after a file changed: the same files, as they are now.
    std::fs::copy(&b, &a).unwrap();
    both.act(&w.ui, "refresh");
    settled(&w, &both);
    assert!(view().identical, "it says when there is no difference");
    assert_eq!(view().hunks, 0);
    assert!(!both.dirty() && matches!(both.closing(&w.ui), Closing::Free), "nothing to save, nothing to ask");
    // Closing it asks nothing.
    let id = both.id().to_string();
    w.ui.close_tab(&id);
    assert!(w.ui.document(&id).is_none() && asked(&w).is_none());
}

#[test]
fn a_file_of_this_computer_is_compared_with_a_server_s_and_two_servers_files_with_each_other() {
    let w = world();
    let dir = Folder::new();
    let here = dir.file("here.conf", b"one\ntwo\n");
    dir.file("a/app.conf", b"one\n2\n");
    dir.file("b/app.conf", b"one\n2\n");
    let (one, two) = (Far::new(&w, "alpha"), Far::new(&w, "beta"));
    let before = ids(&w);
    w.ui.compare_files(FileRef::here(&here), one.file(&dir, "a/app.conf"));
    let both = fresh(&w, &before);
    assert_eq!(both.title(&w.ui), "here.conf ↔ app.conf · alpha");
    assert_eq!(both.with_diff(&w.ui, |d| d.view().hunks), Some(1));
    let before = ids(&w);
    w.ui.compare_files(one.file(&dir, "a/app.conf"), two.file(&dir, "b/app.conf"));
    let both = fresh(&w, &before);
    assert_eq!(both.title(&w.ui), "app.conf · alpha ↔ app.conf · beta", "each side says whose it is");
    assert_eq!(both.with_diff(&w.ui, |d| d.view().identical), Some(true));
}

#[test]
fn what_can_t_be_compared_is_said_where_it_would_have_been_shown() {
    let w = world();
    let dir = Folder::new();
    let a = dir.file("a.txt", b"one\n");
    let blob = dir.file("blob.bin", &[0u8; 400]);
    // A file with itself: there is nothing to show.
    w.ui.compare_files(FileRef::here(&a), FileRef::here(&a));
    assert!(ids(&w).is_empty());
    assert!(toasts(&w).iter().any(|t| t == "Choose two different files to compare."), "{:?}", toasts(&w));
    let before = ids(&w);
    w.ui.compare_files(FileRef::here(&a), FileRef::here(&blob));
    let both = fresh(&w, &before);
    assert_eq!(both.said(), "blob.bin isn't text, so it can't be compared here.");
    let before = ids(&w);
    w.ui.compare_files(FileRef::here(&dir.0.join("gone.txt")), FileRef::here(&a));
    let both = fresh(&w, &before);
    assert!(both.said().starts_with("gone.txt couldn't be read."), "{}", both.said());
    // Once the file is there, reading both again shows them.
    dir.file("gone.txt", b"two\n");
    both.act(&w.ui, "refresh");
    settled(&w, &both);
    assert_eq!(both.said(), "");
    assert_eq!(both.with_diff(&w.ui, |d| d.view().hunks), Some(1));
}

#[test]
fn a_document_is_compared_with_what_is_saved_of_it() {
    let w = world();
    let dir = Folder::new();
    let (doc, path) = changed(&w, &dir, "a.txt");
    let before = ids(&w);
    doc.act(&w.ui, "compare");
    let both = fresh(&w, &before);
    let view = both.with_diff(&w.ui, |d| d.view()).unwrap();
    assert_eq!(
        (view.old_title.as_str(), view.new_title.as_str()),
        ("a.txt as saved", "a.txt with your changes")
    );
    assert_eq!(view.hunks, 1);
    assert_eq!(std::fs::read(&path).unwrap(), b"one\n");
    assert!(doc.dirty(), "looking saves nothing");
    // What was typed is in memory only, so a workspace has nothing to keep of this comparison.
    assert!(both.save(&w.ui).is_none());
}

// ---- where files are opened from ----

#[test]
fn the_files_page_opens_a_file_to_edit_to_read_and_as_bytes() {
    let w = world();
    let dir = Folder::new();
    dir.file("a.txt", b"one\n");
    dir.file("b.txt", b"two\n");
    let far = Far::new(&w, "web1");
    side(&w, &dir.at(""), far.clone(), &["a.txt", "b.txt"], 1);
    w.ui.file_menu(1);
    let offered = menu(&w);
    for word in ["Edit", "View as text", "View as bytes", "Open in another program", "Choose for comparing"] {
        assert!(offered.contains(&word.to_string()), "{word} is offered: {offered:?}");
    }
    assert!(!offered.iter().any(|t| t == "Compare with" || t == "Compare side by side"), "{offered:?}");
    let before = ids(&w);
    w.ui.side_action(1, "edit");
    let doc = fresh(&w, &before);
    assert_eq!((doc.view(), doc.title(&w.ui)), (View::Text, "a.txt · web1".to_string()));
    assert_eq!(text(&w, &doc), "one\n");
    // The other file, only to read, then its bytes.
    side(&w, &dir.at(""), far.clone(), &["b.txt", "a.txt"], 1);
    let before = ids(&w);
    w.ui.side_action(1, "show-text");
    let doc = fresh(&w, &before);
    type_in(&w, &doc, "x");
    assert_eq!(text(&w, &doc), "two\n", "only to read");
    let before = ids(&w);
    w.ui.side_action(1, "show-bytes");
    assert_eq!(fresh(&w, &before).view(), View::Bytes);
    // Several things at once have none of it: two files are compared instead.
    w.ui.state.borrow_mut().sides.entry(1).or_default().chosen = (0..2).collect();
    w.ui.file_menu(1);
    let offered = menu(&w);
    assert!(!offered.contains(&"View as bytes".to_string()), "{offered:?}");
    assert!(offered.contains(&"Compare side by side".to_string()), "{offered:?}");
}

#[test]
fn two_files_chosen_on_the_files_page_are_compared() {
    let w = world();
    let dir = Folder::new();
    dir.file("a.txt", b"one\n");
    dir.file("b.txt", b"two\n");
    side(&w, &dir.at(""), w.ui.core.local_files(), &["a.txt", "b.txt"], 2);
    let before = ids(&w);
    w.ui.side_action(1, "compare-two");
    let both = fresh(&w, &before);
    assert_eq!((both.view(), both.title(&w.ui)), (View::Compare, "a.txt ↔ b.txt".to_string()));
    assert_eq!(both.with_diff(&w.ui, |d| d.view().hunks), Some(1));
}

#[test]
fn a_file_chosen_in_one_place_is_compared_with_one_chosen_in_another() {
    let w = world();
    let dir = Folder::new();
    dir.file("a.txt", b"one\n");
    dir.file("far/b.txt", b"two\n");
    // First a file of this computer…
    side(&w, &dir.at(""), w.ui.core.local_files(), &["a.txt"], 1);
    w.ui.side_action(1, "compare-choose");
    assert_eq!(w.ui.compare_kept().map(|f| f.name()).as_deref(), Some("a.txt"));
    assert!(toasts(&w).iter().any(|t| t.starts_with("a.txt is chosen.")), "{:?}", toasts(&w));
    // …then one of a server, which offers the comparison with it by name.
    let far = Far::new(&w, "web1");
    side(&w, &dir.at("far"), far, &["b.txt"], 1);
    w.ui.file_menu(1);
    let row = w.ui.api().get_menu().iter().find(|r| r.title == "Compare with").expect("offered");
    assert_eq!(row.detail, "a.txt");
    let before = ids(&w);
    w.ui.side_action(1, "compare-with");
    let both = fresh(&w, &before);
    assert_eq!(both.title(&w.ui), "a.txt ↔ b.txt · web1");
    assert!(w.ui.compare_kept().is_none(), "used once");
}

#[test]
fn tools_shows_its_two_files_side_by_side_too() {
    let w = world();
    let dir = Folder::new();
    dir.file("a.txt", b"one\n");
    dir.file("b.txt", b"two\n");
    let before = ids(&w);
    w.ui.compare_sides(&dir.at("a.txt"), &format!("  {}  ", dir.at("b.txt")));
    let both = fresh(&w, &before);
    assert_eq!(both.title(&w.ui), "a.txt ↔ b.txt");
    assert_eq!(both.with_diff(&w.ui, |d| d.view().hunks), Some(1));
    // With a file missing there is nothing to compare, and it says so.
    let n = ids(&w).len();
    w.ui.compare_sides("", &dir.at("b.txt"));
    assert_eq!(ids(&w).len(), n);
    assert!(!toasts(&w).is_empty());
}

#[test]
fn the_command_line_opens_a_file_and_compares_two_in_tabs() {
    use shellglow_core::cli::Action;
    use shellglow_core::instance::Handed;
    let w = world();
    let dir = Folder::new();
    let a = dir.file("a.txt", b"one\n");
    let b = dir.file("b.txt", b"two\n");
    let before = ids(&w);
    w.ui.handed(Handed { action: Action::Edit(a.clone()), hidden: false, updated: false });
    let doc = fresh(&w, &before);
    assert_eq!((doc.view(), text(&w, &doc)), (View::Text, "one\n".to_string()));
    let before = ids(&w);
    w.ui.handed(Handed { action: Action::CompareFiles(a, b), hidden: false, updated: false });
    let both = fresh(&w, &before);
    assert_eq!((both.view(), both.title(&w.ui)), (View::Compare, "a.txt ↔ b.txt".to_string()));
}

// ---- closing ----

#[test]
fn closing_a_tab_asks_about_what_isn_t_saved_and_does_what_is_answered() {
    let w = world();
    let dir = Folder::new();
    let (doc, path) = changed(&w, &dir, "a.txt");
    let id = doc.id().to_string();
    // Cancel: everything stays.
    w.ui.close_tab(&id);
    assert_eq!(asked(&w).as_deref(), Some("Save the changes to a.txt?"));
    w.ui.prompt_done(false);
    assert!(w.ui.document(&id).is_some() && doc.dirty());
    assert_eq!(text(&w, &doc), "xone\n");
    // Asked twice, it is one question.
    w.ui.close_tab(&id);
    w.ui.close_pane(&id);
    w.ui.prompt_done(false);
    assert_eq!(asked(&w), None);
    assert!(w.ui.document(&id).is_some());
    // Don't save: closed, and the file is as it was.
    w.ui.close_pane(&id);
    assert_eq!(asked(&w).as_deref(), Some("Save the changes to a.txt?"));
    w.ui.prompt_other();
    assert!(w.ui.document(&id).is_none());
    assert_eq!(std::fs::read(&path).unwrap(), b"one\n");
    // Save: written, then closed.
    let (doc, path) = changed(&w, &dir, "b.txt");
    let id = doc.id().to_string();
    w.ui.close_tab(&id);
    w.ui.prompt_done(true);
    until(&w, "it is saved and closed", || w.ui.document(&id).is_none());
    assert_eq!(std::fs::read(&path).unwrap(), b"xone\n");
    // With nothing unsaved, nothing is asked.
    let doc = open(&w, FileRef::here(&path), Open::Edit);
    let id = doc.id().to_string();
    w.ui.close_tab(&id);
    assert!(w.ui.document(&id).is_none() && asked(&w).is_none());
}

#[test]
fn a_file_that_can_t_be_read_as_text_is_shown_and_never_called_unsaved() {
    let w = world();
    let dir = Folder::new();
    let path = dir.file("latin.txt", b"caf\xe9\n");
    let doc = open(&w, FileRef::here(&path), Open::Edit);
    let id = doc.id().to_string();
    // What couldn't be read is shown replaced, with what can be done about it.
    assert_eq!(text(&w, &doc), "caf\u{FFFD}\n");
    assert_eq!(banner(&w, &doc), Some(("decode", vec!["encoding", "hex"])));
    // None of it is the person's: it isn't called unsaved, typing changes nothing, and leaving asks nothing.
    type_in(&w, &doc, "x");
    a_while(&w);
    assert!(!doc.dirty());
    assert_eq!(doc.title(&w.ui), "latin.txt");
    assert_eq!(text(&w, &doc), "caf\u{FFFD}\n");
    assert!(w.ui.may_quit(), "nothing here keeps Shellglow open");
    w.ui.close_tab(&id);
    assert!(w.ui.document(&id).is_none() && asked(&w).is_none());
    assert_eq!(std::fs::read(&path).unwrap(), b"caf\xe9\n");
}

#[test]
fn a_save_that_fails_keeps_the_tab_open() {
    let w = world();
    let dir = Folder::new();
    let path = dir.file("app.conf", b"one\n");
    let far = Far::new(&w, "web1");
    let doc = open(&w, far.file(&dir, "app.conf"), Open::Edit);
    let id = doc.id().to_string();
    type_in(&w, &doc, "x");
    until(&w, "the change is known", || doc.dirty());
    far.refuses.store(true, Ordering::SeqCst);
    w.ui.close_tab(&id);
    w.ui.prompt_done(true);
    until(&w, "the failure is said", || banner(&w, &doc).is_some());
    a_while(&w);
    assert!(w.ui.document(&id).is_some() && doc.dirty(), "nothing closes on a save that didn't happen");
    assert_eq!(text(&w, &doc), "xone\n");
    assert_eq!(std::fs::read(&path).unwrap(), b"one\n");
    // Closing again asks again.
    w.ui.close_tab(&id);
    assert_eq!(asked(&w).as_deref(), Some("Save the changes to app.conf · web1?"));
    w.ui.prompt_done(false);
}

#[test]
fn leaving_asks_once_about_every_document_that_isn_t_saved() {
    let w = world();
    let dir = Folder::new();
    let (one, a) = changed(&w, &dir, "a.txt");
    let (two, b) = changed(&w, &dir, "b.txt");
    let saved = dir.file("c.txt", b"one\n");
    open(&w, FileRef::here(&saved), Open::Edit);
    assert!(!w.ui.closing_loses_nothing());
    assert!(!w.ui.may_quit());
    assert_eq!(asked(&w).as_deref(), Some("Save the changes to 2 documents?"));
    let note = w.ui.api().get_prompt_note().to_string();
    assert!(note.contains("a.txt") && note.contains("b.txt") && !note.contains("c.txt"), "{note}");
    assert!(!w.ui.may_quit(), "asked again while it is asked");
    // Cancel: nothing closes, nothing is written, nothing is lost.
    w.ui.prompt_done(false);
    assert_eq!(asked(&w), None, "one question, not two");
    assert!(one.dirty() && two.dirty());
    assert_eq!(
        (std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap()),
        (b"one\n".to_vec(), b"one\n".to_vec())
    );
    // Save all: each is written.
    assert!(!w.ui.may_quit());
    w.ui.prompt_done(true);
    until(&w, "both are saved", || !one.dirty() && !two.dirty());
    assert_eq!(
        (std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap()),
        (b"xone\n".to_vec(), b"xone\n".to_vec())
    );
    assert!(w.ui.closing_loses_nothing());
    assert!(w.ui.may_quit(), "nothing stands in the way now");
}

/// Saving takes a while and may ask where to. What is typed meanwhile into a document that was saved a
/// moment ago is asked about like anything else that isn't saved: it is not closed with the rest.
#[test]
fn what_is_typed_while_the_others_are_saved_is_asked_about_before_leaving() {
    let w = world();
    let dir = Folder::new();
    let (one, a) = changed(&w, &dir, "a.txt");
    let before = ids(&w);
    w.ui.new_document();
    let new = fresh(&w, &before);
    type_in(&w, &new, "n");
    until(&w, "the change is known", || new.dirty());
    assert!(!w.ui.may_quit());
    assert_eq!(asked(&w).as_deref(), Some("Save the changes to 2 documents?"));
    w.ui.prompt_done(true);
    // The first is saved; the second has no file yet and waits to be given one.
    until(&w, "the first is saved", || !one.dirty());
    assert_eq!(std::fs::read(&a).unwrap(), b"xone\n");
    a_while(&w);
    assert!(new.dirty());
    type_in(&w, &one, "y");
    until(&w, "the change is known", || one.dirty());
    new.save_here(&w.ui, &dir.0.join("new.txt"));
    until(&w, "the second is saved", || !new.dirty());
    until(&w, "it is asked about", || asked(&w).is_some());
    assert_eq!(asked(&w).as_deref(), Some("Save the changes to a.txt?"));
    w.ui.prompt_done(false);
    assert!(one.dirty() && w.ui.document(one.id()).is_some());
    assert_eq!(std::fs::read(&a).unwrap(), b"xone\n", "nothing was written that nobody said to write");
}

#[test]
fn leaving_without_saving_writes_nothing() {
    let w = world();
    let dir = Folder::new();
    let (doc, path) = changed(&w, &dir, "a.txt");
    assert!(!w.ui.may_quit());
    assert_eq!(asked(&w).as_deref(), Some("Save the changes to a.txt?"));
    w.ui.prompt_other();
    assert_eq!(asked(&w), None);
    assert_eq!(std::fs::read(&path).unwrap(), b"one\n");
    assert!(doc.dirty());
}

#[test]
fn leaving_stops_at_a_save_that_fails() {
    let w = world();
    let dir = Folder::new();
    let path = dir.file("app.conf", b"one\n");
    let far = Far::new(&w, "web1");
    let doc = open(&w, far.file(&dir, "app.conf"), Open::Edit);
    type_in(&w, &doc, "x");
    until(&w, "the change is known", || doc.dirty());
    let (other, b) = changed(&w, &dir, "b.txt");
    far.refuses.store(true, Ordering::SeqCst);
    assert!(!w.ui.may_quit());
    w.ui.prompt_done(true);
    until(&w, "the failure is said", || banner(&w, &doc).is_some());
    a_while(&w);
    assert!(doc.dirty(), "the one that failed is open, with its changes");
    assert_eq!(std::fs::read(&path).unwrap(), b"one\n");
    assert!(other.dirty(), "and nothing after it was gone on with");
    assert_eq!(std::fs::read(&b).unwrap(), b"one\n");
    assert!(!w.ui.closing_loses_nothing());
    assert!(!w.ui.may_quit(), "leaving is asked about again");
}

#[test]
fn closing_the_window_asks_about_what_isn_t_saved_in_it() {
    let w = world();
    let dir = Folder::new();
    let (doc, path) = changed(&w, &dir, "a.txt");
    assert!(!w.ui.ask_close_window(0));
    assert_eq!(asked(&w).as_deref(), Some("Save the changes to a.txt?"));
    w.ui.prompt_done(false);
    assert!(w.ui.document(doc.id()).is_some() && doc.dirty());
    assert_eq!(std::fs::read(&path).unwrap(), b"one\n");
}

#[test]
fn a_window_asks_about_what_isn_t_saved_and_then_about_what_is_connected() {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    let dir = Folder::new();
    let (win, one, doc, path) = window_with_a_change(&w, &dir, "a.txt");
    let all_there =
        || goes_on(ui, &one) && ui.document(doc.id()).is_some() && ui.wins.borrow().contains_key(&win);
    let (save, close) = (Some("Save the changes to a.txt?"), Some("Close this tab?"));
    // Cancel: everything stays. Asked for twice, it was one question.
    assert!(!ui.ask_close_window(win));
    assert!(!ui.ask_close_window(win));
    assert_eq!(asked_in(&w, win).as_deref(), save);
    ui.within(win, || ui.prompt_done(false));
    assert_eq!(asked_in(&w, win), None);
    assert!(all_there() && doc.dirty());
    // Don't save: the terminal is asked about next, in that window. Cancel there keeps the change, too.
    assert!(!ui.ask_close_window(win));
    ui.within(win, || ui.prompt_other());
    assert_eq!(asked_in(&w, win).as_deref(), close);
    assert_eq!(asked(&w), None, "the main window asks nothing");
    ui.within(win, || ui.prompt_done(false));
    assert!(all_there() && doc.dirty());
    assert_eq!(std::fs::read(&path).unwrap(), b"one\n");
    // Save: it is written, then the same.
    assert!(!ui.ask_close_window(win));
    ui.within(win, || ui.prompt_done(true));
    until(&w, "the terminal is asked about", || asked_in(&w, win).as_deref() == close);
    assert_eq!(asked(&w), None);
    assert_eq!(std::fs::read(&path).unwrap(), b"xone\n");
    ui.within(win, || ui.prompt_done(false));
    assert!(all_there() && !doc.dirty());
    // Yes closes both, and the window.
    assert!(!ui.ask_close_window(win));
    assert_eq!(asked_in(&w, win).as_deref(), close);
    ui.within(win, || ui.prompt_done(true));
    assert!(ui.core.session(&one.id).is_none() && ui.document(doc.id()).is_none());
    assert!(ui.wins.borrow().is_empty());
}

#[test]
fn a_save_that_fails_keeps_the_window_open_with_what_is_connected() {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    let dir = Folder::new();
    let path = dir.file("app.conf", b"one\n");
    let one = connected(&w, "one");
    let win = own_window(ui, &one);
    let far = Far::new(&w, "web1");
    let doc = open(&w, far.file(&dir, "app.conf"), Open::Edit);
    type_in(&w, &doc, "x");
    until(&w, "the change is known", || doc.dirty());
    put_in(ui, doc.id(), win, false);
    far.refuses.store(true, Ordering::SeqCst);
    assert!(!ui.ask_close_window(win));
    ui.within(win, || ui.prompt_done(true));
    until(&w, "the failure is said", || banner(&w, &doc).is_some());
    a_while(&w);
    assert!(ui.document(doc.id()).is_some() && doc.dirty());
    assert!(goes_on(ui, &one) && ui.wins.borrow().contains_key(&win));
    assert_eq!(asked_in(&w, win), None, "nothing more is asked");
    assert_eq!(std::fs::read(&path).unwrap(), b"one\n");
}

/// A window with a changed file asks what becomes of it, and another changed file comes into that window before
/// the answer. Nobody was asked about that one: it stays open, with its change.
fn change_joins_a_closing_window(beside: bool, save: bool) {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    let dir = Folder::new();
    let (win, one, doc, path) = window_with_a_change(&w, &dir, "a.txt");
    let (late, kept) = changed(&w, &dir, "late.txt");
    assert!(!ui.ask_close_window(win));
    assert_eq!(asked_in(&w, win).as_deref(), Some("Save the changes to a.txt?"));
    put_in(ui, late.id(), win, beside);
    assert_eq!(ui.pane_win(late.id()), Some(win));
    if save {
        ui.within(win, || ui.prompt_done(true));
    } else {
        ui.within(win, || ui.prompt_other());
    }
    until(&w, "the terminal is asked about", || asked_in(&w, win).as_deref() == Some("Close this tab?"));
    ui.within(win, || ui.prompt_done(true));
    assert!(ui.document(late.id()).is_some(), "nobody was asked about this one");
    assert!(late.dirty());
    assert_eq!(text(&w, &late), "xone\n");
    assert_eq!(std::fs::read(&kept).unwrap(), b"one\n");
    assert_eq!(ui.pane_win(late.id()), Some(win), "it stays where it was put");
    assert!(ui.core.session(&one.id).is_none() && ui.document(doc.id()).is_none());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), if save { "xone\n" } else { "one\n" });
    // Closing the window again asks about that one.
    assert!(!ui.ask_close_window(win));
    assert_eq!(asked_in(&w, win).as_deref(), Some("Save the changes to late.txt?"));
    ui.within(win, || ui.prompt_other());
    assert!(ui.document(late.id()).is_none() && ui.wins.borrow().is_empty());
}

#[test]
fn a_changed_file_put_in_a_window_that_closes_without_saving_stays() {
    change_joins_a_closing_window(false, false);
}

#[test]
fn a_changed_file_put_beside_what_closes_without_saving_stays() {
    change_joins_a_closing_window(true, false);
}

#[test]
fn a_changed_file_put_in_a_window_that_saves_and_closes_stays() {
    change_joins_a_closing_window(false, true);
}

#[test]
fn a_changed_file_put_beside_what_is_saved_and_closed_stays() {
    change_joins_a_closing_window(true, true);
}

#[test]
fn a_changed_file_put_into_a_tab_that_asks_to_close_stays() {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    let dir = Folder::new();
    let one = connected(&w, "one");
    let (doc, _path) = changed(&w, &dir, "a.txt");
    ui.tab_into(&tab_of(ui, &one));
    let (late, kept) = changed(&w, &dir, "late.txt");
    let at = ui.state.borrow().tabs.iter().position(|t| t.id == doc.id()).unwrap();
    ui.pick_tab(at);
    ui.close_tab(doc.id());
    assert_eq!(asked(&w).as_deref(), Some("Save the changes to a.txt?"));
    ui.tab_into(late.id());
    ui.prompt_other();
    assert_eq!(asked(&w).as_deref(), Some("Close this tab?"));
    ui.prompt_done(true);
    assert!(ui.document(late.id()).is_some(), "nobody was asked about this one");
    assert!(late.dirty());
    assert_eq!(std::fs::read(&kept).unwrap(), b"one\n");
    assert!(ui.core.session(&one.id).is_none() && ui.document(doc.id()).is_none());
}

#[test]
fn what_leaves_a_window_while_it_saves_isn_t_closed_with_it() {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    let dir = Folder::new();
    let one = connected(&w, "one");
    let win = own_window(ui, &one);
    let before = ids(&w);
    ui.new_document();
    let new = fresh(&w, &before);
    type_in(&w, &new, "n");
    until(&w, "the change is known", || new.dirty());
    put_in(ui, new.id(), win, false);
    assert!(!ui.ask_close_window(win));
    ui.within(win, || ui.prompt_done(true));
    // It has no file yet and waits to be given one. The terminal goes back to the main window meanwhile.
    a_while(&w);
    ui.dock(&tab_of(ui, &one), 0, 0);
    new.save_here(ui, &dir.0.join("new.txt"));
    until(&w, "it is saved and closed", || ui.document(new.id()).is_none());
    assert!(ui.wins.borrow().is_empty());
    assert!(goes_on(ui, &one));
    assert_eq!((ui.pane_win(&one.id), asked(&w)), (Some(0), None));
}

/// Replace all is worked out on another thread and ends by itself, also while the window asks something. It
/// counts from when it has ended, not from when a timer looks.
#[test]
fn a_replace_all_that_ends_while_the_terminal_is_asked_about_is_offered_save() {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    let dir = Folder::new();
    let (win, one, doc, path) = window_with_a_file(&w, &dir, "a.txt");
    let (save, close) = (Some("Save the changes to a.txt?"), Some("Close this tab?"));
    assert!(!ui.ask_close_window(win));
    assert_eq!(asked_in(&w, win).as_deref(), close, "nothing is changed yet");
    // The person started it before they closed the window. Here it starts after, so that the order is certain.
    replace_all_unseen(&w, &doc);
    ui.within(win, || ui.prompt_done(true));
    assert!(ui.document(doc.id()).is_some(), "nobody was asked about this change");
    assert_eq!(asked_in(&w, win).as_deref(), save);
    // Cancel: everything is as it was.
    ui.within(win, || ui.prompt_done(false));
    assert_eq!((asked_in(&w, win), asked(&w)), (None, None));
    assert!(goes_on(ui, &one) && ui.wins.borrow().contains_key(&win));
    assert!(doc.dirty());
    assert_eq!(text(&w, &doc), "two\n");
    assert_eq!(std::fs::read(&path).unwrap(), b"one\n");
}

#[test]
fn what_changes_while_the_terminal_is_asked_about_can_be_saved() {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    let dir = Folder::new();
    let (win, one, doc, path) = window_with_a_file(&w, &dir, "a.txt");
    assert!(!ui.ask_close_window(win));
    type_in(&w, &doc, "x");
    ui.within(win, || ui.prompt_done(true));
    assert!(ui.document(doc.id()).is_some(), "nobody was asked about this change");
    assert_eq!(asked_in(&w, win).as_deref(), Some("Save the changes to a.txt?"));
    ui.within(win, || ui.prompt_done(true));
    // The window could be used while it was saved: what is connected in it is asked about again.
    until(&w, "the terminal is asked about", || asked_in(&w, win).as_deref() == Some("Close this tab?"));
    assert_eq!(std::fs::read(&path).unwrap(), b"xone\n");
    assert!(goes_on(ui, &one));
    ui.within(win, || ui.prompt_done(true));
    assert!(ui.core.session(&one.id).is_none() && ui.document(doc.id()).is_none());
    assert!(ui.wins.borrow().is_empty());
}

#[test]
fn a_newer_change_after_don_t_save_is_asked_about_again() {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    let dir = Folder::new();
    let (win, one, doc, path) = window_with_a_change(&w, &dir, "a.txt");
    let (save, close) = (Some("Save the changes to a.txt?"), Some("Close this tab?"));
    // Don't save, then a change that wasn't there when that was said.
    let changed_since = |typed: &str| {
        assert!(!ui.ask_close_window(win));
        assert_eq!(asked_in(&w, win).as_deref(), save);
        ui.within(win, || ui.prompt_other());
        assert_eq!(asked_in(&w, win).as_deref(), close);
        type_in(&w, &doc, typed);
        ui.within(win, || ui.prompt_done(true));
        assert!(ui.document(doc.id()).is_some(), "nobody was asked about this change");
        assert_eq!(asked_in(&w, win).as_deref(), save);
    };
    changed_since("y");
    ui.within(win, || ui.prompt_done(false));
    assert_eq!(asked_in(&w, win), None);
    assert!(goes_on(ui, &one) && ui.wins.borrow().contains_key(&win));
    assert!(doc.dirty());
    assert_eq!(text(&w, &doc), "xyone\n");
    // Not wanted either: it closes, with no question more.
    changed_since("z");
    ui.within(win, || ui.prompt_other());
    assert!(ui.core.session(&one.id).is_none() && ui.document(doc.id()).is_none());
    assert!(ui.wins.borrow().is_empty());
    assert_eq!(std::fs::read(&path).unwrap(), b"one\n");
}

#[test]
fn only_the_file_that_changed_since_don_t_save_is_asked_about() {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    let dir = Folder::new();
    let (win, one, doc, path) = window_with_a_change(&w, &dir, "a.txt");
    let second = dir.file("b.txt", b"one\n");
    let clean = open(&w, FileRef::here(&second), Open::Edit);
    put_in(ui, clean.id(), win, false);
    assert!(!ui.ask_close_window(win));
    assert_eq!(asked_in(&w, win).as_deref(), Some("Save the changes to a.txt?"));
    ui.within(win, || ui.prompt_other());
    type_in(&w, &clean, "x");
    ui.within(win, || ui.prompt_done(true));
    assert!(ui.document(clean.id()).is_some(), "nobody was asked about this change");
    assert_eq!(asked_in(&w, win).as_deref(), Some("Save the changes to b.txt?"), "and not about a.txt again");
    assert!(goes_on(ui, &one) && doc.dirty(), "nothing closes before the answer");
    ui.within(win, || ui.prompt_other());
    assert!(ui.document(doc.id()).is_none() && ui.document(clean.id()).is_none());
    assert!(ui.core.session(&one.id).is_none() && ui.wins.borrow().is_empty());
    assert_eq!(
        (std::fs::read(&path).unwrap(), std::fs::read(&second).unwrap()),
        (b"one\n".to_vec(), b"one\n".to_vec())
    );
}

/// Don't save is about the changes there were when it was asked. A Replace all can end after that.
#[test]
fn what_changes_in_a_file_while_it_is_asked_about_is_asked_about_again() {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    let dir = Folder::new();
    let (win, one, doc, path) = window_with_a_change(&w, &dir, "a.txt");
    let (save, close) = (Some("Save the changes to a.txt?"), Some("Close this tab?"));
    assert!(!ui.ask_close_window(win));
    assert_eq!(asked_in(&w, win).as_deref(), save);
    // The person started it before they closed the window. Here it starts after, so that the order is certain.
    doc.with_editor(ui, |e| {
        e.set_find_text("one");
        e.set_replacement("two");
        e.replace_all();
    })
    .expect("a window has the editor");
    until(&w, "it is replaced", || text(&w, &doc) == "xtwo\n");
    ui.within(win, || ui.prompt_other());
    assert_eq!(asked_in(&w, win).as_deref(), save, "nobody was asked about this change");
    // Not wanted either: that is said once, and what is connected is asked about.
    ui.within(win, || ui.prompt_other());
    assert_eq!(asked_in(&w, win).as_deref(), close);
    ui.within(win, || ui.prompt_done(false));
    assert_eq!(asked_in(&w, win), None);
    assert!(goes_on(ui, &one) && ui.wins.borrow().contains_key(&win));
    assert!(doc.dirty());
    assert_eq!(text(&w, &doc), "xtwo\n");
    assert_eq!(std::fs::read(&path).unwrap(), b"one\n");
}

#[test]
fn a_file_that_changes_while_another_is_asked_about_is_asked_about_next() {
    let w = world();
    let ui = &w.ui;
    let dir = Folder::new();
    let second = dir.file("b.txt", b"one\n");
    let clean = open(&w, FileRef::here(&second), Open::Edit);
    let (doc, path) = changed(&w, &dir, "a.txt");
    ui.tab_into(clean.id());
    ui.close_tab(doc.id());
    assert_eq!(asked(&w).as_deref(), Some("Save the changes to a.txt?"));
    type_in(&w, &clean, "x");
    ui.prompt_other();
    assert!(ui.document(clean.id()).is_some(), "nobody was asked about this change");
    assert_eq!(asked(&w).as_deref(), Some("Save the changes to b.txt?"));
    ui.prompt_done(false);
    assert_eq!(asked(&w), None);
    assert!(doc.dirty() && clean.dirty() && ui.document(doc.id()).is_some());
    // Don't save is about both when both are asked about.
    ui.close_tab(doc.id());
    assert_eq!(asked(&w).as_deref(), Some("Save the changes to 2 documents?"));
    ui.prompt_other();
    assert!(ui.document(doc.id()).is_none() && ui.document(clean.id()).is_none());
    assert_eq!(
        (std::fs::read(&path).unwrap(), std::fs::read(&second).unwrap()),
        (b"one\n".to_vec(), b"one\n".to_vec())
    );
}

/// The end of a save and the first change of another file can come in together, the save first.
#[test]
fn a_change_that_comes_in_with_the_end_of_another_save_is_asked_about() {
    let w = world();
    let ui = &w.ui;
    let dir = Folder::new();
    let path = dir.file("a.txt", b"one\n");
    let far = Far::new(&w, "web1");
    let doc = open(&w, far.file(&dir, "a.txt"), Open::Edit);
    type_in(&w, &doc, "x");
    until(&w, "the change is known", || doc.dirty());
    let second = dir.file("b.txt", b"one\n");
    let clean = open(&w, FileRef::here(&second), Open::Edit);
    ui.tab_into(doc.id());
    ui.close_tab(clean.id());
    assert!(asked(&w).is_some());
    far.waits.store(true, Ordering::SeqCst);
    ui.prompt_done(true);
    assert_eq!(asked(&w), None, "it is being saved");
    far.waits.store(false, Ordering::SeqCst);
    // Time for the save to end. What is typed next is what takes that in.
    std::thread::sleep(Duration::from_millis(500));
    clean.with_editor(ui, |e| e.type_text("x")).expect("a window has the editor");
    assert!(ui.document(clean.id()).is_some(), "nobody was asked about this change");
    until(&w, "it is asked about", || asked(&w).as_deref() == Some("Save the changes to b.txt?"));
    assert_eq!(std::fs::read(&path).unwrap(), b"xone\n");
    ui.prompt_done(false);
    assert!(ui.document(doc.id()).is_some() && clean.dirty());
    assert_eq!(text(&w, &clean), "xone\n");
    assert_eq!(std::fs::read(&second).unwrap(), b"one\n");
}

#[test]
fn a_change_in_a_tab_whose_terminal_is_asked_about_is_offered_save() {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    let dir = Folder::new();
    let one = connected(&w, "one");
    let path = dir.file("a.txt", b"one\n");
    let doc = open(&w, FileRef::here(&path), Open::Edit);
    ui.tab_into(&tab_of(ui, &one));
    ui.close_tab(doc.id());
    assert_eq!(asked(&w).as_deref(), Some("Close this tab?"));
    type_in(&w, &doc, "x");
    ui.prompt_done(true);
    assert!(ui.document(doc.id()).is_some(), "nobody was asked about this change");
    assert_eq!(asked(&w).as_deref(), Some("Save the changes to a.txt?"));
    ui.prompt_done(false);
    assert_eq!(asked(&w), None);
    assert!(goes_on(ui, &one) && doc.dirty());
    assert_eq!(ui.pane_win(&one.id), Some(0));
    assert_eq!(std::fs::read(&path).unwrap(), b"one\n");
}

/// Which text a document holds, and how often that was changed.
fn text_and_changes(w: &World, doc: &Doc) -> (u64, u64) {
    doc.with_editor(&w.ui, |e| (e.document().epoch(), e.document().version()))
        .expect("a window has the editor")
}

/// Reads the file again and drops what was typed, as the person does with Reload and the warning after it.
fn read_again(w: &World, doc: &Rc<Doc>) {
    let (before, _) = text_and_changes(w, doc);
    doc.act(&w.ui, "reload");
    assert_eq!(banner(w, doc).map(|b| b.0), Some("reload-dirty"));
    doc.with_editor(&w.ui, |e| e.answer_banner("reload"));
    until(w, "the file is read again", || text_and_changes(w, doc).0 != before);
    settled(w, doc);
    assert!(!doc.dirty());
}

/// Don't save for one file of a window, then Save for another. That takes a while, and the window can be used
/// until it is done. Gives the window, its terminal, the first file and its path once the second one is being
/// saved, and what lets that end.
fn one_given_up_and_another_being_saved(
    w: &World,
    dir: &Folder,
) -> (u32, Arc<Live>, Rc<Doc>, PathBuf, Arc<Far>) {
    let ui = &w.ui;
    let (win, one, doc, path) = window_with_a_change(w, dir, "a.txt");
    dir.file("b.txt", b"one\n");
    let far = Far::new(w, "web1");
    let other = open(w, far.file(dir, "b.txt"), Open::Edit);
    put_in(ui, other.id(), win, false);
    assert!(!ui.ask_close_window(win));
    assert_eq!(asked_in(w, win).as_deref(), Some("Save the changes to a.txt?"));
    type_in(w, &other, "y");
    ui.within(win, || ui.prompt_other());
    assert_eq!(asked_in(w, win).as_deref(), Some("Save the changes to b.txt · web1?"));
    far.waits.store(true, Ordering::SeqCst);
    ui.within(win, || ui.prompt_done(true));
    assert_eq!(asked_in(w, win), None, "it is being saved");
    (win, one, doc, path, far)
}

/// The changes of a text that is read again are counted from the start: as many as before aren't the same ones.
#[test]
fn what_is_typed_after_reading_a_given_up_file_again_is_asked_about() {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    let dir = Folder::new();
    let (win, one, doc, path, far) = one_given_up_and_another_being_saved(&w, &dir);
    let (_, given_up) = text_and_changes(&w, &doc);
    read_again(&w, &doc);
    type_in(&w, &doc, "z");
    let typed = text(&w, &doc);
    assert!(typed.contains('z') && !typed.contains('x'), "{typed}");
    assert_eq!(
        text_and_changes(&w, &doc).1,
        given_up,
        "it was changed as often as the text that was given up"
    );
    far.waits.store(false, Ordering::SeqCst);
    until(&w, "the other file is saved", || asked_in(&w, win).is_some());
    assert_eq!(std::fs::read(dir.0.join("b.txt")).unwrap(), b"yone\n");
    assert_eq!(
        asked_in(&w, win).as_deref(),
        Some("Save the changes to a.txt?"),
        "nobody was asked about what was typed since"
    );
    ui.within(win, || ui.prompt_done(false));
    assert_eq!(asked_in(&w, win), None);
    assert!(goes_on(ui, &one) && ui.wins.borrow().contains_key(&win));
    assert!(doc.dirty());
    assert_eq!(text(&w, &doc), typed);
    assert_eq!(std::fs::read(&path).unwrap(), b"one\n");
}

#[test]
fn don_t_save_holds_for_an_unchanged_file_while_another_is_saved() {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    let dir = Folder::new();
    let (win, one, doc, path, far) = one_given_up_and_another_being_saved(&w, &dir);
    far.waits.store(false, Ordering::SeqCst);
    until(&w, "the other file is saved", || asked_in(&w, win).is_some());
    assert_eq!(asked_in(&w, win).as_deref(), Some("Close this tab?"), "a.txt isn't asked about twice");
    ui.within(win, || ui.prompt_done(true));
    assert!(ui.core.session(&one.id).is_none() && ui.document(doc.id()).is_none());
    assert!(ui.wins.borrow().is_empty());
    assert_eq!(std::fs::read(&path).unwrap(), b"one\n");
    assert_eq!(std::fs::read(dir.0.join("b.txt")).unwrap(), b"yone\n");
}

/// Everything that remembers an answer about unsaved changes, an update too, remembers this number.
#[test]
fn a_file_that_is_read_again_never_has_an_earlier_revision() {
    let w = world();
    let dir = Folder::new();
    let (doc, _) = changed(&w, &dir, "a.txt");
    let first = doc.revision(&w.ui);
    assert_eq!(doc.revision(&w.ui), first, "nothing was changed");
    read_again(&w, &doc);
    let clean = doc.revision(&w.ui);
    type_in(&w, &doc, "z");
    let second = doc.revision(&w.ui);
    assert!(first != clean && clean != second && first != second, "{first}, {clean}, {second}");
    assert_eq!(doc.revision(&w.ui), second);
}

#[test]
fn a_terminal_that_connects_while_a_file_is_asked_about_is_asked_about_next() {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    let dir = Folder::new();
    let (win, one, doc, path) = window_with_a_file(&w, &dir, "a.txt");
    let two = connected(&w, "two");
    put_in(ui, &tab_of(ui, &two), win, false);
    two.set_state(shellglow_core::live::State::Retrying(5));
    assert!(!ui.ask_close_window(win));
    assert_eq!(asked_in(&w, win).as_deref(), Some("Close this tab?"));
    type_in(&w, &doc, "x");
    ui.within(win, || ui.prompt_done(true));
    assert_eq!(asked_in(&w, win).as_deref(), Some("Save the changes to a.txt?"));
    two.set_state(shellglow_core::live::State::Ready);
    ui.within(win, || ui.prompt_other());
    assert!(goes_on(ui, &two), "nobody was asked about this one");
    assert_eq!(asked_in(&w, win).as_deref(), Some("Close this tab?"));
    ui.within(win, || ui.prompt_done(false));
    assert_eq!(asked_in(&w, win), None);
    assert!(goes_on(ui, &one) && goes_on(ui, &two) && doc.dirty());
    assert_eq!(std::fs::read(&path).unwrap(), b"one\n");
}

#[test]
fn installing_an_update_asks_about_what_isn_t_saved_first() {
    let w = world();
    let ui = &w.ui;
    let dir = Folder::new();
    let (doc, path) = changed(&w, &dir, "a.txt");
    // The update window is where installing is chosen; the question about the document takes its place.
    ui.api().set_update_open(true);
    ui.update_install_now();
    assert_eq!(asked(&w).as_deref(), Some("Save the changes to a.txt?"));
    assert!(!ui.api().get_update_open() && !ui.api().get_update_agreed());
    // Cancel: nothing is installed, nothing is lost.
    ui.prompt_done(false);
    assert!(!ui.api().get_update_open() && !ui.api().get_update_agreed());
    assert!(doc.dirty());
    assert_eq!(text(&w, &doc), "xone\n");
    // Save: written first, and only then does the update go on. A quick disk can be done with it by now; the next
    // test holds the write.
    ui.api().set_update_open(true);
    ui.update_install_now();
    ui.prompt_done(true);
    assert!(!ui.api().get_update_open() || !doc.dirty(), "not before it is saved");
    until(&w, "it is saved", || !doc.dirty());
    assert_eq!(std::fs::read(&path).unwrap(), b"xone\n");
    assert!(ui.api().get_update_open(), "the update goes on where it was");
    // With nothing unsaved nothing is asked.
    ui.update_install_now();
    assert_eq!(asked(&w), None);
    // Told to lose what isn't saved, it isn't asked about a second time when the install is done. What is
    // typed after that answer was never asked about, and is.
    type_in(&w, &doc, "y");
    until(&w, "the change is known", || doc.dirty());
    ui.update_install_now();
    assert_eq!(asked(&w).as_deref(), Some("Save the changes to a.txt?"));
    ui.prompt_other();
    let asks = || ui.update_still_asks().iter().any(|p| p == doc.id());
    assert!(!asks(), "what the person said to lose");
    type_in(&w, &doc, "z");
    assert!(asks(), "what was typed since");
}

/// An update that waits for a save goes on once that has ended, however long it takes. The write is held here until
/// everything was looked at, so how fast this computer is decides nothing.
#[test]
fn an_update_goes_on_only_once_the_save_it_waits_for_has_ended() {
    let w = world();
    let ui = &w.ui;
    let dir = Folder::new();
    let path = dir.file("a.txt", b"one\n");
    let far = Far::new(&w, "web1");
    let doc = open(&w, far.file(&dir, "a.txt"), Open::Edit);
    type_in(&w, &doc, "x");
    until(&w, "the change is known", || doc.dirty());
    ui.api().set_update_open(true);
    ui.update_install_now();
    assert_eq!(asked(&w).as_deref(), Some("Save the changes to a.txt · web1?"));
    let held = far.hold();
    ui.prompt_done(true);
    until(&w, "the write has begun", || far.writing.load(Ordering::SeqCst));
    // What is finished is taken in once more, now that the write is known to be held.
    ui.documents_take_in();
    assert_eq!(doc.with_editor(ui, |e| e.busy()), Some(true), "it is being saved");
    assert_eq!(std::fs::read(&path).unwrap(), b"one\n");
    // Unsaved by the tab's mark, by the text itself, and for whoever closes Shellglow now.
    assert!(doc.dirty());
    assert_eq!(doc.with_editor(ui, |e| e.document().is_dirty()), Some(true));
    assert!(!ui.closing_loses_nothing());
    assert_eq!(asked(&w), None, "nothing is asked again before it is saved");
    assert!(!ui.api().get_update_open() && !ui.api().get_update_agreed(), "not before it is saved");
    drop(held);
    until(&w, "it is saved", || !doc.dirty());
    assert_eq!(std::fs::read(&path).unwrap(), b"xone\n");
    assert!(ui.closing_loses_nothing());
    assert_eq!(asked(&w), None);
    assert!(ui.api().get_update_open(), "the update goes on where it was");
}

/// The last look before Shellglow closes for an update. A Replace all can have ended just before it, with nothing
/// yet that took in what it did.
#[test]
fn a_replace_all_that_ends_before_an_update_closes_shellglow_is_offered_save() {
    let w = world();
    let ui = &w.ui;
    let dir = Folder::new();
    // Because of this one something is asked either way: the program these tests run in is never closed.
    let (first, _) = changed(&w, &dir, "a.txt");
    let path = dir.file("b.txt", b"one\n");
    let doc = open(&w, FileRef::here(&path), Open::Edit);
    // The person agreed to close what is open, and the update is installed.
    ui.api().set_update_agreed(true);
    ui.core.update_step_for_test(shellglow_core::engine::UpdateStep::Close);
    replace_all_unseen(&w, &doc);
    ui.refresh_update();
    let said = format!("{} {}", ui.api().get_prompt_title(), ui.api().get_prompt_note());
    assert!(said.contains("b.txt"), "nobody is asked about this change: {said}");
    assert_eq!(asked(&w).as_deref(), Some("Save the changes to 2 documents?"));
    // Cancel: nothing closes and nothing is lost.
    ui.prompt_done(false);
    assert_eq!(asked(&w), None);
    assert!(first.dirty() && doc.dirty());
    assert_eq!(text(&w, &doc), "two\n");
    assert_eq!(std::fs::read(&path).unwrap(), b"one\n");
}

#[test]
fn an_installer_asks_about_what_isn_t_saved_before_anything_else() {
    let w = world();
    let ui = &w.ui;
    let dir = Folder::new();
    let (doc, path) = changed(&w, &dir, "a.txt");
    assert!(!ui.setup_may_close());
    assert_eq!(asked(&w).as_deref(), Some("Save the changes to a.txt?"));
    // It tries again: still the one question.
    assert!(!ui.setup_may_close());
    ui.prompt_done(false);
    assert_eq!(asked(&w), None, "asked once");
    assert!(doc.dirty());
    // Saved, what else would be lost is asked about as it always was.
    ui.api().set_sheet_open(true);
    assert!(!ui.setup_may_close());
    assert_eq!(asked(&w).as_deref(), Some("Save the changes to a.txt?"));
    ui.prompt_done(true);
    until(&w, "it is saved", || !doc.dirty());
    assert_eq!(std::fs::read(&path).unwrap(), b"xone\n");
    assert_eq!(asked(&w).as_deref(), Some("Close Shellglow?"));
    ui.prompt_done(false);
    ui.api().set_sheet_open(false);
    assert!(ui.setup_may_close(), "nothing stands in the way now");
}

// ---- workspaces ----

#[test]
fn a_workspace_keeps_where_a_document_s_file_is_and_never_what_it_holds() {
    let w = world();
    let dir = Folder::new();
    let (doc, path) = changed(&w, &dir, "a.txt");
    type_in(&w, &doc, "a secret typed and not saved ");
    let kept = doc.save(&w.ui).expect("a file of this computer is found again");
    assert_eq!(kept.kind, "document");
    assert_eq!(kept.data.get("path"), Some(&path.to_string_lossy().into_owned()));
    assert_eq!(kept.data.get("view").map(String::as_str), Some("text"));
    assert!(!format!("{kept:?}").contains("secret"), "{kept:?}");
    // One that was never saved has no place to keep, and a server that isn't a saved host can't be found again.
    let before = ids(&w);
    w.ui.new_document();
    let untitled = fresh(&w, &before);
    type_in(&w, &untitled, "a secret");
    assert!(untitled.save(&w.ui).is_none());
    dir.file("app.conf", b"one\n");
    let far = Far::new(&w, "web1");
    assert!(open(&w, far.file(&dir, "app.conf"), Open::Edit).save(&w.ui).is_none());
    // Nor can one connected to once, by its address: that host is in no list. A saved host's file is kept.
    dir.file("once.conf", b"one\n");
    let once = FileRef::there(Some("connected once".into()), far.clone(), "web1", &dir.at("once.conf"));
    assert!(open(&w, once, Open::Edit).save(&w.ui).is_none());
    let host = Host { label: "web2".into(), address: "web2.example".into(), ..Host::default() };
    let host = w.ui.core.store.put(&host).unwrap();
    dir.file("kept.conf", b"one\n");
    let of_host = FileRef::there(Some(host.clone()), far.clone(), "web2", &dir.at("kept.conf"));
    let kept_there = open(&w, of_host, Open::Edit).save(&w.ui).expect("a saved host is found again");
    assert_eq!(kept_there.data.get("host"), Some(&host));
    assert_eq!(kept_there.data.get("path"), Some(&dir.at("kept.conf")));
    // Two files side by side are kept as their two places.
    let other = dir.file("b.txt", b"two\n");
    let before = ids(&w);
    w.ui.compare_files(FileRef::here(&path), FileRef::here(&other));
    let both = fresh(&w, &before).save(&w.ui).unwrap();
    assert_eq!(both.data.get("view").map(String::as_str), Some("compare"));
    assert_eq!(both.data.get("old-path"), Some(&path.to_string_lossy().into_owned()));
    assert_eq!(both.data.get("new-path"), Some(&other.to_string_lossy().into_owned()));
    // A file that is open is never opened a second time to be changed: two tabs would be two texts of it.
    let open_now = ids(&w);
    assert!(w.ui.restore_content(&kept).is_none());
    assert_eq!(ids(&w), open_now);
    // A comparison whose server is gone leaves nothing behind either.
    let mut lost = both.clone();
    lost.data.insert("new-host".into(), "a host that was removed".into());
    assert!(w.ui.restore_content(&lost).is_none());
    assert_eq!(ids(&w), open_now);
    // Opened again, a document is its file as it is on the disk: what was typed and never saved is nowhere.
    w.ui.close_pane(doc.id());
    w.ui.prompt_other();
    assert!(w.ui.document(doc.id()).is_none());
    let again = w.ui.restore_content(&kept).expect("opened again");
    let id = again.id().to_string();
    w.ui.add_content_tab(again);
    let again = w.ui.document(&id).unwrap();
    settled(&w, &again);
    assert_eq!(text(&w, &again), "one\n");
    assert!(!again.dirty());
}

#[test]
fn a_file_opened_only_to_read_comes_back_only_to_read() {
    let w = world();
    let dir = Folder::new();
    let path = dir.file("log.txt", b"one\n");
    let doc = open(&w, FileRef::here(&path), Open::Read);
    let kept = doc.save(&w.ui).unwrap();
    assert_eq!(kept.data.get("read").map(String::as_str), Some("1"));
    // Asked for to be changed, it opens beside the one that only reads it; asked for to be read, that one
    // is shown.
    w.ui.open_document(FileRef::here(&path), Open::Read);
    assert_eq!(ids(&w).len(), 1);
    let edited = open(&w, FileRef::here(&path), Open::Edit);
    assert_eq!(ids(&w).len(), 2);
    type_in(&w, &edited, "x");
    until(&w, "the change is known", || edited.dirty());
    w.ui.close_pane(edited.id());
    w.ui.prompt_other();
    w.ui.close_pane(doc.id());
    assert!(ids(&w).is_empty());
    let again = w.ui.restore_content(&kept).expect("opened again");
    let id = again.id().to_string();
    w.ui.add_content_tab(again);
    let again = w.ui.document(&id).unwrap();
    settled(&w, &again);
    type_in(&w, &again, "x");
    assert_eq!(text(&w, &again), "one\n", "nothing of it can be changed");
    assert!(!again.dirty());
}

// ---- settings and keys ----

#[test]
fn documents_follow_what_settings_says_of_them() {
    let w = world();
    let ui = &w.ui;
    let c = ui.editor_config();
    assert!(!c.word_wrap && c.line_numbers && c.insert_spaces);
    assert_eq!(c.tab_width, 4);
    assert!(ui.core.settings.bool("editor.open_files"));
    let dir = Folder::new();
    let first = open(&w, FileRef::here(&dir.file("first.txt", b"one\n")), Open::Edit);
    ui.set_setting("editor.word_wrap", "true");
    ui.set_setting("editor.line_numbers", "false");
    ui.set_setting("editor.insert_spaces", "false");
    ui.set_setting("editor.tab_width", "8");
    let c = ui.editor_config();
    assert!(c.word_wrap && !c.line_numbers && !c.insert_spaces);
    assert_eq!(c.tab_width, 8);
    // The one that was open stops numbering its lines at once, and keeps the rest as it started.
    let had = first.with_editor(ui, |e| (e.editor().config.line_numbers, e.editor().config.word_wrap));
    assert_eq!(had, Some((false, false)));
    let next = open(&w, FileRef::here(&dir.file("next.txt", b"two\n")), Open::Edit);
    let has = next.with_editor(ui, |e| (e.editor().config.line_numbers, e.editor().config.word_wrap));
    assert_eq!(has, Some((false, true)));
    // They have a page of their own in Settings.
    ui.go("settings");
    let at = crate::nav::pages().position(|p| p.label == "Documents").expect("a page");
    ui.api().set_setting_group(at as i32);
    ui.refresh_settings();
    let keys: Vec<String> = ui.api().get_settings().iter().map(|s| s.key.to_string()).collect();
    for key in [
        "editor.open_files",
        "editor.word_wrap",
        "editor.line_numbers",
        "editor.tab_width",
        "editor.insert_spaces",
    ] {
        assert!(keys.contains(&key.to_string()), "{key} is on the page: {keys:?}");
    }
}

#[test]
fn a_document_s_keys_are_the_ones_keyboard_shortcuts_lists() {
    use shellglow_core::shortcuts::{ACTIONS, Scope};
    use shellglow_editor::actions::Chord;
    let w = world();
    let ui = &w.ui;
    let dir = Folder::new();
    let path = dir.file("a.txt", b"one\n");
    let doc = open(&w, FileRef::here(&path), Open::Edit);
    let does = |keys: &str| {
        let chord = Chord::parse(keys).unwrap_or_else(|| panic!("{keys} are keys"));
        doc.with_editor(ui, |e| e.actions.action_for(&chord).map(str::to_string)).flatten()
    };
    for a in ACTIONS.iter().filter(|a| a.scope == Scope::Document) {
        let Some(keys) = ui.core.shortcuts().keys(a.id) else { continue };
        let own = if a.id == "editor.close" { "doc.close" } else { a.id };
        assert_eq!(does(&keys.to_string()).as_deref(), Some(own), "{keys}");
    }
    // A key the app does something with in the window never reaches a document, so it isn't called the
    // document's either.
    for a in ACTIONS.iter().filter(|a| matches!(a.scope, Scope::Window | Scope::Terminals)) {
        if let Some(keys) = ui.core.shortcuts().keys(a.id) {
            assert_eq!(does(&keys.to_string()), None, "{keys} are for {}", a.id);
        }
    }
    // Changed in Settings, the documents that are open go by the new keys at once.
    ui.shortcut_record("editor.save");
    assert!(ui.shortcut_hear("s", true, true, false, false));
    ui.shortcut_save(false);
    assert_eq!(ui.core.shortcuts().keys("editor.save").map(|c| c.to_string()).as_deref(), Some("Ctrl+Alt+S"));
    assert_eq!(does("Ctrl+Alt+S").as_deref(), Some("editor.save"));
    assert_eq!(does("Ctrl+S"), None);
    // A key the window takes for itself is no longer the document's, and is again once the window gives
    // it back.
    assert_eq!(does("Ctrl+L").as_deref(), Some("editor.select_line"));
    ui.shortcut_record("app.palette");
    assert!(ui.shortcut_hear("l", true, false, false, false));
    ui.shortcut_save(false);
    assert_eq!(ui.core.shortcuts().keys("app.palette").map(|c| c.to_string()).as_deref(), Some("Ctrl+L"));
    assert_eq!(does("Ctrl+L"), None, "the window has it now");
    ui.shortcut_reset("app.palette");
    assert_eq!(does("Ctrl+L").as_deref(), Some("editor.select_line"), "given back");
    // And one opened afterwards starts with them.
    let other = open(&w, FileRef::here(&dir.file("b.txt", b"two\n")), Open::Edit);
    let chord = Chord::parse("Ctrl+Alt+S").unwrap();
    let found = other.with_editor(ui, |e| e.actions.action_for(&chord).map(str::to_string)).flatten();
    assert_eq!(found.as_deref(), Some("editor.save"));
}

#[test]
fn keys_pressed_in_a_document_do_what_they_do_in_documents() {
    let w = world();
    let ui = &w.ui;
    let dir = Folder::new();
    let (doc, path) = changed(&w, &dir, "a.txt");
    let id = doc.id().to_string();
    // With the keyboard in the text, the document's own keys are left to the editor, which has them.
    ui.typing_in(&id, true);
    assert!(!ui.shortcut("s", true, false, false, false));
    assert!(doc.dirty());
    // The keys that find in a terminal find in the document.
    assert!(ui.shortcut("f", true, false, true, false));
    // While the pane only shows (the keyboard is on a tab, say) its keys are done all the same.
    ui.typing_in(&id, false);
    assert!(ui.shortcut("s", true, false, false, false));
    until(&w, "it is saved", || !doc.dirty());
    assert_eq!(std::fs::read(&path).unwrap(), b"xone\n");
    // Closing with its key asks what closing a tab asks.
    type_in(&w, &doc, "y");
    until(&w, "the change is known", || doc.dirty());
    assert!(ui.shortcut("w", true, false, false, false));
    a_while(&w);
    assert_eq!(asked(&w).as_deref(), Some("Save the changes to a.txt?"));
    // While a question is asked, keys are the question's.
    assert!(!ui.shortcut("s", true, false, false, false));
    ui.prompt_done(false);
    assert!(ui.document(&id).is_some());
    // On another page a document's keys mean nothing.
    ui.go("hosts");
    assert!(!ui.shortcut("s", true, false, false, false));
    assert!(doc.dirty());
}

/// It is out of sight once its page is left.
#[test]
fn a_document_has_the_keyboard_though_a_dialog_was_left_open_on_another_page() {
    let w = world();
    let dir = Folder::new();
    let doc = open(&w, FileRef::here(&dir.file("a.txt", b"one\n")), Open::Edit);
    assert!(has_keyboard(&w.ui, doc.id(), "a.txt"));
    w.ui.go("forwards");
    w.ui.api().set_forward_open(true);
    assert!(!has_keyboard(&w.ui, doc.id(), "a.txt"));
    w.ui.pick_tab(0);
    assert!(has_keyboard(&w.ui, doc.id(), "a.txt"));
}

#[test]
fn the_keys_that_move_through_text_stay_the_text_s() {
    use crate::keys::moves_in_text;
    use shellglow_core::shortcuts::Chord;
    for keys in ["Left", "Ctrl+Right", "Ctrl+Shift+Left", "Shift+Home", "Ctrl+End", "PageDown", "Shift+Up"] {
        assert!(moves_in_text(Chord::parse(keys).unwrap()), "{keys}");
    }
    for keys in ["Alt+Shift+Up", "Alt+Left", "Ctrl+S", "Ctrl+Tab", "F5", "Ctrl+Shift+W"] {
        assert!(!moves_in_text(Chord::parse(keys).unwrap()), "{keys}");
    }
}

#[test]
fn the_palette_lists_what_the_document_in_front_can_do() {
    let w = world();
    let dir = Folder::new();
    let (doc, _path) = changed(&w, &dir, "a.txt");
    let can: Vec<&str> = doc.actions(&w.ui).iter().map(|a| a.id).collect();
    assert_eq!(
        can,
        ["save", "save-as", "reload", "find", "replace", "go-to-line", "compare", "bytes", "outside"]
    );
    let titles: Vec<String> = doc.actions(&w.ui).iter().map(|a| a.title.clone()).collect();
    assert!(titles.iter().all(|t| !t.is_empty()), "{titles:?}");
    // One that has no file yet can't be read again, compared with it, or opened elsewhere.
    let before = ids(&w);
    w.ui.new_document();
    let untitled = fresh(&w, &before);
    let can: Vec<&str> = untitled.actions(&w.ui).iter().map(|a| a.id).collect();
    assert_eq!(can, ["save", "save-as", "find", "replace", "go-to-line"]);
}

#[test]
fn the_palette_finds_a_new_document_and_what_the_one_in_front_can_do() {
    let w = world();
    let found = |text: &str| -> Vec<(String, String)> {
        w.ui.palette_search("");
        w.ui.palette_search(text);
        w.ui.api().get_palette().iter().map(|r| (r.title.to_string(), r.detail.to_string())).collect()
    };
    assert_eq!(found("open a file to edit").first().map(|r| r.0.as_str()), Some("Open a file to edit"));
    // By what another program calls it, too.
    assert!(found("notepad").iter().any(|r| r.0 == "New document"), "{:?}", found("notepad"));
    let before = ids(&w);
    assert_eq!(found("new document").first().map(|r| r.0.as_str()), Some("New document"));
    w.ui.palette_run(0);
    let doc = fresh(&w, &before);
    assert_eq!((doc.view(), doc.file().is_none()), (View::Text, true));
    // What the document in front can do is found by its name, and done.
    type_in(&w, &doc, "kept");
    let rows = found("go to line");
    assert!(rows.iter().any(|r| r.0 == "Go to line" && r.1 == doc.title(&w.ui)), "{rows:?}");
    // Nothing of a document is offered while the app is locked: there is nothing to open one in.
    w.ui.core.create_vault(&shellglow_core::secret::Secret::new(MASTER)).unwrap();
    w.ui.pin_offered.set(true);
    w.ui.core.lock();
    w.ui.cover(true);
    let open = w.ui.documents_open().len();
    w.ui.action("new-document");
    assert_eq!(w.ui.documents_open().len(), open);
}

/// The editor's parts keep their translations beside their own code, and the window is built with both
/// (build.rs): a comparison says everything in the person's language, the editor's own words included.
#[test]
fn the_editor_s_own_words_are_in_the_person_s_language_too() {
    use i_slint_backend_testing::ElementHandle;
    use slint::ComponentHandle;
    let w = world();
    let ui = &w.ui;
    ui.app.window().set_size(slint::PhysicalSize::new(1280, 900));
    ui.app.show().unwrap();
    let dir = Folder::new();
    let (a, b) = (dir.file("a.txt", b"one\n"), dir.file("b.txt", b"two\n"));
    let before = ids(&w);
    ui.compare_files(FileRef::here(&a), FileRef::here(&b));
    let both = fresh(&w, &before);
    assert_eq!(both.with_diff(ui, |d| d.view().hunks), Some(1));
    let said = |label: &str| ElementHandle::find_by_accessible_label(&ui.app, label).count();
    assert!(said("Swap sides") > 0 && said("Next change") > 0, "the comparison is in the window");
    slint::select_bundled_translation("fr").unwrap();
    // The pane's own line, which is the app's, and the comparison's, which is the editor's.
    let (app, editor) = (said("Inverser les côtés"), said("Modification suivante"));
    slint::select_bundled_translation("en").unwrap();
    assert!(app > 0, "the app's words are translated");
    assert!(editor > 0, "the editor's words are translated");
}

#[test]
fn help_opens_at_the_page_about_the_file_in_front() {
    let w = world();
    let ui = &w.ui;
    let dir = Folder::new();
    let at = || crate::help::section_for(&ui.help_place());
    let (_doc, path) = changed(&w, &dir, "a.txt");
    assert_eq!(at(), "files-edit");
    let before = ids(&w);
    ui.open_document(FileRef::here(&path), Open::Bytes);
    fresh(&w, &before);
    assert_eq!(at(), "files-edit");
    let before = ids(&w);
    ui.compare_files(FileRef::here(&path), FileRef::here(&dir.file("b.txt", b"two\n")));
    fresh(&w, &before);
    assert_eq!(at(), "files-compare");
    // On another page the file is not what is being looked at.
    ui.go("hosts");
    assert_eq!(at(), "hosts");
}
