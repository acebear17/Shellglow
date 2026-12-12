// SPDX-License-Identifier: GPL-3.0-only
//! Draws the visible rows as pictures, one per row and only those that changed, the way the terminal does
//! (`shellglow-core`'s `terminal::render`). Coverage masks come from the bundled monospace font, or a font of
//! the person's choice, with the system's fonts for characters it lacks. Colours come in through [`Palette`],
//! which the window fills from its theme: none are decided here.

use shellglow_editor::config::ShowWhitespace;
use shellglow_editor::editor::Editor;
use shellglow_editor::language::{Diagnostic, Severity};
use shellglow_editor::syntax::{Span, TokenKind};
use shellglow_editor::text::Break;
use shellglow_editor::view::{CellKind, Viewport, VisualRow};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::rc::Rc;
use std::sync::OnceLock;
use swash::scale::{Render, ScaleContext, Source};
use swash::zeno::{Angle, Format, Transform};
use swash::{CacheKey, FontRef};

static REGULAR: &[u8] = include_bytes!("../../../assets/fonts/JetBrainsMono-Regular.ttf");
static BOLD: &[u8] = include_bytes!("../../../assets/fonts/JetBrainsMono-Bold.ttf");

/// Red, green, blue.
pub type Rgb = [u8; 3];

/// Every colour the painter uses. The window fills it from the `EditorColors` global, which derives each one
/// from Shellglow's theme.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Palette {
    pub ground: Rgb,
    pub text: Rgb,
    pub gutter_text: Rgb,
    pub gutter_current: Rgb,
    pub current_line: Rgb,
    pub selection: Rgb,
    /// Text inside a selection, when its own colours would not be readable there (high contrast).
    pub selection_text: Option<Rgb>,
    pub caret: Rgb,
    pub find: Rgb,
    pub find_current: Rgb,
    pub find_current_text: Rgb,
    pub bracket: Rgb,
    pub whitespace: Rgb,
    pub trailing: Rgb,
    pub ruler: Rgb,
    pub error: Rgb,
    pub warning: Rgb,
    pub info: Rgb,
    pub added: Rgb,
    pub removed: Rgb,
    pub modified: Rgb,
    pub added_strong: Rgb,
    pub removed_strong: Rgb,
    /// One colour per [`TokenKind`], in `TokenKind::ALL` order.
    pub tokens: Vec<Rgb>,
}

impl Default for Palette {
    /// Grey on black, for tests: the window always sets its own.
    fn default() -> Self {
        let c = |v: u8| [v, v, v];
        Self {
            ground: c(0),
            text: c(220),
            gutter_text: c(120),
            gutter_current: c(200),
            current_line: c(20),
            selection: c(70),
            selection_text: None,
            caret: c(255),
            find: c(60),
            find_current: c(200),
            find_current_text: c(0),
            bracket: c(90),
            whitespace: c(60),
            trailing: c(50),
            ruler: c(40),
            error: [220, 60, 60],
            warning: [220, 180, 60],
            info: [80, 140, 220],
            added: [20, 50, 30],
            removed: [60, 25, 25],
            modified: [50, 45, 20],
            added_strong: [40, 100, 60],
            removed_strong: [120, 50, 50],
            tokens: vec![c(220); TokenKind::ALL.len()],
        }
    }
}

impl Palette {
    pub fn token(&self, kind: TokenKind) -> Rgb {
        let i = TokenKind::ALL.iter().position(|k| *k == kind).unwrap_or(0);
        self.tokens.get(i).copied().unwrap_or(self.text)
    }
}

#[derive(Clone)]
struct Face {
    data: std::sync::Arc<std::borrow::Cow<'static, [u8]>>,
    offset: u32,
    key: CacheKey,
}

impl Face {
    fn new(data: std::borrow::Cow<'static, [u8]>) -> Option<Self> {
        let f = FontRef::from_index(&data, 0)?;
        let (offset, key) = (f.offset, f.key);
        Some(Self { data: std::sync::Arc::new(data), offset, key })
    }
    fn font(&self) -> FontRef<'_> {
        FontRef { data: &self.data, offset: self.offset, key: self.key }
    }
}

