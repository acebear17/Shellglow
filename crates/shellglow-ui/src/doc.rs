// SPDX-License-Identifier: GPL-3.0-only
//! Documents in panes (ADR 0055): a file's text to edit, two files side by side, or a file's bytes.
//!
//! The editing, the comparing and the bytes are `shellglow-editor`'s and are drawn by `shellglow-editor-ui`.
//! This is what makes them a part of the workspace: a kind of pane content (`content.rs`) whose session lives
//! in the hub of the window its pane is in (`hubs.rs`), opened from the Files page, the command palette and
//! the command line, saved through the same files and rules as everything else, and closed the way every tab
//! is closed.
//!
//! Three rules hold everywhere here. A file is open for editing once: opening it again shows the tab it is
//! in. Nothing unsaved is ever written to this computer's disk, so there is no recovery copy and a workspace
//! keeps only where a document's file is. And while Shellglow is locked a document's session is in no window
//! at all, so nothing of it is drawn and nothing reaches it.

use crate::content::{AfterSave, Closing, Content, ContentAction, Ending};
use crate::docfs::{FsProvider, name_of};
use crate::hubs::{Heard, Session, Sessions};
use crate::ui::Ui;
use crate::{DocData, PaneRow};
use shellglow_core::fs::FileSystem;
use shellglow_core::model::Id;
use shellglow_core::workspace::SavedPane;
use shellglow_editor::actions::{Action, ActionRegistry, Chord, ids};
use shellglow_editor::config::EditorConfig;
use shellglow_editor::diff::DiffOptions;
use shellglow_editor::document::{Document, OpenError, OpenOptions};
use shellglow_editor::encoding::Encoding;
use shellglow_editor::language::LanguageServices;
use shellglow_editor::provider::{DocumentProvider, LocalFileProvider};
use shellglow_editor::syntax::LanguageRegistry;
use shellglow_editor_ui::clipboard::{Clipboard, ClipboardError};
use shellglow_editor_ui::diff_session::{DiffSession, DiffSide};
use shellglow_editor_ui::hex_session::{HexSession, ProviderBytes};
use shellglow_editor_ui::session::{EditorSession, SessionEvent, SessionOptions};
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::Receiver;

/// The kind documents are registered as: of their panes' rows and of their saved panes.
pub const KIND: &str = "document";

/// The app's own action that closes the pane, in the editor's list of actions.
const CLOSE: &str = "doc.close";
/// Shows the file's bytes instead of its text.
const BYTES: &str = "doc.bytes";
/// Opens the file in the program the system has for it.
const OUTSIDE: &str = "doc.outside";

/// What a document's pane shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Text,
    Compare,
    Bytes,
}

/// How a file is opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Open {
    /// Its text, to change.
    Edit,
    /// Its text, only to read.
    Read,
    /// Its bytes.
    Bytes,
}

/// A file somewhere: on this computer, or among the files of a server.
#[derive(Clone)]
pub struct FileRef {
    /// The saved host whose file it is. None: this computer's, or a server's that isn't saved.
    pub host: Option<Id>,
    /// The server's files while they are open. None for this computer's, and for a saved host's until they
    /// are asked for.
    pub files: Option<Arc<dyn FileSystem>>,
    /// What the server is called. Empty for this computer.
    pub label: String,
    /// On a server its path there, with `/`. On this computer the system's own path, as it can be shown.
    pub path: String,
    /// On this computer, the path as the system has it: a name that isn't valid text can't be written in
    /// `path`, and the file is read and written by this one.
    pub native: Option<PathBuf>,
}

impl FileRef {
    /// A file of this computer.
    pub fn here(path: &Path) -> Self {
        Self {
            host: None,
            files: None,
            label: String::new(),
            path: path.to_string_lossy().into_owned(),
            native: Some(path.to_path_buf()),
        }
    }
    /// A file of a server whose files are open.
    pub fn there(host: Option<Id>, files: Arc<dyn FileSystem>, label: &str, path: &str) -> Self {
        Self { host, files: Some(files), label: label.into(), path: path.into(), native: None }
    }
    /// A file of this computer, as the system names it.
    pub fn local(&self) -> PathBuf {
        self.native.clone().unwrap_or_else(|| PathBuf::from(&self.path))
    }
    /// Its place can be written down and found again by what is written. Not so for a file of this computer
    /// whose name isn't valid text: what would be written is the name of another file, or of none.
    fn can_be_kept(&self) -> bool {
        self.native.as_ref().is_none_or(|path| path.to_str().is_some())
    }
    pub fn is_here(&self) -> bool {
        self.host.is_none() && self.files.is_none()
    }
    pub fn name(&self) -> String {
        if self.is_here() {
            let name = Path::new(&self.path).file_name().map(|n| n.to_string_lossy().into_owned());
            return name.unwrap_or_else(|| self.path.clone());
        }
        name_of(&self.path)
    }
    /// What a tab says: the name, and whose it is when it isn't this computer's. Two files of one name on two
    /// servers are told apart by it.
    pub fn title(&self) -> String {
        if self.is_here() { self.name() } else { FsProvider::title(&self.label, &self.path) }
    }
    /// Where it is, in full.
    pub fn location(&self) -> String {
        if self.is_here() { self.path.clone() } else { FsProvider::location(&self.label, &self.path) }
    }
    /// What tells it from every other file: the same file reached twice has one key.
    pub fn key(&self) -> String {
        if self.is_here() {
            // A name that isn't valid text is told from every other by its bytes, which `path` has lost.
            let path = match self.native.as_ref().filter(|path| path.to_str().is_none()) {
                Some(odd) => format!("{odd:?}"),
                None => self.path.clone(),
            };
            // Windows takes either slash and tells no capital from a small letter. Elsewhere a backslash is
            // a letter of a name like any other: `a\b` and `a/b` are two files.
            return format!(
                "here:{}",
                if cfg!(windows) { path.replace('\\', "/").to_lowercase() } else { path }
            );
        }
        let place = match (&self.host, &self.files) {
            (Some(host), _) => format!("host:{host}"),
            (None, Some(files)) => files.identity(),
            (None, None) => String::new(),
        };
        format!("{place}:{}", self.path)
    }
    /// What reads and writes it for the editor: for its text, or (`bytes`) only for parts of it.
    fn provider(&self, ui: &Ui, config: &EditorConfig, bytes: bool) -> Arc<dyn DocumentProvider> {
        if self.is_here() {
            return Arc::new(LocalFileProvider::new(self.local()));
        }
        let limit = usize::try_from(config.large_files.max_text_bytes).unwrap_or(usize::MAX);
        let provider = FsProvider::new(
            ui.core.clone(),
            self.host.clone(),
            self.files.clone(),
            &self.label,
            &self.path,
            limit,
        );
        Arc::new(if bytes { provider.for_bytes() } else { provider })
    }
}

/// One side of a comparison.
#[derive(Clone)]
pub enum Side {
    /// A file as it is kept, read when the comparison is made, in this encoding when one is named.
    File { file: FileRef, encoding: Option<Encoding>, title: String },
    /// Text that is nowhere but in memory: what a document holds and hasn't saved.
    Text { title: String, place: String, name: String, text: Arc<str> },
}

