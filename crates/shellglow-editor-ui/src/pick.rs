// SPDX-License-Identifier: GPL-3.0-only
//! The small card for choosing one thing: a language, an encoding, line endings, indentation, or a line to go to.

use crate::session::{Banner, EditorSession};
use shellglow_editor::actions::ids;
use shellglow_editor::encoding::{Encoding, LineEnding};

/// The id of the indentation card, opened from the status bar.
pub const INDENTATION: &str = "editor.indentation";

/// One choice. `label` is shown as it is (a language's name); `note` is a code the window has words for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickItem {
    pub id: String,
    pub label: String,
    pub note: &'static str,
    /// A number the note speaks of (a tab's width).
    pub number: i32,
    pub current: bool,
}

pub(crate) struct Pick {
    pub kind: String,
    pub query: String,
    items: Vec<PickItem>,
    pub selected: usize,
}

impl Pick {
    /// The choices that hold what was typed.
    pub fn shown(&self) -> Vec<&PickItem> {
        let q = self.query.trim().to_lowercase();
        self.items
            .iter()
            .filter(|i| q.is_empty() || i.label.to_lowercase().contains(&q) || i.id.contains(&q))
            .collect()
    }
}

impl EditorSession {
    /// Opens the card for an action: language, encoding, line ending, go to line or [`INDENTATION`].
    pub fn open_pick(&mut self, kind: &str) {
        let item = |id: String, label: &str, note, number, current| PickItem {
            id,
            label: label.into(),
            note,
            number,
            current,
        };
        let doc = self.document();
        let items = match kind {
            ids::LANGUAGE => {
                let mut v: Vec<PickItem> = self
                    .languages
                    .all()
                    .map(|l| item(l.id.into(), l.name, "", 0, l.id == self.language))
                    .collect();
                v.sort_by_key(|i| (i.id != "plain", i.label.to_lowercase()));
                v
            }
            ids::ENCODING => {
                let now = doc.format();
                let mut v = Vec::new();
                if doc.provider().is_some() || doc.read_only().is_some() {
                    for e in Encoding::ALL {
                        v.push(item(format!("read:{}", e.id()), e.label(), "read-as", 0, false));
                    }
                }
                if !self.editor.is_read_only() {
                    for e in Encoding::ALL {
                        let on = now.encoding == e;
                        let utf8 = e == Encoding::Utf8;
                        // UTF-16 files carry their mark; for UTF-8 it is a choice.
                        let id = format!("save:{}", e.id());
                        v.push(item(id.clone(), e.label(), "save-as-encoding", 0, on && !(utf8 && now.bom)));
                        if utf8 {
                            v.push(item(id + "+bom", e.label(), "save-with-bom", 0, on && now.bom));
                        }
                    }
                }
                v
            }
            ids::LINE_ENDING => [LineEnding::Lf, LineEnding::CrLf, LineEnding::Cr]
                .into_iter()
                .map(|e| {
                    let (id, note) = match e {
                        LineEnding::Lf => ("lf", "lf"),
                        LineEnding::CrLf => ("crlf", "crlf"),
                        LineEnding::Cr => ("cr", "cr"),
                    };
                    let on = doc.line_ending() == e && !self.mixed_endings;
                    item(id.into(), e.label(), note, 0, on)
                })
                .collect(),
            INDENTATION => {
                let c = &self.editor.config;
                let mut v = Vec::new();
                for (spaces, note) in [(true, "indent-spaces"), (false, "indent-tabs")] {
                    for n in [2usize, 4, 8] {
                        let on = c.insert_spaces == spaces && c.tab_width == n;
                        let id = format!("{}:{n}", if spaces { "spaces" } else { "tabs" });
                        v.push(item(id, "", note, n as i32, on));
                    }
                }
                if !self.editor.is_read_only() {
                    v.push(item("to-spaces".into(), "", "convert-spaces", 0, false));
                    v.push(item("to-tabs".into(), "", "convert-tabs", 0, false));
                }
                v
            }
            _ => Vec::new(),
        };
        let selected = items.iter().position(|i| i.current).unwrap_or(0);
        self.pick = Some(Pick { kind: kind.into(), query: String::new(), items, selected });
    }

    pub fn close_pick(&mut self) {
        self.pick = None;
    }

