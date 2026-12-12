// SPDX-License-Identifier: GPL-3.0-only
//! Keys as the session takes them, and the window toolkit's way of saying them turned into that.

use shellglow_editor::actions::Chord;

/// A key press. `key` is a name as shortcuts write it (`Enter`, `F3`, `Up`…) or the text the key types.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyPress {
    pub key: PressedKey,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub meta: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PressedKey {
    Named(&'static str),
    Text(String),
}

impl KeyPress {
    /// A named key with no modifiers.
    pub fn named(key: &'static str) -> Self {
        Self { key: PressedKey::Named(key), ctrl: false, alt: false, shift: false, meta: false }
    }

    pub fn text(s: &str) -> Self {
        Self { key: PressedKey::Text(s.into()), ctrl: false, alt: false, shift: false, meta: false }
    }

    /// Keys written as a shortcut (`Ctrl+Shift+K`), for tests and scripts.
    pub fn parse(s: &str) -> Option<Self> {
        let c = Chord::parse(s)?;
        let key = match NAMED.iter().find(|n| **n == c.key) {
            Some(n) => PressedKey::Named(n),
            None if c.shift => PressedKey::Text(c.key.clone()),
            None => PressedKey::Text(c.key.to_lowercase()),
        };
        Some(Self { key, ctrl: c.ctrl, alt: c.alt, shift: c.shift, meta: c.meta })
    }

    /// The shortcuts this press can mean, best first: as typed, then by the key a shifted sign is on (Ctrl+Shift+[
    /// arrives as `{` on many layouts).
    pub fn chords(&self) -> Vec<Chord> {
        let chord = |key: &str, shift: bool| {
            let mut c = Chord::new(key);
            (c.ctrl, c.alt, c.shift, c.meta) = (self.ctrl, self.alt, shift, self.meta);
            c
        };
        match &self.key {
            PressedKey::Named(n) => vec![chord(n, self.shift)],
            PressedKey::Text(t) => {
                let mut out = vec![chord(t, self.shift)];
                let letter = t.chars().next().is_some_and(char::is_alphabetic);
                if self.shift && !letter {
                    if let Some((_, base)) = SHIFTED.iter().find(|(s, _)| *s == t) {
                        out.push(chord(base, true));
                    }
                    // `Ctrl++` is Ctrl, Shift and = on most keyboards; `Ctrl+/` needs Shift on many.
                    out.push(chord(t, false));
                }
                out
            }
        }
    }

    /// The text this press types, if it types any. Ctrl and Alt together are AltGr on Windows.
    pub fn typed(&self) -> Option<&str> {
        match &self.key {
            PressedKey::Text(t) if !self.meta && self.ctrl == self.alt => {
                (!t.is_empty() && !t.chars().any(char::is_control)).then_some(t)
            }
            PressedKey::Named("Space") if !self.meta && self.ctrl == self.alt => Some(" "),
            _ => None,
        }
    }
}

const SHIFTED: &[(&str, &str)] = &[
    ("{", "["),
    ("}", "]"),
    ("|", "\\"),
    ("?", "/"),
    ("_", "-"),
    ("+", "="),
    (":", ";"),
    ("\"", "'"),
    ("<", ","),
    (">", "."),
    ("~", "`"),
    // The digits, as a US keyboard has them.
    ("!", "1"),
    ("@", "2"),
    ("#", "3"),
    ("$", "4"),
    ("%", "5"),
    ("^", "6"),
    ("&", "7"),
    ("*", "8"),
    ("(", "9"),
    (")", "0"),
];

const NAMED: &[&str] = &[
    "Enter",
    "Tab",
    "Space",
    "Backspace",
    "Esc",
    "Insert",
    "Delete",
    "Home",
    "End",
    "PageUp",
    "PageDown",
    "Up",
    "Down",
    "Left",
    "Right",
    "F1",
    "F2",
    "F3",
    "F4",
    "F5",
    "F6",
    "F7",
    "F8",
    "F9",
    "F10",
    "F11",
    "F12",
];

/// What the window says was pressed, or `None` for a key that does nothing by itself (Shift, Caps Lock…).
pub fn from_window(text: &str, ctrl: bool, alt: bool, shift: bool, meta: bool) -> Option<KeyPress> {
    use slint::platform::Key as K;
    let table: [(K, &'static str); 28] = [
        (K::Return, "Enter"),
        (K::Tab, "Tab"),
        (K::Space, "Space"),
        (K::Backspace, "Backspace"),
        (K::Escape, "Esc"),
        (K::Insert, "Insert"),
        (K::Delete, "Delete"),
        (K::Home, "Home"),
        (K::End, "End"),
        (K::PageUp, "PageUp"),
        (K::PageDown, "PageDown"),
        (K::UpArrow, "Up"),
        (K::DownArrow, "Down"),
        (K::LeftArrow, "Left"),
        (K::RightArrow, "Right"),
        (K::F1, "F1"),
        (K::F2, "F2"),
        (K::F3, "F3"),
        (K::F4, "F4"),
        (K::F5, "F5"),
        (K::F6, "F6"),
        (K::F7, "F7"),
        (K::F8, "F8"),
        (K::F9, "F9"),
        (K::F10, "F10"),
        (K::F11, "F11"),
        (K::F12, "F12"),
        (K::Backtab, "Tab"),
    ];
    let first = text.chars().next()?;
    let one = text.chars().count() == 1;
    let backtab = one && first == char::from(K::Backtab);
    let key = match table.iter().find(|(k, _)| one && char::from(*k) == first) {
        Some((_, n)) => PressedKey::Named(n),
        None if first.is_control() || ('\u{F700}'..='\u{F8FF}').contains(&first) => return None,
        None => PressedKey::Text(text.into()),
    };
    Some(KeyPress { key, ctrl, alt, shift: shift || backtab, meta })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn altgr_types_and_ctrl_does_not() {
        let press = |t: &str, ctrl, alt| from_window(t, ctrl, alt, false, false).expect("a key");
        assert_eq!(press("@", true, true).typed(), Some("@"));
        assert_eq!(press("é", false, false).typed(), Some("é"));
        assert_eq!(press("s", true, false).typed(), None);
        assert_eq!(press("s", false, true).typed(), None);
        assert!(
            from_window(&char::from(slint::platform::Key::Shift).to_string(), false, false, true, false)
                .is_none()
        );
    }

    #[test]
    fn shifted_signs_find_their_shortcut() {
        let k = from_window("{", true, false, true, false).expect("a key");
        assert!(k.chords().contains(&Chord::parse("Ctrl+Shift+[").expect("chord")));
        let k = from_window("/", true, false, true, false).expect("a key");
        assert!(k.chords().contains(&Chord::parse("Ctrl+/").expect("chord")));
        let k = from_window("k", true, false, true, false).expect("a key");
        assert_eq!(k.chords(), vec![Chord::parse("Ctrl+Shift+K").expect("chord")]);
    }
}
