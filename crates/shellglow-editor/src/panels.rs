// SPDX-License-Identifier: GPL-3.0-only
//! What optional panels under the editor show: output a tool wrote, problems found in the document, results of a
//! search. The editor works without any of them; an embedding application fills them and reacts to what is
//! chosen. Nothing here runs anything.

use crate::language::{Diagnostic, Severity};
use std::ops::Range;

/// What a line of output is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum OutputKind {
    #[default]
    Normal,
    Error,
    /// A note from the application (started, finished, exit status).
    Status,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputLine {
    pub kind: OutputKind,
    pub text: String,
}

/// Lines a running tool wrote. Keeps at most `max_lines`, dropping the oldest, so a chatty script can't fill
/// memory; a line longer than `MAX_LINE` is cut.
#[derive(Clone, Debug)]
pub struct OutputPanel {
    lines: std::collections::VecDeque<OutputLine>,
    max_lines: usize,
    /// Lines dropped from the start since the last clear.
    dropped: usize,
    /// Text of an unfinished last line (output arrives in pieces).
    open: bool,
}

const MAX_LINE: usize = 16 * 1024;

impl Default for OutputPanel {
    fn default() -> Self {
        Self::new(20_000)
    }
}

impl OutputPanel {
    pub fn new(max_lines: usize) -> Self {
        Self { lines: Default::default(), max_lines: max_lines.max(1), dropped: 0, open: false }
    }

    /// Adds output as it arrives: pieces are joined into lines.
    pub fn write(&mut self, kind: OutputKind, text: &str) {
        for piece in text.split_inclusive('\n') {
            let ended = piece.ends_with('\n');
            let body = piece.trim_end_matches(['\n', '\r']);
            let continues = self.open && self.lines.back().is_some_and(|l| l.kind == kind);
            match self.lines.back_mut() {
                Some(l) if continues => {
                    if l.text.len() < MAX_LINE {
                        l.text.push_str(body);
                    }
                }
                _ => {
                    let mut text = body.to_string();
                    if text.len() > MAX_LINE {
                        let cut = (0..=MAX_LINE).rev().find(|&i| text.is_char_boundary(i)).unwrap_or(0);
                        text.truncate(cut);
                    }
                    self.lines.push_back(OutputLine { kind, text });
                }
            }
            self.open = !ended;
        }
        while self.lines.len() > self.max_lines {
            self.lines.pop_front();
            self.dropped += 1;
        }
    }

    pub fn line(&mut self, kind: OutputKind, text: &str) {
        self.open = false;
        self.write(kind, text);
        self.open = false;
    }

    pub fn clear(&mut self) {
        self.lines.clear();
        self.dropped = 0;
        self.open = false;
    }

    pub fn len(&self) -> usize {
        self.lines.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    pub fn dropped(&self) -> usize {
        self.dropped
    }

    /// Lines, all or only those containing `filter` (ignoring case).
    pub fn lines<'a>(&'a self, filter: &'a str) -> impl Iterator<Item = &'a OutputLine> + 'a {
        let needle = filter.to_lowercase();
        self.lines.iter().filter(move |l| needle.is_empty() || l.text.to_lowercase().contains(&needle))
    }

    /// Everything shown, as text to copy.
    pub fn copy(&self, filter: &str) -> String {
        self.lines(filter).map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n")
    }
}

/// Which severities the problems panel shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SeverityFilter {
    pub errors: bool,
    pub warnings: bool,
    pub information: bool,
    pub hints: bool,
}

impl Default for SeverityFilter {
    fn default() -> Self {
        Self { errors: true, warnings: true, information: true, hints: false }
    }
}

impl SeverityFilter {
    pub fn shows(&self, s: Severity) -> bool {
        match s {
            Severity::Error => self.errors,
            Severity::Warning => self.warnings,
            Severity::Information => self.information,
            Severity::Hint => self.hints,
        }
    }
}

/// The document's problems, sorted by position.
#[derive(Clone, Debug, Default)]
pub struct ProblemsPanel {
    all: Vec<Diagnostic>,
    pub filter: SeverityFilter,
}

impl ProblemsPanel {
    pub fn set(&mut self, mut diagnostics: Vec<Diagnostic>) {
        diagnostics.sort_by_key(|d| (d.range.start, d.range.end));
        self.all = diagnostics;
    }