/// Fonts for characters the main one lacks, read once, off the UI thread.
fn fallback_faces() -> &'static [Face] {
    static FACES: OnceLock<Vec<Face>> = OnceLock::new();
    FACES.get_or_init(|| {
        let paths: Vec<String> = if cfg!(windows) {
            let root = std::env::var("WINDIR").unwrap_or_else(|_| "C:/Windows".into());
            [
                "seguisym.ttf",
                "segoeui.ttf",
                "YuGothM.ttc",
                "msyh.ttc",
                "malgun.ttf",
                "consola.ttf",
                "seguiemj.ttf",
            ]
            .iter()
            .map(|f| format!("{root}/Fonts/{f}"))
            .collect()
        } else {
            [
                "truetype/dejavu/DejaVuSansMono.ttf",
                "TTF/DejaVuSansMono.ttf",
                "dejavu-sans-mono-fonts/DejaVuSansMono.ttf",
                "opentype/noto/NotoSansCJK-Regular.ttc",
                "noto-cjk/NotoSansCJK-Regular.ttc",
                "google-noto-sans-cjk-fonts/NotoSansCJK-Regular.ttc",
                "truetype/noto/NotoSansSymbols2-Regular.ttf",
                "noto/NotoSansSymbols2-Regular.ttf",
                "noto/NotoEmoji-Regular.ttf",
            ]
            .iter()
            .map(|f| format!("/usr/share/fonts/{f}"))
            .collect()
        };
        paths.iter().filter_map(|p| Face::new(std::fs::read(p).ok()?.into())).collect()
    })
}

struct Glyph {
    left: i32,
    top: i32,
    w: usize,
    alpha: Vec<u8>,
}

/// One painted row: 3 bytes a pixel (red, green, blue), in physical pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowImage {
    pub row: usize,
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}

/// Font metrics in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Metrics {
    pub cell_w: usize,
    pub cell_h: usize,
    pub ascent: i32,
}

/// What a diff paints behind a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum RowTint {
    #[default]
    None,
    Added,
    Removed,
    Modified,
    /// A changed line, on the old side.
    ModifiedOld,
    /// Nothing on this side (the other side has a line).
    Missing,
}

/// What is drawn over and beside one row's text.
#[derive(Clone, Debug, Default)]
pub struct RowDeco {
    /// Syntax colours, in columns of the row's line.
    pub spans: Vec<Span>,
    /// Matches to highlight (document positions, sorted), and which is the current one.
    pub matches: Rc<Vec<Range<usize>>>,
    pub current_match: Option<usize>,
    pub diagnostics: Rc<Vec<Diagnostic>>,
    pub tint: RowTint,
    /// Changed parts of the line (a diff), as document positions.
    pub changed: Vec<Range<usize>>,
}

/// What every row of a view shares.
#[derive(Clone, Debug)]
pub struct Frame {
    pub width: usize,
    pub focused: bool,
    pub line_numbers: bool,
    /// Lines in the document, for the gutter's width.
    pub total_lines: usize,
    /// Fold arrows beside the line numbers.
    pub folding: bool,
    pub show_carets: bool,
    pub wrapped: bool,
    /// The bracket at the cursor and its partner (`Editor::bracket_pair`, worked out once a frame).
    pub brackets: Option<(usize, usize)>,
}

/// Style bits for a glyph.
const BOLD_BIT: u8 = 1;
const ITALIC_BIT: u8 = 2;

type GlyphKey = (String, u8);

pub struct Painter {
    regular: Face,
    bold: Face,
    metrics: Metrics,
    size: f32,
    glyphs: HashMap<GlyphKey, Option<Vec<Glyph>>>,
    /// The glyphs from before the cache last filled: the ones still used move back.
    older: HashMap<GlyphKey, Option<Vec<Glyph>>>,
    scale: ScaleContext,
    palette: Palette,
    /// What each row looked like when last painted.
    hashes: Vec<u64>,
    generation: u64,
}

