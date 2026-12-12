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
use shellglow_editor::config::EditorConfig;
use shellglow_editor::document::{
    CloseCheck, Document, ExternalStatus, OpenError, OpenOptions, ReadOnlyReason, SaveAsJob, SaveError,
    SaveJob, SavedAs,
};
use shellglow_editor::editor::{Editor, EditorEvent, Movement};
use shellglow_editor::encoding::Encoding;
use shellglow_editor::language::{
    CompletionItem, Diagnostic, Hover, LanguageServices, Location, SignatureHelp,
};
use shellglow_editor::panels::{OutputKind, OutputPanel, ProblemsPanel};
use shellglow_editor::provider::{DocumentProvider, ProviderError, Sensitivity, VersionToken};
use shellglow_editor::recovery::RecoveryStore;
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
            Some(r) if r.start <= self.at && r.end >= self.at => r.start..r.end.max(head),
            _ => self.at.min(head)..head,
        }
    }
}

/// Whether the letters of `typed` come in `word` in their order, in either case.
fn could_be(word: &str, typed: &str) -> bool {
    let mut rest = word.chars().flat_map(char::to_lowercase);
    typed.chars().flat_map(char::to_lowercase).all(|c| rest.any(|w| w == c))
}

/// A finished save, with what it was and how it went.
type SaveDone = (SaveJob, Result<Option<VersionToken>, ProviderError>);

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
    pub show_toolbar: bool,
    pub show_status: bool,
    pub panels: bool,
    pub panel: Panel,
    pub(crate) find: FindBar,
    pub(crate) pick: Option<Pick>,
    pub(crate) completion: Option<CompletionList>,
    pub(crate) signature: Option<SignatureHelp>,
    pub(crate) hover: Option<(Hover, usize)>,
    pub(crate) banner: Option<Banner>,
    banner_until: Option<Instant>,
    /// Asking whether to save before closing.
    pub(crate) closing: bool,
    close_after_save: bool,
    pub(crate) diagnostics: Rc<Vec<Diagnostic>>,
    /// Tab moves the keyboard on instead of indenting.
    pub(crate) tab_leaves: bool,
    pub(crate) pointer: crate::input::Pointer,
    source: Option<(Arc<dyn DocumentProvider>, OpenOptions)>,
    loading: Option<(Job<Result<Document, OpenError>>, bool)>,
    saving: Option<Job<SaveDone>>,
    saving_as: Option<Job<(SaveAsJob, Result<SavedAs, ProviderError>)>>,
    checking: Option<Job<Result<ExternalStatus, ProviderError>>>,
    follow: bool,
    /// To follow the document being loaded, once it is here.
    follow_next: bool,
    follow_at: Instant,
    following: Option<Job<Result<Followed, ProviderError>>>,
    diagnose_at: Option<Instant>,
    recover_at: Option<Instant>,
    recovered: bool,
    last_len: usize,
    pub(crate) mixed_endings: bool,
    events: Vec<SessionEvent>,
    /// The widest line seen, in cells, for the sideways scroll bar.
    pub(crate) widest: usize,
}