    pub fn all(&self) -> &[Diagnostic] {
        &self.all
    }

    /// What the panel shows with the current filter.
    pub fn shown(&self) -> impl Iterator<Item = &Diagnostic> + '_ {
        self.all.iter().filter(|d| self.filter.shows(d.severity))
    }

    /// Errors, warnings and the rest.
    pub fn counts(&self) -> (usize, usize, usize) {
        let n = |s: Severity| self.all.iter().filter(|d| d.severity == s).count();
        (n(Severity::Error), n(Severity::Warning), n(Severity::Information) + n(Severity::Hint))
    }

    /// The next (or previous) shown problem from a position, going round at the ends.
    pub fn next_from(&self, pos: usize, forward: bool) -> Option<&Diagnostic> {
        let shown: Vec<&Diagnostic> = self.shown().collect();
        if forward {
            shown.iter().find(|d| d.range.start > pos).or_else(|| shown.first()).copied()
        } else {
            shown.iter().rev().find(|d| d.range.start < pos).or_else(|| shown.last()).copied()
        }
    }
}

/// One search match as the results panel lists it: where it is, and its line's text around it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResultLine {
    pub range: Range<usize>,
    pub line: usize,
    pub column: usize,
    pub preview: String,
    /// Where the match is in `preview`, in chars.
    pub highlight: Range<usize>,
}

/// The lines of matches, for a results list. At most `limit`, each preview at most 200 chars.
pub fn result_lines(text: &crate::text::Text, matches: &[Range<usize>], limit: usize) -> Vec<ResultLine> {
    const PREVIEW: usize = 200;
    matches
        .iter()
        .take(limit)
        .map(|m| {
            let lc = text.to_line_col(m.start);
            let from = lc.col.saturating_sub(40);
            let line_start = text.line_start(lc.line);
            let line = text.line(lc.line);
            let to = (from + PREVIEW).min(line.len_chars());
            let preview: String = line.slice(from.min(to)..to).to_string();
            let hl_start = lc.col - from;
            let hl_end = (m.end.min(text.line_end(lc.line)).saturating_sub(line_start))
                .saturating_sub(from)
                .min(to - from.min(to));
            ResultLine {
                range: m.clone(),
                line: lc.line + 1,
                column: lc.col + 1,
                preview,
                highlight: hl_start..hl_end.max(hl_start),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_joins_pieces_and_stays_bounded() {
        let mut o = OutputPanel::new(3);
        o.write(OutputKind::Normal, "hel");
        o.write(OutputKind::Normal, "lo\nwor");
        o.write(OutputKind::Normal, "ld\n");
        o.write(OutputKind::Error, "bad\n");
        o.line(OutputKind::Status, "finished");
        assert_eq!(o.len(), 3);
        assert_eq!(o.dropped(), 1);
        assert_eq!(o.copy(""), "world\nbad\nfinished");
        assert_eq!(o.copy("BAD"), "bad");
        o.clear();
        assert!(o.is_empty());
    }

    #[test]
    fn problems_filter_and_navigate() {
        let d = |s, start| Diagnostic {
            range: start..start + 1,
            severity: s,
            message: "m".into(),
            source: None,
            code: None,
        };
        let mut p = ProblemsPanel::default();
        p.set(vec![d(Severity::Warning, 10), d(Severity::Error, 2), d(Severity::Hint, 5)]);
        assert_eq!(p.counts(), (1, 1, 1));
        assert_eq!(p.shown().count(), 2);
        assert_eq!(p.next_from(2, true).map(|d| d.range.start), Some(10));
        assert_eq!(p.next_from(10, true).map(|d| d.range.start), Some(2));
        assert_eq!(p.next_from(2, false).map(|d| d.range.start), Some(10));
        p.filter.warnings = false;
        assert_eq!(p.shown().count(), 1);
    }

    #[test]
    fn result_previews() {
        let t = crate::text::Text::from("first\n  second match here\n");
        let r = result_lines(&t, std::slice::from_ref(&(15..20)), 10);
        assert_eq!(r.len(), 1);
        assert_eq!((r[0].line, r[0].column), (2, 10));
        let hl: String = r[0].preview.chars().skip(r[0].highlight.start).take(r[0].highlight.len()).collect();
        assert_eq!(hl, "match");
    }
}