impl Side {
    pub fn file(file: FileRef) -> Self {
        let title = file.title();
        Side::File { file, encoding: None, title }
    }
    fn title(&self) -> &str {
        match self {
            Side::File { title, .. } | Side::Text { title, .. } => title,
        }
    }
    fn place(&self) -> String {
        match self {
            Side::File { file, .. } => file.location(),
            Side::Text { place, .. } => place.clone(),
        }
    }
    fn name(&self) -> String {
        match self {
            Side::File { file, .. } => file.name(),
            Side::Text { name, .. } => name.clone(),
        }
    }
}

/// Why a side of a comparison couldn't be read: what it is called, and what went wrong.
enum NotRead {
    Binary(String),
    TooLarge(String),
    Other(String, String),
}

/// The clipboard documents copy to and paste from: the app's own, as everywhere else in it.
struct AppClipboard;

impl Clipboard for AppClipboard {
    fn get(&mut self) -> Option<String> {
        crate::outside::clipboard()
    }
    fn set(&mut self, text: &str) -> Result<(), ClipboardError> {
        if crate::outside::set_clipboard(text) { Ok(()) } else { Err(ClipboardError::default()) }
    }
}

/// One document's pane.
pub struct Doc {
    id: Id,
    view: Cell<View>,
    /// The file it shows. None for a document that was never saved, and for a comparison.
    file: RefCell<Option<FileRef>>,
    /// What it is called while it has no file.
    name: RefCell<String>,
    /// What a comparison shows, old side first.
    sides: RefCell<Option<[Side; 2]>>,
    /// Its session while no window has it: before its pane is first drawn, and while the app is locked.
    parked: RefCell<Option<Session>>,
    /// The window whose hub has its session.
    at: Cell<Option<u32>>,
    /// The app is locked.
    covered: Cell<bool>,
    /// It was opened only to be read: nothing of it can be changed.
    read_only: Cell<bool>,
    dirty: Cell<bool>,
    /// The text its revision was last asked of, as the editor numbers texts and the changes to each, and the
    /// number that was given for it.
    revised: Cell<((u64, u64), u64)>,
    /// A comparison's files are being read.
    busy: Cell<bool>,
    /// Why there is nothing to show.
    note: RefCell<String>,
    /// What waits to hear whether the document was saved.
    waiting: RefCell<Option<AfterSave>>,
    /// Where a save under another name is going, until it got there.
    going_to: RefCell<Option<FileRef>>,
    /// Which reading of a comparison's files is the newest: an older one that arrives late is dropped.
    reading: Cell<u32>,
    /// Where what was read of a comparison's files arrives, from the thread that read them.
    arriving: RefCell<Option<Receiver<Read>>>,
    /// The script of the library it shows, with how its run stands (`scripts.rs`). None for any other document.
    pub(crate) script: RefCell<Option<crate::scripts::Link>>,
}

/// What a reading of a comparison's two files came to: which reading it was, and each side.
type Read = (u32, Vec<Result<Document, NotRead>>);

/// The documents that are open, and what all of them share.
#[derive(Default)]
pub struct Documents {
    /// The editor's parts of each window, by the window's number.
    hubs: RefCell<BTreeMap<u32, Rc<dyn Sessions>>>,
    open: RefCell<BTreeMap<Id, Rc<Doc>>>,
    made: Cell<u64>,
    /// The file chosen to compare another with.
    compare_first: RefCell<Option<FileRef>>,
    languages: OnceCell<Arc<LanguageRegistry>>,
    services: OnceCell<Arc<LanguageServices>>,
}

impl Documents {
    fn languages(&self) -> Arc<LanguageRegistry> {
        self.languages.get_or_init(|| Arc::new(LanguageRegistry::builtin())).clone()
    }
    /// What the editor knows about a language beyond its colours. For Lua: what is wrong with the text, found
    /// without running it, and in a script of the library what Shellglow lets a script call.
    fn services(&self, ui: &Ui) -> Arc<LanguageServices> {
        let made = || {
            let shared = ui.scripts.shared.clone();
            let api = Arc::new(crate::scripts::LuaApi::new(shared.clone()));
            let mut services = LanguageServices::new();
            services.register_diagnostics("lua", Arc::new(crate::scripts::LuaProblems(shared)));
            services.register_completion("lua", api.clone());
            services.register_signature("lua", api.clone());
            services.register_hover("lua", api);
            Arc::new(services)
        };
        self.services.get_or_init(made).clone()
    }
    /// A window's editor parts are there: its documents are drawn by them from now on.
    pub fn window_opened(&self, win: u32, hub: Rc<dyn Sessions>) {
        self.hubs.borrow_mut().insert(win, hub);
    }
    /// A window is gone: nothing is drawn by its editor parts any more.
    fn window_closed(&self, win: u32) {
        self.hubs.borrow_mut().remove(&win);
    }
    fn hub(&self, win: u32) -> Option<Rc<dyn Sessions>> {
        self.hubs.borrow().get(&win).cloned()
    }
    fn all(&self) -> Vec<Rc<Doc>> {
        self.open.borrow().values().cloned().collect()
    }
}

impl Doc {
    fn new(ui: &Ui, view: View, session: Option<Session>) -> Rc<Self> {
        let made = ui.documents.made.get() + 1;
        ui.documents.made.set(made);
        let doc = Rc::new(Self {
            id: format!("doc-{made}"),
            view: Cell::new(view),
            file: RefCell::default(),
            name: RefCell::default(),
            sides: RefCell::default(),
            parked: RefCell::new(session),
            at: Cell::new(None),
            covered: Cell::new(false),
            read_only: Cell::new(false),
            dirty: Cell::new(false),
            revised: Cell::default(),
            busy: Cell::new(false),
            note: RefCell::default(),
            waiting: RefCell::default(),
            going_to: RefCell::default(),
            reading: Cell::new(0),
            arriving: RefCell::default(),
            script: RefCell::default(),
        });
        ui.documents.open.borrow_mut().insert(doc.id.clone(), doc.clone());
        doc
    }

    pub fn view(&self) -> View {
        self.view.get()
    }
    /// The file it shows, when it shows one.
    pub fn file(&self) -> Option<FileRef> {
        self.file.borrow().clone()
    }

    /// The hub that has its session, when one has.
    fn hub(&self, ui: &Ui) -> Option<Rc<dyn Sessions>> {
        self.at.get().and_then(|win| ui.documents.hub(win))
    }

    /// Puts the session in the window its pane is in. A pane dragged to another window takes it along.
    fn settle(&self, ui: &Ui) {
        if self.covered.get() {
            return;
        }
        // In no tab (not yet, or no longer): there is no window to draw it in.
        let Some(want) = ui.pane_win(&self.id) else { return };
        if self.at.get() == Some(want) {
            return;
        }
        let Some(to) = ui.documents.hub(want) else { return };
        let session = match self.hub(ui) {
            Some(from) => from.take(&self.id),
            None => self.parked.borrow_mut().take(),
        };
        if let Some(session) = session {
            to.put(&self.id, session);
            self.at.set(Some(want));
        }
    }

    /// Takes the session out of its window, to keep here.
    fn park(&self, ui: &Ui) {
        if let Some(session) = self.hub(ui).and_then(|hub| hub.take(&self.id)) {
            *self.parked.borrow_mut() = Some(session);
        }
        self.at.set(None);
    }