enum Followed {
    More(Vec<u8>, Option<VersionToken>),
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
            follow_next: false,
            follow_at: Instant::now(),
            following: None,
            diagnose_at: None,
            recover_at: None,
            recovered: false,
            last_len: 0,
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
        self.source = Some((provider.clone(), options.clone()));
        self.load(provider, options, false);
    }

    fn load(&mut self, provider: Arc<dyn DocumentProvider>, options: OpenOptions, keep_place: bool) {
        self.banner = None;
        let job = Job::spawn("editor-load", move || Document::open(provider, &options));
        self.loading = Some((job, keep_place));
    }

    /// Shows another document.
    pub fn set_document(&mut self, doc: Document) {
        self.editor.set_document(doc);
        self.editor.set_selection(Selection::point(0));
        if self.editor.config.detect_indentation {
            self.editor.detect_indentation();
        }
        self.vp.top_line = 0;
        self.vp.top_row = 0;
        self.vp.scroll_x = 0;
        self.follow = false;
        self.document_arrived();
        if std::mem::take(&mut self.follow_next) {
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
        self.completion = None;
        self.signature = None;
        self.hover = None;
        self.find.forget();
        self.set_diagnostics(Vec::new());
        self.recovered = false;
        self.last_len = self.editor.text().len_chars();
        self.find.len = self.last_len;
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
        self.diagnose_at = Some(Instant::now());
    }

    fn apply_language(&mut self, id: &str) {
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
                self.banner = None;
                self.saving = Some(Job::spawn("editor-save", move || {
                    let result = job.run();
                    (job, result)
                }));
            }
            Err(e) => self.save_failed(e),
        }
    }

    /// Saves to a new place, which then is the document's own.
    pub fn save_as(&mut self, via: Arc<dyn DocumentProvider>, location: &str) {
        if self.saving.is_some() || self.saving_as.is_some() {
            return;
        }
        match self.editor.document().prepare_save_as(via, location) {
            Ok(job) => {
                self.banner = None;
                self.saving_as = Some(Job::spawn("editor-save", move || {
                    let result = job.run();
                    (job, result)
                }));
            }
            Err(e) => self.save_failed(e),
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

    fn save_failed(&mut self, e: SaveError) {
        let (code, detail, actions): (_, _, Vec<&'static str>) = match &e {
            SaveError::NeedsLocation => {
                self.event(SessionEvent::SaveAsRequested);
                return;
            }
            SaveError::Conflict => ("conflict", String::new(), vec!["overwrite", "reload", "save-as"]),
            SaveError::ReadOnly(_) => ("save-read-only", String::new(), vec!["save-as"]),
            SaveError::Encode(e) => ("cannot-encode", e.to_string(), vec!["encoding"]),
            SaveError::Provider(p) => (provider_code(p), provider_detail(p), vec!["retry", "save-as"]),
        };
        self.stay_open();
        self.say(Banner { code, detail, actions, level: 2 });
    }

    fn saved(&mut self) {
        self.editor.refresh_dirty();
        self.recover_at = None;
        self.drop_recovery();
        // The name may be another now, and with it the language.
        if self.document().language().is_none() {
            let path = self.document().location().unwrap_or_else(|| self.document().name());
            let id = self.languages.detect(Some(path), "").id;
            if id != "plain" && id != self.language {
                self.apply_language(id);
            }
        }
        self.event(SessionEvent::Saved);
        self.after();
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
        let mut options = self.source.as_ref().map(|s| s.1.clone()).unwrap_or_default();
        options.encoding = encoding;
        options.force_text = false;
        self.load(provider, options, true);
    }

    /// Asks the provider whether the document changed where it is kept: done when the keyboard comes back.
    pub fn check_external(&mut self) {
        let busy = self.checking.is_some() || self.busy() || self.follow;
        let doc = self.editor.document();
        let Some(p) = doc.provider().filter(|p| !busy && p.capabilities().detect_changes) else { return };
        let (p, token, dirty) = (p.clone(), doc.version_token().cloned(), doc.is_dirty());
        self.checking = Some(Job::spawn("editor-check", move || {
            use shellglow_editor::provider::ExternalChange as E;
            Ok(match p.check_external_changes(token.as_ref())? {
                E::Unchanged => ExternalStatus::Unchanged,
                E::Deleted => ExternalStatus::Deleted,
                E::Modified(_) if dirty => ExternalStatus::ChangedWhileDirty,
                E::Modified(_) => ExternalStatus::ChangedClean,
            })
        }));
    }

    /// Follows what is added to the stored document (a log being written), keeping the end in view while the
    /// cursor is there. Needs a document without unsaved changes; it is read-only from then on.
    pub fn set_follow(&mut self, on: bool) {
        if self.loading.is_some() {
            self.follow_next = on;
            return;
        }
        let can = self.document().provider().is_some_and(|p| p.capabilities().follow);
        self.follow = on && can && !self.document().is_dirty();
        self.follow_at = Instant::now();
        if self.follow {
            self.editor.document_mut().set_read_only(true);
            self.editor.move_cursors(Movement::DocEnd, false);
            self.after();
        }
    }

    pub fn following(&self) -> bool {
        self.follow
    }

    /// The person wants to close: gives [`SessionEvent::CloseRequested`] at once when nothing would be lost,
    /// otherwise asks first.
    pub fn request_close(&mut self) {
        match self.document().close_check() {
            CloseCheck::Clean => self.event(SessionEvent::CloseRequested),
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

    fn recovery_key(&self) -> String {
        self.document().location().unwrap_or_else(|| self.document().name()).to_string()
    }

    fn keep_recovery(&mut self) {
        let doc = self.editor.document();
        let Some(store) = self.recovery.clone() else { return };
        if !doc.is_dirty() || doc.sensitivity() == Sensitivity::Sensitive {
            return;
        }
        let (name, snap, sens) = (doc.name().to_string(), doc.snapshot(), doc.sensitivity());
        let key = self.recovery_key();
        self.recovered = true;
        let _ = std::thread::Builder::new().name("editor-recovery".into()).spawn(move || {
            let _ = store.keep(&key, &name, &snap, sens);
        });
    }

    fn drop_recovery(&mut self) {
        if std::mem::take(&mut self.recovered)
            && let Some(store) = &self.recovery
        {
            let _ = store.discard(&self.recovery_key());
        }
    }

    // ---- what is said ----

    pub(crate) fn say(&mut self, b: Banner) {
        self.banner = Some(b);
        self.banner_until = None;
    }

    /// Something worth saying once; it goes by itself.
    pub(crate) fn note(&mut self, code: &'static str, detail: String, level: i32) {
        self.banner = Some(Banner { code, detail, actions: Vec::new(), level });
        self.banner_until = Some(Instant::now() + NOTE_FOR);
    }

    pub fn banner(&self) -> Option<&Banner> {
        self.banner.as_ref()
    }

    /// One of the banner's actions, or `dismiss`.
    pub fn answer_banner(&mut self, action: &str) {
        let source = self.source.clone();
        let opened = self.document().provider().is_some() || self.document().is_dirty();
        self.banner = None;
        match (action, source) {
            ("retry", Some((p, o))) if !opened => self.load(p, o, false),
            ("retry", _) => self.save(false),
            ("overwrite" | "save", _) => self.save(true),
            ("reload", _) => self.reload(),
            ("save-as", _) => self.event(SessionEvent::SaveAsRequested),
            ("encoding", _) => self.open_pick(ids::ENCODING),
            ("hex", Some((p, _))) => self.event(SessionEvent::HexRequested(p)),
            ("as-text", Some((p, o))) => self.load(p, OpenOptions { force_text: true, ..o }, false),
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
            self.completion = None;
            self.signature = None;
        }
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
            self.hover = None;
            self.find.cursor_moved(self.editor.selection().primary().span());
        }
    }

    fn text_changed(&mut self) {
        let now = Instant::now();
        // Problems stay on their text until they are looked for again.
        let len = self.editor.text().len_chars();
        let delta = len as isize - self.last_len as isize;
        self.last_len = len;
        if !self.diagnostics.is_empty() {
            let head = self.editor.selection().primary().head;
            let from = if delta > 0 { head.saturating_sub(delta.unsigned_abs()) } else { head };
            let shift = |p: usize| {
                let moved = if p > from { p.saturating_add_signed(delta).max(from) } else { p };
                moved.min(len)
            };
            for d in Rc::make_mut(&mut self.diagnostics) {
                d.range = shift(d.range.start)..shift(d.range.end);
            }
            self.panel.problems.set(self.diagnostics.to_vec());
        }
        self.diagnose_at = Some(now + DIAGNOSE_AFTER);
        if self.recovery.is_some() && self.document().is_dirty() {
            self.recover_at = Some(now + RECOVER_AFTER);
        }
        self.refresh_find();
    }

    /// When [`Self::pump`] is next needed; `None` when nothing is going on.
    pub fn next_wake(&self) -> Option<Duration> {
        let now = Instant::now();
        let running = self.busy()
            || self.checking.is_some()
            || self.following.is_some()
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
        if self.banner_until.is_some_and(|t| t <= now) {
            self.banner_until = None;
            self.banner = None;
            changed = true;
        }
        changed | self.pump_pointer(now)
    }

    fn pump_documents(&mut self, _now: Instant) -> bool {
        let mut changed = false;
        if let Some((done, keep)) = self.loading.as_ref().and_then(|(j, k)| j.poll().map(|d| (d, *k))) {
            self.loading = None;
            changed = true;
            match done {
                Some(Ok(doc)) => self.loaded(doc, keep),
                Some(Err(e)) => self.open_failed(e),
                None => {
                    let actions = vec!["retry"];
                    self.say(Banner { code: "failed", detail: String::new(), actions, level: 2 });
                }
            }
        }
        if let Some(done) = self.saving.as_ref().and_then(Job::poll) {
            self.saving = None;
            changed = true;
            if let Some((job, result)) = done {
                match self.editor.document_mut().finish_save(&job, result) {
                    Ok(()) => self.saved(),
                    Err(e) => self.save_failed(e),
                }
            }
        }
        if let Some(done) = self.saving_as.as_ref().and_then(Job::poll) {
            self.saving_as = None;
            changed = true;
            if let Some((job, result)) = done {
                let old = self.recovery_key();
                match self.editor.document_mut().finish_save_as(&job, result) {
                    Ok(()) => {
                        if let Some(store) = self.recovery.as_ref().filter(|_| self.recovered) {
                            let _ = store.discard(&old);
                        }
                        self.source = self.document().provider().map(|p| (p.clone(), OpenOptions::default()));
                        self.saved();
                    }
                    Err(e) => self.save_failed(e),
                }
            }
        }
        if let Some(done) = self.checking.as_ref().and_then(Job::poll) {
            self.checking = None;
            let say = match done {
                Some(Ok(ExternalStatus::ChangedClean)) => Some(("changed", vec!["reload"])),
                Some(Ok(ExternalStatus::ChangedWhileDirty)) => {
                    Some(("changed-dirty", vec!["reload", "save-as"]))
                }
                Some(Ok(ExternalStatus::Deleted)) => Some(("deleted", vec!["save", "save-as"])),
                _ => None,
            };
            if let Some((code, actions)) = say {
                self.say(Banner { code, detail: String::new(), actions, level: 1 });
                changed = true;
            }
        }
        changed
    }

    fn pump_follow(&mut self, now: Instant) -> bool {
        let mut changed = false;
        if let Some(done) = self.following.as_ref().and_then(Job::poll) {
            self.following = None;
            self.follow_at = now + FOLLOW_EVERY;
            match done {
                Some(Ok(Followed::More(bytes, token))) if !bytes.is_empty() && self.follow => {
                    self.appended(&bytes, token, now);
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
            let from = doc.loaded_len();
            self.following = Some(Job::spawn("editor-follow", move || {
                if p.metadata()?.size.is_some_and(|s| s < from) {
                    return Ok(Followed::Restarted);
                }
                let bytes = p.read_appended(from, FOLLOW_STEP)?;
                Ok(Followed::More(bytes, p.version_token().ok().flatten()))
            }));
        }
        changed
    }

    fn appended(&mut self, bytes: &[u8], token: Option<VersionToken>, now: Instant) {
        let at_end = self.editor.selection().primary().head == self.editor.text().len_chars();
        if bytes.len() == FOLLOW_STEP {
            self.follow_at = now;
        }
        let last = self.editor.text().len_lines().saturating_sub(1);
        let added = self.editor.document_mut().take_appended(bytes, token);
        self.highlighter.edited(last, 1, added + 1);
        self.last_len = self.editor.text().len_chars();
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

    fn loaded(&mut self, doc: Document, keep_place: bool) {
        if keep_place {
            // The same document again: the cursor, the view and a chosen language stay.
            let language = self.document().language().map(str::to_string);
            let head = self.editor.selection().primary().head;
            let top = self.vp.top_line;
            self.editor.set_document(doc);
            self.editor.document_mut().set_language(language);
            self.editor.set_selection(Selection::point(head));
            self.document_arrived();
            view::scroll_to_line(&self.editor, &mut self.vp, top);
            if self.follow {
                self.editor.document_mut().set_read_only(true);
            }
        } else {
            self.set_document(doc);
        }
        self.event(SessionEvent::Opened);
    }

    fn open_failed(&mut self, e: OpenError) {
        let (code, detail, actions, level): (_, _, Vec<&'static str>, _) = match e {
            OpenError::Binary { .. } => ("binary", String::new(), vec!["hex", "as-text"], 1),
            OpenError::TooLarge { size } => ("too-large", crate::view_model::size_text(size), vec!["hex"], 1),
            OpenError::Decode { preview, .. } => {
                self.set_document(*preview);
                ("decode", String::new(), vec!["encoding", "hex"], 1)
            }
            OpenError::Provider(p) => (provider_code(&p), provider_detail(&p), vec!["retry"], 2),
        };
        self.say(Banner { code, detail, actions, level });
    }

    // ---- language services ----

    pub(crate) fn ask(&mut self, ask: Ask, pos: usize) {
        let q = Question {
            ask,
            text: self.editor.text().clone(),
            language: self.language.clone(),
            uri: self.document().location().map(str::to_string),
            version: self.document().version(),
            pos,
        };
        match ask {
            Ask::Diagnostics | Ask::Format => self.slow.ask(q),
            _ => self.quick.ask(q),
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
            if r.version != self.document().version() {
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
                    self.hover = Some((h, at));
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

    pub(crate) fn show_hover(&mut self, pos: usize) {
        let here: Vec<&str> = self
            .diagnostics
            .iter()
            .filter(|d| d.range.start <= pos && pos < d.range.end.max(d.range.start + 1))
            .map(|d| d.message.as_str())
            .collect();
        if !here.is_empty() {
            self.hover = Some((Hover { contents: here.join("\n"), range: None }, pos));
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
        if let Some(d) = self.panel.problems.next_from(from, forward).cloned() {
            let at = d.range.start;
            self.select(d.range);
            self.hover = Some((Hover { contents: d.message, range: None }, at));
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
        self.completion = None;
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
            ids::RELOAD if self.document().is_dirty() => {
                let actions = vec!["reload"];
                self.say(Banner { code: "reload-dirty", detail: String::new(), actions, level: 1 });
            }
            ids::RELOAD => self.reload(),
            ids::CLOSE => self.request_close(),
            ids::COPY => {
                if let Some(t) = self.editor.copy() {
                    self.clipboard.set(&t);
                }
            }
            ids::CUT => {
                if let Some(t) = self.editor.cut() {
                    self.clipboard.set(&t);
                }
                self.after();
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

    pub(crate) fn set_clipboard(&mut self, text: &str) {
        self.clipboard.set(text);
    }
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
