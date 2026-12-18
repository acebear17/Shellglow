// SPDX-License-Identifier: GPL-3.0-only
//! One open editor, with everything a window needs and nothing of the window: it takes keys, pointer and wheel
//! events and actions, runs loading, saving, searching and language services off the window's thread, and gives
//! back row pictures and a [`View`](crate::view_model::View) of plain values. The window draws those and
//! forwards what the person does.
//!
//! Nothing runs by itself: after any call the window paints ([`EditorSession::render`]), and while
//! [`EditorSession::next_wake`] says so it calls [`EditorSession::pump`]. An idle editor has no timer.

use crate::clipboard::Clipboard;
use crate::find::FindBar;
use crate::painter::{Frame, Painter, Palette, RowDeco, RowImage};
use crate::pick::Pick;
use crate::worker::{Answer, Ask, Asker, Job, Question};
use shellglow_editor::actions::{ActionRegistry, ActionState, ids, run_editing};
use shellglow_editor::change::LineEdit;
use shellglow_editor::config::EditorConfig;
use shellglow_editor::document::{
    CloseCheck, Document, OpenError, OpenOptions, ReadOnlyReason, SaveAsJob, SaveError, SaveJob, SavedAs,
    Written,
};
use shellglow_editor::editor::{Editor, EditorEvent, Movement};
use shellglow_editor::encoding::Encoding;
use shellglow_editor::language::{CompletionItem, Diagnostic, LanguageServices, Location, SignatureHelp};
use shellglow_editor::panels::{OutputKind, OutputPanel, ProblemsPanel};
use shellglow_editor::provider::{
    Appended, DocumentProvider, ExternalChange, ProviderError, Sensitivity, VersionToken,
};
use shellglow_editor::recovery::{RecoveryError, RecoveryStore, new_key};
use shellglow_editor::rules::LanguageRules;
use shellglow_editor::selection::{Range as Cursor, Selection};
use shellglow_editor::syntax::{Highlighter, LanguageRegistry};
use shellglow_editor::text::is_word_char;
use shellglow_editor::view::{self, Viewport, VisualRow};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long typing rests before problems are looked for, and before a recovery copy is kept.
const DIAGNOSE_AFTER: Duration = Duration::from_millis(300);
const RECOVER_AFTER: Duration = Duration::from_secs(2);
const FOLLOW_EVERY: Duration = Duration::from_secs(1);
const NOTE_FOR: Duration = Duration::from_secs(5);
/// While something runs elsewhere, how often its answer is looked for.
const POLL: Duration = Duration::from_millis(12);
/// The most places moved along with an edit: past it they are dropped, and looked for again.
pub(crate) const MOST_MOVES: usize = 2_000_000;
/// The most a follow step reads at once.
const FOLLOW_STEP: usize = 4 * 1024 * 1024;

/// What the application should know about or do. Taken with [`EditorSession::take_events`].
pub enum SessionEvent {
    DirtyChanged(bool),
    /// The text changed (the document's new version).
    TextChanged(u64),
    /// The person asked for a new document, or to open one.
    NewRequested,
    OpenRequested,
    /// The document needs a place: choose one, then call [`EditorSession::save_as`].
    SaveAsRequested,
    Saved,
    /// Loading finished: the document is there to edit or read.
    Opened,
    /// The document can be closed now: it had nothing unsaved, or the person said what to do with it.
    CloseRequested,
    /// A close that was asked for doesn't happen: the person thought better of it, or the save before it failed.
    CloseCancelled,
    /// The document isn't text: show these bytes in the hex viewer.
    HexRequested(Arc<dyn DocumentProvider>),
    /// One of the application's own actions was started, by id.
    Action(String),
    /// Go to a place in another document.
    OpenLocation(Location),
    /// What became of the recovery copy kept under `key`. The key says whose: a copy that couldn't be removed
    /// may be of the document shown before.
    RecoveryChanged {
        key: String,
        status: RecoveryStatus,
    },
}

/// Whether unsaved work has a recovery copy. The reasons are the system's own words.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum RecoveryStatus {
    /// There is none, and none is needed or wanted.
    #[default]
    None,
    /// One is being written. Until it is there, only an older one is, if any.
    Pending,
    Kept,
    /// The newest one couldn't be written: what was typed since the last one is only in memory.
    NotKept(String),
    /// What is no longer needed couldn't be removed: it is still on the disk, in plain text.
    NotRemoved(String),
}

/// Something said above the text, with what can be done about it. `code` and the action ids are put into words
/// by the window (`words.slint`); `detail` is data: a name, a count, the system's own message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Banner {
    pub code: &'static str,
    pub detail: String,
    pub actions: Vec<&'static str>,
    /// 0 note, 1 warning, 2 error.
    pub level: i32,
}

/// What opens a session.
pub struct SessionOptions {
    pub config: EditorConfig,
    pub actions: ActionRegistry,
    pub languages: Arc<LanguageRegistry>,
    pub services: Arc<LanguageServices>,
    pub clipboard: Box<dyn Clipboard>,
    /// Where copies of unsaved ordinary documents are kept. Without one, none are. Sensitive documents never are.
    pub recovery: Option<Arc<RecoveryStore>>,
    /// Typing that never rests doesn't put a recovery copy off for longer than this.
    pub recover_at_most: Duration,
    pub toolbar: bool,
    pub status_bar: bool,
    /// Whether the panel under the text can be opened.
    pub panels: bool,
}

impl Default for SessionOptions {
    fn default() -> Self {
        Self {
            config: EditorConfig::default(),
            actions: ActionRegistry::standard(),
            languages: Arc::new(LanguageRegistry::builtin()),
            services: Arc::new(LanguageServices::new()),
            clipboard: Box::new(crate::clipboard::SystemClipboard::default()),
            recovery: None,
            recover_at_most: Duration::from_secs(20),
            toolbar: true,
            status_bar: true,
            panels: true,
        }
    }
}

/// The tabs of the panel under the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PanelTab {
    #[default]
    Output,
    Problems,
    Results,
    Info,
}

/// The optional panel: output an application writes, problems, search results and facts about the document.
#[derive(Default)]
pub struct Panel {
    pub open: bool,
    pub tab: PanelTab,
    /// Only output lines holding this are shown.
    pub query: String,
    pub output: OutputPanel,
    pub problems: ProblemsPanel,
    /// What runs or ran, in the application's words, and whether it went well.
    pub status: Option<(String, OutputKind)>,
}

/// Something said about a place in the text. With a code, the window has words for it, and `arg` is what it is
/// about; without one, `text` is said as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Saying {
    pub code: &'static str,
    pub arg: String,
    pub text: String,
}

/// What is said of the place the pointer (or the cursor) rests on.
pub(crate) struct HoverBox {
    pub lines: Vec<Saying>,
    pub at: usize,
}

pub(crate) struct CompletionList {
    pub items: Vec<CompletionItem>,
    pub selected: usize,
    /// Where the cursor was when these were asked for.
    pub at: usize,
}

impl CompletionList {
    /// What an item replaces now, with everything typed since the list was asked for.
    fn replaces(&self, item: &CompletionItem, head: usize) -> std::ops::Range<usize> {
        match &item.replace {
            // What was typed went in at `at`, so what stood after it has moved along.
            Some(r) if r.start <= self.at && r.end >= self.at => {
                r.start..r.end + head.saturating_sub(self.at)
            }
            _ => self.at.min(head)..head,
        }
    }
}

/// Whether the letters of `typed` come in `word` in their order, in either case.
fn could_be(word: &str, typed: &str) -> bool {
    let mut rest = word.chars().flat_map(char::to_lowercase);
    typed.chars().flat_map(char::to_lowercase).all(|c| rest.any(|w| w == c))
}

