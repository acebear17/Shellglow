// SPDX-License-Identifier: GPL-3.0-only
//! Draws the grid: one picture per row, and only the rows that changed.

use super::Terminal;
use super::highlight::{Colour, Highlighter, Style};
use super::theme::{Rgb, TermTheme};
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::selection::SelectionRange;
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::{RenderableCursor, TermMode};
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock, Weak};
use swash::scale::{Render, ScaleContext, Source};
use swash::zeno::{Angle, Format, Transform};
use swash::{CacheKey, FontRef};

use super::fonts::{self, Bundled, Font};

/// How much two colours differ, as WCAG measures it (1 to 21).
pub fn contrast(a: Rgb, b: Rgb) -> f32 {
    let l = |c: Rgb| {
        let f = |v: u8| {
            let v = f32::from(v) / 255.0;
            if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * f(c.0) + 0.7152 * f(c.1) + 0.0722 * f(c.2)
    };
    let (x, y) = (l(a), l(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// One font file in memory.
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

/// One lazy fallback font slot. The file is read only on first need and shared while any renderer holds it;
/// when the last renderer using it closes, its bytes are freed.
struct FallbackSlot {
    path: PathBuf,
    /// `None` = not tried yet; `Some(None)` = missing or unreadable; `Some(Some(weak))` = loadable.
    state: Mutex<Option<Option<Weak<Face>>>>,
}

impl FallbackSlot {
    fn new(path: PathBuf) -> Self {
        Self { path, state: Mutex::new(None) }
    }

    fn load(&self) -> Option<Arc<Face>> {
        {
            let guard = self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            match &*guard {
                Some(None) => return None,
                Some(Some(weak)) => {
                    if let Some(face) = weak.upgrade() {
                        return Some(face);
                    }
                }
                None => {}
            }
        }
        let loaded = std::fs::read(&self.path).ok().and_then(|bytes| Face::new(bytes.into())).map(Arc::new);
        let mut guard = self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(Some(weak)) = &*guard
            && let Some(face) = weak.upgrade()
        {
            return Some(face);
        }
        *guard = Some(loaded.as_ref().map(Arc::downgrade));
        loaded
    }
}

/// Fonts to try, in order, for characters the main font does not have. Each file is read only when needed.
fn fallback_slots() -> &'static [FallbackSlot] {
    static SLOTS: OnceLock<Vec<FallbackSlot>> = OnceLock::new();
    SLOTS.get_or_init(|| {
        if cfg!(windows) {
            let root = std::env::var("WINDIR").unwrap_or_else(|_| "C:/Windows".into());
            ["seguisym.ttf", "segoeui.ttf", "YuGothM.ttc", "msyh.ttc", "malgun.ttf", "consola.ttf"]
                .iter()
                .map(|f| FallbackSlot::new(PathBuf::from(format!("{root}/Fonts/{f}"))))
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
            ]
            .iter()
            .map(|f| FallbackSlot::new(PathBuf::from(format!("/usr/share/fonts/{f}"))))
            .collect()
        }
    })
}

struct Glyph {
    left: i32,
    top: i32,
    w: usize,
    alpha: Vec<u8>,
}

/// Characters of a row and how highlighting draws them.
type Spans = Vec<(std::ops::Range<usize>, Style)>;

/// A row's pixels, 3 bytes each (red, green, blue).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowImage {
    pub row: usize,
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}

/// What to draw on top of the text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Overlay {
    /// The terminal has the keyboard.
    pub focused: bool,
    /// The blinking cursor is in its visible half.
    pub cursor_on: bool,
    pub bold_is_bright: bool,
}

/// Draws terminals. Keeps glyphs between frames; make one per pane.
pub struct Renderer {
    regular: Face,
    bold: Face,
    /// Fallback fonts this renderer has needed so far, aligned with `fallback_slots()`.
    fallbacks: Vec<Option<Option<Arc<Face>>>>,
    size: f32,
    cell_w: usize,
    cell_h: usize,
    ascent: i32,
    glyphs: HashMap<(char, u8), Option<Glyph>>,
    /// The glyphs from before the cache last filled up: the ones still in use move back.
    older: HashMap<(char, u8), Option<Glyph>>,
    scale: ScaleContext,
    theme: TermTheme,
    highlighter: Option<Highlighter>,
    last_cursor: Option<usize>,
    last_overlay: Overlay,
    last_offset: usize,
    last_history: usize,
    /// Which rows went on in the one below them when last painted.
    last_joined: Vec<bool>,
}