    /// Uses the editor, when the pane shows text and a window has it.
    pub fn with_editor<R>(&self, ui: &Ui, f: impl FnOnce(&mut EditorSession) -> R) -> Option<R> {
        self.hub(ui)?.with_editor(&self.id, f)
    }

    /// Does one of the editor's actions, by its id. False when there was nothing to do it.
    fn run(&self, ui: &Ui, action: &str) -> bool {
        self.with_editor(ui, |e| e.run(action)).unwrap_or(false)
    }

    /// The script it shows, while a run of it has not ended.
    pub(crate) fn busy_script(&self) -> Option<String> {
        self.script.borrow().as_ref().filter(|link| link.busy).map(|link| link.id.clone())
    }

    fn label(&self, ui: &Ui) -> String {
        if let Some(link) = self.script.borrow().as_ref() {
            return if link.title.is_empty() {
                ui.script_word("a-script", "", "")
            } else {
                link.title.clone()
            };
        }
        match self.view.get() {
            View::Compare => {
                let sides = self.sides.borrow();
                match sides.as_ref() {
                    Some([old, new]) => format!("{} ↔ {}", old.title(), new.title()),
                    None => String::new(),
                }
            }
            View::Text | View::Bytes => match self.file.borrow().as_ref() {
                Some(file) => file.title(),
                None if self.name.borrow().is_empty() => ui.say("doc-untitled", "", ""),
                None => self.name.borrow().clone(),
            },
        }
    }

    // ---- what the editor said ----

    fn heard(self: &Rc<Self>, ui: &Rc<Ui>, event: SessionEvent) {
        match event {
            SessionEvent::DirtyChanged(dirty) => {
                self.dirty.set(dirty);
                ui.content_renamed(&self.id);
            }
            SessionEvent::Saved => self.saved(ui),
            SessionEvent::Opened => {
                self.dirty.set(false);
                ui.content_renamed(&self.id);
                ui.script_read(self);
            }
            SessionEvent::NewRequested => ui.new_document(),
            SessionEvent::OpenRequested => ui.pick_document(),
            // A script is saved under another name in the library, not in a folder of this computer.
            SessionEvent::SaveAsRequested if self.script.borrow().is_some() => ui.script_save_as(self),
            SessionEvent::SaveAsRequested => self.ask_where(ui),
            // The editor's own question about closing isn't used, except after a save it was asked to
            // close behind: then this is its answer.
            SessionEvent::CloseRequested => self.answer(ui, true),
            SessionEvent::CloseCancelled => self.answer(ui, false),
            // In its place, unless something was typed here meanwhile: then beside it, and that is kept.
            SessionEvent::HexRequested(_) if self.dirty.get() => self.asked(ui, BYTES),
            SessionEvent::HexRequested(provider) => self.show_bytes(ui, provider),
            SessionEvent::Action(action) => self.asked(ui, &action),
            SessionEvent::TextChanged(_)
            | SessionEvent::OpenLocation(_)
            | SessionEvent::RecoveryChanged { .. } => {}
        }
    }

    fn saved(&self, ui: &Rc<Ui>) {
        // Saved under another name: that file is the document's from now on.
        let now = self.with_editor(ui, |e| e.document().location().map(str::to_string)).flatten();
        let went = self.going_to.borrow_mut().take();
        if let Some(to) = went
            && now.as_deref() == Some(to.location().as_str())
        {
            *self.file.borrow_mut() = Some(to);
        }
        self.dirty.set(self.with_editor(ui, |e| e.document().is_dirty()).unwrap_or(false));
        ui.content_renamed(&self.id);
        ui.remember_open();
    }

    fn answer(&self, ui: &Rc<Ui>, saved: bool) {
        let waiting = self.waiting.borrow_mut().take();
        if let Some(then) = waiting {
            then(ui, saved);
        }
    }

    fn asked(self: &Rc<Self>, ui: &Rc<Ui>, action: &str) {
        match action {
            ids::COMPARE => self.compare_with_saved(ui),
            CLOSE => ui.close_pane(&self.id),
            BYTES => {
                if let Some(file) = self.file() {
                    ui.open_document(file, Open::Bytes);
                }
            }
            OUTSIDE => {
                if let Some(file) = self.file() {
                    ui.open_in_program(&file);
                }
            }
            // A script's own: run it, stop it, copy it.
            other => {
                ui.script_asked(self, other);
            }
        }
    }

    /// The document needs a place: the system's own window asks for one on this computer.
    fn ask_where(self: &Rc<Self>, ui: &Rc<Ui>) {
        // A test has no person to answer the system's window: it says where itself ([`Doc::save_here`]).
        if cfg!(test) {
            return;
        }
        // A server's file is offered under its own name: what the document calls it also says whose it is.
        let name = match self.file() {
            Some(file) => file.name(),
            None => self.with_editor(ui, |e| e.document().name().to_string()).unwrap_or_default(),
        };
        let id = self.id.clone();
        // Someone waits for this answer (a close, a quit): it is taken even when the window that asked is gone
        // by then, its tab having been dragged to another.
        ui.spawn_kept(async move { crate::outside::pick_save(&name).await }, move |ui, chosen| {
            let Some(doc) = ui.document(&id) else { return };
            match chosen {
                Some(path) => doc.save_here(ui, &path),
                None => doc.not_saved(ui),
            }
        });
    }

    /// Uses the editor wherever it is kept: in a window, or out of them all while the app is locked.
    pub(crate) fn with_editor_kept<R>(&self, ui: &Ui, f: impl FnOnce(&mut EditorSession) -> R) -> Option<R> {
        if let Some(Session::Editor(editor)) = self.parked.borrow_mut().as_mut() {
            return Some(f(editor));
        }
        self.with_editor(ui, f)
    }

    /// Reads the editor wherever it is kept, as it is at this moment. Nothing is taken in and nothing is heard
    /// because of it: what several documents say, one after another, is how they all are at one time.
    fn look<R>(&self, ui: &Ui, f: impl FnOnce(&EditorSession) -> R) -> Option<R> {
        if let Some(Session::Editor(editor)) = self.parked.borrow().as_ref() {
            return Some(f(editor));
        }
        self.hub(ui)?.look_at_editor(&self.id, f)
    }

    /// A save that was asked for isn't going to happen: no place was given, or it can't be done now. Whatever
    /// waited for it hears so, and a close that was to follow it doesn't.
    fn not_saved(&self, ui: &Rc<Ui>) {
        *self.going_to.borrow_mut() = None;
        self.with_editor_kept(ui, EditorSession::save_cancelled);
        self.answer(ui, false);
    }

    /// The file with this key is this document's to change: it is its own, or the one it is being saved to
    /// under another name (also while a save there that failed can still be tried again).
    fn edits(&self, ui: &Ui, key: &str) -> bool {
        if self.view.get() != View::Text || self.read_only.get() {
            return false;
        }
        if self.file.borrow().as_ref().is_some_and(|f| f.key() == key) {
            return true;
        }
        let Some(to) = self.going_to.borrow().clone().filter(|to| to.key() == key) else { return false };
        let place = to.location();
        self.with_editor_kept(ui, |e| e.saving_to() == Some(place.as_str())).unwrap_or(false)
    }