impl Painter {
    /// `size_px` is in physical pixels; `font` a font file to use instead of the bundled one.
    pub fn new(
        size_px: f32,
        line_height: f32,
        palette: Palette,
        font: Option<&std::path::Path>,
    ) -> Option<Self> {
        static WARM: std::sync::Once = std::sync::Once::new();
        WARM.call_once(|| {
            let _ = std::thread::Builder::new().name("editor-fonts".into()).spawn(|| {
                fallback_faces();
            });
        });
        let custom = font.and_then(|p| Face::new(std::fs::read(p).ok()?.into()));
        let (regular, bold) = match custom {
            Some(f) => (f.clone(), f),
            None => (Face::new(REGULAR.into())?, Face::new(BOLD.into())?),
        };
        let mut p = Self {
            regular,
            bold,
            metrics: Metrics { cell_w: 8, cell_h: 16, ascent: 12 },
            size: size_px,
            glyphs: HashMap::new(),
            older: HashMap::new(),
            scale: ScaleContext::new(),
            palette,
            hashes: Vec::new(),
            generation: 0,
        };
        p.set_size(size_px, line_height);
        Some(p)
    }

    /// Changes the font size and line height (a zoom, another screen).
    pub fn set_size(&mut self, size_px: f32, line_height: f32) {
        self.size = size_px.clamp(5.0, 160.0);
        let f = self.regular.font();
        let m = f.metrics(&[]).scale(self.size);
        let adv = f.glyph_metrics(&[]).scale(self.size).advance_width(f.charmap().map('M'));
        let natural = m.ascent + m.descent;
        let cell_h = (self.size * line_height.clamp(1.0, 3.0)).round().max(natural.ceil());
        let pad = (cell_h - natural) / 2.0;
        self.metrics = Metrics {
            cell_w: adv.round().max(3.0) as usize,
            cell_h: cell_h as usize,
            ascent: (m.ascent + pad).round() as i32,
        };
        self.glyphs.clear();
        self.older.clear();
        self.invalidate();
    }

    pub fn metrics(&self) -> Metrics {
        self.metrics
    }

    pub fn palette(&self) -> &Palette {
        &self.palette
    }

    pub fn set_palette(&mut self, palette: Palette) {
        if palette != self.palette {
            self.palette = palette;
            self.invalidate();
        }
    }

    /// Paints every row again next time.
    pub fn invalidate(&mut self) {
        self.generation += 1;
        self.hashes.clear();
    }

    /// Drops the glyph pictures (they tell which characters a sensitive document had).
    pub fn forget_glyphs(&mut self) {
        self.glyphs.clear();
        self.older.clear();
        self.invalidate();
    }

    /// Forgets rows past `n` (fewer are shown now).
    pub fn keep_rows(&mut self, n: usize) {
        self.hashes.truncate(n);
    }

    /// Cells the gutter takes: a problem bar, the line number, a fold arrow and a gap.
    pub fn gutter_cells(total_lines: usize, line_numbers: bool) -> usize {
        if !line_numbers {
            return 1;
        }
        total_lines.max(1).to_string().len().max(3) + 4
    }

    fn glyph(&mut self, g: &str, style: u8) -> Option<&Vec<Glyph>> {
        let key = (g.to_string(), style);
        if !self.glyphs.contains_key(&key) {
            if self.glyphs.len() >= 8192 {
                self.older = std::mem::take(&mut self.glyphs);
            }
            let v = match self.older.remove(&key) {
                Some(v) => v,
                None => self.rasterise(g, style),
            };
            self.glyphs.insert(key.clone(), v);
        }
        self.glyphs.get(&key).and_then(|g| g.as_ref())
    }

    /// A grapheme's glyphs: its base character and any marks over it, each from the first font that has it.
    fn rasterise(&mut self, g: &str, style: u8) -> Option<Vec<Glyph>> {
        let mut out = Vec::new();
        for c in g.chars().filter(|c| !matches!(c, '\u{FE0F}' | '\u{200D}')).take(8) {
            let mut face = if style & BOLD_BIT != 0 { self.bold.clone() } else { self.regular.clone() };
            let mut id = face.font().charmap().map(c);
            if id == 0 {
                for f in fallback_faces() {
                    let found = f.font().charmap().map(c);
                    if found != 0 {
                        face = f.clone();
                        id = found;
                        break;
                    }
                }
            }
            let mut scaler = self.scale.builder(face.font()).size(self.size).hint(true).build();
            let mut r = Render::new(&[Source::Outline]);
            r.format(Format::Alpha);
            if style & ITALIC_BIT != 0 {
                r.transform(Some(Transform::skew(Angle::from_degrees(12.0), Angle::ZERO)));
            }
            if let Some(img) = r.render(&mut scaler, id) {
                let p = img.placement;
                if p.width > 0 {
                    out.push(Glyph { left: p.left, top: p.top, w: p.width as usize, alpha: img.data });
                }
            }
            // An emoji sequence is drawn as its first emoji: the fonts have no joined glyphs.
            if !g.is_ascii() && shellglow_editor::text::grapheme_width(g) == 2 {
                break;
            }
        }
        (!out.is_empty()).then_some(out)
    }