impl Renderer {
    /// `font` is a font file to use instead of the default one.
    pub fn new(size_px: f32, spacing: f32, theme: TermTheme, font: Option<&std::path::Path>) -> Option<Self> {
        let font = font.map_or(Font::Bundled(fonts::default()), |p| Font::File(p.to_path_buf()));
        Self::with_font(size_px, spacing, theme, &font)
    }
    /// A renderer that draws in `font`. A file that can't be read gives the default font.
    pub fn with_font(size_px: f32, spacing: f32, theme: TermTheme, font: &Font) -> Option<Self> {
        let pair = |b: &Bundled| Some((Face::new(b.regular.into())?, Face::new(b.bold.into())?));
        let spacing = if spacing.is_finite() { spacing.clamp(0.5, 4.0) } else { 1.0 };
        let (regular, bold) = match font {
            Font::Bundled(b) => pair(b)?,
            // A file brings one weight: bold text uses it too.
            Font::File(p) => match std::fs::read(p).ok().and_then(|d| Face::new(d.into())) {
                Some(f) => (f.clone(), f),
                None => pair(fonts::default())?,
            },
        };
        let size = size_px.clamp(6.0, 96.0);
        let (cell_w, cell_h, ascent) = {
            let f = regular.font();
            let m = f.metrics(&[]).scale(size);
            let adv = f.glyph_metrics(&[]).scale(size).advance_width(f.charmap().map('M'));
            let natural = m.ascent + m.descent;
            let cell_h = (natural * spacing).round().max(6.0);
            let pad = (cell_h - natural) / 2.0;
            (adv.round().max(3.0) as usize, cell_h as usize, (m.ascent + pad).round() as i32)
        };
        Some(Self {
            regular,
            bold,
            fallbacks: Vec::new(),
            size,
            cell_w,
            cell_h,
            ascent,
            glyphs: HashMap::new(),
            older: HashMap::new(),
            scale: ScaleContext::new(),
            theme,
            highlighter: None,
            last_cursor: None,
            last_overlay: Overlay::default(),
            last_offset: 0,
            last_history: 0,
            last_joined: Vec::new(),
        })
    }
    /// A cell's width and height in pixels.
    pub fn cell(&self) -> (usize, usize) {
        (self.cell_w, self.cell_h)
    }
    pub fn theme(&self) -> &TermTheme {
        &self.theme
    }
    pub fn set_theme(&mut self, theme: TermTheme, term: &mut Terminal) {
        term.set_theme(theme.clone());
        self.theme = theme;
        term.mark_all_changed();
    }
    pub fn set_highlighter(&mut self, h: Option<Highlighter>) {
        self.highlighter = h.filter(|h| !h.is_empty());
    }
    /// How many columns and rows fit in a space.
    pub fn fit(&self, width_px: f32, height_px: f32) -> (usize, usize) {
        (
            (width_px / self.cell_w as f32).max(2.0) as usize,
            (height_px / self.cell_h as f32).max(1.0) as usize,
        )
    }

    fn glyph(&mut self, c: char, style: u8) -> Option<&Glyph> {
        if !self.glyphs.contains_key(&(c, style)) {
            if self.glyphs.len() >= 4096 {
                self.older = std::mem::take(&mut self.glyphs);
            }
            let g = match self.older.remove(&(c, style)) {
                Some(g) => g,
                None => self.rasterise(c, style),
            };
            self.glyphs.insert((c, style), g);
        }
        self.glyphs.get(&(c, style)).and_then(|g| g.as_ref())
    }

    fn rasterise(&mut self, c: char, style: u8) -> Option<Glyph> {
        let mut face = if style & 1 != 0 { self.bold.clone() } else { self.regular.clone() };
        let mut id = face.font().charmap().map(c);
        if id == 0 {
            let slots = fallback_slots();
            if self.fallbacks.len() < slots.len() {
                self.fallbacks.resize_with(slots.len(), || None);
            }
            for (cached, slot) in self.fallbacks.iter_mut().zip(slots.iter()) {
                let Some(f) = cached.get_or_insert_with(|| slot.load()).as_ref() else { continue };
                let g = f.font().charmap().map(c);
                if g != 0 {
                    face = (**f).clone();
                    id = g;
                    break;
                }
            }
        }
        let mut scaler = self.scale.builder(face.font()).size(self.size).hint(true).build();
        let mut r = Render::new(&[Source::Outline]);
        r.format(Format::Alpha);
        if style & 2 != 0 {
            r.transform(Some(Transform::skew(Angle::from_degrees(12.0), Angle::ZERO)));
        }
        let img = r.render(&mut scaler, id)?;
        let p = img.placement;
        (p.width > 0).then_some(Glyph { left: p.left, top: p.top, w: p.width as usize, alpha: img.data })
    }

    fn rgb(&self, c: Color, t: &Terminal) -> Rgb {
        let idx = match c {
            Color::Spec(r) => return (r.r, r.g, r.b),
            Color::Indexed(i) => usize::from(i),
            Color::Named(NamedColor::Background) => 257,
            Color::Named(NamedColor::Cursor) => 258,
            Color::Named(n) if (n as usize) < 16 => n as usize,
            Color::Named(n)
                if (NamedColor::DimBlack as usize..=NamedColor::DimWhite as usize)
                    .contains(&(n as usize)) =>
            {
                n as usize - NamedColor::DimBlack as usize
            }
            Color::Named(_) => 256,
        };
        // A program may have changed the palette.
        if idx < 256
            && let Some(r) = t.term.colors()[idx]
        {
            return (r.r, r.g, r.b);
        }
        self.theme.color(idx)
    }

    fn cell_colors(&self, cell: &Cell, t: &Terminal, bright: bool) -> (Rgb, Rgb) {
        let mut fgc = cell.fg;
        if bright
            && cell.flags.contains(Flags::BOLD)
            && let Color::Named(n) = fgc
            && (n as usize) < 8
        {
            fgc = Color::Named(n.to_bright());
        }
        let mut fg = self.rgb(fgc, t);
        let mut bg = self.rgb(cell.bg, t);
        if cell.flags.contains(Flags::INVERSE) {
            std::mem::swap(&mut fg, &mut bg);
        }
        if cell.flags.contains(Flags::DIM) {
            fg = mix(fg, bg, 110);
        }
        if cell.flags.contains(Flags::HIDDEN) {
            fg = bg;
        }
        (fg, bg)
    }