/// Something asked for that can fail, kept so that trying again does that very thing.
#[derive(Clone)]
enum Request {
    Open {
        provider: Arc<dyn DocumentProvider>,
        options: OpenOptions,
        keep_place: bool,
    },
    Save {
        overwrite: bool,
    },
    SaveAs {
        via: Arc<dyn DocumentProvider>,
        location: String,
    },
    /// Reading the document again, once it is agreed to drop what isn't saved.
    ReadAgain(Option<Encoding>),
}

/// A save on its thread: what was asked for, and its answer with the job it came from.
struct Running<J, T> {
    request: Request,
    job: Job<(J, Result<T, SaveError>)>,
}

/// What a provider said of the stored document, and what it was asked about.
struct Checked {
    epoch: u64,
    token: Option<VersionToken>,
    found: Result<ExternalChange, ProviderError>,
}

pub struct EditorSession {
    pub(crate) editor: Editor,
    pub(crate) highlighter: Highlighter,
    pub(crate) languages: Arc<LanguageRegistry>,
    pub(crate) language: String,
    pub(crate) services: Arc<LanguageServices>,
    quick: Asker,
    slow: Asker,
    pub actions: ActionRegistry,
    flags: Vec<String>,
    pub(crate) painter: Painter,
    pub(crate) vp: Viewport,
    pub(crate) rows: Vec<VisualRow>,
    pub(crate) size: (f32, f32),
    pub(crate) scale: f32,
    pub(crate) focused: bool,
    clipboard: Box<dyn Clipboard>,
    recovery: Option<Arc<RecoveryStore>>,
    recover_at_most: Duration,
    pub show_toolbar: bool,
    pub show_status: bool,
    pub panels: bool,
    pub panel: Panel,
    pub(crate) find: FindBar,
    pub(crate) pick: Option<Pick>,
    pub(crate) completion: Option<CompletionList>,
    pub(crate) signature: Option<SignatureHelp>,
    pub(crate) hover: Option<HoverBox>,
    pub(crate) banner: Option<Banner>,
    banner_until: Option<Instant>,
    /// What the banner is about: its answers are for this and nothing else.
    failed: Option<Request>,
    /// Asking whether to save before closing.
    pub(crate) closing: bool,
    close_after_save: bool,
    pub(crate) diagnostics: Rc<Vec<Diagnostic>>,
    /// Tab moves the keyboard on instead of indenting.
    pub(crate) tab_leaves: bool,
    pub(crate) pointer: crate::input::Pointer,
    source: Option<(Arc<dyn DocumentProvider>, OpenOptions)>,
    loading: Option<Loading>,
    saving: Option<Running<SaveJob, Written>>,
    saving_as: Option<Running<SaveAsJob, SavedAs>>,
    checking: Option<Job<Checked>>,
    follow: bool,
    /// Whether to follow the document being loaded, if that was asked for before it is here.
    follow_next: Option<bool>,
    follow_at: Instant,
    /// With the text it was asked for: an answer about another one is dropped.
    following: Option<(Job<Result<Followed, ProviderError>>, u64)>,
    diagnose_at: Option<Instant>,
    recover_at: Option<Instant>,
    /// When a copy is kept even if typing goes on: counted from the first change not in one.
    recover_by: Option<Instant>,
    /// Read-only only because it was followed: reading it again lets it be changed.
    follow_holds: bool,
    /// What this document's recovery copy is kept under: its own, so two without a name don't share one.
    recovery_key: String,
    /// A copy may be on the disk.
    recovered: bool,
    /// The newest copy on its way. Letting go of it drops its answer.
    recovering: Option<Job<Result<(), RecoveryError>>>,
    recovery_status: RecoveryStatus,
    pub(crate) mixed_endings: bool,
    events: Vec<SessionEvent>,
    /// The widest line seen, in cells, for the sideways scroll bar.
    pub(crate) widest: usize,
}

/// A document on its way, and the text that was shown when it was asked for: what is typed into that one
/// meanwhile isn't dropped without asking.
struct Loading {
    job: Job<Result<Document, OpenError>>,
    request: Request,
    epoch: u64,
    version: u64,
    token: Option<VersionToken>,
}

enum Followed {
    /// What was found past this many bytes.
    More(u64, Appended),
    /// The document is now shorter than what was read: it was started over (a rotated log).
    Restarted,
}

impl EditorSession {
    /// A session showing `doc`. `None` only if the bundled font can't be read.
    pub fn new(doc: Document, options: SessionOptions) -> Option<Self> {
        let painter = Painter::new(
            options.config.effective_font_size(),
            options.config.line_height,
            Palette::default(),
            options.config.font_path.as_deref(),
        )?;
        let plain = options.languages.plain().clone();
        let mut s = Self {
            editor: Editor::new(doc, options.config),
            highlighter: Highlighter::new(plain),
            languages: options.languages,
            language: "plain".into(),
            quick: Asker::new(options.services.clone()),
            slow: Asker::new(options.services.clone()),
            services: options.services,
            actions: options.actions,
            flags: Vec::new(),
            painter,
            vp: Viewport { rows: 1, cols: 80, ..Viewport::default() },
            rows: Vec::new(),
            size: (0.0, 0.0),
            scale: 1.0,
            focused: false,
            clipboard: options.clipboard,
            recovery: options.recovery,
            recover_at_most: options.recover_at_most,
            show_toolbar: options.toolbar,
            show_status: options.status_bar,
            panels: options.panels,
            panel: Panel::default(),
            find: FindBar::default(),
            pick: None,
            completion: None,
            signature: None,
            hover: None,
            banner: None,
            banner_until: None,
            failed: None,
            closing: false,
            close_after_save: false,
            diagnostics: Rc::new(Vec::new()),
            tab_leaves: false,
            pointer: crate::input::Pointer::default(),
            source: None,
            loading: None,
            saving: None,
            saving_as: None,
            checking: None,
            follow: false,
            follow_next: None,
            follow_at: Instant::now(),
            following: None,
            diagnose_at: None,
            recover_at: None,
            recover_by: None,
            follow_holds: false,
            recovery_key: new_key(),
            recovered: false,
            recovering: None,
            recovery_status: RecoveryStatus::None,
            mixed_endings: false,
            events: Vec::new(),
            widest: 0,
        };
        s.document_arrived();
        Some(s)
    }

    // ---- the document ----

    pub fn editor(&self) -> &Editor {
        &self.editor
    }

    /// Changes the text, the cursors or the settings from outside; call [`Self::changed`] after.
    pub fn editor_mut(&mut self) -> &mut Editor {
        &mut self.editor
    }

    /// After [`Self::editor_mut`]: brings everything that follows the text up to date.
    pub fn changed(&mut self) {
        self.apply_font();
        self.after();
    }

    pub fn document(&self) -> &Document {
        self.editor.document()
    }

    /// What happened since the last call.
    pub fn take_events(&mut self) -> Vec<SessionEvent> {
        std::mem::take(&mut self.events)
    }

    fn event(&mut self, e: SessionEvent) {
        self.events.push(e);
    }

    /// Opens a document, off the window's thread. What is shown stays until it arrives.
    pub fn open(&mut self, provider: Arc<dyn DocumentProvider>, options: OpenOptions) {
        self.load(provider, options, false);
    }

    fn load(&mut self, provider: Arc<dyn DocumentProvider>, options: OpenOptions, keep_place: bool) {
        self.clear_banner();
        let request = Request::Open { provider: provider.clone(), options: options.clone(), keep_place };
        let job = Job::spawn("editor-load", move || Document::open(provider, &options));
        let doc = self.editor.document();
        let (epoch, version, token) = (doc.epoch(), doc.version(), doc.version_token().cloned());
        self.loading = Some(Loading { job, request, epoch, version, token });
    }

    /// Shows another document. What wasn't saved of the one before is dropped with its recovery copy, as after a
    /// discard: ask first ([`Self::request_close`]). One still being opened is no longer wanted.
    pub fn set_document(&mut self, doc: Document) {
        if self.loading.take().is_some() {
            self.follow_next = None;
        }
        self.show(doc);
    }