    fn draw(&mut self, px: &mut Canvas, g: &str, style: u8, x: i64, color: Rgb, min_x: usize) {
        let ascent = i64::from(self.metrics.ascent);
        if let Some(glyphs) = self.glyph(g, style) {
            for gl in glyphs {
                px.glyph(x + i64::from(gl.left), ascent - i64::from(gl.top), gl, color, min_x);
            }
        }
    }

    /// Whether row `index` looks different from its last paint (and remembers the new look).
    fn changed(&mut self, index: usize, hash: u64) -> bool {
        if self.hashes.get(index) == Some(&hash) {
            return false;
        }
        if self.hashes.len() <= index {
            self.hashes.resize(index + 1, 0);
        }
        if let Some(slot) = self.hashes.get_mut(index) {
            *slot = hash;
        }
        true
    }

    /// Paints the rows whose look changed since the last call. Every picture is `frame.width` wide, so the view
    /// keeps the ones that didn't change.
    pub fn paint(
        &mut self,
        editor: &Editor,
        vp: &Viewport,
        rows: &[VisualRow],
        mut deco: impl FnMut(usize, &VisualRow) -> RowDeco,
        frame: &Frame,
    ) -> Vec<RowImage> {
        let mut out = Vec::new();
        for (i, r) in rows.iter().enumerate() {
            let d = deco(i, r);
            out.extend(self.paint_one(i, editor, vp, r, &d, frame));
        }
        self.keep_rows(rows.len());
        out
    }

    /// Paints row `index`, or gives `None` when it looks the same as last time. For views whose rows don't all
    /// come from one editor (a unified diff).
    pub fn paint_one(
        &mut self,
        index: usize,
        editor: &Editor,
        vp: &Viewport,
        row: &VisualRow,
        deco: &RowDeco,
        frame: &Frame,
    ) -> Option<RowImage> {
        let ctx = Ctx {
            editor,
            vp,
            row,
            deco,
            frame,
            brackets: frame.brackets,
            gutter: Self::gutter_cells(frame.total_lines, frame.line_numbers),
            current: row.line == editor.text().line_of(editor.selection().primary().head),
        };
        let h = self.hash(&ctx);
        self.changed(index, h).then(|| self.paint_row(&ctx, index))
    }

    fn hash(&self, c: &Ctx<'_>) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let r = c.row;
        // Positions are hashed relative to the row: an edit above moves them without changing how it looks.
        let base = r.start;
        (self.generation, r.line, r.segment, r.end - r.start, r.last_segment, r.folded).hash(&mut h);
        for cell in &r.cells {
            (cell.col, &cell.text).hash(&mut h);
        }
        let f = c.frame;
        (c.vp.scroll_x, f.width, f.focused, f.line_numbers, f.show_carets, f.wrapped, c.gutter, c.current)
            .hash(&mut h);
        for s in &c.deco.spans {
            (s.start, s.end, s.kind).hash(&mut h);
        }
        let touches = |s: usize, e: usize| s <= r.end && e >= r.start;
        let rel = |p: usize| p as i64 - base as i64;
        for (i, m) in matches_near(&c.deco.matches, r) {
            (rel(m.start), rel(m.end), c.deco.current_match == Some(i)).hash(&mut h);
        }
        for d in c.deco.diagnostics.iter().filter(|d| touches(d.range.start, d.range.end)) {
            (rel(d.range.start), rel(d.range.end), severity_rank(d.severity)).hash(&mut h);
        }
        if r.segment == 0 && c.deco.tint != RowTint::Missing {
            worst_on_line(c).map(severity_rank).hash(&mut h);
        }
        if c.editor.config.show_line_endings && r.last_segment {
            c.editor.text().line_break(r.line).map(|b| b as u8).hash(&mut h);
        }
        c.deco.tint.hash(&mut h);
        for x in &c.deco.changed {
            (rel(x.start), rel(x.end)).hash(&mut h);
        }
        for s in c.editor.selection().ranges().iter().filter(|s| touches(s.start(), s.end())) {
            (rel(s.start()), rel(s.end()), rel(s.head)).hash(&mut h);
        }
        c.editor.selection().len().hash(&mut h);
        if let Some((a, b)) = c.brackets.filter(|(a, b)| touches(*a, *a) || touches(*b, *b)) {
            (rel(a), rel(b)).hash(&mut h);
        }
        let cfg = &c.editor.config;
        (cfg.tab_width, cfg.show_line_endings, cfg.highlight_trailing_whitespace, cfg.highlight_current_line)
            .hash(&mut h);
        (cfg.show_whitespace as u8, &cfg.rulers, c.editor.is_read_only()).hash(&mut h);
        (f.folding && r.segment == 0 && c.editor.can_fold(r.line)).hash(&mut h);
        h.finish()
    }