    /// Saves under a name on this computer. A file that is open to be changed in another tab, or being saved
    /// to from one, is never written from here.
    pub fn save_here(&self, ui: &Rc<Ui>, path: &Path) {
        let to = FileRef::here(path);
        if !to.can_be_kept() {
            // The editor names in text the place it saves to: a name that isn't valid text would be read as
            // another file's.
            ui.toast(&ui.say("fail", &to.name(), ""), 2);
            return self.not_saved(ui);
        }
        let key = to.key();
        let taken = ui.documents.all().iter().any(|d| d.id != self.id && d.edits(ui, &key));
        if taken {
            ui.toast(&ui.say("doc-open-elsewhere", &to.name(), ""), 1);
            return self.not_saved(ui);
        }
        match self.with_editor(ui, |e| e.busy()) {
            // Locked since the place was asked for: nothing is saved behind the lock.
            None => return self.not_saved(ui),
            // The editor does one thing at a time with its file, and would let this one go without a word.
            Some(true) => {
                ui.toast(&ui.say("doc-busy", &self.label(ui), ""), 1);
                return self.not_saved(ui);
            }
            Some(false) => {}
        }
        let place = to.location();
        *self.going_to.borrow_mut() = Some(to);
        self.with_editor(ui, |e| e.save_as(Arc::new(LocalFileProvider::new(path.to_path_buf())), &place));
    }

    /// The file isn't text: the pane shows its bytes instead.
    fn show_bytes(&self, ui: &Rc<Ui>, provider: Arc<dyn DocumentProvider>) {
        let title = self.label(ui);
        let Some(bytes) = HexSession::new(&title, Arc::new(ProviderBytes(provider)), &ui.editor_config())
        else {
            return;
        };
        let Some(hub) = self.hub(ui) else { return };
        if let Some(Session::Editor(mut old)) = hub.take(&self.id) {
            old.clear_sensitive();
        }
        self.view.set(View::Bytes);
        self.dirty.set(false);
        hub.put(&self.id, Session::Hex(Box::new(bytes)));
        ui.content_renamed(&self.id);
    }

    // ---- comparing ----

    /// Shows what is kept of this document's file beside what is here now. Nothing is changed by it.
    fn compare_with_saved(&self, ui: &Rc<Ui>) {
        let Some(file) = self.file() else { return };
        let Some(snapshot) = self.with_editor(ui, |e| e.document().snapshot()) else { return };
        let old = Side::File {
            title: ui.say("doc-as-saved", &file.title(), ""),
            encoding: Some(snapshot.format.encoding),
            file: file.clone(),
        };
        let new = Side::Text {
            title: ui.say("doc-as-here", &file.title(), ""),
            place: file.location(),
            name: file.name(),
            text: snapshot.text.to_string().into(),
        };
        ui.compare(old, new);
    }

    /// Reads both sides of a comparison again, off the window's thread, and shows them when they are there.
    fn read_sides(self: &Rc<Self>, ui: &Rc<Ui>) {
        let Some(sides) = self.sides.borrow().clone() else { return };
        let config = ui.editor_config();
        let run = self.reading.get().wrapping_add(1);
        self.reading.set(run);
        self.busy.set(true);
        self.note.borrow_mut().clear();
        if let Some(hub) = self.hub(ui) {
            hub.take(&self.id);
        }
        *self.parked.borrow_mut() = None;
        self.at.set(None);
        ui.touch_pane(&self.id);
        let sources = sides.map(|side| match side {
            Side::File { file, encoding, .. } => {
                let options = OpenOptions {
                    encoding,
                    limits: config.large_files,
                    read_only: true,
                    ..OpenOptions::default()
                };
                (file.title(), Ok((file.provider(ui, &config, false), options)))
            }
            Side::Text { name, text, .. } => (name.clone(), Err((name, text))),
        });
        let (said, arriving) = std::sync::mpsc::channel();
        *self.arriving.borrow_mut() = Some(arriving);
        let read = move || {
            let mut documents = Vec::new();
            for (title, source) in sources {
                documents.push(match source {
                    Ok((provider, options)) => Document::open(provider, &options).map_err(|e| match e {
                        OpenError::Binary { .. } => NotRead::Binary(title),
                        OpenError::TooLarge { .. } => NotRead::TooLarge(title),
                        // What could be read of a file that isn't valid in its encoding is not compared: a
                        // difference shown there might not be one.
                        e => NotRead::Other(title, e.to_string()),
                    }),
                    Err((name, text)) => Ok(Document::from_text(name, &text)),
                });
            }
            // Left where the document finds it, then the window is woken to take it in.
            if said.send((run, documents)).is_ok() {
                let _ = slint::invoke_from_event_loop(|| crate::ui::with_ui(Ui::documents_take_in));
            }
        };
        if std::thread::Builder::new().name("compare".into()).spawn(read).is_err() {
            self.busy.set(false);
            *self.note.borrow_mut() = ui.say("fail", "", "");
            ui.touch_pane(&self.id);
        }
    }

    /// Takes in what a reading of the comparison's files came to, if one is done.
    fn take_read(&self, ui: &Rc<Ui>) {
        let read = self.arriving.borrow().as_ref().and_then(|r| r.try_recv().ok());
        if let Some((run, documents)) = read {
            self.sides_read(ui, run, documents);
        }
    }

    fn sides_read(&self, ui: &Rc<Ui>, run: u32, mut documents: Vec<Result<Document, NotRead>>) {
        if run != self.reading.get() {
            return;
        }
        self.busy.set(false);
        let (new, old) = (documents.pop(), documents.pop());
        let said = match (old, new) {
            (Some(Ok(old)), Some(Ok(new))) => self.show_sides(ui, old, new),
            (Some(Err(e)), _) | (_, Some(Err(e))) => Some(match e {
                NotRead::Binary(name) => ui.say("doc-compare-binary", &name, ""),
                NotRead::TooLarge(name) => ui.say("doc-compare-large", &name, ""),
                NotRead::Other(name, why) => ui.say("doc-compare-failed", &name, &why),
            }),
            _ => Some(ui.say("fail", "", "")),
        };
        *self.note.borrow_mut() = said.unwrap_or_default();
        ui.touch_pane(&self.id);
    }

    /// Makes the comparison of two texts that were read. Gives back what to say when it can't be made.
    fn show_sides(&self, ui: &Rc<Ui>, old: Document, new: Document) -> Option<String> {
        let sides = self.sides.borrow().clone()?;
        let [was, is] = &sides;
        let languages = ui.documents.languages();
        let first = {
            let text = new.text();
            let start = text.line_start(0);
            text.slice_string(start..text.line_end(0).min(start + 400))
        };
        let language = languages.detect(Some(&is.name()), &first).id.to_string();
        let session = DiffSession::new(
            DiffSide { title: was.title().to_string(), document: old, editable: false },
            DiffSide { title: is.title().to_string(), document: new, editable: false },
            DiffOptions::default(),
            &ui.editor_config(),
            &language,
            &languages,
            Box::new(AppClipboard),
        );
        let Some(session) = session else { return Some(ui.say("fail", "", "")) };
        *self.parked.borrow_mut() = Some(Session::Diff(Box::new(session)));
        self.at.set(None);
        self.settle(ui);
        None
    }
}

