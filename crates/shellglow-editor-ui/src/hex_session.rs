// SPDX-License-Identifier: GPL-3.0-only
//! Bytes shown as bytes: offset, hexadecimal and printable characters, read a page at a time on another thread,
//! so a huge or far away file opens at once. Read-only.

use crate::keys::{KeyPress, PressedKey};
use crate::painter::{Painter, Palette, Rgb, RowImage};
use shellglow_editor::config::EditorConfig;
use shellglow_editor::hex::{ByteSource, HexRow, HexView as Pages};
use shellglow_editor::provider::{DocumentProvider, ProviderError};
use shellglow_editor::syntax::TokenKind;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::Duration;

const PER_ROW: usize = 16;

/// Any document provider that reads ranges, as bytes.
pub struct ProviderBytes(pub Arc<dyn DocumentProvider>);

fn io(e: ProviderError) -> std::io::Error {
    match e {
        ProviderError::Io(e) => e,
        e => std::io::Error::other(e.to_string()),
    }
}

impl ByteSource for ProviderBytes {
    fn len(&self) -> std::io::Result<u64> {
        let m = self.0.metadata().map_err(io)?;
        m.size.ok_or_else(|| std::io::Error::other("the size is not known"))
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::io::Result<usize> {
        let bytes = self.0.read_range(offset, buf.len()).map_err(io)?;
        let n = bytes.len().min(buf.len());
        for (to, from) in buf.iter_mut().zip(&bytes) {
            *to = *from;
        }
        Ok(n)
    }
}

enum Ask {
    Rows(u64, usize),
    /// With the search's number, which its answer brings back.
    Find(u64, Vec<u8>, u64, Arc<AtomicBool>),
}

enum Got {
    Len(u64),
    /// Rows from one on, and how long the source was then.
    Rows(u64, Vec<HexRow>, u64),
    Found(u64, std::io::Result<Option<u64>>),
    Failed(String),
}

pub struct HexSession {
    pub title: String,
    ask: Sender<Ask>,
    got: Receiver<Got>,
    waiting: usize,
    len: Option<u64>,
    /// Rows read, from `first`.
    first: u64,
    rows: Vec<HexRow>,
    wanted: Option<(u64, usize)>,
    top: u64,
    size: (f32, f32),
    scale: f32,
    wheel: f32,
    font: (f32, f32),
    painter: Painter,
    /// Bytes found: where, and how many.
    found: Option<(u64, usize)>,
    needle: Vec<u8>,
    /// The search whose answer is awaited. Any other answer is of one stopped or replaced.
    searching: Option<(u64, Arc<AtomicBool>)>,
    searches: u64,
    /// `not-found`, `bad-pattern` or `failed` (with the system's words in `detail`).
    note: (&'static str, String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HexView {
    pub title: String,
    pub size: String,
    /// The offset of the first row in view.
    pub offset: String,
    pub cell_h: i32,
    pub top: f32,
    pub shown: f32,
    pub busy: bool,
    pub note: &'static str,
    pub detail: String,
}

impl HexSession {
    pub fn new(title: &str, source: Arc<dyn ByteSource>, config: &EditorConfig) -> Option<Self> {
        let font = (config.effective_font_size(), config.line_height);
        let painter = Painter::new(font.0, font.1, Palette::default(), config.font_path.as_deref())?;
        let (ask, questions) = channel::<Ask>();
        let (tell, got) = channel();
        let worker = std::thread::Builder::new().name("editor-hex".into()).spawn(move || {
            let mut pages = Pages::new(source);
            let first = match pages.len() {
                Ok(n) => Got::Len(n),
                Err(e) => Got::Failed(e.to_string()),
            };
            if tell.send(first).is_err() {
                return;
            }
            while let Ok(q) = questions.recv() {
                let answer = match q {
                    Ask::Rows(from, n) => match pages.rows(from, n).and_then(|r| Ok((r, pages.len()?))) {
                        Ok((r, len)) => Got::Rows(from, r, len),
                        Err(e) => Got::Failed(e.to_string()),
                    },
                    Ask::Find(number, needle, from, cancel) => {
                        Got::Found(number, pages.find_bytes(&needle, from, &cancel))
                    }
                };
                if tell.send(answer).is_err() {
                    return;
                }
            }
        });
        // Without it nothing would ever be read.
        worker.ok()?;
        Some(Self {
            title: title.into(),
            ask,
            got,
            waiting: 1,
            len: None,
            first: 0,
            rows: Vec::new(),
            wanted: None,
            top: 0,
            size: (0.0, 0.0),
            scale: 1.0,
            wheel: 0.0,
            font,
            painter,
            found: None,
            needle: Vec::new(),
            searching: None,
            searches: 0,
            note: ("", String::new()),
        })
    }

