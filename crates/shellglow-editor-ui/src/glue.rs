// SPDX-License-Identifier: GPL-3.0-only
//! Ties sessions to a window. Slint makes a window's types inside the application that compiles it, so this is
//! a macro the application calls once, where those types are in scope:
//!
//! ```ignore
//! slint::include_modules!();
//! shellglow_editor_ui::bind_editor!(MainWindow);
//!
//! let hub = editor_hub::Hub::attach(&window);
//! hub.add_editor("notes", session);
//! ```
//!
//! The application's root `.slint` file must export `EditorApi`, `EditorColors`, `DiffApi` and `HexApi`.
//! docs/editor/embedding.md has the whole of it.

use crate::painter::RowImage;
use slint::{Image, Model, Rgb8Pixel, SharedPixelBuffer, VecModel};

/// Makes a model hold `new`, touching only the lines that differ, so what is on screen keeps its state (what
/// is hovered, what has the keyboard).
pub fn sync<T: Clone + PartialEq + 'static>(model: &VecModel<T>, new: Vec<T>) {
    while model.row_count() > new.len() {
        model.remove(model.row_count() - 1);
    }
    for (i, n) in new.into_iter().enumerate() {
        match model.row_data(i) {
            Some(old) if old == n => {}
            Some(_) => model.set_row_data(i, n),
            None => model.push(n),
        }
    }
}

/// Puts freshly drawn rows on screen. Rows not given are as they were.
pub fn put_rows(model: &VecModel<Image>, count: usize, drawn: Vec<RowImage>) {
    while model.row_count() > count {
        model.remove(model.row_count() - 1);
    }
    while model.row_count() < count {
        model.push(Image::default());
    }
    for r in drawn {
        if r.row < count && r.rgb.len() == r.width as usize * r.height as usize * 3 {
            let pixels = SharedPixelBuffer::<Rgb8Pixel>::clone_from_slice(&r.rgb, r.width, r.height);
            model.set_row_data(r.row, Image::from_rgb8(pixels));
        }
    }
}