impl Content for Doc {
    fn id(&self) -> &str {
        &self.id
    }
    fn kind(&self) -> &'static str {
        KIND
    }
    fn title(&self, ui: &Ui) -> String {
        let label = self.label(ui);
        if self.dirty.get() { format!("● {label}") } else { label }
    }
    fn icon(&self) -> &'static str {
        if self.script.borrow().is_some() {
            return if self.busy_script().is_some() { "play" } else { "script" };
        }
        match self.view.get() {
            View::Text | View::Bytes => "file",
            View::Compare => "splitv",
        }
    }
    fn host(&self) -> Option<Id> {
        self.file.borrow().as_ref().and_then(|f| f.host.clone())
    }
    fn dirty(&self) -> bool {
        self.dirty.get()
    }
    fn revision(&self, ui: &Ui) -> u64 {
        // The editor counts the changes to each text, and a file that is read again is another text: its count
        // starts over. The two together never come back, so each pair has a number of its own here.
        let now = self.look(ui, |e| (e.document().epoch(), e.document().version())).unwrap_or_default();
        let (before, number) = self.revised.get();
        if now == before {
            return number;
        }
        self.revised.set((now, number + 1));
        number + 1
    }

    fn fill(&self, ui: &Ui, row: &mut PaneRow) {
        self.settle(ui);
        let place = match self.sides.borrow().as_ref() {
            Some([old, new]) => format!("{}  ↔  {}", old.place(), new.place()),
            None => String::new(),
        };
        row.doc = DocData {
            view: match self.view.get() {
                View::Text => 0,
                View::Compare => 1,
                View::Bytes => 2,
            },
            busy: self.busy.get(),
            note: self.note.borrow().as_str().into(),
            place: place.into(),
            sides: self.sides.borrow().is_some(),
        };
    }

    fn focus(&self, ui: &Ui, has: bool) {
        // Back at the keyboard: someone else may have changed the file meanwhile.
        if has && self.view.get() == View::Text {
            self.with_editor(ui, EditorSession::check_external);
        }
    }
    fn takes_text(&self) -> bool {
        self.view.get() == View::Text
    }
    fn shortcut(&self, ui: &Rc<Ui>, action: &str) -> bool {
        // Not while something is open over the panes: its keys are its own.
        let api = ui.api();
        if api.get_prompt_open() || api.get_menu_open() {
            return false;
        }
        // What the terminal's keys mean in a document: finding is finding in the document, and its text
        // gets bigger and smaller, not the terminals'. A comparison and a file's bytes have neither, and
        // the keys do nothing there rather than something to a terminal that isn't in front.
        let own = match action {
            "terminal.find" => ids::FIND,
            "terminal.bigger" => ids::ZOOM_IN,
            "terminal.smaller" => ids::ZOOM_OUT,
            // Closing is the pane's, whatever it shows.
            ids::CLOSE if self.view.get() != View::Text => {
                ui.close_pane(&self.id);
                return true;
            }
            // The document's own (the Documents part of the keyboard shortcuts): the editor has the same keys
            // and does them itself when they reach it. While the pane only shows, with the keyboard somewhere
            // else in the window, they are done from here.
            own if own.starts_with("editor.") || own.starts_with("script.") => {
                let typing = ui.state.borrow().typing_in.as_deref() == Some(self.id.as_str());
                if typing || self.view.get() != View::Text {
                    return false;
                }
                return self.run(ui, if own == ids::CLOSE { CLOSE } else { own });
            }
            _ => return false,
        };
        if self.view.get() == View::Text {
            self.run(ui, own);
        }
        true
    }

    fn closing(&self, ui: &Ui) -> Closing {
        // What the editor says now. The mark on the tab follows it one event after another, and the event before
        // this document's own can be the end of a save that a close was waiting for.
        let unsaved = self.look(ui, |e| e.document().is_dirty()).unwrap_or(self.dirty.get());
        if self.view.get() == View::Text && unsaved {
            let name = self.label(ui);
            return Closing::Unsaved {
                title: ui.say("doc-unsaved-title", &name, ""),
                name,
                text: ui.say("doc-unsaved-text", "", ""),
            };
        }
        self.ends(ui).map_or(Closing::Free, Closing::from)
    }
    fn ends(&self, ui: &Ui) -> Option<Ending> {
        // Closing the tab of a script that runs stops it: said first, since what a server did stays done.
        let which = self.script.borrow().as_ref().filter(|link| link.busy).map(|link| link.runs)?;
        let name = self.label(ui);
        Some(Ending {
            title: ui.script_word("close-running", &name, ""),
            text: ui.script_word("close-running-note", "", ""),
            which,
            connected: false,
        })
    }
    fn save_then(&self, ui: &Rc<Ui>, then: AfterSave) {
        if self.view.get() != View::Text || !self.dirty.get() {
            return then(ui, true);
        }
        if self.hub(ui).is_none() {
            // No window has it (the app is locked): nothing can be saved now.
            return then(ui, false);
        }
        *self.waiting.borrow_mut() = Some(then);
        // The editor saves, then says whether it may close: its answer is the one waited for.
        self.with_editor(ui, |e| e.answer_close("save"));
    }
    fn close(&self, ui: &Ui) {
        let session = match self.hub(ui) {
            Some(hub) => hub.take(&self.id),
            None => self.parked.borrow_mut().take(),
        };
        if let Some(Session::Editor(mut editor)) = session {
            // What it held of the text is wiped, not only let go of.
            editor.clear_sensitive();
        }
        self.at.set(None);
        *self.sides.borrow_mut() = None;
        *self.waiting.borrow_mut() = None;
        *self.arriving.borrow_mut() = None;
        // A script's run ends with its tab: nothing is left running that nobody can see or stop.
        if let Some(link) = self.script.borrow_mut().take() {
            let id = self.id.clone();
            crate::ui::with_ui(move |ui| ui.script_closed(&id, &link));
        }
        ui.typing_in(&self.id, false);
        ui.documents.open.borrow_mut().remove(&self.id);
    }
    fn locked(&self, ui: &Ui, locked: bool) {
        self.covered.set(locked);
        if locked {
            // Out of the window altogether: what was drawn of it goes with the hub's rows, and no key,
            // timer or answer from a server reaches it until the person is back.
            self.park(ui);
        } else {
            self.settle(ui);
        }
    }

    fn save(&self, ui: &Ui) -> Option<SavedPane> {
        // Only where the file is, never what the document holds: one that was never saved isn't kept, and
        // a server's file only when its host is a saved one, which is how it is found again. A connection
        // made once, from the address bar or the command line, is in no list to be asked later.
        let place = |file: &FileRef, at: &str| {
            if !file.can_be_kept() {
                return None;
            }
            let mut data = BTreeMap::new();
            if !file.is_here() {
                let host = file.host.clone().filter(|h| ui.core.workspace_host(h).is_some())?;
                data.insert(format!("{at}host"), host);
                data.insert(format!("{at}label"), file.label.clone());
            }
            data.insert(format!("{at}path"), file.path.clone());
            Some(data)
        };
        // A script is found again by the library's name for it. Only that it was open is kept: it is read again,
        // and never run, when the workspace opens.
        if let Some(link) = self.script.borrow().as_ref() {
            let data = BTreeMap::from([("script".to_string(), link.id.clone())]);
            return Some(SavedPane { id: self.id.clone(), kind: KIND.into(), data, ..SavedPane::default() });
        }
        let mut data = match self.view.get() {
            View::Text | View::Bytes => place(self.file.borrow().as_ref()?, "")?,
            View::Compare => {
                let sides = self.sides.borrow();
                let [Side::File { file: old, .. }, Side::File { file: new, .. }] = sides.as_ref()? else {
                    return None;
                };
                let mut data = place(old, "old-")?;
                data.extend(place(new, "new-")?);
                data
            }
        };
        let view = match self.view.get() {
            View::Text => "text",
            View::Compare => "compare",
            View::Bytes => "bytes",
        };
        data.insert("view".into(), view.into());
        if self.read_only.get() {
            data.insert("read".into(), "1".into());
        }
        Some(SavedPane { id: self.id.clone(), kind: KIND.into(), data, ..SavedPane::default() })
    }

    fn actions(&self, ui: &Ui) -> Vec<ContentAction> {
        let all: &[(&str, &str)] = match self.view.get() {
            View::Text => &[
                ("save", "save"),
                ("save-as", "save"),
                ("reload", "refresh"),
                ("find", "search"),
                ("replace", "search"),
                ("go-to-line", "search"),
                ("compare", "splitv"),
                ("bytes", "grid"),
                ("outside", "link"),
            ],
            View::Compare => {
                &[("next", "splitv"), ("previous", "splitv"), ("swap", "splitv"), ("refresh", "refresh")]
            }
            View::Bytes => &[("outside", "link")],
        };
        let has_file = self.file.borrow().is_some();
        let mut actions: Vec<ContentAction> = all
            .iter()
            .filter(|(id, _)| has_file || !matches!(*id, "reload" | "compare" | "bytes" | "outside"))
            .map(|(id, icon)| ContentAction { id, title: ui.say(&format!("doc-do-{id}"), "", ""), icon })
            .collect();
        // What a script adds, first: running it, stopping it, and what its last run left.
        let own: &[(&str, &str)] = match self.script.borrow().as_ref() {
            Some(link) if link.busy => &[("script-stop", "stop")],
            Some(link) if link.builtin => &[("script-run", "play"), ("script-copy", "copy")],
            Some(_) => &[("script-run", "play")],
            None => &[],
        };
        let table = self.script.borrow().as_ref().is_some_and(|link| link.report.is_some());
        let table: &[(&str, &str)] = if table { &[("script-table", "save")] } else { &[] };
        // A Lua file of this computer can be kept among the scripts, where it can be run.
        let lua = self.view.get() == View::Text
            && self.file.borrow().as_ref().is_some_and(|f| f.is_here() && f.name().ends_with(".lua"));
        let adopt: &[(&str, &str)] =
            if lua && !ui.scripts_off() { &[("script-adopt", "script")] } else { &[] };
        let scripts = own.iter().chain(table).chain(adopt);
        let scripts = scripts.map(|(id, icon)| ContentAction { id, title: ui.script_word(id, "", ""), icon });
        actions.splice(0..0, scripts);
        actions
    }

    fn act(&self, ui: &Rc<Ui>, what: &str) {
        let Some(me) = ui.document(&self.id) else { return };
        match (self.view.get(), what) {
            (View::Text, "script-run") => ui.script_run(&me),
            (View::Text, "script-stop") => ui.script_stop(&me),
            (View::Text, "script-copy") => {
                ui.script_asked(&me, crate::scripts::COPY);
            }
            (View::Text, "script-table") => ui.script_export_report(&me),
            (View::Text, "script-adopt") => {
                if let Some(file) = self.file().filter(FileRef::is_here) {
                    ui.script_import(&file.local(), shellglow_script::registry::OnConflict::Stop);
                }
            }
            (View::Text, "save") => {
                self.run(ui, ids::SAVE);
            }
            (View::Text, "save-as") => {
                self.run(ui, ids::SAVE_AS);
            }
            (View::Text, "reload") => {
                self.run(ui, ids::RELOAD);
            }
            (View::Text, "find") => {
                self.run(ui, ids::FIND);
            }
            (View::Text, "replace") => {
                self.run(ui, ids::REPLACE);
            }
            (View::Text, "go-to-line") => {
                self.run(ui, ids::GO_TO_LINE);
            }
            (View::Text, "compare") => self.compare_with_saved(ui),
            (View::Text, "bytes") => me.asked(ui, BYTES),
            (View::Text | View::Bytes, "outside") => me.asked(ui, OUTSIDE),
            (View::Compare, "next" | "previous") => {
                if let Some(hub) = self.hub(ui) {
                    hub.with_diff(&self.id, |d| d.step(what == "next"));
                }
            }
            (View::Compare, "swap") => {
                if let Some(sides) = self.sides.borrow_mut().as_mut() {
                    sides.swap(0, 1);
                }
                ui.content_renamed(&self.id);
                me.read_sides(ui);
            }
            (View::Compare, "refresh") => me.read_sides(ui),
            _ => {}
        }
    }
}