    fn paint_row(&mut self, c: &Ctx<'_>, index: usize) -> RowImage {
        let Metrics { cell_w: cw, cell_h: ch, .. } = self.metrics;
        let width = c.frame.width.max(1);
        let p = self.palette.clone();
        let cfg = &c.editor.config;
        let text = c.editor.text();
        let row = c.row;
        let sel = c.editor.selection();
        let bg = match c.deco.tint {
            RowTint::None
                if cfg.highlight_current_line && c.current && sel.len() == 1 && sel.primary().is_empty() =>
            {
                p.current_line
            }
            RowTint::None => p.ground,
            RowTint::Added => p.added,
            RowTint::Removed => p.removed,
            RowTint::Modified | RowTint::ModifiedOld => p.modified,
            RowTint::Missing => mix(p.ground, p.gutter_text, 0.12),
        };
        let mut px = Canvas::new(width, ch, bg);
        let origin = c.gutter * cw;
        let left = if c.frame.wrapped { row.first_col } else { c.vp.scroll_x };
        let x_of = |col: usize| origin as i64 + (col as i64 - left as i64) * cw as i64;
        if !c.frame.wrapped {
            for ruler in cfg.rulers.iter().map(|r| x_of(*r)).filter(|x| *x >= origin as i64) {
                px.fill(ruler, 0, 1, ch, p.ruler);
            }
        }

        // What is behind the text: trailing spaces, changes, matches and selections.
        let line_start = text.line_start(row.line);
        let line_end = text.line_end(row.line);
        // Not while typing at the end of the line.
        let trails = cfg.highlight_trailing_whitespace
            && row.last_segment
            && !c.editor.is_read_only()
            && sel.primary().head != line_end;
        let trail_from = if trails { trailing_from(text, row.line) } else { None };
        let sels: Vec<Range<usize>> = sel
            .ranges()
            .iter()
            .filter(|r| !r.is_empty() && r.start() <= row.end && r.end() >= row.start)
            .map(shellglow_editor::selection::Range::span)
            .collect();
        let in_sel = |pos: usize| sels.iter().any(|s| s.contains(&pos));
        let sel_bg = if c.frame.focused { p.selection } else { mix(p.selection, bg, 0.5) };
        let mut looks: Vec<(Rgb, u8)> = Vec::with_capacity(row.cells.len());
        for cell in &row.cells {
            let (x, w) = (x_of(cell.col), cell.width * cw);
            let pos = cell.pos;
            let (mut fg, mut style) = (p.text, 0u8);
            if let Some(s) = span_at(&c.deco.spans, pos.saturating_sub(line_start)) {
                fg = p.token(s.kind);
                style = style_of(s.kind);
            }
            if trail_from.is_some_and(|f| pos >= f) {
                px.fill(x, 0, w, ch, p.trailing);
            }
            if c.deco.changed.iter().any(|r| r.contains(&pos)) {
                px.fill(
                    x,
                    0,
                    w,
                    ch,
                    if matches!(c.deco.tint, RowTint::Removed | RowTint::ModifiedOld) {
                        p.removed_strong
                    } else {
                        p.added_strong
                    },
                );
            }
            let found = match_at(&c.deco.matches, pos);
            let current = found.is_some() && found == c.deco.current_match;
            if found.is_some() {
                if current {
                    px.fill(x, 0, w, ch, p.find_current);
                    fg = p.find_current_text;
                } else {
                    px.fill(x, 0, w, ch, p.find);
                }
            }
            // Finding selects what it found: the colour of the current match says it better.
            if in_sel(pos) && !current {
                px.fill(x, 0, w, ch, sel_bg);
                fg = p.selection_text.unwrap_or(fg);
            }
            if c.brackets.is_some_and(|(a, b)| pos == a || pos == b) {
                px.frame(x, w, ch, p.bracket);
            }
            looks.push((fg, style));
        }
        // A selection that goes past the line break shows it as half a cell.
        if row.last_segment && text.line_break(row.line).is_some() && in_sel(line_end) {
            px.fill(x_of(row.end_col()), 0, cw / 2, ch, sel_bg);
        }

        // Text.
        for (cell, &(fg, style)) in row.cells.iter().zip(&looks) {
            let x = x_of(cell.col);
            if x + (cell.width * cw) as i64 <= origin as i64 {
                continue;
            }
            match cell.kind {
                CellKind::Text => self.draw(&mut px, &cell.text, style, x, fg, origin),
                CellKind::Control => {
                    self.draw(&mut px, &control_picture(&cell.text), 0, x, p.whitespace, origin);
                }
                CellKind::Space | CellKind::Tab => {
                    let visible = match cfg.show_whitespace {
                        ShowWhitespace::None => false,
                        ShowWhitespace::All => true,
                        ShowWhitespace::Trailing => trail_from.is_some_and(|f| cell.pos >= f),
                        ShowWhitespace::Selection => in_sel(cell.pos),
                    };
                    if visible {
                        let sign = if cell.kind == CellKind::Tab { "→" } else { "·" };
                        self.draw(&mut px, sign, 0, x, p.whitespace, origin);
                    }
                }
            }
        }
        let end_x = x_of(row.end_col());
        if cfg.show_line_endings
            && row.last_segment
            && let Some(b) = text.line_break(row.line)
        {
            let sign = match b {
                Break::Lf => "¬",
                Break::CrLf => "¤",
                Break::Cr => "←",
            };
            self.draw(&mut px, sign, 0, end_x, p.whitespace, origin);
        }
        if row.folded && row.last_segment {
            self.draw(&mut px, "…", BOLD_BIT, end_x + (cw / 2) as i64, p.gutter_current, origin);
        }

        // Underlines for problems.
        let near = |d: &&Diagnostic| d.range.start <= row.end && d.range.end >= row.start;
        for d in c.deco.diagnostics.iter().filter(near) {
            let from = d.range.start.max(row.start);
            let to = d.range.end.min(row.end);
            let Some(a) = col_in_row(row, from) else { continue };
            let b = col_in_row(row, to).unwrap_or(a).max(a + 1);
            let y = ch.saturating_sub((ch / 10).max(2));
            px.wave(x_of(a), x_of(b), y, (ch / 14).max(1), severity_color(&p, d.severity), origin);
        }

        if c.frame.show_carets && c.frame.focused {
            let thick = (cw as f32 / 6.0).round().max(2.0) as usize;
            for r in sel.ranges() {
                let here =
                    r.head >= row.start && (r.head < row.end || (r.head == row.end && row.last_segment));
                if let Some(col) = here.then(|| col_in_row(row, r.head)).flatten() {
                    let x = x_of(col);
                    if x >= origin as i64 {
                        px.fill(x, 0, thick, ch, p.caret);
                    }
                }
            }
        }
        self.paint_gutter(&mut px, c, bg);
        RowImage { row: index, width: width as u32, height: ch as u32, rgb: px.data }
    }