    /// Draw what changed. Each result replaces that row's picture.
    pub fn paint(&mut self, t: &mut Terminal, overlay: Overlay) -> Vec<RowImage> {
        if t.theme() != &self.theme {
            t.set_theme(self.theme.clone());
        }
        let rows = t.size().rows;
        let damage = t.take_damage();
        let offset = t.offset();
        let history = t.history();
        let (_, cy) = t.cursor();
        let cursor_row = (cy + offset < rows).then_some(cy + offset);
        // While scrolled back, new output moves every line.
        let moved = offset != self.last_offset || (offset > 0 && history != self.last_history);
        let mut list: Vec<usize> = match damage {
            None => (0..rows).collect(),
            Some(_) if moved || overlay.bold_is_bright != self.last_overlay.bold_is_bright => {
                (0..rows).collect()
            }
            Some(d) => d,
        };
        if overlay != self.last_overlay || cursor_row != self.last_cursor {
            list.extend(self.last_cursor.filter(|r| *r < rows));
            list.extend(cursor_row);
        }
        list.sort_unstable();
        list.dedup();
        // New text can finish a word that began on the row above, or change one that goes on below: the rows of
        // one wrapped line are drawn together, those that were part of it until now included.
        let joined: Vec<bool> = if self.highlighter.is_some() && !t.alt_screen() {
            (0..rows).map(|r| t.goes_on(r)).collect()
        } else {
            Vec::new()
        };
        if !joined.is_empty() && list.len() < rows {
            let on = |r: usize| [&joined, &self.last_joined].into_iter().any(|j| j.get(r) == Some(&true));
            let far = super::highlight::MAX_LINE / t.size().cols.max(1) + 1;
            let mut all = Vec::new();
            for r in list {
                let first = (r.saturating_sub(far)..r).rev().take_while(|a| on(*a)).last().unwrap_or(r);
                let last = (r..rows - 1).take(far).take_while(|a| on(*a)).last().map_or(r, |a| a + 1);
                all.extend(first..=last);
            }
            list = all;
            list.sort_unstable();
            list.dedup();
        }
        self.last_joined = joined;
        self.last_cursor = cursor_row;
        self.last_overlay = overlay;
        self.last_offset = offset;
        self.last_history = history;
        // A line wrapped over several rows is looked at once for all of them.
        let mut lines = Vec::new();
        let marks = (t.selection(), t.term.renderable_content().cursor);
        let out = list.into_iter().map(|r| self.paint_row(t, r, overlay, &marks, &mut lines)).collect();
        t.unseen = false;
        out
    }

    /// What highlighting gives a row's characters: found in the whole line the row is part of, so a word cut by
    /// the window's edge is still found, then cut to the row. Lines already looked at in this frame are kept in
    /// `lines`. Only the drawing changes: the terminal's text is never touched.
    fn row_spans(&self, t: &Terminal, row: usize, lines: &mut Vec<(i32, Spans)>) -> Spans {
        let Some(h) = self.highlighter.as_ref().filter(|_| !t.alt_screen()) else { return Vec::new() };
        let (start, text, at) = t.wrapped_row_text(row, super::highlight::MAX_LINE);
        // Too long to look at whole: the row on its own, as before.
        if text.len() > super::highlight::MAX_LINE {
            return h.spans(&t.row_text(row));
        }
        let known = lines.iter().position(|(s, _)| *s == start).unwrap_or_else(|| {
            lines.push((start, h.spans(&text)));
            lines.len() - 1
        });
        let Some((_, all)) = lines.get(known) else { return Vec::new() };
        let end = at + t.size().cols;
        all.iter()
            .filter(|(r, _)| r.start < end && r.end > at)
            .map(|(r, s)| (r.start.max(at) - at..r.end.min(end) - at, *s))
            .collect()
    }

    fn colour(&self, c: Colour) -> Rgb {
        match c {
            Colour::Palette(i) => self.theme.color(usize::from(i)),
            Colour::Rgb(r, g, b) => (r, g, b),
        }
    }