#[cfg(test)]
impl Doc {
    /// Uses the comparison, when the pane shows one and a window has it.
    pub fn with_diff<R>(&self, ui: &Ui, f: impl FnOnce(&mut DiffSession) -> R) -> Option<R> {
        self.hub(ui)?.with_diff(&self.id, f)
    }
    /// Uses the viewer of bytes, when the pane shows one and a window has it.
    pub fn with_hex<R>(&self, ui: &Ui, f: impl FnOnce(&mut HexSession) -> R) -> Option<R> {
        self.hub(ui)?.with_hex(&self.id, f)
    }
    /// A comparison's files are being read.
    pub fn is_reading(&self) -> bool {
        self.busy.get()
    }
    /// What the pane says instead of showing anything.
    pub fn said(&self) -> String {
        self.note.borrow().clone()
    }
}

/// Opens a document again from what a workspace kept: where its file is, and how it was shown.
fn restore(ui: &Rc<Ui>, saved: &SavedPane) -> Option<Rc<dyn Content>> {
    let place = |at: &str| {
        let path = saved.data.get(&format!("{at}path"))?.clone();
        Some(match saved.data.get(&format!("{at}host")) {
            Some(host) => {
                // A host that is no longer saved can't be asked for its files.
                let label = ui.core.workspace_host(host).map(|h| h.label)?;
                FileRef { host: Some(host.clone()), files: None, label, path, native: None }
            }
            None => FileRef::here(Path::new(&path)),
        })
    };
    if let Some(script) = saved.data.get("script") {
        // Where scripts are turned off none is opened, and one open already keeps the one tab it has.
        if ui.scripts_off() || ui.script_document(script).is_some() {
            return None;
        }
        return Some(ui.script_document_for(script, "")?);
    }
    let doc = match saved.data.get("view").map(String::as_str) {
        Some("compare") => {
            // Both places first: a host that is gone leaves nothing behind.
            let (old, new) = (place("old-")?, place("new-")?);
            let doc = Doc::new(ui, View::Compare, None);
            *doc.sides.borrow_mut() = Some([Side::file(old), Side::file(new)]);
            doc.busy.set(true);
            // Read once its pane is in a tab: there is nothing to show it in before.
            let id = doc.id.clone();
            slint::Timer::single_shot(std::time::Duration::ZERO, move || {
                crate::ui::with_ui(|ui| {
                    if let Some(doc) = ui.document(&id) {
                        doc.read_sides(ui);
                    }
                });
            });
            doc
        }
        view => {
            let how = match view {
                Some("bytes") => Open::Bytes,
                _ if saved.data.contains_key("read") => Open::Read,
                _ => Open::Edit,
            };
            let file = place("")?;
            // A file that is open already keeps the one tab it has: two would be two texts of one file.
            if ui.document_of(&file, how).is_some() {
                return None;
            }
            ui.make_document(file, how)?
        }
    };
    Some(doc)
}