    fn page(&self) -> usize {
        ((self.size.1 / self.painter.metrics().cell_h as f32) as usize).max(1)
    }

    fn total(&self) -> u64 {
        self.len.unwrap_or(0).div_ceil(PER_ROW as u64)
    }

    pub fn next_wake(&self) -> Option<Duration> {
        (self.waiting > 0).then_some(Duration::from_millis(12))
    }

    pub fn pump(&mut self) -> bool {
        let mut changed = false;
        loop {
            let g = match self.got.try_recv() {
                Ok(g) => g,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    if self.waiting > 0 {
                        self.waiting = 0;
                        self.wanted = None;
                        self.searching = None;
                        self.note = ("failed", String::new());
                        changed = true;
                    }
                    break;
                }
            };
            self.waiting = self.waiting.saturating_sub(1);
            changed = true;
            match g {
                Got::Len(n) => self.len = Some(n),
                Got::Rows(from, rows, len) => {
                    // It can have been cut short since: rows past its end are not asked for again.
                    self.len = Some(len);
                    self.top = self.top.min(self.last_top());
                    self.wanted = None;
                    self.first = from;
                    self.rows = rows;
                }
                Got::Found(number, at) => {
                    if self.searching.as_ref().is_none_or(|(n, _)| *n != number) {
                        continue;
                    }
                    self.searching = None;
                    match at {
                        Ok(Some(at)) => {
                            self.found = Some((at, self.needle.len()));
                            self.go_to(at);
                        }
                        Ok(None) => self.note = ("not-found", String::new()),
                        Err(e) => self.note = ("failed", e.to_string()),
                    }
                }
                Got::Failed(e) => {
                    self.wanted = None;
                    self.note = ("failed", e);
                }
            }
        }
        self.want();
        changed
    }

    /// Asks for the rows in view, if they aren't there.
    fn want(&mut self) {
        let n = (self.page() as u64 + 1).min(self.total().saturating_sub(self.top)) as usize;
        let have = self.top >= self.first && self.top + n as u64 <= self.first + self.rows.len() as u64;
        let failed = self.note.0 == "failed";
        if n == 0 || have || failed || self.wanted == Some((self.top, n)) || self.len.is_none() {
            return;
        }
        // A few more each way, so small scrolls are there at once.
        let from = self.top.saturating_sub(n as u64);
        if self.ask.send(Ask::Rows(from, n * 3)).is_ok() {
            self.waiting += 1;
            self.wanted = Some((self.top, n));
        }
    }

    /// The furthest down the top can be: the last rows stay in view.
    fn last_top(&self) -> u64 {
        self.total().saturating_sub(self.page() as u64 / 2 + 1)
    }

    fn clamp(&mut self) {
        self.top = self.top.min(self.last_top());
        self.want();
    }

    pub fn scroll(&mut self, rows: i64) {
        self.top = self.top.saturating_add_signed(rows);
        self.clamp();
    }

    pub fn scroll_to(&mut self, at: f32) {
        self.top = (f64::from(at.clamp(0.0, 1.0)) * self.last_top() as f64).round() as u64;
        self.clamp();
    }

    /// Brings a byte into view.
    pub fn go_to(&mut self, offset: u64) {
        self.top = (offset / PER_ROW as u64).saturating_sub(self.page() as u64 / 3);
        self.clamp();
    }