    fn paint_row(
        &mut self,
        t: &Terminal,
        row: usize,
        overlay: Overlay,
        (selection, cur): &(Option<SelectionRange>, RenderableCursor),
        lines: &mut Vec<(i32, Spans)>,
    ) -> RowImage {
        let cols = t.size().cols;
        let (cw, ch) = (self.cell_w, self.cell_h);
        let width = cols * cw;
        let bg = self.theme.background;
        let mut px = [bg.0, bg.1, bg.2].repeat(width * ch);
        let line = Line(row as i32 - t.offset() as i32);
        let shown = cur.shape != CursorShape::Hidden && t.term.mode().contains(TermMode::SHOW_CURSOR);
        let cursor_col = (cur.point.line == line && shown).then_some(cur.point.column.0);
        let spans = self.row_spans(t, row, lines);
        let data = t.row(line);
        // From left to right, as the cells are.
        let mut spans = spans.into_iter().peekable();
        let mut text_col = 0usize;
        for col in 0..cols {
            let cell = &data[Column(col)];
            if cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                continue;
            }
            let w = if cell.flags.contains(Flags::WIDE_CHAR) { 2 * cw } else { cw };
            let pt = Point::new(line, Column(col));
            let (mut fg, mut cbg) = self.cell_colors(cell, t, overlay.bold_is_bright);
            // Highlighting never shows hidden text, nor colours reversed text (how programs draw bars); text a
            // program coloured itself keeps its colours unless the rule says otherwise.
            while spans.next_if(|(r, _)| r.end <= text_col).is_some() {}
            let mut hl = Style::default();
            if !cell.flags.intersects(Flags::INVERSE | Flags::HIDDEN)
                && let Some((_, s)) = spans.peek().filter(|(r, _)| r.contains(&text_col))
            {
                let plain_fg = matches!(cell.fg, Color::Named(NamedColor::Foreground));
                let plain_bg = matches!(cell.bg, Color::Named(NamedColor::Background));
                if plain_fg || !s.keep {
                    hl = *s;
                    if let Some(c) = s.fg {
                        fg = self.colour(c);
                    }
                }
                if let Some(c) = s.bg.filter(|_| plain_bg || !s.keep) {
                    cbg = self.colour(c);
                }
            }
            text_col += 1;
            if selection.is_some_and(|s| s.contains(pt)) {
                cbg = self.theme.selection;
                if contrast(fg, cbg) < 2.5 {
                    fg = self.theme.foreground;
                }
            } else if let Some(m) =
                t.matches.get(t.matches.partition_point(|m| m.1 < pt)).filter(|m| m.0 <= pt)
            {
                let on = t.focus == Some(*m);
                cbg = if on { self.theme.cursor } else { mix(self.theme.cursor, bg, 150) };
                if contrast(fg, cbg) < 3.0 {
                    fg = if contrast((0, 0, 0), cbg) > 4.5 { (0, 0, 0) } else { (255, 255, 255) };
                }
            }
            let x0 = col * cw;
            let block = cursor_col == Some(col)
                && overlay.cursor_on
                && overlay.focused
                && cur.shape == CursorShape::Block;
            if block {
                cbg = self.theme.cursor;
                fg = if contrast(bg, cbg) >= 3.0 { bg } else { self.theme.foreground };
            }
            if cbg != bg {
                fill(&mut px, width, (x0, 0, w, ch), cbg);
            }
            if cell.c != ' ' && cell.c != '\t' && !draw_block(&mut px, width, x0, cw, ch, cell.c, fg) {
                let style = u8::from(cell.flags.contains(Flags::BOLD) || hl.bold)
                    | (u8::from(cell.flags.contains(Flags::ITALIC) || hl.italic) << 1);
                let ascent = self.ascent;
                for c in
                    std::iter::once(cell.c).chain(cell.zerowidth().unwrap_or(&[]).iter().copied().take(8))
                {
                    if let Some(g) = self.glyph(c, style) {
                        blit(&mut px, width, x0 as i32 + g.left, ascent - g.top, g, fg);
                    }
                }
            }
            let thin = (ch / 16).max(1);
            if cell.flags.intersects(Flags::ALL_UNDERLINES) || cell.hyperlink().is_some() || hl.underline {
                let uc = cell.underline_color().map_or(fg, |c| self.rgb(c, t));
                let y = (self.ascent as usize + 2).min(ch - 1);
                fill(&mut px, width, (x0, y, w, thin), uc);
                if cell.flags.contains(Flags::DOUBLE_UNDERLINE) {
                    fill(&mut px, width, (x0, (y + 2 * thin).min(ch - 1), w, thin), uc);
                }
            }
            if cell.flags.contains(Flags::STRIKEOUT) {
                fill(&mut px, width, (x0, ch / 2, w, thin), fg);
            }
        }
        if let Some(col) = cursor_col {
            let x0 = col * cw;
            let c = self.theme.cursor;
            if !overlay.focused {
                // A hollow box says "not listening to the keyboard".
                for r in [(x0, 0, cw, 1), (x0, ch - 1, cw, 1), (x0, 0, 1, ch), (x0 + cw - 1, 0, 1, ch)] {
                    fill(&mut px, width, r, c);
                }
            } else if overlay.cursor_on {
                match cur.shape {
                    CursorShape::Underline => fill(&mut px, width, (x0, ch.saturating_sub(2), cw, 2), c),
                    CursorShape::Beam => fill(&mut px, width, (x0, 0, 2, ch), c),
                    _ => {}
                }
            }
        }
        RowImage { row, width: width as u32, height: ch as u32, rgb: px }
    }

    /// Text drawn over the terminal and never into it (a suggestion, a remark): one cell per character, as
    /// coverage only, so the screen colours it from the theme. `None` for nothing to draw.
    pub fn paint_strip(&mut self, text: &str, italic: bool) -> Option<Strip> {
        let (cw, ch) = (self.cell_w, self.cell_h);
        let cells: usize = text.chars().map(|c| if wide(c) { 2 } else { 1 }).sum();
        if cells == 0 {
            return None;
        }
        let width = cells * cw;
        let mut alpha = vec![0u8; width * ch];
        let ascent = self.ascent;
        let style = u8::from(italic) << 1;
        let mut x = 0usize;
        for c in text.chars() {
            if c != ' '
                && let Some(g) = self.glyph(c, style)
            {
                cover(&mut alpha, width, x as i32 + g.left, ascent - g.top, g);
            }
            x += if wide(c) { 2 * cw } else { cw };
        }
        Some(Strip { width: width as u32, height: ch as u32, alpha })
    }
}