    fn show(&mut self, doc: Document) {
        self.drop_recovery();
        self.recovery_key = new_key();
        // One that couldn't be removed was said, with its key: this document has none.
        self.recovered = false;
        self.recovery_status = RecoveryStatus::None;
        self.source = None;
        self.editor.set_document(doc);
        self.editor.set_selection(Selection::point(0));
        if self.editor.config.detect_indentation {
            self.editor.detect_indentation();
        }
        self.vp.top_line = 0;
        self.vp.top_row = 0;
        self.vp.scroll_x = 0;
        self.follow = false;
        self.following = None;
        self.document_arrived();
        if self.follow_next.take() == Some(true) {
            self.set_follow(true);
        }
    }

    /// What depends on which document it is: its language, how much is done for it, its problems.
    fn document_arrived(&mut self) {
        let doc = self.editor.document();
        let first = {
            let t = doc.text();
            let start = t.line_start(0);
            t.slice_string(start..t.line_end(0).min(start + 400))
        };
        let path = doc.location().unwrap_or_else(|| doc.name());
        let id = match doc.language() {
            Some(l) => l.to_string(),
            None => self.languages.detect(Some(path), &first).id.to_string(),
        };
        self.follow_holds = false;
        self.dismiss_popups();
        self.find.forget();
        self.set_diagnostics(Vec::new());
        self.mixed_endings = self.document().read_with_mixed_line_endings();
        self.widest = view::approx_max_width(self.editor.text(), self.editor.config.tab_width, 2_000);
        let _ = self.editor.take_line_edits();
        self.apply_language(&id);
        self.after();
        self.diagnose_at = Some(Instant::now());
        if !self.editor.full_features() {
            let code = match self.document().read_only() {
                Some(ReadOnlyReason::TooLarge) => "large-read-only",
                _ => "reduced",
            };
            self.note(code, String::new(), 0);
        }
    }

    pub fn language(&self) -> &str {
        &self.language
    }

    /// Uses a language, chosen by the person or the application, whatever the file's name says.
    pub fn set_language(&mut self, id: &str) {
        self.editor.document_mut().set_language(Some(id.to_string()));
        self.apply_language(id);
    }

    fn apply_language(&mut self, id: &str) {
        self.dismiss_popups();
        self.diagnose_at = Some(Instant::now());
        let lang = self.languages.get(id).unwrap_or_else(|| self.languages.plain()).clone();
        self.language = lang.id.to_string();
        self.editor.set_rules(LanguageRules::from(&lang));
        self.highlighter.set_language(lang);
        self.highlighter.set_max_line_chars(self.editor.config.large_files.max_highlight_line_chars);
        self.highlighter.set_disabled(!self.editor.full_features());
        self.painter.invalidate();
    }

    /// Sets or clears a flag the application's own actions look at (`script-running`…).
    pub fn set_flag(&mut self, flag: &str, on: bool) {
        self.flags.retain(|f| f != flag);
        if on {
            self.flags.push(flag.into());
        }
    }

    // ---- saving, reloading, closing ----

    /// Saves where the document is kept, off the window's thread. Without a place, asks for one.
    pub fn save(&mut self, overwrite: bool) {
        if self.saving.is_some() || self.saving_as.is_some() {
            return;
        }
        match self.editor.document().prepare_save(overwrite) {
            Ok(job) => {
                self.clear_banner();
                let run = move || {
                    let result = job.run();
                    (job, result)
                };
                let request = Request::Save { overwrite };
                self.saving = Some(Running { request, job: Job::spawn("editor-save", run) });
            }
            Err(e) => self.save_failed(e, Request::Save { overwrite }),
        }
    }

    /// Saves to a new place, which then is the document's own.
    pub fn save_as(&mut self, via: Arc<dyn DocumentProvider>, location: &str) {
        if self.saving.is_some() || self.saving_as.is_some() {
            return;
        }
        let request = Request::SaveAs { via: via.clone(), location: location.into() };
        match self.editor.document().prepare_save_as(via, location) {
            Ok(job) => {
                self.clear_banner();
                let run = move || {
                    let result = job.run();
                    (job, result)
                };
                self.saving_as = Some(Running { request, job: Job::spawn("editor-save", run) });
            }
            Err(e) => self.save_failed(e, request),
        }
    }

    /// Where a save under another name is going, or would go if it were tried again: until it got there, or
    /// what was said about its failing was answered or put away.
    pub fn saving_to(&self) -> Option<&str> {
        match self.saving_as.as_ref().map(|running| &running.request).or(self.failed.as_ref()) {
            Some(Request::SaveAs { location, .. }) => Some(location),
            _ => None,
        }
    }

    /// The place asked for was not chosen: a close that waited for the save doesn't happen.
    pub fn save_cancelled(&mut self) {
        self.stay_open();
    }

    fn stay_open(&mut self) {
        if std::mem::take(&mut self.close_after_save) {
            self.event(SessionEvent::CloseCancelled);
        }
    }

    fn save_failed(&mut self, e: SaveError, request: Request) {
        let (code, detail, actions): (_, _, Vec<&'static str>) = match &e {
            SaveError::NeedsLocation => {
                self.event(SessionEvent::SaveAsRequested);
                return;
            }
            // Another document is shown by now, or this one was read again: there is nothing to say about it.
            SaveError::Superseded => {
                self.stay_open();
                return;
            }
            SaveError::Conflict if matches!(request, Request::SaveAs { .. }) => {
                ("conflict", String::new(), vec!["retry", "save-as"])
            }
            SaveError::Conflict => {
                ("conflict", String::new(), self.with_compare(vec!["overwrite", "reload", "save-as"]))
            }
            SaveError::ReadOnly(_) => ("save-read-only", String::new(), vec!["save-as"]),
            SaveError::Encode(e) => ("cannot-encode", e.to_string(), vec!["encoding"]),
            SaveError::Provider(p) => (provider_code(p), provider_detail(p), vec!["retry", "save-as"]),
        };
        self.stay_open();
        self.say_about(Banner { code, detail, actions, level: 2 }, request);
    }

    fn saved(&mut self) {
        self.editor.refresh_dirty();
        if self.document().is_dirty() && self.document().sensitivity() != Sensitivity::Sensitive {
            // Typed on while it was being saved: a copy of that takes the older one's place at once, so there
            // is no moment without one.
            self.recover_at = None;
            self.keep_recovery();
        } else {
            self.drop_recovery();
        }
        // The name may be another now, and with it the language.
        if self.document().language().is_none() {
            let path = self.document().location().unwrap_or_else(|| self.document().name());
            let id = self.languages.detect(Some(path), "").id;
            if id != "plain" && id != self.language {
                self.apply_language(id);
            }
        }
        self.after();
        self.event(SessionEvent::Saved);
        if std::mem::take(&mut self.close_after_save) {
            // Typed on while it was being saved: ask again rather than lose that.
            self.request_close();
        }
    }

    /// Whether saving or loading is going on.
    pub fn busy(&self) -> bool {
        self.saving.is_some() || self.saving_as.is_some() || self.loading.is_some()
    }

    /// Reads the stored document again, dropping unsaved changes. The cursor stays where it can.
    pub fn reload(&mut self) {
        self.reopen(Some(self.document().format().encoding));
    }

    /// Reads the stored document again in another encoding.
    pub fn reopen(&mut self, encoding: Option<Encoding>) {
        let provider =
            self.document().provider().cloned().or_else(|| self.source.as_ref().map(|s| s.0.clone()));
        let Some(provider) = provider else { return };
        let doc = self.editor.document();
        let mut options = if doc.provider().is_some() {
            // Under the limits it was opened with, wherever it was saved since, and still for reading only if
            // that was chosen (but not because it was followed).
            let mut options = doc.options().clone();
            if doc.read_only() != Some(ReadOnlyReason::DecodePreview) {
                options.read_only = doc.read_only() == Some(ReadOnlyReason::Viewer)
                    && (!self.follow_holds || options.read_only);
            }
            options
        } else {
            self.source.as_ref().map(|s| s.1.clone()).unwrap_or_default()
        };
        options.encoding = encoding;
        options.force_text = false;
        self.load(provider, options, true);
    }