impl Ui {
    /// Make documents known as a kind of content, and connect the main window's editor parts.
    pub fn register_documents(&self) {
        self.register_content(KIND, restore);
        self.documents.window_opened(0, crate::hubs::of_main(&self.app));
    }

    /// An open document, by its pane's id.
    pub fn document(&self, id: &str) -> Option<Rc<Doc>> {
        self.documents.open.borrow().get(id).cloned()
    }

    /// The open documents.
    pub fn documents_open(&self) -> Vec<Rc<Doc>> {
        self.documents.all()
    }

    /// How documents are shown and edited: the editor's own way, with what Settings, Documents says.
    pub fn editor_config(&self) -> EditorConfig {
        let settings = &self.core.settings;
        let width = usize::try_from(settings.int("editor.tab_width")).unwrap_or(4);
        EditorConfig {
            word_wrap: settings.bool("editor.word_wrap"),
            line_numbers: settings.bool("editor.line_numbers"),
            tab_width: width.clamp(1, 16),
            insert_spaces: settings.bool("editor.insert_spaces"),
            ..EditorConfig::default()
        }
    }

    /// Gives the editor's actions the keys the app's list of shortcuts has for them (Settings, Keyboard
    /// shortcuts, Documents), and takes from the editor every key the app does something with in the
    /// window: that key never reaches it, so it must not be shown as its own.
    fn editor_keys(&self, actions: &mut ActionRegistry) {
        use shellglow_core::shortcuts::{ACTIONS, Scope};
        let keys = self.core.shortcuts();
        let chord = |id: &str| keys.keys(id).and_then(|c| Chord::parse(&c.to_string()));
        for a in ACTIONS.iter().filter(|a| a.scope == Scope::Document) {
            let own = if a.id == ids::CLOSE { CLOSE } else { a.id };
            actions.set_shortcut(own, chord(a.id));
        }
        for a in ACTIONS.iter().filter(|a| matches!(a.scope, Scope::Window | Scope::Terminals)) {
            if let Some(taken) = chord(a.id) {
                actions.release(&taken);
            }
        }
    }

    /// Settings, Documents changed: the documents that are open number their lines, or stop, at once. The rest
    /// is how a document starts, and a document that is open has chosen for itself since.
    pub fn documents_follow_settings(&self) {
        let numbers = self.core.settings.bool("editor.line_numbers");
        for doc in self.documents.all() {
            doc.with_editor(self, |e| {
                if e.editor().config.line_numbers != numbers {
                    e.editor_mut().config.line_numbers = numbers;
                    e.changed();
                }
            });
        }
    }

    /// The keys changed in Settings: the documents that are open go by the new ones at once.
    pub fn rebind_documents(&self) {
        for doc in self.documents.all() {
            // From the start each time, so a key the window took and gave back is the editor's own again.
            // Made outside the session: nothing of the app is asked while a hub is borrowed.
            let actions = self.editor_actions();
            doc.with_editor(self, |e| {
                e.actions = actions;
                e.changed();
            });
        }
    }

    /// The editor's actions as they are in a tab: its own, without what belongs to the tab, with what only
    /// the app can do.
    fn editor_actions(&self) -> ActionRegistry {
        let mut actions = ActionRegistry::standard();
        // Closing is the tab's: it asks what closing any tab asks.
        actions.unregister(ids::CLOSE);
        actions.register(Action::new(CLOSE, self.say("close", "", ""), "file"), Some("Ctrl+W"));
        let kept = |s: &shellglow_editor::actions::ActionState| !s.untitled;
        actions.register(
            Action::new(ids::COMPARE, "Compare with what is saved", "file")
                .icon("compare")
                .in_toolbar()
                .enabled_when(kept),
            None,
        );
        actions
            .register(Action::new(BYTES, self.say("doc-do-bytes", "", ""), "file").enabled_when(kept), None);
        actions.register(
            Action::new(OUTSIDE, self.say("doc-do-outside", "", ""), "file").enabled_when(kept),
            None,
        );
        // A script's own (`scripts.rs`): shown only in a script's document, and each only while it can be done.
        use crate::scripts::{COPY, RUN, STOP};
        type State = shellglow_editor::actions::ActionState;
        let script = |s: &State| s.flag("script");
        actions.register(
            Action::new(RUN, self.script_word("script-run", "", ""), "script")
                .icon("play")
                .in_toolbar()
                .visible_when(script)
                .enabled_when(|s: &State| !s.flag("running")),
            None,
        );
        actions.register(
            Action::new(STOP, self.script_word("script-stop", "", ""), "script")
                .icon("stop")
                .in_toolbar()
                .visible_when(script)
                .enabled_when(|s: &State| s.flag("running")),
            None,
        );
        actions.register(
            Action::new(COPY, self.script_word("script-copy", "", ""), "script")
                .icon("copy")
                .in_toolbar()
                .visible_when(|s: &State| s.flag("builtin")),
            None,
        );
        self.editor_keys(&mut actions);
        actions
    }

    /// A document read and saved through something of the app's own rather than a file: a script of the
    /// library. `panels` gives it the panel under its text, where a run writes. Not yet in a tab; None when the
    /// editor can't be made (its font is missing).
    pub(crate) fn document_through(
        &self,
        name: &str,
        provider: Arc<dyn DocumentProvider>,
        read_only: bool,
        panels: bool,
    ) -> Option<Rc<Doc>> {
        let config = self.editor_config();
        let options = SessionOptions { panels, ..self.editor_options() };
        let mut editor = EditorSession::new(Document::untitled(name.to_string()), options)?;
        editor.open(
            provider,
            OpenOptions {
                read_only,
                force_text: true,
                limits: config.large_files,
                history: config.history,
                ..OpenOptions::default()
            },
        );
        let doc = Doc::new(self, View::Text, Some(Session::Editor(Box::new(editor))));
        doc.read_only.set(read_only);
        Some(doc)
    }

    fn editor_options(&self) -> SessionOptions {
        SessionOptions {
            config: self.editor_config(),
            actions: self.editor_actions(),
            languages: self.documents.languages(),
            services: self.documents.services(self),
            clipboard: Box::new(AppClipboard),
            // Nothing unsaved is written to this computer's disk: there is no recovery copy to find, to
            // leak, or to forget.
            recovery: None,
            recover_at_most: std::time::Duration::from_secs(20),
            toolbar: true,
            status_bar: true,
            panels: false,
        }
    }

    /// A window is going. What its documents drew in it is taken out first, and those whose tab lives on in
    /// another window (it was dragged there, which emptied this one) are drawn there from now on.
    pub fn documents_leave(&self, win: u32) {
        let all = self.documents.all();
        for doc in all.iter().filter(|d| d.at.get() == Some(win)) {
            doc.park(self);
        }
        self.documents.window_closed(win);
        for doc in &all {
            doc.settle(self);
        }
    }