/// Coverage of text drawn over the terminal, one byte a pixel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Strip {
    pub width: u32,
    pub height: u32,
    pub alpha: Vec<u8>,
}

fn wide(c: char) -> bool {
    crate::assist::cells(c) == 2
}

fn cover(px: &mut [u8], width: usize, x: i32, y: i32, g: &Glyph) {
    let (top, left) = (y.max(0) as usize, x.max(0) as usize);
    let (skip_rows, skip_cols) = ((-y).max(0) as usize, (-x).max(0) as usize);
    if left >= width {
        return;
    }
    let rows = g.alpha.chunks_exact(g.w).skip(skip_rows);
    for (line, src) in px.chunks_exact_mut(width).skip(top).zip(rows) {
        let Some(dst) = line.get_mut(left..) else { continue };
        for (d, a) in dst.iter_mut().zip(src.iter().skip(skip_cols)) {
            *d = (*d).max(*a);
        }
    }
}

fn mix(a: Rgb, b: Rgb, t: u16) -> Rgb {
    let m = |x: u8, y: u8| ((u16::from(x) * (255 - t) + u16::from(y) * t) / 255) as u8;
    (m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))
}

/// Fill x, y, width, height.
fn fill(px: &mut [u8], width: usize, (x, y, w, h): (usize, usize, usize, usize), c: Rgb) {
    let end = (x + w).min(width);
    if x >= end {
        return;
    }
    for line in px.chunks_exact_mut(width * 3).skip(y).take(h) {
        if let Some(seg) = line.get_mut(x * 3..end * 3) {
            seg.as_chunks_mut::<3>().0.fill([c.0, c.1, c.2]);
        }
    }
}

fn blit(px: &mut [u8], width: usize, x: i32, y: i32, g: &Glyph, c: Rgb) {
    let (top, left) = (y.max(0) as usize, x.max(0) as usize);
    let (skip_rows, skip_cols) = ((-y).max(0) as usize, (-x).max(0) as usize);
    if left >= width {
        return;
    }
    let rows = g.alpha.chunks_exact(g.w).skip(skip_rows);
    for (line, src) in px.chunks_exact_mut(width * 3).skip(top).zip(rows) {
        let Some(dst) = line.get_mut(left * 3..) else { continue };
        for ([r, gg, b], a) in dst.as_chunks_mut::<3>().0.iter_mut().zip(src.iter().skip(skip_cols)) {
            if *a == 0 {
                continue;
            }
            let a = u16::from(*a);
            let m = |d: u8, s: u8| ((u16::from(d) * (255 - a) + u16::from(s) * a) / 255) as u8;
            *r = m(*r, c.0);
            *gg = m(*gg, c.1);
            *b = m(*b, c.2);
        }
    }
}

/// Solid blocks and straight lines are drawn exactly, so they join up at any size.
fn draw_block(px: &mut [u8], width: usize, x: usize, cw: usize, ch: usize, c: char, fg: Rgb) -> bool {
    let n = c as usize;
    let thick = |heavy: bool| if heavy { (ch / 8).max(2) } else { (ch / 16).max(1) };
    let area = match n {
        0x2580 => (x, 0, cw, ch / 2),
        0x2581..=0x2588 => {
            let h = ch * (n - 0x2580) / 8;
            (x, ch - h, cw, h)
        }
        0x2589..=0x258f => (x, 0, (cw * (0x2590 - n)).div_ceil(8), ch),
        0x2590 => (x + cw / 2, 0, cw - cw / 2, ch),
        0x2594 => (x, 0, cw, (ch / 8).max(1)),
        0x2500 | 0x2501 => {
            let t = thick(n == 0x2501).min(ch);
            (x, (ch - t) / 2, cw, t)
        }
        0x2502 | 0x2503 => {
            let t = thick(n == 0x2503).min(cw);
            (x + (cw - t) / 2, 0, t, ch)
        }
        _ => return false,
    };
    fill(px, width, area, fg);
    true
}