    /// Reads the document again if nothing is lost by it, otherwise asks first.
    pub(crate) fn ask_reopen(&mut self, encoding: Option<Encoding>) {
        if self.document().is_dirty() {
            let actions = vec!["reload"];
            let b = Banner { code: "reload-dirty", detail: String::new(), actions, level: 1 };
            self.say_about(b, Request::ReadAgain(encoding));
        } else {
            self.reopen(encoding);
        }
    }

    /// Asks the provider whether the document changed where it is kept: done when the keyboard comes back.
    pub fn check_external(&mut self) {
        let busy = self.checking.is_some() || self.busy() || self.follow;
        let doc = self.editor.document();
        let Some(p) = doc.provider().filter(|p| !busy && p.capabilities().detect_changes) else { return };
        let (p, token, epoch) = (p.clone(), doc.version_token().cloned(), doc.epoch());
        // Without a version there is nothing to compare with.
        if token.is_none() {
            return;
        }
        self.checking = Some(Job::spawn("editor-check", move || {
            let found = p.check_external_changes(token.as_ref());
            Checked { epoch, token, found }
        }));
    }

    /// Follows what is added to the stored document (a log being written), keeping the end in view while the
    /// cursor is there. Needs a document without unsaved changes; it is read-only from then on.
    pub fn set_follow(&mut self, on: bool) {
        if self.loading.is_some() {
            self.follow_next = Some(on);
            return;
        }
        self.following = None;
        let can = self.document().provider().is_some_and(|p| p.capabilities().follow);
        self.follow = on && can && !self.document().is_dirty();
        self.follow_at = Instant::now();
        if self.follow {
            self.hold_for_following();
            self.editor.move_cursors(Movement::DocEnd, false);
            self.after();
        }
    }

    /// A document that is followed can't be typed in.
    fn hold_for_following(&mut self) {
        self.follow_holds |= self.document().read_only() != Some(ReadOnlyReason::Viewer);
        self.editor.document_mut().set_read_only(true);
    }

    pub fn following(&self) -> bool {
        self.follow
    }

    /// The person wants to close: gives [`SessionEvent::CloseRequested`] at once when nothing would be lost,
    /// otherwise asks first.
    pub fn request_close(&mut self) {
        match self.document().close_check() {
            CloseCheck::Clean => {
                self.drop_recovery();
                self.event(SessionEvent::CloseRequested);
            }
            CloseCheck::Unsaved => self.closing = true,
        }
    }

    /// The answer to that question: `save`, `discard` or `cancel`.
    pub fn answer_close(&mut self, answer: &str) {
        self.closing = false;
        match answer {
            "save" => {
                self.close_after_save = true;
                self.save(false);
            }
            "discard" => {
                self.drop_recovery();
                self.event(SessionEvent::CloseRequested);
            }
            _ => self.event(SessionEvent::CloseCancelled),
        }
    }

    /// Wipes what can be wiped of a sensitive document. Call when its editor goes away.
    pub fn clear_sensitive(&mut self) {
        if self.document().sensitivity() == Sensitivity::Sensitive {
            self.editor.document_mut().clear_sensitive();
            self.editor.document_replaced();
            self.rows.clear();
            self.painter.forget_glyphs();
            self.after();
        }
    }

    // ---- recovery ----

    fn keep_recovery(&mut self) {
        self.recover_by = None;
        let doc = self.editor.document();
        let Some(store) = self.recovery.clone() else { return };
        if !doc.is_dirty() || doc.sensitivity() == Sensitivity::Sensitive {
            return;
        }
        let (name, snap, sens) = (doc.name().to_string(), doc.snapshot(), doc.sensitivity());
        let location = doc.location().map(str::to_string);
        self.recovered = true;
        // Its place in line is taken here: a copy that is late never comes after a newer one, or a discard.
        let ticket = store.ticket(&self.recovery_key);
        self.recovering = Some(Job::spawn("editor-recovery", move || {
            store.keep(&ticket, location.as_deref(), &name, &snap, sens)
        }));
        self.recovery_is(RecoveryStatus::Pending);
    }

    /// Takes the answer of the copy on its way.
    fn pump_recovery(&mut self) {
        let Some(done) = self.recovering.as_ref().and_then(Job::poll) else { return };
        self.recovering = None;
        self.recovery_is(match done {
            Some(Ok(())) => RecoveryStatus::Kept,
            Some(Err(e)) => RecoveryStatus::NotKept(e.to_string()),
            None => RecoveryStatus::NotKept("the copy was never finished".into()),
        });
    }

    fn recovery_is(&mut self, status: RecoveryStatus) {
        if self.recovery_status != status {
            self.recovery_status = status.clone();
            self.event(SessionEvent::RecoveryChanged { key: self.recovery_key.clone(), status });
        }
    }

    /// Whether what isn't saved of this document has a recovery copy.
    pub fn recovery_status(&self) -> &RecoveryStatus {
        &self.recovery_status
    }

    /// Tries again what failed: keeping a copy, or removing one that is no longer needed.
    pub fn retry_recovery(&mut self) {
        match self.recovery_status {
            RecoveryStatus::NotKept(_) => {
                self.recover_at = None;
                self.keep_recovery();
            }
            RecoveryStatus::NotRemoved(_) => self.drop_recovery(),
            RecoveryStatus::None | RecoveryStatus::Pending | RecoveryStatus::Kept => {}
        }
    }

    /// Nothing is unsaved any more, or the person let it go: no copy stays, and none is on its way.
    fn drop_recovery(&mut self) {
        self.recover_at = None;
        self.recover_by = None;
        self.recovering = None;
        if std::mem::take(&mut self.recovered)
            && let Some(store) = &self.recovery
        {
            let gone = store.discard(&self.recovery_key);
            // One that stays is tried again the next time.
            self.recovered = gone.is_err();
            self.recovery_is(
                gone.map_or_else(|e| RecoveryStatus::NotRemoved(e.to_string()), |()| RecoveryStatus::None),
            );
        }
    }

    // ---- what is said ----

    pub(crate) fn say(&mut self, b: Banner) {
        self.banner = Some(b);
        self.banner_until = None;
        self.failed = None;
    }

    /// Says something that went wrong with a request, or waits for a yes to it.
    fn say_about(&mut self, b: Banner, request: Request) {
        self.say(b);
        self.failed = Some(request);
    }

    pub(crate) fn clear_banner(&mut self) -> bool {
        self.banner_until = None;
        self.failed = None;
        self.banner.take().is_some()
    }

    /// Something worth saying once; it goes by itself.
    pub(crate) fn note(&mut self, code: &'static str, detail: String, level: i32) {
        self.say(Banner { code, detail, actions: Vec::new(), level });
        self.banner_until = Some(Instant::now() + NOTE_FOR);
    }

    pub fn banner(&self) -> Option<&Banner> {
        self.banner.as_ref()
    }