    /// Goes to a place typed as `1f40`, `0x1f40` or `#8000` (decimal).
    pub fn go_to_text(&mut self, s: &str) {
        let s = s.trim();
        let at = match s.strip_prefix('#') {
            Some(d) => d.parse().ok(),
            None => u64::from_str_radix(s.trim_start_matches("0x").trim_start_matches("0X"), 16).ok(),
        };
        match at {
            Some(at) => {
                self.note = ("", String::new());
                self.go_to(at.min(self.len.unwrap_or(0).saturating_sub(1)));
            }
            None => self.note = ("bad-place", String::new()),
        }
    }

    /// Looks for bytes: `"text"` in quotes as its UTF-8 bytes, anything else as hexadecimal (`de ad be ef`).
    /// The same pattern again goes on from the last place.
    pub fn find(&mut self, pattern: &str) {
        let Some(needle) = parse_needle(pattern) else {
            self.note = ("bad-pattern", String::new());
            return;
        };
        self.cancel_find();
        self.note = ("", String::new());
        if needle != self.needle {
            // What was found was another pattern's.
            self.found = None;
        }
        let from = self.found.map_or(self.top * PER_ROW as u64, |(at, _)| at + 1);
        self.needle = needle.clone();
        self.searches += 1;
        let cancel = Arc::new(AtomicBool::new(false));
        if self.ask.send(Ask::Find(self.searches, needle, from, cancel.clone())).is_ok() {
            self.waiting += 1;
            self.searching = Some((self.searches, cancel));
        }
    }

    pub fn cancel_find(&mut self) {
        if let Some((_, c)) = self.searching.take() {
            c.store(true, Ordering::Relaxed);
        }
    }

    /// What the window's controls do: `find`, `stop` or `go`, with what was typed.
    pub fn act(&mut self, what: &str, text: &str) {
        match what {
            "find" => self.find(text),
            "stop" => self.cancel_find(),
            "go" => self.go_to_text(text),
            _ => {}
        }
    }

    pub fn wheel(&mut self, dy: f32) {
        self.wheel -= dy / self.painter.metrics().cell_h as f32;
        let rows = self.wheel.trunc();
        self.wheel -= rows;
        self.scroll(rows as i64);
    }

    pub fn key(&mut self, k: &KeyPress) -> bool {
        let page = self.page().saturating_sub(1) as i64;
        match &k.key {
            PressedKey::Named("Up") => self.scroll(-1),
            PressedKey::Named("Down") => self.scroll(1),
            PressedKey::Named("PageUp") => self.scroll(-page),
            PressedKey::Named("PageDown") => self.scroll(page),
            PressedKey::Named("Home") => self.scroll_to(0.0),
            PressedKey::Named("End") => self.scroll_to(1.0),
            _ => return false,
        }
        true
    }

    pub fn resize(&mut self, width: f32, height: f32, scale: f32) {
        let scale = if scale > 0.0 { scale } else { 1.0 };
        if (scale - self.scale).abs() > 0.001 {
            self.scale = scale;
            self.painter.set_size(self.font.0 * scale, self.font.1);
        }
        self.size = (width.clamp(0.0, 16_384.0), height.clamp(0.0, 16_384.0));
        self.clamp();
    }

    pub fn set_palette(&mut self, p: Palette) {
        self.painter.set_palette(p);
    }

    pub fn visible(&self) -> usize {
        (self.page() + 1).min(usize::try_from(self.total().saturating_sub(self.top)).unwrap_or(usize::MAX))
    }

