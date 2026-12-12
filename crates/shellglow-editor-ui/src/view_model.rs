// SPDX-License-Identifier: GPL-3.0-only
//! What the window shows of a session besides the text rows, as plain values: the toolbar, the status bar, the
//! find bar, lists and messages. Words are left to the window: what needs translating is given as a code.

use crate::find::one_line;
use crate::pick::PickItem;
use crate::session::{Banner, EditorSession, PanelTab, Saying};
use shellglow_editor::actions::{ToolbarItem, ids};
use shellglow_editor::document::ReadOnlyReason;
use shellglow_editor::editor::Status;
use shellglow_editor::encoding::LineEnding;
use shellglow_editor::language::{CompletionItemKind, Severity};
use shellglow_editor::panels::{OutputKind, result_lines};
use shellglow_editor::provider::Sensitivity;
use shellglow_editor::view;

/// The most lines a panel lists at once.
pub const PANEL_LINES: usize = 1_000;
/// The most completions shown.
const COMPLETIONS: usize = 200;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct EditorView {
    pub name: String,
    pub location: String,
    pub dirty: bool,
    pub busy: bool,
    /// Why the document can't be changed (`viewer`, `provider`, `too-large`, `preview`), empty when it can.
    pub read_only: &'static str,
    pub reduced: bool,
    /// Physical pixels.
    pub cell_h: i32,
    pub cell_w: i32,
    /// Where the main cursor is, in physical pixels from the rows' corner; off when it is out of view.
    pub caret_x: i32,
    pub caret_y: i32,
    pub caret_on: bool,
    /// The scroll bars: where the view is (0 to 1) and how much of the whole it shows.
    pub top: f32,
    pub shown: f32,
    pub left: f32,
    pub shown_across: f32,
    pub show_toolbar: bool,
    pub show_status: bool,
    pub toolbar: Vec<ToolbarItem>,
    pub status: Status,
    pub language: String,
    pub language_id: String,
    pub encoding: &'static str,
    pub bom: bool,
    pub line_ending: &'static str,
    pub mixed_endings: bool,
    pub spaces: bool,
    pub tab_width: i32,
    pub zoom: i32,
    pub tab_leaves: bool,
    pub following: bool,
    pub wrap: bool,
    /// The current line's text, for a screen reader.
    pub line_text: String,
    pub find: FindView,
    pub pick: Option<PickView>,
    pub completion: Option<CompletionView>,
    pub signature: Option<SignatureView>,
    pub hover: Option<HoverView>,
    pub banner: Option<Banner>,
    pub closing: bool,
    pub problems: (i32, i32, i32),
    pub has_panel: bool,
    pub panel: Option<PanelView>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FindView {
    pub open: bool,
    pub replacing: bool,
    pub pattern: String,
    pub replacement: String,
    pub case: bool,
    pub word: bool,
    pub regex: bool,
    pub selection: bool,
    /// From 1; 0 when none is current.
    pub current: i32,
    pub count: i32,
    pub more: bool,
    pub busy: bool,
    pub replacing_all: bool,
    /// What is wrong with the pattern, as a code, and the parser's own words.
    pub problem: &'static str,
    pub problem_detail: String,
    /// The current match and what it would become.
    pub before: String,
    pub after: String,
    pub turn: i32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PickView {
    pub kind: String,
    pub query: String,
    pub items: Vec<PickItem>,
    pub selected: i32,
    pub lines: i32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CompletionView {
    pub items: Vec<CompletionRow>,
    pub selected: i32,
    pub detail: String,
    pub doc: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CompletionRow {
    pub label: String,
    pub detail: String,
    /// A letter that says what it is (ƒ for a function, k for a keyword…), and which token colour it takes.
    pub sign: &'static str,
    pub tone: &'static str,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SignatureView {
    /// The call, in three parts: before the parameter the cursor is at, that one, and after it.
    pub before: String,
    pub current: String,
    pub after: String,
    pub doc: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HoverView {
    pub x: i32,
    pub y: i32,
    pub lines: Vec<Saying>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PanelView {
    pub tab: i32,
    pub query: String,
    pub lines: Vec<PanelLine>,
    /// Lines there are but that are not listed.
    pub more: i32,
    /// There is output, listed or not.
    pub has_output: bool,
    pub status: String,
    pub status_kind: i32,
    pub errors: bool,
    pub warnings: bool,
    pub information: bool,
    pub hints: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PanelLine {
    /// Output: 0 normal, 1 error, 2 a note. Problems: 1 error, 2 warning, 3 information. Facts: 0.
    pub kind: i32,
    pub text: String,
    /// When the window has words for it, what it is and what about; `text` is the same in English.
    pub code: &'static str,
    pub arg: String,
    /// A place (`12:5`), who found it, or a fact's code.
    pub detail: String,
    pub index: i32,
}

fn int(n: usize) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX)
}

/// `1.5 MB`, as the files pages write sizes.
pub fn size_text(bytes: u64) -> String {
    let mut n = bytes as f64;
    for unit in ["B", "KB", "MB", "GB"] {
        if n < 1024.0 {
            return if unit == "B" { format!("{bytes} B") } else { format!("{n:.1} {unit}") };
        }
        n /= 1024.0;
    }
    format!("{n:.1} TB")
}

/// Documentation as plain text. Markdown is shown without its marks; nothing in it is ever followed or run.
fn plain(doc: &str) -> String {
    let mut out = String::new();
    for line in doc.lines().filter(|l| !l.trim_start().starts_with("```")).take(40) {
        if !out.is_empty() {
            out.push('\n');
        }
        out.extend(line.trim_start_matches('#').chars().filter(|c| !matches!(c, '`' | '*')).take(600));
    }
    out.trim().to_string()
}

fn sign_of(kind: CompletionItemKind) -> (&'static str, &'static str) {
    use CompletionItemKind as K;
    match kind {
        K::Function | K::Method | K::Constructor => ("ƒ", "function"),
        K::Keyword | K::Operator => ("k", "keyword"),
        K::Variable | K::Reference | K::Text => ("a", "variable"),
        K::Field | K::Property => ("p", "property"),
        K::Constant | K::EnumMember | K::Value | K::Unit | K::Color => ("c", "constant"),
        K::Module | K::Folder | K::File => ("m", "type"),
        K::Class | K::Interface | K::Struct | K::Enum | K::Type | K::Event => ("T", "type"),
        K::Snippet => ("s", "string"),
    }
}

impl EditorSession {
    /// Where a document position is on screen, in physical pixels, if it is in view.
    fn place(&self, pos: usize) -> Option<(i32, i32)> {
        let m = self.metrics();
        let (row, col) = view::locate(&self.editor, &self.vp, &self.rows, pos)?;
        Some((int((self.gutter() + col) * m.cell_w), int(row * m.cell_h)))
    }

    /// Everything but the rows. Cheap enough to make after every key; call it after [`EditorSession::render`].
    pub fn view(&self) -> EditorView {
        let e = &self.editor;
        let doc = e.document();
        let status = e.status();
        let m = self.metrics();
        let caret = self.place(e.selection().primary().head);
        let lines = status.lines.max(1);
        let room = self.sideways_room();
        let (errors, warnings, rest) = self.panel.problems.counts();
        EditorView {
            name: doc.name().to_string(),
            location: doc.location().unwrap_or_default().to_string(),
            dirty: doc.is_dirty(),
            busy: self.busy(),
            read_only: match doc.read_only() {
                None => "",
                Some(ReadOnlyReason::Viewer) => "viewer",
                Some(ReadOnlyReason::Provider) => "provider",
                Some(ReadOnlyReason::TooLarge) => "too-large",
                Some(ReadOnlyReason::DecodePreview) => "preview",
            },
            reduced: !e.full_features(),
            cell_h: int(m.cell_h),
            cell_w: int(m.cell_w),
            caret_x: caret.map_or(0, |c| c.0),
            caret_y: caret.map_or(0, |c| c.1),
            caret_on: caret.is_some(),
            top: (self.vp.top_line as f64 / lines.saturating_sub(1).max(1) as f64).min(1.0) as f32,
            shown: (self.vp.rows as f64 / (lines + self.vp.rows / 2) as f64).min(1.0) as f32,
            left: if room == 0 { 0.0 } else { (self.vp.scroll_x as f32 / room as f32).min(1.0) },
            shown_across: if room == 0 { 1.0 } else { self.vp.cols as f32 / (self.vp.cols + room) as f32 },
            show_toolbar: self.show_toolbar,
            show_status: self.show_status,
            toolbar: self.actions.toolbar(&self.action_state()),
            status,
            language: self.highlighter.language().name.to_string(),
            language_id: self.language.clone(),
            encoding: doc.format().encoding.label(),
            bom: doc.format().bom,
            line_ending: match doc.line_ending() {
                LineEnding::Lf => "LF",
                LineEnding::CrLf => "CRLF",
                LineEnding::Cr => "CR",
            },
            mixed_endings: self.mixed_endings,
            spaces: e.config.insert_spaces,
            tab_width: int(e.config.tab_width),
            zoom: (e.config.zoom * 100.0).round() as i32,
            tab_leaves: self.tab_leaves,
            following: self.following(),
            wrap: e.config.word_wrap,
            line_text: {
                let t = e.text();
                let line = t.line_of(e.selection().primary().head);
                let start = t.line_start(line);
                t.slice_string(start..t.line_end(line).min(start + 500))
            },
            find: self.find_view(),
            pick: self.pick.as_ref().map(|p| PickView {
                kind: p.kind.clone(),
                query: p.query.clone(),
                items: if p.kind == ids::GO_TO_LINE {
                    Vec::new()
                } else {
                    p.shown().into_iter().cloned().collect()
                },
                selected: int(p.selected),
                lines: int(lines),
            }),
            completion: self.completion_view(),
            signature: self.signature_view(),
            hover: self.hover.as_ref().and_then(|h| {
                let (x, y) = self.place(h.at)?;
                let lines = h.lines.iter().map(|l| Saying { text: plain(&l.text), ..l.clone() }).collect();
                Some(HoverView { x, y, lines })
            }),
            banner: self.banner.clone(),
            closing: self.closing,
            problems: (int(errors), int(warnings), int(rest)),
            has_panel: self.panels,
            panel: (self.panels && self.panel.open).then(|| self.panel_view()),
        }
    }

    fn find_view(&self) -> FindView {
        let f = &self.find;
        let (before, after) = self.replace_preview().unwrap_or_default();
        FindView {
            open: f.open,
            replacing: f.replacing,
            pattern: f.query.pattern.clone(),
            replacement: f.replacement.clone(),
            case: f.query.match_case,
            word: f.query.whole_word,
            regex: f.query.regex,
            selection: f.within.is_some(),
            current: f.current.map_or(0, |i| int(i + 1)),
            count: int(f.results().len()),
            more: f.truncated,
            busy: f.busy(),
            replacing_all: f.replacing_all(),
            problem: f.problem.as_ref().map_or("", |p| p.0),
            problem_detail: f.problem.as_ref().map(|p| p.1.clone()).unwrap_or_default(),
            before,
            after,
            turn: f.turn,
        }
    }

    fn completion_view(&self) -> Option<CompletionView> {
        let list = self.completion.as_ref()?;
        let chosen = list.items.get(list.selected);
        Some(CompletionView {
            items: list
                .items
                .iter()
                .take(COMPLETIONS.max(list.selected + 1))
                .map(|i| {
                    let (sign, tone) = sign_of(i.kind);
                    let detail = one_line(i.detail.as_deref().unwrap_or_default());
                    CompletionRow { label: one_line(&i.label), detail, sign, tone }
                })
                .collect(),
            selected: int(list.selected),
            detail: chosen.and_then(|c| c.detail.clone()).unwrap_or_default(),
            doc: chosen.and_then(|c| c.documentation.as_deref()).map(plain).unwrap_or_default(),
        })
    }

    fn signature_view(&self) -> Option<SignatureView> {
        let help = self.signature.as_ref()?;
        let s = help.signatures.get(help.active_signature).or_else(|| help.signatures.first())?;
        let current = s.parameters.get(help.active_parameter);
        // Found in their order, after the opening bracket: one's name can be part of another's.
        let mut from = s.label.find('(').map_or(0, |i| i + 1);
        let mut now = (s.label.len(), s.label.len());
        for (i, p) in s.parameters.iter().enumerate().take(help.active_parameter + 1) {
            let Some(at) = s.label.get(from..).and_then(|rest| rest.find(p.label.as_str())) else { break };
            let start = from + at;
            from = start + p.label.len();
            if i == help.active_parameter {
                now = (start, from);
            }
        }
        // In characters: the label is cut to one short line after.
        let chars = |byte: usize| s.label.get(..byte).map_or(0, |t| t.chars().count());
        let (from, to) = (chars(now.0), chars(now.1));
        let label: Vec<char> = one_line(&s.label).chars().collect();
        let part = |a: usize, b: usize| -> String { label.iter().skip(a).take(b - a).collect() };
        let doc = current.and_then(|p| p.documentation.as_deref()).or(s.documentation.as_deref());
        Some(SignatureView {
            before: part(0, from),
            current: part(from, to),
            after: part(to, usize::MAX),
            doc: doc.map(plain).unwrap_or_default(),
        })
    }

    fn panel_view(&self) -> PanelView {
        let p = &self.panel;
        let t = self.editor.text();
        let (lines, total): (Vec<PanelLine>, usize) = match p.tab {
            PanelTab::Output => {
                let all = p.output.lines(&p.query).count();
                let skip = all.saturating_sub(PANEL_LINES);
                let lines = p.output.lines(&p.query).skip(skip).enumerate().map(|(i, l)| PanelLine {
                    kind: match l.kind {
                        OutputKind::Normal => 0,
                        OutputKind::Error => 1,
                        OutputKind::Status => 2,
                    },
                    text: l.text.clone(),
                    index: int(i),
                    ..PanelLine::default()
                });
                (lines.collect(), all)
            }
            PanelTab::Problems => {
                let lines = p.problems.shown().take(PANEL_LINES).enumerate().map(|(i, d)| {
                    let at = t.to_line_col(d.range.start);
                    let said = self.saying(d);
                    let by = d.source.as_deref().filter(|_| said.code.is_empty());
                    let by = by.map(|s| format!("{s} ")).unwrap_or_default();
                    PanelLine {
                        kind: match d.severity {
                            Severity::Error => 1,
                            Severity::Warning => 2,
                            Severity::Information | Severity::Hint => 3,
                        },
                        text: one_line(&said.text),
                        code: said.code,
                        arg: said.arg,
                        detail: format!("{by}{}:{}", at.line + 1, at.col + 1),
                        index: int(i),
                    }
                });
                (lines.collect(), p.problems.shown().count())
            }
            PanelTab::Results => {
                let found = self.find.results();
                let lines = result_lines(t, found, PANEL_LINES).into_iter().enumerate();
                let lines = lines.map(|(i, r)| PanelLine {
                    kind: 0,
                    text: r.preview.trim_start().replace('\t', " "),
                    detail: format!("{}:{}", r.line, r.column),
                    index: int(i),
                    ..PanelLine::default()
                });
                (lines.collect(), found.len())
            }
            PanelTab::Info => {
                let facts = self.facts();
                let n = facts.len();
                (facts, n)
            }
        };
        let (status, kind) = p.status.clone().unwrap_or_default();
        PanelView {
            tab: match p.tab {
                PanelTab::Output => 0,
                PanelTab::Problems => 1,
                PanelTab::Results => 2,
                PanelTab::Info => 3,
            },
            query: p.query.clone(),
            more: int(total.saturating_sub(lines.len())),
            has_output: !p.output.is_empty() || p.status.is_some(),
            lines,
            status,
            status_kind: i32::from(kind == OutputKind::Error),
            errors: p.problems.filter.errors,
            warnings: p.problems.filter.warnings,
            information: p.problems.filter.information,
            hints: p.problems.filter.hints,
        }
    }

    /// Facts about the document: `detail` is a code for what it is, `text` the value.
    fn facts(&self) -> Vec<PanelLine> {
        let doc = self.document();
        let fact =
            |detail: &str, text: String| PanelLine { detail: detail.into(), text, ..PanelLine::default() };
        let mut out = vec![fact("name", doc.name().into())];
        if let Some(l) = doc.location() {
            out.push(fact("place", l.into()));
        }
        out.push(fact("size", size_text(doc.text().len_bytes() as u64)));
        out.push(fact("lines", doc.text().len_lines().to_string()));
        out.push(fact("characters", doc.text().len_chars().to_string()));
        out.push(fact("language", self.highlighter.language().name.into()));
        out.push(fact("encoding", doc.format().encoding.label().into()));
        if doc.sensitivity() == Sensitivity::Sensitive {
            out.push(fact("sensitive", String::new()));
        }
        out
    }

    // ---- the panel ----

    /// Shows a tab of the panel, opening it.
    pub fn show_panel(&mut self, tab: PanelTab) {
        self.panel.open = self.panels;
        self.panel.tab = tab;
    }

    /// Goes to what line `index` of the panel is about.
    pub fn open_panel_line(&mut self, index: usize) {
        match self.panel.tab {
            PanelTab::Problems => {
                let found = self.panel.problems.shown().nth(index).map(|d| d.range.clone());
                if let Some(r) = found {
                    self.select(r);
                }
            }
            PanelTab::Results => self.select_match(index),
            PanelTab::Output | PanelTab::Info => {}
        }
    }

    /// `clear`, `copy` or `close` the panel, or turn a severity on or off (`errors`, `warnings`,
    /// `information`, `hints`).
    pub fn panel_action(&mut self, what: &str) {
        let filter = &mut self.panel.problems.filter;
        match what {
            "close" => self.panel.open = false,
            "errors" => filter.errors = !filter.errors,
            "warnings" => filter.warnings = !filter.warnings,
            "information" => filter.information = !filter.information,
            "hints" => filter.hints = !filter.hints,
            "clear" => {
                self.panel.output.clear();
                self.panel.status = None;
            }
            "copy" => {
                let text = if self.panel.tab == PanelTab::Output {
                    self.panel.output.copy(&self.panel.query)
                } else {
                    let lines = self.panel_view().lines;
                    lines.iter().map(|l| format!("{}\t{}", l.detail, l.text)).collect::<Vec<_>>().join("\n")
                };
                self.set_clipboard(&text);
            }
            _ => {}
        }
    }
}