    /// What can be done about a stored document that is no longer the one that was read, with a look at both
    /// when the application can show one ([`ids::COMPARE`]), after reading it again.
    fn with_compare(&self, mut actions: Vec<&'static str>) -> Vec<&'static str> {
        if self.actions.get(ids::COMPARE).is_some() {
            let at = actions.iter().position(|a| *a == "reload").map_or(actions.len(), |i| i + 1);
            actions.insert(at, "compare");
        }
        actions
    }

    /// One of the banner's actions, or `dismiss`.
    pub fn answer_banner(&mut self, action: &str) {
        if action == "compare" {
            // Looking changes nothing: what was said stays, with everything that can still be done about it.
            self.run(ids::COMPARE);
            return;
        }
        let failed = self.failed.take();
        let warned = self.banner.as_ref().is_some_and(|b| matches!(b.code, "reload-dirty" | "changed-dirty"));
        self.clear_banner();
        match (action, failed) {
            ("retry", Some(Request::Open { provider, options, keep_place })) => {
                self.load(provider, options, keep_place);
            }
            ("retry", Some(Request::Save { overwrite })) => self.save(overwrite),
            ("retry", Some(Request::SaveAs { via, location })) => self.save_as(via, &location),
            ("overwrite" | "save", _) => self.save(true),
            // Something may have been typed since it was asked: only who was told so drops that.
            ("reload", Some(Request::ReadAgain(encoding))) => self.reopen(encoding),
            ("reload", _) if warned => self.reload(),
            ("reload", _) => self.ask_reopen(Some(self.document().format().encoding)),
            ("save-as", _) => self.event(SessionEvent::SaveAsRequested),
            ("encoding", _) => self.open_pick(ids::ENCODING),
            ("hex", Some(Request::Open { provider, .. })) => {
                self.event(SessionEvent::HexRequested(provider));
            }
            // Agreed to: what was typed into the one shown goes.
            ("open", Some(Request::Open { provider, options, keep_place })) => {
                self.load(provider, options, keep_place);
            }
            ("as-text", Some(Request::Open { provider, options, .. })) => {
                self.load(provider, OpenOptions { force_text: true, ..options }, false);
            }
            _ => {}
        }
    }

    // ---- size, colours, focus ----

    /// The room for text rows, in physical pixels, and physical pixels per logical one.
    pub fn resize(&mut self, width: f32, height: f32, scale: f32) {
        let scale = if scale > 0.0 { scale } else { 1.0 };
        let rescaled = (self.scale - scale).abs() > 0.001;
        self.scale = scale;
        self.size = (width.clamp(0.0, 16_384.0), height.clamp(0.0, 16_384.0));
        if rescaled {
            self.apply_font();
        }
        self.fit();
    }

    fn fit(&mut self) {
        let m = self.painter.metrics();
        let gutter = self.gutter();
        self.vp.rows = ((self.size.1 / m.cell_h as f32).floor() as usize).max(1);
        self.vp.cols = ((self.size.0 / m.cell_w as f32).floor() as usize).saturating_sub(gutter).max(1);
        self.editor.set_page_rows(self.vp.rows);
        // Another width or height can leave the top on a row that isn't there any more.
        view::settle(&self.editor, &mut self.vp);
    }

    fn apply_font(&mut self) {
        let c = &self.editor.config;
        self.painter.set_size(c.effective_font_size() * self.scale, c.line_height);
        self.fit();
    }

    pub fn metrics(&self) -> crate::painter::Metrics {
        self.painter.metrics()
    }

    pub(crate) fn gutter(&self) -> usize {
        Painter::gutter_cells(self.editor.text().len_lines(), self.editor.config.line_numbers)
    }

    pub fn set_palette(&mut self, palette: Palette) {
        self.painter.set_palette(palette);
    }

    pub fn set_focused(&mut self, on: bool) {
        if on && !self.focused {
            self.check_external();
        }
        self.focused = on;
        if !on {
            self.dismiss_completion();
            self.dismiss_signature();
        }
    }

    // What was asked for and isn't here yet goes too: dismissed, it must not come back by itself.
    pub(crate) fn dismiss_completion(&mut self) -> bool {
        self.quick.forget(Ask::Complete);
        self.completion.take().is_some()
    }

    pub(crate) fn dismiss_signature(&mut self) -> bool {
        self.quick.forget(Ask::Signature);
        self.signature.take().is_some()
    }

    pub(crate) fn dismiss_hover(&mut self) {
        self.forget_hover();
        self.hover = None;
    }

    /// What is shown may stay; an answer still on its way isn't for this place.
    pub(crate) fn forget_hover(&mut self) {
        self.quick.forget(Ask::Hover);
    }

    fn dismiss_popups(&mut self) {
        self.dismiss_completion();
        self.dismiss_signature();
        self.dismiss_hover();
    }

    /// The rows in view and the one cut off at the bottom.
    pub(crate) fn lay_out(&mut self) -> Viewport {
        let mut vp = self.vp;
        vp.rows += 1;
        self.rows = view::layout(&self.editor, &vp);
        vp
    }

    /// Paints what changed since the last call: one picture per visible row.
    pub fn render(&mut self) -> Vec<RowImage> {
        self.fit();
        let vp = self.lay_out();
        self.widest = self.rows.iter().map(VisualRow::end_col).max().unwrap_or(0).max(self.widest);
        let text = self.editor.text();
        let matches = self.find.shown();
        let decos: Vec<RowDeco> = self
            .rows
            .iter()
            .map(|r| RowDeco {
                spans: self.highlighter.spans(text, r.line),
                matches: matches.clone(),
                current_match: self.find.current,
                diagnostics: self.diagnostics.clone(),
                ..RowDeco::default()
            })
            .collect();
        let frame = Frame {
            width: self.size.0 as usize,
            focused: self.focused,
            line_numbers: self.editor.config.line_numbers,
            total_lines: text.len_lines(),
            folding: self.editor.config.folding && self.editor.full_features(),
            show_carets: true,
            wrapped: self.wrapped(),
            brackets: if self.focused { self.editor.bracket_pair() } else { None },
        };
        let deco = |i: usize, _: &VisualRow| decos.get(i).cloned().unwrap_or_default();
        self.painter.paint(&self.editor, &vp, &self.rows, deco, &frame)
    }

    pub(crate) fn wrapped(&self) -> bool {
        self.editor.config.word_wrap && self.editor.full_features()
    }

    /// Paints every row again next time (the window lost its pictures).
    pub fn repaint(&mut self) {
        self.painter.invalidate();
    }

    /// How many rows are shown.
    pub fn row_count(&self) -> usize {
        self.rows.len()
    }

    // ---- keeping up ----

    /// After anything that may have changed the text or the cursors.
    pub(crate) fn after(&mut self) {
        let edits = self.editor.take_line_edits();
        self.follow_edits(&edits);
        if edits.len() > 2_000 || edits.iter().any(|e| e.removed > usize::MAX / 4) {
            self.highlighter.reset();
        } else {
            for e in edits {
                self.highlighter.edited(e.line, e.removed + 1, e.inserted + 1);
            }
        }
        let (mut moved, mut text) = (false, None);
        for e in self.editor.take_events() {
            match e {
                EditorEvent::DirtyChanged(d) => self.event(SessionEvent::DirtyChanged(d)),
                EditorEvent::TextChanged(v) => text = Some(v),
                EditorEvent::SelectionChanged => moved = true,
                EditorEvent::ReadOnlyRefused => self.note("read-only", String::new(), 0),
            }
        }
        if let Some(v) = text {
            self.text_changed();
            self.event(SessionEvent::TextChanged(v));
        }
        if moved {
            let head = self.editor.selection().primary().head;
            view::reveal(&self.editor, &mut self.vp, head);
            self.dismiss_hover();
            self.find.cursor_moved(self.editor.selection().primary().span());
        }
    }

    /// Moves what belongs to a part of the text along with it, until it is looked for again.
    fn follow_edits(&mut self, edits: &[LineEdit]) {
        if edits.is_empty() {
            return;
        }
        self.find.follow(edits);
        if self.diagnostics.is_empty() {
            return;
        }
        let problems = Rc::make_mut(&mut self.diagnostics);
        if edits.len().saturating_mul(problems.len()) > MOST_MOVES {
            problems.clear();
        }
        problems.retain_mut(|d| {
            let kept = edits.iter().try_fold(d.range.clone(), |r, e| e.chars.keep(&r));
            if let Some(r) = &kept {
                d.range = r.clone();
            }
            kept.is_some()
        });
        self.panel.problems.set(self.diagnostics.to_vec());
    }

    fn text_changed(&mut self) {
        let now = Instant::now();
        self.diagnose_at = Some(now + DIAGNOSE_AFTER);
        if !self.document().is_dirty() {
            // Undone back to what is stored.
            self.drop_recovery();
        } else if self.recovery.is_some() {
            let by = *self.recover_by.get_or_insert(now + self.recover_at_most);
            self.recover_at = Some(by.min(now + RECOVER_AFTER));
        }
        self.refresh_find();
    }

    /// When [`Self::pump`] is next needed; `None` when nothing is going on.
    pub fn next_wake(&self) -> Option<Duration> {
        let now = Instant::now();
        let running = self.busy()
            || self.checking.is_some()
            || self.following.is_some()
            || self.recovering.is_some()
            || self.quick.busy()
            || self.slow.busy()
            || self.find.busy()
            || self.highlighter.pending();
        let due = [
            running.then(|| now + POLL),
            self.diagnose_at,
            self.recover_at,
            self.pointer.hover_at,
            self.banner_until,
            (self.follow && self.following.is_none()).then_some(self.follow_at),
            self.dragging_outside().then(|| now + Duration::from_millis(40)),
        ];
        let next = due.into_iter().flatten().min()?;
        Some(next.saturating_duration_since(now).max(Duration::from_millis(4)))
    }

    /// Takes the results of work done elsewhere and does what is due. Returns whether anything may look
    /// different.
    pub fn pump(&mut self) -> bool {
        let now = Instant::now();
        let mut changed = self.pump_documents(now);
        changed |= self.pump_follow(now);
        changed |= self.pump_language(now);
        changed |= self.pump_find();
        if self.highlighter.pending() {
            let step = self.editor.config.large_files.highlight_step_lines;
            self.highlighter.advance(self.editor.text(), step);
            changed = true;
        }
        if self.recover_at.is_some_and(|t| t <= now) {
            self.recover_at = None;
            self.keep_recovery();
        }
        self.pump_recovery();
        if self.banner_until.is_some_and(|t| t <= now) {
            changed |= self.clear_banner();
        }
        changed | self.pump_pointer(now)
    }

    fn pump_documents(&mut self, _now: Instant) -> bool {
        let mut changed = false;
        if let Some(done) = self.loading.as_ref().and_then(|l| l.job.poll())
            && let Some(loading) = self.loading.take()
        {
            changed = true;
            let replaces = matches!(done, Some(Ok(_) | Err(OpenError::Decode { .. })));
            if !replaces || self.still_expected(&loading) {
                match done {
                    Some(Ok(doc)) => self.loaded(doc, loading.request),
                    Some(Err(e)) => self.open_failed(e, loading.request),
                    None => {
                        self.not_read_again(&loading.request);
                        self.say_about(lost(), loading.request);
                    }
                }
            }
        }
        if let Some(done) = self.saving.as_ref().and_then(|r| r.job.poll())
            && let Some(Running { request, .. }) = self.saving.take()
        {
            changed = true;
            match done.map(|(job, result)| self.editor.document_mut().finish_save(&job, result)) {
                Some(Ok(())) => self.saved(),
                Some(Err(e)) => self.save_failed(e, request),
                None => self.save_lost(request),
            }
        }
        if let Some(done) = self.saving_as.as_ref().and_then(|r| r.job.poll())
            && let Some(Running { request, .. }) = self.saving_as.take()
        {
            changed = true;
            match done.map(|(job, result)| self.editor.document_mut().finish_save_as(&job, result)) {
                Some(Ok(())) => {
                    self.source = self.document().provider().map(|p| (p.clone(), OpenOptions::default()));
                    self.saved();
                }
                Some(Err(e)) => self.save_failed(e, request),
                None => self.save_lost(request),
            }
        }
        if let Some(done) = self.checking.as_ref().and_then(Job::poll) {
            self.checking = None;
            changed |= done.is_some_and(|c| self.checked(c));
        }
        changed
    }

    /// Whether what was read may take the place of the text shown. Typed in since it was asked for, the person is
    /// asked; saved since, it is read again, as what was read may be from before that.
    fn still_expected(&mut self, loading: &Loading) -> bool {
        let doc = self.editor.document();
        if doc.epoch() != loading.epoch {
            return true;
        }
        let Request::Open { provider, options, keep_place } = &loading.request else { return true };
        if doc.version() != loading.version && doc.is_dirty() {
            let request = loading.request.clone();
            self.not_read_again(&request);
            let (code, action, request) = if *keep_place {
                ("reload-dirty", "reload", Request::ReadAgain(options.encoding))
            } else {
                ("open-dirty", "open", request)
            };
            self.say_about(Banner { code, detail: String::new(), actions: vec![action], level: 1 }, request);
            return false;
        }
        if *keep_place && doc.version_token() != loading.token.as_ref() {
            self.load(provider.clone(), options.clone(), true);
            return false;
        }
        true
    }

    /// What was asked of the document that didn't come; of the one still here, it holds.
    fn not_read_again(&mut self, request: &Request) {
        if let (Some(on), Request::Open { keep_place: true, .. }) = (self.follow_next.take(), request) {
            self.set_follow(on);
        }
    }

    /// The thread that saved ended without a word. A close that waited for it doesn't happen.
    fn save_lost(&mut self, request: Request) {
        self.stay_open();
        self.say_about(lost(), request);
    }

    /// Says what was found of the stored document, if it is still the one shown.
    fn checked(&mut self, c: Checked) -> bool {
        let doc = self.document();
        if c.epoch != doc.epoch() || c.token.as_ref() != doc.version_token() || self.busy() {
            return false;
        }
        let conflict = self.banner.as_ref().is_some_and(|b| b.code == "conflict");
        let (code, actions) = match c.found {
            // Said already, by a save that was refused for it, and with more that can be done about it.
            Ok(ExternalChange::Modified(_)) if conflict => return false,
            Ok(ExternalChange::Modified(_)) if doc.is_dirty() => {
                ("changed-dirty", self.with_compare(vec!["reload", "save-as"]))
            }
            Ok(ExternalChange::Modified(_)) => ("changed", self.with_compare(vec!["reload"])),
            Ok(ExternalChange::Deleted) => ("deleted", vec!["save", "save-as"]),
            Ok(ExternalChange::Unchanged) | Err(_) => return false,
        };
        self.say(Banner { code, detail: String::new(), actions, level: 1 });
        true
    }

    fn pump_follow(&mut self, now: Instant) -> bool {
        let mut changed = false;
        if let Some((done, epoch)) = self.following.as_ref().and_then(|(j, e)| j.poll().map(|d| (d, *e))) {
            self.following = None;
            self.follow_at = now + FOLLOW_EVERY;
            match done {
                // Stopped meanwhile, or the document was read again.
                _ if !self.follow || epoch != self.document().epoch() => {}
                Some(Ok(Followed::More(from, more))) if !more.bytes.is_empty() => {
                    self.appended(from, more, now);
                    changed = true;
                }
                Some(Ok(Followed::Restarted)) => self.reload(),
                Some(Err(e)) => {
                    self.follow = false;
                    let (code, detail) = (provider_code(&e), provider_detail(&e));
                    self.say(Banner { code, detail, actions: vec![], level: 2 });
                    changed = true;
                }
                _ => {}
            }
        }
        if self.follow && self.following.is_none() && self.loading.is_none() && self.follow_at <= now {
            let doc = self.editor.document();
            let Some(p) = doc.provider().cloned() else { return changed };
            let (from, epoch) = (doc.loaded_len(), doc.epoch());
            let job = Job::spawn("editor-follow", move || {
                if p.metadata()?.size.is_some_and(|s| s < from) {
                    return Ok(Followed::Restarted);
                }
                Ok(Followed::More(from, p.read_appended(from, FOLLOW_STEP)?))
            });
            self.following = Some((job, epoch));
        }
        changed
    }

    fn appended(&mut self, from: u64, more: Appended, now: Instant) {
        let at_end = self.editor.selection().primary().head == self.editor.text().len_chars();
        if more.bytes.len() == FOLLOW_STEP {
            self.follow_at = now;
        }
        let last = self.editor.text().len_lines().saturating_sub(1);
        let before = self.document().version();
        let added = self.editor.document_mut().take_appended(from, more);
        let version = self.document().version();
        if version == before {
            return;
        }
        self.highlighter.edited(last, 1, added + 1);
        self.event(SessionEvent::TextChanged(version));
        self.refresh_find();
        if at_end {
            self.editor.move_cursors(Movement::DocEnd, false);
        }
        self.after();
        if self.document().loaded_len() > self.editor.config.large_files.max_text_bytes {
            self.follow = false;
            self.note("follow-stopped", String::new(), 1);
        }
    }

    fn loaded(&mut self, doc: Document, request: Request) {
        let Request::Open { provider, options, keep_place } = request else { return };
        if keep_place {
            self.drop_recovery();
            // The same document again: the cursor, the view and a chosen language stay.
            let language = self.document().language().map(str::to_string);
            let head = self.editor.selection().primary().head;
            let top = self.vp.top_line;
            self.editor.set_document(doc);
            self.editor.document_mut().set_language(language);
            self.editor.set_selection(Selection::point(head));
            self.document_arrived();
            view::scroll_to_line(&self.editor, &mut self.vp, top);
            self.following = None;
            let follow = self.follow_next.take().unwrap_or(self.follow);
            if follow != self.follow {
                self.set_follow(follow);
            } else if follow {
                self.hold_for_following();
            }
        } else {
            self.show(doc);
        }
        self.source = Some((provider, options));
        self.event(SessionEvent::Opened);
    }

    fn open_failed(&mut self, e: OpenError, request: Request) {
        self.not_read_again(&request);
        let (code, detail, actions, level): (_, _, Vec<&'static str>, _) = match e {
            OpenError::Binary { .. } => ("binary", String::new(), vec!["hex", "as-text"], 1),
            OpenError::TooLarge { size } => ("too-large", crate::view_model::size_text(size), vec!["hex"], 1),
            OpenError::Decode { preview, .. } => {
                self.show(*preview);
                if let Request::Open { provider, options, .. } = &request {
                    self.source = Some((provider.clone(), options.clone()));
                }
                ("decode", String::new(), vec!["encoding", "hex"], 1)
            }
            OpenError::Provider(p) => (provider_code(&p), provider_detail(&p), vec!["retry"], 2),
        };
        self.say_about(Banner { code, detail, actions, level }, request);
    }

    // ---- language services ----

    pub(crate) fn ask(&mut self, ask: Ask, pos: usize) {
        let q = Question {
            text: self.editor.text().clone(),
            language: self.language.clone(),
            uri: self.document().location().map(str::to_string),
            version: self.document().version(),
            epoch: self.document().epoch(),
            pos,
        };
        match ask {
            Ask::Diagnostics | Ask::Format => self.slow.ask(ask, q),
            _ => self.quick.ask(ask, q),
        }
    }

    /// Asks for completions at the cursor; they show when they arrive, if it is still there.
    pub fn complete(&mut self) {
        if self.services.has_completion(&self.language) && !self.editor.is_read_only() {
            self.ask(Ask::Complete, self.editor.selection().primary().head);
        }
    }

    fn pump_language(&mut self, now: Instant) -> bool {
        if self.diagnose_at.is_some_and(|t| t <= now) {
            self.diagnose_at = None;
            if self.editor.full_features() && self.services.has_diagnostics(&self.language) {
                self.ask(Ask::Diagnostics, 0);
            }
        }
        let mut changed = false;
        while let Some(r) = self.quick.poll().or_else(|| self.slow.poll()) {
            let here = (self.document().epoch(), self.document().version(), self.language.as_str());
            if (r.epoch, r.version, r.language.as_str()) != here {
                continue;
            }
            changed = true;
            let head = self.editor.selection().primary().head;
            match r.answer {
                Answer::Complete(items) if r.pos == head && self.focused => {
                    self.completion =
                        (!items.is_empty()).then_some(CompletionList { items, selected: 0, at: r.pos });
                }
                Answer::Signature(s) if r.pos == head => self.signature = s,
                Answer::Hover(Some(h)) => {
                    let at = h.range.as_ref().map_or(r.pos, |g| g.start);
                    let text = h.contents;
                    self.hover = Some(HoverBox { lines: vec![Saying { text, ..Saying::default() }], at });
                }
                Answer::Definition(places) => match places.into_iter().next() {
                    Some(p) if p.uri.is_none() || p.uri.as_deref() == self.document().location() => {
                        self.select(p.range);
                    }
                    Some(p) => self.event(SessionEvent::OpenLocation(p)),
                    None => self.note("no-definition", String::new(), 0),
                },
                Answer::Diagnostics(d) => self.set_diagnostics(d),
                Answer::Format(Some(e)) => {
                    self.editor.apply_edits(e);
                    self.after();
                }
                Answer::Format(None) => self.note("cannot-format", String::new(), 0),
                _ => {}
            }
        }
        changed
    }

    /// Shows problems an application found itself (a script's error, a validator's answer). The session's own
    /// providers, if the language has any, replace them after the next edit.
    pub fn set_diagnostics(&mut self, d: Vec<Diagnostic>) {
        self.panel.problems.set(d);
        self.diagnostics = Rc::new(self.panel.problems.all().to_vec());
    }

    /// A problem as the window says it. The editor's own ones have codes; a provider's come in its words.
    pub(crate) fn saying(&self, d: &Diagnostic) -> Saying {
        let code = match d.code.as_deref() {
            Some("unmatched-bracket") => "unmatched-bracket",
            Some("unclosed-bracket") => "unclosed-bracket",
            _ => "",
        };
        let arg = if code.is_empty() {
            String::new()
        } else {
            let len = self.document().text().len_chars();
            self.document().text().slice_string(d.range.start.min(len)..d.range.end.min(len))
        };
        Saying { code, arg, text: d.message.clone() }
    }

    pub(crate) fn show_hover(&mut self, pos: usize) {
        let here: Vec<Saying> = self
            .diagnostics
            .iter()
            .filter(|d| d.range.start <= pos && pos < d.range.end.max(d.range.start + 1))
            .map(|d| self.saying(d))
            .collect();
        if !here.is_empty() {
            self.hover = Some(HoverBox { lines: here, at: pos });
        } else if self.services.has_hover(&self.language) {
            self.ask(Ask::Hover, pos);
        }
    }

    /// Selects a place and brings it into view.
    pub fn select(&mut self, range: std::ops::Range<usize>) {
        let len = self.editor.text().len_chars();
        let cursor = Cursor::new(range.start.min(len), range.end.min(len));
        self.editor.set_selection(Selection::single(cursor));
        self.after();
    }

    fn go_to_problem(&mut self, forward: bool) {
        let from = self.editor.selection().primary().start();
        if let Some(d) = self.panel.problems.go(from, forward).cloned() {
            let at = d.range.start;
            let said = self.saying(&d);
            self.select(d.range);
            self.hover = Some(HoverBox { lines: vec![said], at });
        }
    }

    /// Leaves in the list what still fits after more was typed: the new answer takes a moment, and Enter must
    /// not take something that no longer fits.
    pub(crate) fn narrow_completions(&mut self) {
        let Some(mut list) = self.completion.take() else { return };
        let head = self.editor.selection().primary().head;
        let text = self.document().text();
        if head < list.at || !text.slice_string(list.at..head).chars().all(is_word_char) {
            return;
        }
        let chosen = list.items.get(list.selected).map(|i| i.label.clone());
        let mut items = std::mem::take(&mut list.items);
        items.retain(|i| {
            let typed = text.slice_string(list.replaces(i, head).start..head);
            could_be(&i.insert_text, &typed) || could_be(&i.label, &typed)
        });
        if !items.is_empty() {
            list.selected = chosen.and_then(|c| items.iter().position(|i| i.label == c)).unwrap_or(0);
            list.items = items;
            self.completion = Some(list);
        }
    }

    /// Puts a completion in: item `i` of the list, or the selected one.
    pub fn accept_completion(&mut self, i: Option<usize>) {
        let Some(list) = self.completion.take() else { return };
        self.dismiss_completion();
        let Some(item) = list.items.get(i.unwrap_or(list.selected)) else { return };
        let head = self.editor.selection().primary().head;
        let range = list.replaces(item, head);
        let end = range.start + item.insert_text.chars().count();
        if self.editor.apply_edits(vec![(range, item.insert_text.clone())]) {
            self.editor.set_selection(Selection::point(end));
        }
        self.after();
        // A call just completed wants its parameters.
        let last = item.insert_text.chars().next_back();
        if last.is_some_and(|c| self.services.signature_triggers(&self.language).contains(&c)) {
            self.ask(Ask::Signature, self.editor.selection().primary().head);
        }
    }

    // ---- actions ----

    pub fn action_state(&self) -> ActionState {
        ActionState::of(&self.editor, &self.language, &self.flags)
    }

    /// Starts an action by id. False when there is none, or it isn't available now.
    pub fn run(&mut self, id: &str) -> bool {
        if self.actions.get(id).is_none() || !self.actions.is_enabled(id, &self.action_state()) {
            return false;
        }
        self.dismiss_completion();
        let zoom = self.editor.config.zoom;
        if run_editing(&mut self.editor, id).is_some() {
            if (self.editor.config.zoom - zoom).abs() > f32::EPSILON {
                self.apply_font();
            }
            self.after();
            return true;
        }
        let head = self.editor.selection().primary().head;
        match id {
            ids::NEW => self.event(SessionEvent::NewRequested),
            ids::OPEN => self.event(SessionEvent::OpenRequested),
            ids::SAVE => self.save(false),
            ids::SAVE_AS => self.event(SessionEvent::SaveAsRequested),
            ids::RELOAD => self.ask_reopen(Some(self.document().format().encoding)),
            ids::CLOSE => self.request_close(),
            ids::COPY => {
                if let Some(t) = self.editor.copy() {
                    self.set_clipboard(&t);
                }
            }
            ids::CUT => {
                // Only what is safely copied is taken out.
                if let Some(t) = self.editor.copy()
                    && self.set_clipboard(&t)
                {
                    self.editor.cut();
                    self.after();
                }
            }
            ids::PASTE => {
                if let Some(t) = self.clipboard.get().filter(|t| !t.is_empty()) {
                    self.editor.paste(&t);
                    self.after();
                }
            }
            ids::FIND => self.open_find(false),
            ids::REPLACE => self.open_find(true),
            ids::FIND_NEXT => self.find_step(true),
            ids::FIND_PREV => self.find_step(false),
            ids::GO_TO_LINE | ids::LANGUAGE | ids::ENCODING | ids::LINE_ENDING => self.open_pick(id),
            ids::COMPLETE => self.complete(),
            ids::SIGNATURE => self.ask(Ask::Signature, head),
            ids::HOVER => self.show_hover(head),
            ids::DEFINITION => self.ask(Ask::Definition, head),
            ids::FORMAT => self.ask(Ask::Format, 0),
            ids::NEXT_PROBLEM => self.go_to_problem(true),
            ids::PREV_PROBLEM => self.go_to_problem(false),
            ids::TOGGLE_PANEL => self.panel.open = self.panels && !self.panel.open,
            ids::TAB_FOCUS => self.tab_leaves = !self.tab_leaves,
            other => self.event(SessionEvent::Action(other.to_string())),
        }
        true
    }

    /// Copies a text, or says that it couldn't be.
    pub(crate) fn set_clipboard(&mut self, text: &str) -> bool {
        match self.clipboard.set(text) {
            Ok(()) => true,
            Err(e) => {
                self.note("not-copied", e.0, 2);
                false
            }
        }
    }
}

/// A thread ended without an answer.
fn lost() -> Banner {
    Banner { code: "failed", detail: String::new(), actions: vec!["retry"], level: 2 }
}

/// A provider's failure as a code the window has words for.
pub(crate) fn provider_code(e: &ProviderError) -> &'static str {
    match e {
        ProviderError::NotFound => "not-found",
        ProviderError::PermissionDenied => "denied",
        ProviderError::ReadOnly => "save-read-only",
        ProviderError::Conflict { .. } => "conflict",
        ProviderError::Unsupported => "unsupported",
        ProviderError::TooLarge { .. } => "too-large",
        ProviderError::Io(_) | ProviderError::Other(_) => "failed",
    }
}