    fn paint_gutter(&mut self, px: &mut Canvas, c: &Ctx<'_>, bg: Rgb) {
        let Metrics { cell_w: cw, cell_h: ch, .. } = self.metrics;
        let p = self.palette.clone();
        // Text scrolled under the gutter was clipped at its edge; the half cell before the text stays clear.
        px.fill(0, 0, (c.gutter * cw).saturating_sub(cw / 2), ch, bg);
        let row = c.row;
        if row.segment != 0 || c.deco.tint == RowTint::Missing {
            return;
        }
        if let Some(severity) = worst_on_line(c) {
            px.fill(0, 0, (cw / 3).max(2), ch, severity_color(&p, severity));
        }
        if !c.frame.line_numbers {
            return;
        }
        let digits = c.gutter - 4;
        let label = format!("{:>digits$}", row.line + 1);
        let color = if c.current { p.gutter_current } else { p.gutter_text };
        for (i, d) in label.chars().enumerate().filter(|(_, d)| *d != ' ') {
            self.draw(px, d.encode_utf8(&mut [0; 4]), 0, ((i + 1) * cw) as i64, color, 0);
        }
        // A diff says what a line is with a sign as well as a colour.
        let sign = match c.deco.tint {
            RowTint::Added => "+",
            RowTint::Removed => "−",
            RowTint::Modified | RowTint::ModifiedOld => "~",
            RowTint::None | RowTint::Missing => "",
        };
        if !sign.is_empty() {
            self.draw(px, sign, BOLD_BIT, ((digits + 2) * cw) as i64, p.gutter_current, 0);
            return;
        }
        if c.frame.folding && c.editor.can_fold(row.line) {
            let sign = if row.folded { "▸" } else { "▾" };
            let color = if row.folded { p.gutter_current } else { p.gutter_text };
            self.draw(px, sign, 0, ((digits + 2) * cw) as i64, color, 0);
        }
    }