    pub fn set_pick_text(&mut self, text: &str) {
        if let Some(p) = &mut self.pick {
            p.query = text.into();
            p.selected = 0;
        }
    }

    pub fn move_pick(&mut self, by: isize) {
        if let Some(p) = &mut self.pick {
            let last = p.shown().len().saturating_sub(1);
            p.selected = p.selected.saturating_add_signed(by).min(last);
        }
    }

    /// Takes choice `i` of those shown, or the selected one.
    pub fn accept_pick(&mut self, i: Option<usize>) {
        let Some(p) = self.pick.take() else { return };
        if p.kind == ids::GO_TO_LINE {
            if let Some((line, col)) = parse_place(&p.query, self.editor.text().len_lines()) {
                self.editor.go_to(line, col);
                self.after();
            }
            return;
        }
        let Some(id) = p.shown().get(i.unwrap_or(p.selected)).map(|i| i.id.clone()) else { return };
        match p.kind.as_str() {
            ids::LANGUAGE => self.set_language(&id),
            ids::ENCODING => self.choose_encoding(&id),
            ids::LINE_ENDING => {
                let to = match id.as_str() {
                    "lf" => LineEnding::Lf,
                    "crlf" => LineEnding::CrLf,
                    _ => LineEnding::Cr,
                };
                // Every break is rewritten, but the lines stay: so does the part that is searched.
                let t = self.editor.text();
                let part = self.find.within.clone().map(|w| (t.to_line_col(w.start), t.to_line_col(w.end)));
                self.mixed_endings &= !self.editor.set_line_ending(to);
                self.after();
                if let Some((a, b)) = part {
                    let t = self.editor.text();
                    self.find.within = Some(t.from_line_col(a)..t.from_line_col(b));
                    self.refresh_find();
                }
            }
            _ => self.choose_indentation(&id),
        }
    }

    fn choose_encoding(&mut self, id: &str) {
        let Some((how, name)) = id.split_once(':') else { return };
        let (name, bom) = name.strip_suffix("+bom").map_or((name, false), |n| (n, true));
        let Some(encoding) = Encoding::from_id(name) else { return };
        if how == "read" {
            // Asks first when that would drop what was typed.
            self.ask_reopen(Some(encoding));
            return;
        }
        let bom = bom || matches!(encoding, Encoding::Utf16Le | Encoding::Utf16Be);
        if let Err(e) = self.editor.document_mut().set_encoding(encoding, bom) {
            let actions = vec!["encoding"];
            self.say(Banner { code: "cannot-encode", detail: e.to_string(), actions, level: 2 });
        }
        self.editor.refresh_dirty();
        self.after();
    }

    fn choose_indentation(&mut self, id: &str) {
        match id {
            "to-spaces" | "to-tabs" => {
                self.editor.convert_indentation(id == "to-spaces");
                self.editor.config.insert_spaces = id == "to-spaces";
            }
            _ => {
                let Some((how, n)) = id.split_once(':') else { return };
                self.editor.config.insert_spaces = how == "spaces";
                self.editor.config.tab_width = n.parse().unwrap_or(4);
            }
        }
        self.after();
    }
}

/// `120`, `120:8` or `120,8`; a minus counts from the end. Lines and columns count from 1.
fn parse_place(s: &str, lines: usize) -> Option<(usize, usize)> {
    let s = s.trim();
    let (line, col) = s.split_once([':', ',']).unwrap_or((s, "1"));
    let col = col.trim().parse().unwrap_or(1usize).max(1);
    let line = line.trim();
    let line = match line.strip_prefix('-') {
        Some(back) => (lines + 1).saturating_sub(back.parse::<usize>().ok()?),
        None => line.parse().ok()?,
    };
    Some((line.clamp(1, lines.max(1)), col))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places() {
        assert_eq!(parse_place("12", 100), Some((12, 1)));
        assert_eq!(parse_place(" 12:5", 100), Some((12, 5)));
        assert_eq!(parse_place("12,5", 100), Some((12, 5)));
        assert_eq!(parse_place("-1", 100), Some((100, 1)));
        assert_eq!(parse_place("9999", 100), Some((100, 1)));
        assert_eq!(parse_place("0", 100), Some((1, 1)));
        assert_eq!(parse_place("x", 100), None);
    }
}