/// What the system or the provider said itself.
pub(crate) fn provider_detail(e: &ProviderError) -> String {
    match e {
        ProviderError::Io(e) => e.to_string(),
        ProviderError::Other(s) => s.clone(),
        ProviderError::TooLarge { size } => crate::view_model::size_text(*size),
        _ => String::new(),
    }
}

impl EditorSession {
    /// Everything the window's controls do, by name, so the window's side stays one line. Unknown names do
    /// nothing.
    pub fn act(&mut self, what: &str, text: &str, n: i32) {
        let index = usize::try_from(n).ok();
        match what {
            "run" => {
                self.run(text);
            }
            "find-text" => self.set_find_text(text),
            "replace-text" => self.set_replacement(text),
            "find-option" => self.toggle_find_option(text),
            "find-next" => self.find_step(true),
            "find-previous" => self.find_step(false),
            "find-older" => self.find_history(n == 1, true),
            "find-newer" => self.find_history(n == 1, false),
            "find-replacing" => self.toggle_replace(),
            "find-list" => self.list_matches(),
            "find-cancel" => self.cancel_find(),
            "find-close" => self.close_find(),
            "replace-one" => self.replace_one(),
            "replace-all" => self.replace_all(),
            "pick-open" => self.open_pick(text),
            "pick-text" => self.set_pick_text(text),
            "pick-move" => self.move_pick(n as isize),
            "pick-take" => self.accept_pick(index),
            "pick-close" => self.close_pick(),
            "complete-take" => self.accept_completion(index),
            "banner" => self.answer_banner(text),
            "close" => self.answer_close(text),
            "panel-tab" => self.show_panel(match n {
                1 => PanelTab::Problems,
                2 => PanelTab::Results,
                3 => PanelTab::Info,
                _ => PanelTab::Output,
            }),
            "panel-line" => self.open_panel_line(index.unwrap_or(0)),
            "panel-query" => self.panel.query = text.into(),
            "panel" => self.panel_action(text),
            _ => {}
        }
    }
}