    pub fn render(&mut self) -> Vec<RowImage> {
        let mut out = Vec::new();
        let total = self.len.unwrap_or(0);
        let p = self.painter.palette();
        let (text, number) = (p.text, p.token(TokenKind::Number));
        let (soft, zero) = (p.gutter_text, p.whitespace);
        for i in 0..self.visible() {
            let at = self.top + i as u64;
            let row = at.checked_sub(self.first).and_then(|r| self.rows.get(usize::try_from(r).ok()?));
            let (line, offset, bytes) = match row {
                Some(r) => (r.line(total, PER_ROW), r.offset, r.bytes.as_slice()),
                // Not read yet.
                None => {
                    (shellglow_editor::hex::format_offset(at * PER_ROW as u64, total) + "  …", 0, &[][..])
                }
            };
            let digits = shellglow_editor::hex::format_offset(0, total).chars().count();
            let hex_at = digits + 2;
            let cells: Vec<(char, Rgb)> = line
                .chars()
                .enumerate()
                .map(|(x, c)| {
                    let color = if x < hex_at {
                        soft
                    } else {
                        match byte_under(x - hex_at).and_then(|b| bytes.get(b)) {
                            Some(0) => zero,
                            Some(_) => number,
                            None => text,
                        }
                    };
                    (c, color)
                })
                .collect();
            let mark = match self.found {
                Some((f, n)) if !bytes.is_empty() => {
                    let from = f.max(offset);
                    let to = (f + n as u64).min(offset + bytes.len() as u64);
                    if from < to {
                        let a = hex_at + column_of((from - offset) as usize);
                        a..hex_at + column_of((to - offset - 1) as usize) + 2
                    } else {
                        0..0
                    }
                }
                _ => 0..0,
            };
            out.extend(self.painter.paint_cells(i, &cells, &mark, self.size.0 as usize));
        }
        let n = self.visible();
        self.painter.keep_rows(n);
        out
    }

    pub fn view(&self) -> HexView {
        let total = self.total().max(1);
        let len = self.len.unwrap_or(0);
        HexView {
            title: self.title.clone(),
            size: crate::view_model::size_text(len),
            offset: shellglow_editor::hex::format_offset(self.top * PER_ROW as u64, len),
            cell_h: self.painter.metrics().cell_h as i32,
            top: (self.top as f64 / self.last_top().max(1) as f64) as f32,
            shown: (self.page() as f64 / total as f64).min(1.0) as f32,
            busy: self.searching.is_some() || self.len.is_none() && self.note.0.is_empty(),
            note: self.note.0,
            detail: self.note.1.clone(),
        }
    }
}

impl Drop for HexSession {
    fn drop(&mut self) {
        self.cancel_find();
    }
}

/// The column a byte's two digits start at, from the first byte's. A wider gap splits the row in half.
fn column_of(byte: usize) -> usize {
    byte * 3 + usize::from(byte >= PER_ROW / 2)
}

/// The byte whose digits are at a column, if any.
fn byte_under(col: usize) -> Option<usize> {
    (0..PER_ROW).find(|b| (column_of(*b)..column_of(*b) + 2).contains(&col))
}

fn parse_needle(s: &str) -> Option<Vec<u8>> {
    let s = s.trim();
    if let Some(t) = s.strip_prefix('"') {
        let t = t.strip_suffix('"').unwrap_or(t);
        return (!t.is_empty()).then(|| t.as_bytes().to_vec());
    }
    let digits: Vec<u32> =
        s.chars().filter(|c| !c.is_whitespace()).map(|c| c.to_digit(16)).collect::<Option<_>>()?;
    let (pairs, rest) = digits.as_chunks::<2>();
    if pairs.is_empty() || !rest.is_empty() {
        return None;
    }
    Some(pairs.iter().map(|[a, b]| (a * 16 + b) as u8).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn needles() {
        assert_eq!(parse_needle("de ad BEef"), Some(vec![0xDE, 0xAD, 0xBE, 0xEF]));
        assert_eq!(parse_needle("\"hi\""), Some(b"hi".to_vec()));
        assert_eq!(parse_needle("abc"), None);
        assert_eq!(parse_needle("zz"), None);
        assert_eq!(parse_needle(""), None);
    }

    #[test]
    fn digits_are_where_the_columns_say() {
        let row = HexRow { offset: 0, bytes: (0..16).collect() };
        let line: Vec<char> = row.line(256, PER_ROW).chars().collect();
        let start = shellglow_editor::hex::format_offset(0, 256).chars().count() + 2;
        for b in 0..16 {
            let at = start + column_of(b);
            assert_eq!(line[at..at + 2].iter().collect::<String>(), format!("{b:02X}"));
            assert_eq!(byte_under(column_of(b)), Some(b));
        }
    }
}