/// Makes the module `editor_hub`, with its `Hub`, for the window type given.
#[macro_export]
macro_rules! bind_editor {
    ($app:ty) => {
        /// The editors, comparisons and hex viewers of one window.
        #[allow(dead_code)]
        pub mod editor_hub {
            use super::*;
            use slint::{Color, ComponentHandle, Global, Model, ModelRc, SharedString, VecModel};
            use std::cell::{Cell, RefCell};
            use std::rc::{Rc, Weak};
            use std::time::Duration;
            use $crate::diff_session::{DiffEvent, DiffSession, DiffView as DiffSays};
            use $crate::glue::{put_rows, sync};
            use $crate::hex_session::{HexSession, HexView as HexSays};
            use $crate::keys::from_window;
            use $crate::painter::{Palette, Rgb};
            use $crate::session::{EditorSession, SessionEvent};
            use $crate::view_model::EditorView as EditorSays;

            /// What the application hears, with the id it gave.
            pub enum HubEvent {
                Editor(SessionEvent),
                Diff(DiffEvent),
            }

            struct EditorSlot {
                session: EditorSession,
                said: Option<EditorSays>,
                data: EditorData,
                /// In logical pixels, as the window says it.
                size: (f32, f32),
                rows: Rc<VecModel<slint::Image>>,
                tools: Rc<VecModel<EditorTool>>,
                answers: Rc<VecModel<SharedString>>,
                choices: Rc<VecModel<EditorChoice>>,
                completions: Rc<VecModel<EditorCompletion>>,
                sayings: Rc<VecModel<EditorSaying>>,
                lines: Rc<VecModel<EditorPanelLine>>,
            }

            struct DiffSlot {
                session: DiffSession,
                said: Option<DiffSays>,
                data: DiffData,
                /// In logical pixels, as the window says it.
                size: (f32, f32),
                old: Rc<VecModel<slint::Image>>,
                new: Rc<VecModel<slint::Image>>,
                marks: Rc<VecModel<DiffMark>>,
                overview: Rc<VecModel<DiffSpan>>,
            }

            struct HexSlot {
                session: HexSession,
                said: Option<HexSays>,
                data: HexData,
                /// In logical pixels, as the window says it.
                size: (f32, f32),
                rows: Rc<VecModel<slint::Image>>,
            }

            type Listener = Rc<dyn Fn(&Rc<Hub>, &str, HubEvent)>;

            pub struct Hub {
                app: slint::Weak<$app>,
                editors: RefCell<Vec<EditorSlot>>,
                diffs: RefCell<Vec<DiffSlot>>,
                hexes: RefCell<Vec<HexSlot>>,
                editor_model: Rc<VecModel<EditorData>>,
                diff_model: Rc<VecModel<DiffData>>,
                hex_model: Rc<VecModel<HexData>>,
                timer: slint::Timer,
                soon: Cell<bool>,
                /// How many `with_` calls are running, one inside the other.
                inside: Cell<u32>,
                listener: RefCell<Option<Listener>>,
            }

            fn s(t: &str) -> SharedString {
                SharedString::from(t)
            }

            fn int(n: usize) -> i32 {
                i32::try_from(n).unwrap_or(i32::MAX)
            }

            fn rgb(c: Color) -> Rgb {
                [c.red(), c.green(), c.blue()]
            }

            /// The theme's colours, as the painter takes them.
            pub fn palette(app: &$app) -> Palette {
                let c = app.global::<EditorColors>();
                Palette {
                    ground: rgb(c.get_ground()),
                    text: rgb(c.get_text()),
                    gutter_text: rgb(c.get_gutter_text()),
                    gutter_current: rgb(c.get_gutter_current()),
                    current_line: rgb(c.get_current_line()),
                    selection: rgb(c.get_selection()),
                    selection_text: c.get_selection_text_on().then(|| rgb(c.get_selection_text())),
                    caret: rgb(c.get_caret()),
                    find: rgb(c.get_find()),
                    find_current: rgb(c.get_find_current()),
                    find_current_text: rgb(c.get_find_current_text()),
                    bracket: rgb(c.get_bracket()),
                    whitespace: rgb(c.get_whitespace()),
                    trailing: rgb(c.get_trailing()),
                    ruler: rgb(c.get_ruler()),
                    error: rgb(c.get_error()),
                    warning: rgb(c.get_warning()),
                    info: rgb(c.get_info()),
                    added: rgb(c.get_added()),
                    removed: rgb(c.get_removed()),
                    modified: rgb(c.get_modified()),
                    added_strong: rgb(c.get_added_strong()),
                    removed_strong: rgb(c.get_removed_strong()),
                    tokens: c.get_tokens().iter().map(rgb).collect(),
                }
            }

            impl EditorSlot {
                /// Draws what changed and tells the window. True when the data it shows changed.
                fn refresh(&mut self, scale: f32) -> bool {
                    if self.size.0 <= 0.0 || self.size.1 <= 0.0 {
                        // Not on screen: nothing to draw, but what it says (unsaved, a name) is kept right.
                    } else {
                        self.session.resize(self.size.0 * scale, self.size.1 * scale, scale);
                        let drawn = self.session.render();
                        put_rows(&self.rows, self.session.row_count(), drawn);
                    }
                    let v = self.session.view();
                    if self.said.as_ref() == Some(&v) {
                        return false;
                    }
                    self.tell(&v);
                    self.said = Some(v);
                    true
                }

                fn tell(&mut self, v: &EditorSays) {
                    sync(
                        &self.tools,
                        v.toolbar
                            .iter()
                            .map(|t| EditorTool {
                                id: s(&t.id),
                                label: s(t.tooltip.as_deref().unwrap_or(&t.label)),
                                icon: s(t.icon.as_deref().unwrap_or_default()),
                                shortcut: s(t.shortcut.as_deref().unwrap_or_default()),
                                enabled: t.enabled,
                                gap: t.starts_group,
                            })
                            .collect(),
                    );
                    let banner = v.banner.clone();
                    sync(&self.answers, banner.iter().flat_map(|b| b.actions.iter().map(|a| s(a))).collect());
                    let d = &mut self.data;
                    d.state = EditorState {
                        name: s(&v.name),
                        dirty: v.dirty,
                        busy: v.busy,
                        read_only: s(v.read_only),
                        reduced: v.reduced,
                        cell_w: v.cell_w,
                        cell_h: v.cell_h,
                        caret_x: v.caret_x,
                        caret_y: v.caret_y,
                        caret_on: v.caret_on,
                        top: v.top,
                        shown: v.shown,
                        left: v.left,
                        shown_across: v.shown_across,
                        show_toolbar: v.show_toolbar,
                        show_status: v.show_status,
                        line: int(v.status.line),
                        column: int(v.status.column),
                        chars: int(v.status.selected_chars),
                        selected_lines: int(v.status.selected_lines),
                        cursors: int(v.status.cursors),
                        line_count: int(v.status.lines),
                        line_text: s(&v.line_text),
                        language: s(&v.language),
                        language_id: s(&v.language_id),
                        encoding: s(v.encoding),
                        bom: v.bom,
                        line_ending: s(v.line_ending),
                        mixed: v.mixed_endings,
                        spaces: v.spaces,
                        tab_width: v.tab_width,
                        zoom: v.zoom,
                        tab_leaves: v.tab_leaves,
                        following: v.following,
                        wrap: v.wrap,
                        banner: s(banner.as_ref().map_or("", |b| b.code)),
                        banner_detail: s(banner.as_ref().map_or("", |b| b.detail.as_str())),
                        banner_answers: ModelRc::from(self.answers.clone()),
                        banner_level: banner.as_ref().map_or(0, |b| b.level),
                        closing: v.closing,
                        errors: v.problems.0,
                        warnings: v.problems.1,
                        notes: v.problems.2,
                        has_panel: v.has_panel,
                    };
                    let f = &v.find;
                    d.find = EditorFind {
                        open: f.open,
                        replacing: f.replacing,
                        pattern: s(&f.pattern),
                        replacement: s(&f.replacement),
                        case: f.case,
                        word: f.word,
                        regex: f.regex,
                        selection: f.selection,
                        current: f.current,
                        count: f.count,
                        more: f.more,
                        busy: f.busy,
                        replacing_all: f.replacing_all,
                        problem: s(f.problem),
                        problem_detail: s(&f.problem_detail),
                        before: s(&f.before),
                        after: s(&f.after),
                        turn: f.turn,
                    };
                    if let Some(p) = &v.pick {
                        sync(
                            &self.choices,
                            p.items
                                .iter()
                                .map(|i| EditorChoice {
                                    id: s(&i.id),
                                    label: s(&i.label),
                                    note: s(i.note),
                                    number: i.number,
                                    current: i.current,
                                })
                                .collect(),
                        );
                        d.pick.kind = s(&p.kind);
                        d.pick.query = s(&p.query);
                        d.pick.selected = p.selected;
                        d.pick.lines = p.lines;
                    }
                    d.pick.open = v.pick.is_some();
                    if let Some(c) = &v.completion {
                        sync(
                            &self.completions,
                            c.items
                                .iter()
                                .map(|i| EditorCompletion {
                                    label: s(&i.label),
                                    detail: s(&i.detail),
                                    sign: s(i.sign),
                                    tone: s(i.tone),
                                })
                                .collect(),
                        );
                        d.hint.selected = c.selected;
                        d.hint.doc = s(&c.doc);
                    }
                    d.hint.completing = v.completion.is_some();
                    if let Some(g) = &v.signature {
                        d.hint.before = s(&g.before);
                        d.hint.now = s(&g.current);
                        d.hint.after = s(&g.after);
                        d.hint.signature_doc = s(&g.doc);
                    }
                    d.hint.signature = v.signature.is_some();
                    if let Some(h) = &v.hover {
                        d.hint.hover_x = h.x;
                        d.hint.hover_y = h.y;
                        sync(
                            &self.sayings,
                            h.lines
                                .iter()
                                .map(|l| EditorSaying { code: s(l.code), arg: s(&l.arg), text: s(&l.text) })
                                .collect(),
                        );
                    }
                    d.hint.hover = v.hover.is_some();
                    if let Some(p) = &v.panel {
                        sync(
                            &self.lines,
                            p.lines
                                .iter()
                                .map(|l| EditorPanelLine {
                                    kind: l.kind,
                                    text: s(&l.text),
                                    code: s(l.code),
                                    arg: s(&l.arg),
                                    detail: s(&l.detail),
                                    index: l.index,
                                })
                                .collect(),
                        );
                        d.panel.tab = p.tab;
                        d.panel.query = s(&p.query);
                        d.panel.more = p.more;
                        d.panel.has_output = p.has_output;
                        d.panel.status = s(&p.status);
                        d.panel.status_kind = p.status_kind;
                        d.panel.errors = p.errors;
                        d.panel.warnings = p.warnings;
                        d.panel.information = p.information;
                        d.panel.hints = p.hints;
                    }
                    d.panel.open = v.panel.is_some();
                }
            }

            impl DiffSlot {
                fn refresh(&mut self, scale: f32) -> bool {
                    if self.size.0 > 0.0 && self.size.1 > 0.0 {
                        self.session.resize(self.size.0 * scale, self.size.1 * scale, scale);
                        let (old, new) = self.session.render();
                        let n = self.session.visible();
                        put_rows(&self.old, n, old);
                        put_rows(&self.new, if self.session.is_unified() { 0 } else { n }, new);
                    }
                    let v = self.session.view();
                    if self.said.as_ref() == Some(&v) {
                        return false;
                    }
                    sync(&self.marks, v.marks.iter().map(|&(hunk, y)| DiffMark { hunk, y }).collect());
                    sync(
                        &self.overview,
                        v.overview
                            .iter()
                            .map(|&(start, size, kind)| DiffSpan { start, size, kind })
                            .collect(),
                    );
                    self.data.state = DiffState {
                        old_title: s(&v.old_title),
                        new_title: s(&v.new_title),
                        unified: v.unified,
                        busy: v.busy,
                        identical: v.identical,
                        degraded: s(v.degraded),
                        note: s(v.note),
                        current_result: v.is_current,
                        added: v.added,
                        removed: v.removed,
                        modified: v.modified,
                        hunks: v.hunks,
                        current: v.current,
                        whitespace: v.whitespace,
                        ignore_case: v.ignore_case,
                        ignore_endings: v.ignore_endings,
                        to_old: v.to_old,
                        to_new: v.to_new,
                        cell_h: v.cell_h,
                        top: v.top,
                        shown: v.shown,
                        left: v.left,
                        shown_across: v.shown_across,
                    };
                    self.said = Some(v);
                    true
                }
            }

            impl HexSlot {
                fn refresh(&mut self, scale: f32) -> bool {
                    if self.size.0 > 0.0 && self.size.1 > 0.0 {
                        self.session.resize(self.size.0 * scale, self.size.1 * scale, scale);
                        let drawn = self.session.render();
                        put_rows(&self.rows, self.session.visible(), drawn);
                    }
                    let v = self.session.view();
                    if self.said.as_ref() == Some(&v) {
                        return false;
                    }
                    self.data.state = HexState {
                        title: s(&v.title),
                        size: s(&v.size),
                        offset: s(&v.offset),
                        cell_h: v.cell_h,
                        top: v.top,
                        shown: v.shown,
                        busy: v.busy,
                        note: s(v.note),
                        detail: s(&v.detail),
                    };
                    self.said = Some(v);
                    true
                }
            }

            impl Hub {
                /// Connects a window. Keep what it returns for as long as the window lives.
                pub fn attach(app: &$app) -> Rc<Self> {
                    let hub = Rc::new(Self {
                        app: app.as_weak(),
                        editors: RefCell::default(),
                        diffs: RefCell::default(),
                        hexes: RefCell::default(),
                        editor_model: Rc::default(),
                        diff_model: Rc::default(),
                        hex_model: Rc::default(),
                        timer: slint::Timer::default(),
                        soon: Cell::new(false),
                        inside: Cell::new(0),
                        listener: RefCell::default(),
                    });
                    hub.connect_editors(app);
                    hub.connect_diffs(app);
                    hub.connect_hexes(app);
                    hub
                }

                /// Calls `f` for everything the application should know of or do. `f` may use the hub.
                pub fn on_event(&self, f: impl Fn(&Rc<Hub>, &str, HubEvent) + 'static) {
                    *self.listener.borrow_mut() = Some(Rc::new(f));
                }

                pub fn add_editor(self: &Rc<Self>, id: &str, mut session: EditorSession) {
                    self.remove_editor(id);
                    if let Some(app) = self.app.upgrade() {
                        session.set_palette(palette(&app));
                    }
                    let mut slot = EditorSlot {
                        session,
                        said: None,
                        data: EditorData { id: s(id), ..Default::default() },
                        size: (0.0, 0.0),
                        rows: Rc::default(),
                        tools: Rc::default(),
                        answers: Rc::default(),
                        choices: Rc::default(),
                        completions: Rc::default(),
                        sayings: Rc::default(),
                        lines: Rc::default(),
                    };
                    slot.data.rows = ModelRc::from(slot.rows.clone());
                    slot.data.tools = ModelRc::from(slot.tools.clone());
                    slot.data.pick.items = ModelRc::from(slot.choices.clone());
                    slot.data.hint.completions = ModelRc::from(slot.completions.clone());
                    slot.data.hint.sayings = ModelRc::from(slot.sayings.clone());
                    slot.data.panel.lines = ModelRc::from(slot.lines.clone());
                    slot.refresh(self.scale());
                    self.editor_model.push(slot.data.clone());
                    self.editors.borrow_mut().push(slot);
                    self.later();
                }

                pub fn add_diff(self: &Rc<Self>, id: &str, mut session: DiffSession) {
                    self.remove_diff(id);
                    if let Some(app) = self.app.upgrade() {
                        session.set_palette(&palette(&app));
                    }
                    let mut slot = DiffSlot {
                        session,
                        said: None,
                        data: DiffData { id: s(id), ..Default::default() },
                        size: (0.0, 0.0),
                        old: Rc::default(),
                        new: Rc::default(),
                        marks: Rc::default(),
                        overview: Rc::default(),
                    };
                    slot.data.old_rows = ModelRc::from(slot.old.clone());
                    slot.data.new_rows = ModelRc::from(slot.new.clone());
                    slot.data.marks = ModelRc::from(slot.marks.clone());
                    slot.data.overview = ModelRc::from(slot.overview.clone());
                    slot.refresh(self.scale());
                    self.diff_model.push(slot.data.clone());
                    self.diffs.borrow_mut().push(slot);
                    self.later();
                }

                pub fn add_hex(self: &Rc<Self>, id: &str, mut session: HexSession) {
                    self.remove_hex(id);
                    if let Some(app) = self.app.upgrade() {
                        session.set_palette(palette(&app));
                    }
                    let mut slot = HexSlot {
                        session,
                        said: None,
                        data: HexData { id: s(id), ..Default::default() },
                        size: (0.0, 0.0),
                        rows: Rc::default(),
                    };
                    slot.data.rows = ModelRc::from(slot.rows.clone());
                    slot.refresh(self.scale());
                    self.hex_model.push(slot.data.clone());
                    self.hexes.borrow_mut().push(slot);
                    self.later();
                }

                /// Takes an editor out, for the application to keep or drop.
                pub fn remove_editor(&self, id: &str) -> Option<EditorSession> {
                    let mut all = self.editors.borrow_mut();
                    let i = all.iter().position(|e| e.data.id == id)?;
                    self.editor_model.remove(i);
                    Some(all.remove(i).session)
                }

                pub fn remove_diff(&self, id: &str) -> Option<DiffSession> {
                    let mut all = self.diffs.borrow_mut();
                    let i = all.iter().position(|e| e.data.id == id)?;
                    self.diff_model.remove(i);
                    Some(all.remove(i).session)
                }

                pub fn remove_hex(&self, id: &str) -> Option<HexSession> {
                    let mut all = self.hexes.borrow_mut();
                    let i = all.iter().position(|e| e.data.id == id)?;
                    self.hex_model.remove(i);
                    Some(all.remove(i).session)
                }

                /// Uses an editor, then shows what came of it. None when there is none by that id. Inside `f` a
                /// comparison or a hex viewer can be used too, but not another editor: they are lent all at once.
                /// What came of it is shown when the outermost of them is done.
                pub fn with_editor<R>(
                    self: &Rc<Self>,
                    id: &str,
                    f: impl FnOnce(&mut EditorSession) -> R,
                ) -> Option<R> {
                    self.inside.set(self.inside.get() + 1);
                    let r = {
                        let mut all = self.editors.borrow_mut();
                        all.iter_mut().find(|e| e.data.id == id).map(|e| f(&mut e.session))
                    };
                    self.inside.set(self.inside.get() - 1);
                    self.refresh();
                    r
                }

                /// Reads an editor as it is at this moment. Nothing is taken in, drawn or told because of it, so
                /// nothing happens between reading one and the next. None when there is none by that id.
                pub fn look_at_editor<R>(&self, id: &str, f: impl FnOnce(&EditorSession) -> R) -> Option<R> {
                    let all = self.editors.borrow();
                    all.iter().find(|e| e.data.id == id).map(|e| f(&e.session))
                }

                pub fn with_diff<R>(
                    self: &Rc<Self>,
                    id: &str,
                    f: impl FnOnce(&mut DiffSession) -> R,
                ) -> Option<R> {
                    self.inside.set(self.inside.get() + 1);
                    let r = {
                        let mut all = self.diffs.borrow_mut();
                        all.iter_mut().find(|e| e.data.id == id).map(|e| f(&mut e.session))
                    };
                    self.inside.set(self.inside.get() - 1);
                    self.refresh();
                    r
                }

                pub fn with_hex<R>(
                    self: &Rc<Self>,
                    id: &str,
                    f: impl FnOnce(&mut HexSession) -> R,
                ) -> Option<R> {
                    self.inside.set(self.inside.get() + 1);
                    let r = {
                        let mut all = self.hexes.borrow_mut();
                        all.iter_mut().find(|e| e.data.id == id).map(|e| f(&mut e.session))
                    };
                    self.inside.set(self.inside.get() - 1);
                    self.refresh();
                    r
                }

                /// The ids of the editors with something unsaved: what to ask about before the window closes.
                pub fn unsaved(&self) -> Vec<String> {
                    let all = self.editors.borrow();
                    all.iter()
                        .filter(|e| e.session.document().is_dirty())
                        .map(|e| e.data.id.to_string())
                        .collect()
                }

                /// Takes the theme's colours again. The window calls it when they change.
                pub fn recolour(self: &Rc<Self>) {
                    let Some(app) = self.app.upgrade() else { return };
                    let p = palette(&app);
                    for e in self.editors.borrow_mut().iter_mut() {
                        e.session.set_palette(p.clone());
                    }
                    for e in self.diffs.borrow_mut().iter_mut() {
                        e.session.set_palette(&p);
                    }
                    for e in self.hexes.borrow_mut().iter_mut() {
                        e.session.set_palette(p.clone());
                    }
                    self.later();
                }

                fn scale(&self) -> f32 {
                    self.app.upgrade().map_or(1.0, |a| a.window().scale_factor())
                }

                /// Takes in what background work finished, draws what changed, tells the application what
                /// happened, and sees to being woken when there is more to take in.
                pub fn refresh(self: &Rc<Self>) {
                    if self.inside.get() > 0 {
                        return;
                    }
                    let scale = self.scale();
                    let mut heard: Vec<(String, HubEvent)> = Vec::new();
                    let mut wake: Option<Duration> = None;
                    let mut sooner = |d: Option<Duration>| {
                        if let Some(d) = d {
                            wake = Some(wake.map_or(d, |w| w.min(d)));
                        }
                    };
                    for (i, e) in self.editors.borrow_mut().iter_mut().enumerate() {
                        e.session.pump();
                        if e.refresh(scale) {
                            self.editor_model.set_row_data(i, e.data.clone());
                        }
                        let id = e.data.id.to_string();
                        heard.extend(
                            e.session.take_events().into_iter().map(|v| (id.clone(), HubEvent::Editor(v))),
                        );
                        sooner(e.session.next_wake());
                    }
                    for (i, e) in self.diffs.borrow_mut().iter_mut().enumerate() {
                        e.session.pump();
                        if e.refresh(scale) {
                            self.diff_model.set_row_data(i, e.data.clone());
                        }
                        let id = e.data.id.to_string();
                        heard.extend(
                            e.session.take_events().into_iter().map(|v| (id.clone(), HubEvent::Diff(v))),
                        );
                        sooner(e.session.next_wake());
                    }
                    for (i, e) in self.hexes.borrow_mut().iter_mut().enumerate() {
                        e.session.pump();
                        if e.refresh(scale) {
                            self.hex_model.set_row_data(i, e.data.clone());
                        }
                        sooner(e.session.next_wake());
                    }
                    match wake {
                        Some(d) => self.wake_in(d),
                        None if !self.soon.get() => self.timer.stop(),
                        None => {}
                    }
                    if !heard.is_empty() {
                        // Nothing is borrowed here, so the application may use the hub as it likes.
                        let listener = self.listener.borrow().clone();
                        if let Some(f) = listener {
                            for (id, e) in heard {
                                f(self, &id, e);
                            }
                        }
                    }
                }

                fn wake_in(self: &Rc<Self>, d: Duration) {
                    if self.soon.get() {
                        return;
                    }
                    let hub = Rc::downgrade(self);
                    self.timer.start(slint::TimerMode::SingleShot, d, move || {
                        if let Some(h) = hub.upgrade() {
                            h.soon.set(false);
                            h.refresh();
                        }
                    });
                }

                /// Refreshes once the window is done with what it is doing now.
                fn later(self: &Rc<Self>) {
                    self.wake_in(Duration::ZERO);
                    self.soon.set(true);
                }

                fn connect_editors(self: &Rc<Self>, app: &$app) {
                    let api = app.global::<EditorApi>();
                    api.set_editors(ModelRc::from(self.editor_model.clone()));
                    let hub: Weak<Self> = Rc::downgrade(self);
                    api.on_key({
                        let hub = hub.clone();
                        move |id, text, ctrl, alt, shift, meta| {
                            let Some(h) = hub.upgrade() else { return false };
                            let Some(k) = from_window(&text, ctrl, alt, shift, meta) else { return false };
                            h.with_editor(&id, |e| e.key(&k)).unwrap_or(false)
                        }
                    });
                    api.on_typed({
                        let hub = hub.clone();
                        move |id, text| {
                            if let Some(h) = hub.upgrade() {
                                h.with_editor(&id, |e| e.type_text(&text));
                            }
                        }
                    });
                    api.on_resized({
                        let hub = hub.clone();
                        move |id, w, h| {
                            let Some(hub) = hub.upgrade() else { return };
                            if let Some(e) = hub.editors.borrow_mut().iter_mut().find(|e| e.data.id == id) {
                                e.size = (w, h);
                            }
                            hub.later();
                        }
                    });
                    api.on_focused({
                        let hub = hub.clone();
                        move |id, on| {
                            let Some(hub) = hub.upgrade() else { return };
                            if let Some(e) = hub.editors.borrow_mut().iter_mut().find(|e| e.data.id == id) {
                                e.session.set_focused(on);
                            }
                            hub.later();
                        }
                    });
                    api.on_mouse({
                        let hub = hub.clone();
                        move |id, kind, x, y, ctrl, alt, shift| {
                            let Some(h) = hub.upgrade() else { return };
                            // The window speaks in logical pixels; the rows are in the screen's own.
                            let (x, y) = (x * h.scale(), y * h.scale());
                            h.with_editor(&id, |e| match kind {
                                0 => e.mouse_down(x, y, ctrl, alt, shift),
                                1 => e.mouse_up(),
                                2 => e.mouse_drag(x, y),
                                3 => e.mouse_over(Some((x, y))),
                                _ => e.mouse_over(None),
                            });
                        }
                    });
                    api.on_wheel({
                        let hub = hub.clone();
                        move |id, dx, dy, ctrl, shift| {
                            if let Some(h) = hub.upgrade() {
                                let k = h.scale();
                                h.with_editor(&id, |e| e.wheel(dx * k, dy * k, ctrl, shift));
                            }
                        }
                    });
                    api.on_scroll_to({
                        let hub = hub.clone();
                        move |id, at| {
                            if let Some(h) = hub.upgrade() {
                                h.with_editor(&id, |e| e.scroll_to(at));
                            }
                        }
                    });
                    api.on_scroll_across({
                        let hub = hub.clone();
                        move |id, at| {
                            if let Some(h) = hub.upgrade() {
                                h.with_editor(&id, |e| e.scroll_sideways_to(at));
                            }
                        }
                    });
                    api.on_act({
                        let hub = hub.clone();
                        move |id, what, text, n| {
                            if let Some(h) = hub.upgrade() {
                                h.with_editor(&id, |e| e.act(&what, &text, n));
                            }
                        }
                    });
                    api.on_recoloured(move || {
                        if let Some(h) = hub.upgrade() {
                            h.recolour();
                        }
                    });
                }

                fn connect_diffs(self: &Rc<Self>, app: &$app) {
                    let api = app.global::<DiffApi>();
                    api.set_diffs(ModelRc::from(self.diff_model.clone()));
                    let hub: Weak<Self> = Rc::downgrade(self);
                    api.on_key({
                        let hub = hub.clone();
                        move |id, text, ctrl, alt, shift, meta| {
                            let Some(h) = hub.upgrade() else { return false };
                            let Some(k) = from_window(&text, ctrl, alt, shift, meta) else { return false };
                            h.with_diff(&id, |e| e.key(&k)).unwrap_or(false)
                        }
                    });
                    api.on_resized({
                        let hub = hub.clone();
                        move |id, w, h| {
                            let Some(hub) = hub.upgrade() else { return };
                            if let Some(e) = hub.diffs.borrow_mut().iter_mut().find(|e| e.data.id == id) {
                                e.size = (w, h);
                            }
                            hub.later();
                        }
                    });
                    api.on_focused({
                        let hub = hub.clone();
                        move |id, on| {
                            let Some(hub) = hub.upgrade() else { return };
                            if let Some(e) = hub.diffs.borrow_mut().iter_mut().find(|e| e.data.id == id) {
                                e.session.set_focused(on);
                            }
                            hub.later();
                        }
                    });
                    api.on_mouse({
                        let hub = hub.clone();
                        move |id, side, kind, x, y, shift| {
                            if let Some(h) = hub.upgrade() {
                                let k = h.scale();
                                h.with_diff(&id, |e| e.mouse_on(side, kind, x * k, y * k, shift));
                            }
                        }
                    });
                    api.on_wheel({
                        let hub = hub.clone();
                        move |id, dx, dy, shift| {
                            if let Some(h) = hub.upgrade() {
                                let k = h.scale();
                                h.with_diff(&id, |e| e.wheel(dx * k, dy * k, shift));
                            }
                        }
                    });
                    api.on_scroll_to({
                        let hub = hub.clone();
                        move |id, at| {
                            if let Some(h) = hub.upgrade() {
                                h.with_diff(&id, |e| e.scroll_to(at));
                            }
                        }
                    });
                    api.on_scroll_across({
                        let hub = hub.clone();
                        move |id, at| {
                            if let Some(h) = hub.upgrade() {
                                h.with_diff(&id, |e| e.scroll_sideways_to(at));
                            }
                        }
                    });
                    api.on_act(move |id, what, n| {
                        if let Some(h) = hub.upgrade() {
                            h.with_diff(&id, |e| e.act(&what, n));
                        }
                    });
                }

                fn connect_hexes(self: &Rc<Self>, app: &$app) {
                    let api = app.global::<HexApi>();
                    api.set_hexes(ModelRc::from(self.hex_model.clone()));
                    let hub: Weak<Self> = Rc::downgrade(self);
                    api.on_key({
                        let hub = hub.clone();
                        move |id, text, ctrl, alt, shift, meta| {
                            let Some(h) = hub.upgrade() else { return false };
                            let Some(k) = from_window(&text, ctrl, alt, shift, meta) else { return false };
                            h.with_hex(&id, |e| e.key(&k)).unwrap_or(false)
                        }
                    });
                    api.on_resized({
                        let hub = hub.clone();
                        move |id, w, h| {
                            let Some(hub) = hub.upgrade() else { return };
                            if let Some(e) = hub.hexes.borrow_mut().iter_mut().find(|e| e.data.id == id) {
                                e.size = (w, h);
                            }
                            hub.later();
                        }
                    });
                    api.on_wheel({
                        let hub = hub.clone();
                        move |id, dy| {
                            if let Some(h) = hub.upgrade() {
                                let k = h.scale();
                                h.with_hex(&id, |e| e.wheel(dy * k));
                            }
                        }
                    });
                    api.on_scroll_to({
                        let hub = hub.clone();
                        move |id, at| {
                            if let Some(h) = hub.upgrade() {
                                h.with_hex(&id, |e| e.scroll_to(at));
                            }
                        }
                    });
                    api.on_act(move |id, what, text| {
                        if let Some(h) = hub.upgrade() {
                            h.with_hex(&id, |e| e.act(&what, &text));
                        }
                    });
                }
            }
        }
    };
}