#[test]
// Any unexpected provider or session failure is a test failure.
#[allow(clippy::unwrap_used)]
fn a_check_started_before_a_refused_save_cannot_replace_the_conflict() {
    use shellglow_editor::provider::MemoryProvider;

    let store = Arc::new(MemoryProvider::new("one.conf", "one"));
    let doc = Document::open(store.clone(), &OpenOptions::default()).unwrap();
    let mut session = EditorSession::new(doc, SessionOptions::default()).unwrap();
    session.type_text("x");
    store.replace_externally("two");

    // Hold the answer until the save has finished. Neither the epoch nor the token changes on refusal.
    let doc = session.document();
    let check = Checked {
        epoch: doc.epoch(),
        token: doc.version_token().cloned(),
        found: store.check_external_changes(doc.version_token()),
    };
    assert!(matches!(check.found, Ok(ExternalChange::Modified(_))));
    session.save(false);
    let start = Instant::now();
    while session.busy() {
        assert!(start.elapsed() < Duration::from_secs(20));
        session.pump();
        std::thread::yield_now();
    }
    assert_eq!(session.banner().unwrap().code, "conflict");
    session.checked(check);
    let banner = session.banner().unwrap();
    assert_eq!(banner.code, "conflict");
    assert_eq!(banner.actions, ["overwrite", "reload", "save-as"]);
    assert!(session.document().is_dirty());
    assert_eq!(session.document().text().to_string(), "xone");
    assert_eq!(store.bytes(), b"two");
}