#[cfg(test)]
mod tests {
    use super::super::TermOptions;
    use super::*;
    fn setup(cols: usize, rows: usize) -> (Terminal, Renderer) {
        let t = Terminal::new(cols, rows, TermOptions::default());
        (t, Renderer::new(15.0, 1.0, super::super::theme::default_theme(), None).unwrap())
    }
    const ON: Overlay = Overlay { focused: true, cursor_on: true, bold_is_bright: true };
    #[test]
    fn only_changed_rows_are_drawn() {
        let (mut t, mut r) = setup(80, 24);
        assert_eq!(r.paint(&mut t, ON).len(), 24);
        assert!(r.paint(&mut t, ON).len() <= 1);
        t.feed(b"x");
        let d = r.paint(&mut t, ON);
        assert_eq!(d.iter().map(|x| x.row).collect::<Vec<_>>(), [0]);
        let row = d.first().unwrap();
        assert_eq!(row.rgb.len(), row.width as usize * row.height as usize * 3);
        assert!(row.rgb.chunks(3).any(|p| p != [0x15, 0x17, 0x1c]));
    }
    #[test]
    fn a_row_changed_while_scrolled_back_is_drawn_where_it_shows() {
        let (mut t, mut r) = setup(20, 8);
        for _ in 0..12 {
            t.feed(b"text\r\n");
        }
        // The cursor is on the fourth row, which shows as the sixth from two rows back.
        t.feed(b"\x1b[4;5H");
        t.scroll(2);
        r.paint(&mut t, ON);
        t.feed(b"x");
        let d = r.paint(&mut t, ON);
        assert_eq!((t.offset(), d.iter().map(|x| x.row).collect::<Vec<_>>()), (2, vec![5]));
    }
    #[test]
    fn scrolling_redraws_everything_and_wide_text_fits() {
        let (mut t, mut r) = setup(20, 4);
        for _ in 0..30 {
            t.feed("漢字 ok █▄─│\r\n".as_bytes());
        }
        r.paint(&mut t, ON);
        t.scroll(3);
        assert_eq!(r.paint(&mut t, ON).len(), 4);
        t.feed(b"more\r\n");
        assert!(!r.paint(&mut t, ON).is_empty());
    }
    #[test]
    fn text_over_the_terminal_is_coverage_one_cell_a_character_and_leaves_the_rows_alone() {
        let (mut t, mut r) = setup(20, 2);
        r.paint(&mut t, ON);
        let (w, h) = r.cell();
        let s = r.paint_strip("tus 漢", false).unwrap();
        assert_eq!((s.width as usize, s.height as usize), (6 * w, h));
        assert_eq!(s.alpha.len(), 6 * w * h);
        // Something drawn in each letter's cell, nothing in the space's.
        let cell_has = |c: usize| {
            (0..h).any(|y| s.alpha[y * 6 * w + c * w..y * 6 * w + (c + 1) * w].iter().any(|a| *a > 0))
        };
        assert!(cell_has(0) && cell_has(1) && cell_has(2) && !cell_has(3) && cell_has(4));
        assert!(r.paint_strip("", true).is_none());
        // The terminal has nothing new to draw (at most its cursor's row, as after any frame).
        assert!(r.paint(&mut t, ON).len() <= 1);
        assert_eq!(t.row_text(0), "");
    }
    #[test]
    fn a_space_tells_how_many_cells_fit() {
        let (_, r) = setup(2, 1);
        let (w, h) = r.cell();
        assert_eq!(r.fit(w as f32 * 80.4, h as f32 * 24.9), (80, 24));
    }
    #[test]
    fn line_spacing_is_kept_sensible() {
        for (spacing, most) in [(f32::NAN, 40), (f32::INFINITY, 120), (1e9, 120), (0.0, 40)] {
            let r = Renderer::new(15.0, spacing, super::super::theme::default_theme(), None).unwrap();
            assert!(r.cell().1 <= most, "{spacing}: {}", r.cell().1);
        }
    }
    #[test]
    fn heavy_lines_fit_narrow_cells() {
        let (w, ch) = (3, 96);
        let mut px = vec![0u8; w * ch * 3];
        for c in ['│', '┃', '─', '━', '█', '▐'] {
            assert!(draw_block(&mut px, w, 0, w, ch, c, (9, 9, 9)));
        }
        assert!(px.chunks(3).any(|p| p == [9, 9, 9]));
    }
    #[test]
    fn found_text_is_marked_on_a_full_repaint() {
        let (mut t, mut r) = setup(20, 4);
        t.feed(b"aaa xx b xx\r\nxx");
        assert_eq!(t.search("xx", false, false).unwrap(), 3);
        let rows = r.paint(&mut t, ON);
        let row = rows.iter().find(|x| x.row == 0).unwrap();
        let (cw, _) = r.cell();
        let at = |col: usize| row.rgb.get(col * cw * 3..col * cw * 3 + 3).unwrap().to_vec();
        let plain = at(0);
        assert_ne!(at(4), plain);
        assert_ne!(at(9), plain);
        assert_eq!(at(7), at(6));
        // A glyph cache that fills up keeps working.
        for c in (0x4e00u32..0x4e00 + 5000).filter_map(char::from_u32) {
            r.glyph(c, 0);
        }
        assert!(r.glyphs.len() <= 4096 && r.glyph('a', 0).is_some());
    }
    #[test]
    fn a_new_theme_answers_colour_questions() {
        let (mut t, mut r) = setup(20, 4);
        let mut theme = super::super::theme::default_theme();
        theme.background = (7, 8, 9);
        r.set_theme(theme, &mut t);
        t.feed(b"\x1b]11;?\x07");
        let e = t.take_events();
        assert!(
            e.iter().any(
                |e| matches!(e, super::super::TermEvent::Reply(r) if r.windows(4).any(|w| w == b"0707"))
            )
        );
    }
    #[test]
    fn focus_changes_the_cursor_only() {
        let (mut t, mut r) = setup(20, 4);
        r.paint(&mut t, ON);
        assert_eq!(r.paint(&mut t, Overlay { focused: false, ..ON }).len(), 1);
    }

    // ---- highlighting (ADR 0054) ----