    /// Paints a row of plain cells, each with its own colour (the hex viewer). `None` when it looks the same as
    /// last time.
    pub fn paint_cells(
        &mut self,
        index: usize,
        cells: &[(char, Rgb)],
        highlight: &Range<usize>,
        width: usize,
    ) -> Option<RowImage> {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (self.generation, cells, highlight, width).hash(&mut h);
        if !self.changed(index, h.finish()) {
            return None;
        }
        let Metrics { cell_w: cw, cell_h: ch, .. } = self.metrics;
        let width = width.max(1);
        let (ground, find) = (self.palette.ground, self.palette.find);
        let mut px = Canvas::new(width, ch, ground);
        for (i, (c, color)) in cells.iter().enumerate() {
            let x = (i * cw) as i64;
            if highlight.contains(&i) {
                px.fill(x, 0, cw, ch, find);
            }
            if *c != ' ' {
                self.draw(&mut px, c.encode_utf8(&mut [0; 4]), 0, x, *color, 0);
            }
        }
        Some(RowImage { row: index, width: width as u32, height: ch as u32, rgb: px.data })
    }
}

struct Ctx<'a> {
    editor: &'a Editor,
    vp: &'a Viewport,
    row: &'a VisualRow,
    deco: &'a RowDeco,
    frame: &'a Frame,
    brackets: Option<(usize, usize)>,
    gutter: usize,
    current: bool,
}

/// The most spaces at a line's end that are told from the rest: looked for on every repaint of the row.
const MOST_TRAILING: usize = 20_000;

fn trailing_from(text: &shellglow_editor::text::Text, line: usize) -> Option<usize> {
    let (start, end) = (text.line_start(line), text.line_end(line));
    let back = text.rope().chars_at(end).reversed().take((end - start).min(MOST_TRAILING));
    let n = back.take_while(|c| matches!(c, ' ' | '\t')).count();
    (n > 0).then(|| end - n)
}

/// The worst problem anywhere on a line, which the mark beside its first row is for.
fn worst_on_line(c: &Ctx<'_>) -> Option<Severity> {
    let end = c.editor.text().line_end(c.row.line);
    let on_line = |d: &&Diagnostic| d.range.start <= end && d.range.end >= c.row.start;
    c.deco.diagnostics.iter().filter(on_line).map(|d| d.severity).min_by_key(|s| severity_rank(*s))
}

fn col_in_row(row: &VisualRow, pos: usize) -> Option<usize> {
    if pos < row.start || pos > row.end {
        return None;
    }
    match row.cells.iter().find(|c| pos >= c.pos && pos < c.pos + c.chars) {
        Some(c) => Some(c.col),
        None if pos >= row.end => Some(row.end_col()),
        None => None,
    }
}

fn span_at(spans: &[Span], col: usize) -> Option<&Span> {
    let i = spans.partition_point(|s| s.end <= col);
    spans.get(i).filter(|s| s.start <= col)
}

fn match_at(matches: &[Range<usize>], pos: usize) -> Option<usize> {
    let i = matches.partition_point(|m| m.end <= pos);
    matches.get(i).filter(|m| m.start <= pos).map(|_| i)
}

