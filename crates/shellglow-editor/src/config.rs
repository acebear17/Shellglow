// SPDX-License-Identifier: GPL-3.0-only
//! How an editor behaves and looks. The embedding application builds one from its own settings (and policy);
//! the editor keeps no settings of its own.

/// Sizes past which the editor does less, so a large file still opens and scrolls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LargeFileLimits {
    /// From this size: no syntax highlighting, word wrap, folding or word completion ("reduced mode").
    pub reduced_bytes: u64,
    /// From this size: read-only.
    pub read_only_bytes: u64,
    /// Larger documents are not opened as text (the hex viewer shows them instead).
    pub max_text_bytes: u64,
    /// Characters of a line that are highlighted; the rest is plain.
    pub max_highlight_line_chars: usize,
    /// Lines highlighted per step when catching up in the background.
    pub highlight_step_lines: usize,
}

impl Default for LargeFileLimits {
    fn default() -> Self {
        Self {
            reduced_bytes: 16 * 1024 * 1024,
            read_only_bytes: 128 * 1024 * 1024,
            max_text_bytes: 512 * 1024 * 1024,
            max_highlight_line_chars: 10_000,
            highlight_step_lines: 20_000,
        }
    }
}

/// Whitespace the editor draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ShowWhitespace {
    #[default]
    None,
    /// Only spaces and tabs inside a selection.
    Selection,
    /// Only at the end of lines.
    Trailing,
    All,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EditorConfig {
    pub tab_width: usize,
    /// Tab inserts spaces.
    pub insert_spaces: bool,
    /// Guess `tab_width`/`insert_spaces` from the document when it opens.
    pub detect_indentation: bool,
    pub auto_indent: bool,
    pub auto_close_brackets: bool,
    pub word_wrap: bool,
    pub show_whitespace: ShowWhitespace,
    pub show_line_endings: bool,
    pub highlight_trailing_whitespace: bool,
    pub rulers: Vec<usize>,
    pub line_numbers: bool,
    pub highlight_current_line: bool,
    pub match_brackets: bool,
    pub folding: bool,
    /// Font size in logical pixels, before zoom.
    pub font_size: f32,
    /// Line height as a multiple of the font size.
    pub line_height: f32,
    /// 1.0 is 100%.
    pub zoom: f32,
    /// A font file to use instead of the bundled monospace font.
    pub font_path: Option<std::path::PathBuf>,
    /// Lines kept visible above and below the cursor when scrolling to it.
    pub scroll_margin: usize,
    pub large_files: LargeFileLimits,
    pub history: crate::history::HistoryLimits,
}

impl Default for EditorConfig {
    fn default() -> Self {
        Self {
            tab_width: 4,
            insert_spaces: true,
            detect_indentation: true,
            auto_indent: true,
            auto_close_brackets: true,
            word_wrap: false,
            show_whitespace: ShowWhitespace::None,
            show_line_endings: false,
            highlight_trailing_whitespace: true,
            rulers: Vec::new(),
            line_numbers: true,
            highlight_current_line: true,
            match_brackets: true,
            folding: true,
            font_size: 13.0,
            line_height: 1.45,
            zoom: 1.0,
            font_path: None,
            scroll_margin: 3,
            large_files: LargeFileLimits::default(),
            history: crate::history::HistoryLimits::default(),
        }
    }
}

impl EditorConfig {
    /// Zoom steps, as in the rest of the app's text sizes.
    pub const ZOOM_STEPS: [f32; 9] = [0.7, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0];

    pub fn zoom_in(&mut self) {
        self.zoom = Self::ZOOM_STEPS.iter().copied().find(|&z| z > self.zoom + 0.001).unwrap_or(2.0);
    }

    pub fn zoom_out(&mut self) {
        self.zoom = Self::ZOOM_STEPS.iter().rev().copied().find(|&z| z < self.zoom - 0.001).unwrap_or(0.7);
    }

    /// The font size after zoom, in logical pixels.
    pub fn effective_font_size(&self) -> f32 {
        (self.font_size * self.zoom).clamp(6.0, 72.0)
    }

    /// One level of indentation as text.
    pub fn indent_unit(&self) -> String {
        if self.insert_spaces { " ".repeat(self.tab_width.max(1)) } else { "\t".into() }
    }
}