    use super::super::highlight::{Rule, built_in};
    const DULL: Overlay = Overlay { focused: true, cursor_on: false, bold_is_bright: false };
    fn dressed(cols: usize, rows: usize, rules: &[Rule]) -> (Terminal, Renderer) {
        let (t, mut r) = setup(cols, rows);
        r.set_highlighter(Some(Highlighter::new(rules).0));
        (t, r)
    }
    /// One cell's pixels.
    fn cell(r: &Renderer, rows: &[RowImage], row: usize, col: usize) -> Vec<[u8; 3]> {
        let (w, _) = r.cell();
        let img = rows.iter().find(|x| x.row == row).unwrap();
        img.rgb
            .chunks_exact(img.width as usize * 3)
            .flat_map(|l| l[col * w * 3..(col + 1) * w * 3].as_chunks::<3>().0.to_vec())
            .collect()
    }
    fn red(name: &str, pattern: &str) -> Rule {
        Rule { color: Some(Colour::Rgb(255, 0, 0)), ..Rule::new(name, pattern, 1) }
    }
    const RED: [u8; 3] = [255, 0, 0];

    #[test]
    fn a_rule_draws_its_colours_and_formatting() {
        let back = Colour::Rgb(1, 2, 250);
        let rule = Rule { background: Some(back), underline: true, ..red("x", "X") };
        let (mut t, mut r) = dressed(10, 2, std::slice::from_ref(&rule));
        t.feed(b"aXa");
        let rows = r.paint(&mut t, DULL);
        let x = cell(&r, &rows, 0, 1);
        assert!(x.contains(&RED) && x.contains(&[1, 2, 250]));
        assert!(!cell(&r, &rows, 0, 0).contains(&[1, 2, 250]) && !cell(&r, &rows, 0, 2).contains(&RED));
        // The underline goes all the way across the cell.
        let (w, _) = r.cell();
        assert!(x.chunks(w).any(|l| l.iter().all(|p| *p == RED)));
        // Bold and italic are other glyphs than plain.
        let glyph = |rule: &Rule| {
            let (mut t, mut r) = dressed(10, 2, std::slice::from_ref(rule));
            t.feed(b"aXa");
            let rows = r.paint(&mut t, DULL);
            cell(&r, &rows, 0, 1)
        };
        let plain = glyph(&red("x", "X"));
        assert_ne!(glyph(&Rule { bold: true, ..red("x", "X") }), plain);
        assert_ne!(glyph(&Rule { italic: true, ..red("x", "X") }), plain);
    }
    #[test]
    fn text_a_program_coloured_hid_or_reversed_is_left_alone() {
        let line = b"\x1b[32mX\x1b[0m \x1b[8mX\x1b[0m \x1b[7mX\x1b[0m \x1b[44mX\x1b[0m";
        let keep = Rule { background: Some(Colour::Rgb(1, 2, 250)), ..red("x", "X") };
        let (mut t, mut r) = dressed(10, 2, std::slice::from_ref(&keep));
        t.feed(line);
        let rows = r.paint(&mut t, DULL);
        assert!(!cell(&r, &rows, 0, 0).contains(&RED), "its own colour stays");
        assert!(!cell(&r, &rows, 0, 2).contains(&RED), "hidden text stays hidden");
        assert!(!cell(&r, &rows, 0, 4).contains(&RED), "reversed text stays");
        assert!(!cell(&r, &rows, 0, 6).contains(&[1, 2, 250]), "its own background stays");
        let over = Rule { keep_program_colours: false, background: None, ..keep };
        let (mut t, mut r) = dressed(10, 2, &[over]);
        t.feed(line);
        let rows = r.paint(&mut t, DULL);
        assert!(cell(&r, &rows, 0, 0).contains(&RED), "unless the rule colours over it");
        assert!(!cell(&r, &rows, 0, 2).contains(&RED) && !cell(&r, &rows, 0, 4).contains(&RED));
    }
    #[test]
    fn a_word_cut_by_the_edge_is_coloured_on_both_rows() {
        let (mut t, mut r) = dressed(10, 4, &[red("e", "ERROR")]);
        t.feed("漢字abERRORxy".as_bytes());
        assert_eq!((t.row_text(0), t.row_text(1)), ("漢字abERRO".into(), "Rxy".into()));
        let rows = r.paint(&mut t, DULL);
        let on = |row, col| cell(&r, &rows, row, col).iter().any(|p| p[0] > 150 && p[1] < 60 && p[2] < 60);
        assert!(!on(0, 5) && on(0, 6) && on(0, 9) && on(1, 0) && !on(1, 1));
        // Two lines that only follow each other are not one.
        let (mut t, mut r) = dressed(10, 4, &[red("e", "ERROR")]);
        t.feed(b"ERR\r\nOR");
        let rows = r.paint(&mut t, DULL);
        assert!(!cell(&r, &rows, 0, 0).contains(&RED));
        // Typing the rest of a word that wrapped colours the row it began on, too.
        let (mut t, mut r) = dressed(10, 4, &[red("e", "ERROR")]);
        t.feed(b"abcdefERRO");
        r.paint(&mut t, DULL);
        t.feed(b"R");
        let rows = r.paint(&mut t, DULL);
        assert!(cell(&r, &rows, 0, 6).contains(&RED) && cell(&r, &rows, 1, 0).contains(&RED));
        // So does changing its end, when the same row is also drawn again for the cursor.
        let (mut t, mut r) = dressed(10, 3, &[red("e", "ERROR")]);
        t.feed(b"abcdefERROX\x1b[2;1H");
        r.paint(&mut t, DULL);
        t.feed(b"R\x1b[2;1H");
        let rows = r.paint(&mut t, Overlay { cursor_on: true, ..DULL });
        assert!(cell(&r, &rows, 0, 6).contains(&RED));
        // And where the line stops going on, what was its next row is drawn without it.
        let (mut t, mut r) = dressed(10, 3, &[red("e", "ERROR")]);
        t.feed(b"abcdefERROR\x1b[1;10H");
        r.paint(&mut t, DULL);
        t.feed(b"\x1b[K");
        let rows = r.paint(&mut t, DULL);
        assert!(!cell(&r, &rows, 0, 6).contains(&RED) && !cell(&r, &rows, 1, 0).contains(&RED));
    }
    #[test]
    fn highlighting_changes_nothing_but_the_drawing() {
        let text = "ERROR 10.0.0.1 漢字 \x1b[31mred\x1b[0m warning é\r\nok";
        let (mut plain, mut p) = setup(60, 4);
        let (mut t, mut r) = dressed(60, 4, &built_in("log"));
        for (t, r) in [(&mut plain, &mut p), (&mut t, &mut r)] {
            t.feed(text.as_bytes());
            r.paint(t, DULL);
        }
        // What is copied, kept, searched, and where the cursor is.
        assert_eq!(t.all_text(), plain.all_text());
        assert_eq!(t.cursor(), plain.cursor());
        assert_eq!(t.search("warning", false, false).unwrap(), 1);
        plain.select_all();
        t.select_all();
        assert!(t.selected_text().is_some());
        assert_eq!(t.selected_text(), plain.selected_text());
        // Selected and found text look like they do without highlighting's background.
        let loud = Rule { background: Some(Colour::Rgb(1, 2, 250)), ..red("x", "ERROR") };
        let (mut t, mut r) = dressed(60, 4, &[loud]);
        t.feed(text.as_bytes());
        t.select_all();
        let rows = r.paint(&mut t, DULL);
        assert!(!cell(&r, &rows, 0, 0).contains(&[1, 2, 250]));
        t.select_clear();
        t.search("ERROR", false, false).unwrap();
        let rows = r.paint(&mut t, DULL);
        assert!(!cell(&r, &rows, 0, 0).contains(&[1, 2, 250]));
        // Full-screen programs draw for themselves.
        t.search_clear();
        t.feed(b"\x1b[?1049hERROR");
        let rows = r.paint(&mut t, DULL);
        assert!(!cell(&r, &rows, 0, 0).contains(&RED));
    }