    /// What every hub's sessions said and finished is taken in now, rather than at the hubs' next turn.
    pub fn documents_take_in(self: &Rc<Self>) {
        for doc in self.documents.all() {
            doc.take_read(self);
        }
        let hubs: Vec<Rc<dyn Sessions>> = self.documents.hubs.borrow().values().cloned().collect();
        for hub in hubs {
            hub.take_in();
        }
    }

    /// The theme's colours changed: what documents drew is drawn again in them.
    pub fn recolour_documents(&self) {
        let hubs: Vec<Rc<dyn Sessions>> = self.documents.hubs.borrow().values().cloned().collect();
        for hub in hubs {
            hub.colour_again();
        }
    }

    /// What a document's session said.
    pub fn doc_heard(self: &Rc<Self>, id: &str, heard: Heard) {
        let Some(doc) = self.document(id) else { return };
        let win = self.win_of(id);
        self.within(win, || match heard {
            Heard::Editor(event) => doc.heard(self, event),
            // Both sides of a comparison are only shown: nothing is brought from one into the other.
            Heard::Diff(_) => {}
        });
    }

    /// A document for a file, not yet in a tab. None when the editor can't be made (its font is missing).
    fn make_document(&self, file: FileRef, how: Open) -> Option<Rc<Doc>> {
        let config = self.editor_config();
        let provider = file.provider(self, &config, how == Open::Bytes);
        let (view, session) = match how {
            Open::Bytes => {
                let bytes = HexSession::new(&file.title(), Arc::new(ProviderBytes(provider)), &config)?;
                (View::Bytes, Session::Hex(Box::new(bytes)))
            }
            Open::Edit | Open::Read => {
                let mut editor = EditorSession::new(Document::untitled(file.name()), self.editor_options())?;
                let options = OpenOptions {
                    // Only to read: shown as text whatever it looks like, and nothing of it can be changed.
                    read_only: how == Open::Read,
                    force_text: how == Open::Read,
                    limits: config.large_files,
                    history: config.history,
                    ..OpenOptions::default()
                };
                editor.open(provider, options);
                (View::Text, Session::Editor(Box::new(editor)))
            }
        };
        let doc = Doc::new(self, view, Some(session));
        doc.read_only.set(how == Open::Read);
        *doc.file.borrow_mut() = Some(file);
        Some(doc)
    }

    /// The document a file is already open in, for what it is asked for now: its bytes, its text to read, or
    /// its text to change. Each is a tab of its own: text asked for only to read isn't found in the tab that
    /// changes it, which could change it, nor the other way round.
    fn document_of(&self, file: &FileRef, how: Open) -> Option<Rc<Doc>> {
        let key = file.key();
        let shows = |d: &Doc| d.file.borrow().as_ref().is_some_and(|f| f.key() == key);
        self.documents.all().into_iter().find(|d| match how {
            Open::Bytes => d.view.get() == View::Bytes && shows(d),
            Open::Read => d.view.get() == View::Text && d.read_only.get() && shows(d),
            Open::Edit => d.edits(self, &key),
        })
    }

    /// Opens a file in a tab: its text or its bytes. A file that is open already is shown where it is.
    pub fn open_document(self: &Rc<Self>, file: FileRef, how: Open) {
        if self.is_locked() {
            return;
        }
        if let Some(open) = self.document_of(&file, how) {
            return self.show_pane(&open.id);
        }
        // Said here rather than in a tab that could only say it too: reading a server's file is a download.
        if !file.is_here()
            && let Err(e) = self.core.may_download()
        {
            return self.toast_error(&e);
        }
        let name = file.name();
        match self.make_document(file, how) {
            Some(doc) => self.in_main(|| self.add_content_tab(doc)),
            None => self.toast(&self.say("doc-not-opened", &name, ""), 2),
        }
    }

    /// Keeps a file to compare another with: chosen in one place, compared with one chosen in another.
    pub fn compare_keep(&self, file: FileRef) {
        self.toast(&self.say("doc-compare-chosen", &file.name(), ""), 0);
        *self.documents.compare_first.borrow_mut() = Some(file);
    }

    /// The file kept for comparing, if any.
    pub fn compare_kept(&self) -> Option<FileRef> {
        self.documents.compare_first.borrow().clone()
    }

    /// Shows two files side by side in a tab, older one on the left. Reading a server's file is a download,
    /// and is refused where downloads are.
    pub fn compare_files(self: &Rc<Self>, old: FileRef, new: FileRef) {
        if old.key() == new.key() {
            return self.toast(&self.say("doc-compare-same", "", ""), 1);
        }
        if !(old.is_here() && new.is_here())
            && let Err(e) = self.core.may_download()
        {
            return self.toast_error(&e);
        }
        *self.documents.compare_first.borrow_mut() = None;
        self.compare(Side::file(old), Side::file(new));
    }

    /// A new document, in a tab, with no file yet.
    pub fn new_document(self: &Rc<Self>) {
        if self.is_locked() {
            return;
        }
        let name = self.say("doc-untitled", "", "");
        let Some(editor) = EditorSession::new(Document::untitled(name.clone()), self.editor_options()) else {
            return self.toast(&self.say("doc-not-opened", &name, ""), 2);
        };
        let doc = Doc::new(self, View::Text, Some(Session::Editor(Box::new(editor))));
        *doc.name.borrow_mut() = name;
        self.in_main(|| self.add_content_tab(doc));
    }

    /// Asks which file of this computer to open, with the system's own window.
    pub fn pick_document(self: &Rc<Self>) {
        // A test has no person to answer the system's window.
        if cfg!(test) {
            return;
        }
        self.spawn(crate::outside::pick_file(), |ui, chosen| {
            if let Some(path) = chosen {
                ui.open_document(FileRef::here(&path), Open::Edit);
            }
        });
    }

    /// Shows two texts side by side in a tab. Nothing is changed by it.
    pub fn compare(self: &Rc<Self>, old: Side, new: Side) {
        if self.is_locked() {
            return;
        }
        let doc = Doc::new(self, View::Compare, None);
        *doc.sides.borrow_mut() = Some([old, new]);
        doc.busy.set(true);
        self.in_main(|| self.add_content_tab(doc.clone()));
        doc.read_sides(self);
    }

    /// Opens a file in the program the system has for it: this computer's as it is, a server's as the Files
    /// page does it, through a copy that is sent back when it is saved.
    pub fn open_in_program(self: &Rc<Self>, file: &FileRef) {
        if file.is_here() {
            return self.open_file(&file.local());
        }
        let (label, path, host, files) =
            (file.label.clone(), file.path.clone(), file.host.clone(), file.files.clone());
        let (allowed, core) = (self.core.may_download(), self.core.clone());
        self.attempt(
            async move {
                allowed?;
                let files = match files.filter(|f| !f.is_closed()) {
                    Some(files) => files,
                    None => {
                        let host = host.ok_or_else(|| {
                            shellglow_core::Error::NotFound("the connection to that server".into())
                        })?;
                        core.files(&host).await?
                    }
                };
                core.edit_manager
                    .open(files, &path, &label, None, &shellglow_core::tools::Cancel::new())
                    .await
            },
            move |ui, info| {
                ui.open_file(&info.local_path);
                ui.refresh_edits();
            },
        );
    }
}