/// The matches that touch a row, with their places in the list.
fn matches_near<'a>(
    matches: &'a [Range<usize>],
    row: &VisualRow,
) -> impl Iterator<Item = (usize, &'a Range<usize>)> + use<'a> {
    let first = matches.partition_point(|m| m.end < row.start);
    let end = row.end;
    matches.iter().enumerate().skip(first).take_while(move |(_, m)| m.start <= end)
}

fn style_of(kind: TokenKind) -> u8 {
    match kind {
        TokenKind::Comment | TokenKind::Emphasis => ITALIC_BIT,
        TokenKind::Heading | TokenKind::Section => BOLD_BIT,
        _ => 0,
    }
}

fn severity_rank(s: Severity) -> u8 {
    match s {
        Severity::Error => 0,
        Severity::Warning => 1,
        Severity::Information => 2,
        Severity::Hint => 3,
    }
}

fn severity_color(p: &Palette, s: Severity) -> Rgb {
    match s {
        Severity::Error => p.error,
        Severity::Warning => p.warning,
        Severity::Information | Severity::Hint => p.info,
    }
}

/// A control character as the Unicode picture of its name (␀, ␛…).
fn control_picture(g: &str) -> String {
    match g.chars().next().map(u32::from) {
        Some(c) if c < 0x20 => char::from_u32(0x2400 + c).map_or_else(|| "?".into(), String::from),
        Some(0x7F) => "␡".into(),
        _ => "\u{FFFD}".into(),
    }
}

/// `t` of the way from `a` to `b`.
pub fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let m = |x: u8, y: u8| (f32::from(x) * (1.0 - t) + f32::from(y) * t).round() as u8;
    let ([a0, a1, a2], [b0, b1, b2]) = (a, b);
    [m(a0, b0), m(a1, b1), m(a2, b2)]
}

struct Canvas {
    data: Vec<u8>,
    w: usize,
    h: usize,
}

impl Canvas {
    fn new(w: usize, h: usize, bg: Rgb) -> Self {
        Self { data: bg.repeat(w * h), w, h }
    }

    fn fill(&mut self, x: i64, y: usize, w: usize, h: usize, c: Rgb) {
        let x0 = x.clamp(0, self.w as i64) as usize;
        let x1 = (x + w as i64).clamp(0, self.w as i64) as usize;
        for row in y..(y + h).min(self.h) {
            if let Some(line) = self.data.get_mut((row * self.w + x0) * 3..(row * self.w + x1) * 3) {
                for px in line.as_chunks_mut::<3>().0 {
                    *px = c;
                }
            }
        }
    }

    /// A one-pixel outline, the row's full height.
    fn frame(&mut self, x: i64, w: usize, h: usize, c: Rgb) {
        self.fill(x, 0, w, 1, c);
        self.fill(x, h.saturating_sub(1), w, 1, c);
        self.fill(x, 0, 1, h, c);
        self.fill(x + w as i64 - 1, 0, 1, h, c);
    }

    /// A stepped wave under text, from `x1` to `x2`.
    fn wave(&mut self, x1: i64, x2: i64, y: usize, size: usize, c: Rgb, min_x: usize) {
        let mut x = x1.max(min_x as i64);
        let mut up = false;
        while x < x2 {
            self.fill(x, if up { y.saturating_sub(size) } else { y }, size * 2, size, c);
            up = !up;
            x += size as i64 * 2;
        }
    }

    fn glyph(&mut self, x: i64, y: i64, g: &Glyph, c: Rgb, min_x: usize) {
        if g.w == 0 {
            return;
        }
        for (gy, line) in g.alpha.chunks(g.w).enumerate() {
            let py = y + gy as i64;
            if py < 0 || py >= self.h as i64 {
                continue;
            }
            for (gx, &a) in line.iter().enumerate().filter(|(_, a)| **a != 0) {
                let at = x + gx as i64;
                if at < min_x as i64 || at >= self.w as i64 {
                    continue;
                }
                let i = (py as usize * self.w + at as usize) * 3;
                if let Some(dst) = self.data.get_mut(i..i + 3) {
                    let a = u32::from(a);
                    for (d, s) in dst.iter_mut().zip(c) {
                        *d = ((u32::from(s) * a + u32::from(*d) * (255 - a)) / 255) as u8;
                    }
                }
            }
        }
    }
}