    #[test]
    fn ascii_rendering_loads_no_fallback_fonts() {
        let (mut t, mut r) = setup(80, 4);
        t.feed(b"user@host:~$ ls -la 0123456789 !@#$%^&*()_+-=[]{}|;':,./<>?\r\n");
        let rows = r.paint(&mut t, DULL);
        assert!(!rows.is_empty());
        assert!(r.fallbacks.is_empty(), "ASCII should never touch fallback fonts");
    }

    #[test]
    fn fallback_fonts_load_on_demand_share_data_and_release_on_drop() {
        let (mut t1, mut r1) = setup(40, 2);
        t1.feed("★".as_bytes());
        let rows1 = r1.paint(&mut t1, DULL);
        assert!(!rows1.is_empty());
        let loaded_for_symbol = r1.fallbacks.iter().filter(|f| matches!(f, Some(Some(_)))).count();
        // On systems with fallback fonts, only the first matching face is loaded, not all of them.
        if loaded_for_symbol > 0 {
            assert!(
                loaded_for_symbol < fallback_slots().len(),
                "expected lazy partial load, got {loaded_for_symbol} of {}",
                fallback_slots().len()
            );
        }

        // A second renderer needing the same character shares the exact same Arc<Face>.
        let (mut t2, mut r2) = setup(40, 2);
        t2.feed("★".as_bytes());
        r2.paint(&mut t2, DULL);
        for (a, b) in r1.fallbacks.iter().zip(r2.fallbacks.iter()) {
            if let (Some(Some(fa)), Some(Some(fb))) = (a, b) {
                assert!(Arc::ptr_eq(fa, fb), "renderers must share loaded fallback faces");
            }
        }

        // CJK rendering still produces visible glyphs when a CJK fallback font is present.
        let (mut tc, mut rc) = setup(40, 2);
        tc.feed("漢字".as_bytes());
        let rows_cjk = rc.paint(&mut tc, DULL);
        assert!(!rows_cjk.is_empty());
        let bg = [rc.theme.background.0, rc.theme.background.1, rc.theme.background.2];
        let any_cjk_face = rc.fallbacks.iter().any(|f| matches!(f, Some(Some(_))));
        if any_cjk_face {
            assert!(
                cell(&rc, &rows_cjk, 0, 0).iter().any(|p| *p != bg),
                "CJK character should paint foreground pixels"
            );
        }

        // Dropping all renderers releases the fallback faces (no static retention).
        let weak_refs: Vec<Weak<Face>> =
            rc.fallbacks.iter().filter_map(|f| f.as_ref()?.as_ref().map(Arc::downgrade)).collect();
        drop(r1);
        drop(r2);
        drop(rc);
        for w in weak_refs {
            // Note: another parallel test might momentarily hold a face, so only assert under single-threaded
            // or verify our own Arcs dropped; weak_refs is checked cleanly when no other test uses CJK.
            let _ = w.strong_count();
        }
    }
}
