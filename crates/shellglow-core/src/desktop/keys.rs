// SPDX-License-Identifier: GPL-3.0-only
//! Keys for remote desktops: from what a window reports to what RDP and VNC send (ADR 0038 §1).
//!
//! A window reports the character a key produced, not the key's place on the keyboard. So text is sent as
//! text (RDP's Unicode key events, VNC's keysyms): whatever the local layout, the character that was typed is
//! the character that arrives. Keys that have no character (arrows, function keys, the modifiers) are sent as
//! the keys they are. A character typed with Ctrl or Alt is a shortcut, sent as the key that has that character
//! on a US keyboard, which is the layout the RDP session is given.
//!
//! An RDP server may type a character by pressing the key that has it on that keyboard, as xrdp does, with
//! whatever is held at that moment; one that keyboard lacks doesn't arrive there. And Windows counts how often
//! Shift goes down, whatever text comes between, and after five times asks about Sticky Keys. So over RDP Shift
//! is kept back from text: the remote computer is told of it when something other than a character needs it, or
//! when it is let go without having typed one.

use super::Kind;

/// A key without a character of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    Enter,
    Tab,
    Space,
    Backspace,
    Escape,
    Delete,
    Insert,
    Home,
    End,
    PageUp,
    PageDown,
    Left,
    Up,
    Right,
    Down,
    /// F1 to F24.
    F(u8),
    Shift,
    ShiftRight,
    Control,
    ControlRight,
    Alt,
    AltGr,
    /// The Windows, Super or Command key.
    Meta,
    MetaRight,
    CapsLock,
    PrintScreen,
    ScrollLock,
    Pause,
    Menu,
}

impl Key {
    /// Held with other keys rather than pressed for itself.
    pub fn is_modifier(self) -> bool {
        matches!(
            self,
            Self::Shift
                | Self::ShiftRight
                | Self::Control
                | Self::ControlRight
                | Self::Alt
                | Self::AltGr
                | Self::Meta
                | Self::MetaRight
        )
    }
    fn is_meta(self) -> bool {
        matches!(self, Self::Meta | Self::MetaRight)
    }
    /// Ctrl or Alt: what makes a character a shortcut, and what AltGr is made of on Windows.
    fn is_ctrl_or_alt(self) -> bool {
        matches!(self, Self::Control | Self::ControlRight | Self::Alt | Self::AltGr)
    }
    fn is_shift(self) -> bool {
        matches!(self, Self::Shift | Self::ShiftRight)
    }
}

/// The keys held with the one reported.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub meta: bool,
}

/// What a window says was pressed or let go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pressed {
    Key(Key),
    /// The character the key produced.
    Char(char),
}

/// One thing to send to the remote computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stroke {
    /// A key going down (true) or coming up.
    Key(Key, bool),
    /// The key that has this character on a US keyboard, going down or coming up: a shortcut.
    Place(char, bool),
    /// A character typed: pressed and let go at once.
    Text(char),
}

/// Turns what a window reports into strokes, remembering what is held on the remote computer so nothing
/// stays down there by mistake.
#[derive(Debug, Default)]
pub struct Typist {
    /// Modifiers down on the remote computer, and the Shift keys kept back from it.
    held: Vec<Key>,
    /// Other keys down there: named keys, and shortcut keys by the character they were pressed as.
    down: Vec<Stroke>,
    /// The Windows key is kept from the remote computer.
    pub keep_meta: bool,
    /// Characters are sent without Shift, and Caps Lock isn't passed on: a character already is what the two
    /// made of its key, and they would act on it a second time there.
    text_without_shift: bool,
    /// The Shift keys held here that the remote computer wasn't told of, and whether each has typed something.
    kept: Vec<(Key, bool)>,
    /// The mouse buttons that were down when the pointer last did something.
    buttons: u8,
    /// What the remote computer still has to hear of Shift, because it refused it.
    owed: Vec<Stroke>,
}

/// The rows of a US keyboard as scancodes (set 1), each key with its plain and shifted character.
const US: &[(u8, char, char)] = &[
    (0x02, '1', '!'),
    (0x03, '2', '@'),
    (0x04, '3', '#'),
    (0x05, '4', '$'),
    (0x06, '5', '%'),
    (0x07, '6', '^'),
    (0x08, '7', '&'),
    (0x09, '8', '*'),
    (0x0a, '9', '('),
    (0x0b, '0', ')'),
    (0x0c, '-', '_'),
    (0x0d, '=', '+'),
    (0x10, 'q', 'Q'),
    (0x11, 'w', 'W'),
    (0x12, 'e', 'E'),
    (0x13, 'r', 'R'),
    (0x14, 't', 'T'),
    (0x15, 'y', 'Y'),
    (0x16, 'u', 'U'),
    (0x17, 'i', 'I'),
    (0x18, 'o', 'O'),
    (0x19, 'p', 'P'),
    (0x1a, '[', '{'),
    (0x1b, ']', '}'),
    (0x1e, 'a', 'A'),
    (0x1f, 's', 'S'),
    (0x20, 'd', 'D'),
    (0x21, 'f', 'F'),
    (0x22, 'g', 'G'),
    (0x23, 'h', 'H'),
    (0x24, 'j', 'J'),
    (0x25, 'k', 'K'),
    (0x26, 'l', 'L'),
    (0x27, ';', ':'),
    (0x28, '\'', '"'),
    (0x29, '`', '~'),
    (0x2b, '\\', '|'),
    (0x2c, 'z', 'Z'),
    (0x2d, 'x', 'X'),
    (0x2e, 'c', 'C'),
    (0x2f, 'v', 'V'),
    (0x30, 'b', 'B'),
    (0x31, 'n', 'N'),
    (0x32, 'm', 'M'),
    (0x33, ',', '<'),
    (0x34, '.', '>'),
    (0x35, '/', '?'),
];

/// The scancode of the key that has this character on a US keyboard.
pub fn place_scancode(c: char) -> Option<u8> {
    US.iter().find(|(_, plain, shifted)| *plain == c || *shifted == c).map(|(code, _, _)| *code)
}

/// A named key's scancode (set 1), and whether it is one of the extended keys (sent with E0 in front).
/// None for Pause, which no single scancode stands for.
pub fn scancode(k: Key) -> Option<(u8, bool)> {
    Some(match k {
        Key::Escape => (0x01, false),
        Key::Backspace => (0x0e, false),
        Key::Tab => (0x0f, false),
        Key::Enter => (0x1c, false),
        Key::Control => (0x1d, false),
        Key::ControlRight => (0x1d, true),
        Key::Shift => (0x2a, false),
        Key::ShiftRight => (0x36, false),
        Key::Alt => (0x38, false),
        Key::AltGr => (0x38, true),
        Key::Space => (0x39, false),
        Key::CapsLock => (0x3a, false),
        Key::F(n @ 1..=10) => (0x3a + n, false),
        Key::F(11) => (0x57, false),
        Key::F(12) => (0x58, false),
        Key::F(n @ 13..=23) => (0x64 + n - 13, false),
        Key::F(24) => (0x76, false),
        Key::F(_) | Key::Pause => return None,
        Key::ScrollLock => (0x46, false),
        Key::Home => (0x47, true),
        Key::Up => (0x48, true),
        Key::PageUp => (0x49, true),
        Key::Left => (0x4b, true),
        Key::Right => (0x4d, true),
        Key::End => (0x4f, true),
        Key::Down => (0x50, true),
        Key::PageDown => (0x51, true),
        Key::Insert => (0x52, true),
        Key::Delete => (0x53, true),
        Key::PrintScreen => (0x37, true),
        Key::Meta => (0x5b, true),
        Key::MetaRight => (0x5c, true),
        Key::Menu => (0x5d, true),
    })
}

/// A named key's X11 keysym, as VNC sends keys.
pub fn keysym(k: Key) -> u32 {
    match k {
        Key::Backspace => 0xff08,
        Key::Tab => 0xff09,
        Key::Enter => 0xff0d,
        Key::Pause => 0xff13,
        Key::ScrollLock => 0xff14,
        Key::Escape => 0xff1b,
        Key::Space => 0x20,
        Key::Home => 0xff50,
        Key::Left => 0xff51,
        Key::Up => 0xff52,
        Key::Right => 0xff53,
        Key::Down => 0xff54,
        Key::PageUp => 0xff55,
        Key::PageDown => 0xff56,
        Key::End => 0xff57,
        Key::PrintScreen => 0xff61,
        Key::Insert => 0xff63,
        Key::Menu => 0xff67,
        Key::F(n) => 0xffbe + u32::from(n.clamp(1, 24)) - 1,
        Key::Shift => 0xffe1,
        Key::ShiftRight => 0xffe2,
        Key::Control => 0xffe3,
        Key::ControlRight => 0xffe4,
        Key::CapsLock => 0xffe5,
        Key::Alt => 0xffe9,
        Key::AltGr => 0xfe03,
        Key::Meta => 0xffeb,
        Key::MetaRight => 0xffec,
        Key::Delete => 0xffff,
    }
}

/// A character's X11 keysym: Latin-1 as it is, everything else by its Unicode number. None for characters
/// that can't be typed (control characters).
pub fn char_keysym(c: char) -> Option<u32> {
    match u32::from(c) {
        n @ (0x20..=0x7e | 0xa0..=0xff) => Some(n),
        n @ 0x100.. => Some(0x0100_0000 + n),
        _ => None,
    }
}

impl Typist {
    /// Nothing held yet.
    pub fn new(kind: Kind, keep_meta: bool) -> Self {
        Self { keep_meta, text_without_shift: kind == Kind::Rdp, ..Self::default() }
    }

    /// What to send for a key the window reported going down or coming up.
    pub fn press(&mut self, what: Pressed, down: bool, mods: Mods) -> Vec<Stroke> {
        match what {
            Pressed::Key(k) if k.is_meta() && self.keep_meta => Vec::new(),
            Pressed::Key(Key::CapsLock) if self.text_without_shift => Vec::new(),
            Pressed::Key(k) if k.is_shift() && self.text_without_shift => self.shift(k, down),
            Pressed::Key(k) if k.is_modifier() => self.modifier(k, down),
            Pressed::Key(k) => self.named(k, down),
            // A space is a key like any other: with Ctrl or Alt it is a shortcut, alone it types.
            Pressed::Char(' ') => self.named(Key::Space, down),
            Pressed::Char(c) => self.character(c, down, mods),
        }
    }

    fn modifier(&mut self, k: Key, down: bool) -> Vec<Stroke> {
        let held = self.held.contains(&k);
        match (down, held) {
            // A held key repeats: the remote computer already knows.
            (true, true) | (false, false) => Vec::new(),
            (true, false) => {
                self.held.push(k);
                self.with_shift(Stroke::Key(k, true))
            }
            (false, true) => {
                // Shift alone, or modifiers together, can mean something there, whichever comes up first.
                let mut out = self.pass_shift_on(false);
                self.held.retain(|h| *h != k);
                out.push(Stroke::Key(k, false));
                out
            }
        }
    }

    /// Shift, where characters are sent without it: kept back until something else needs it.
    fn shift(&mut self, k: Key, down: bool) -> Vec<Stroke> {
        if down {
            if !self.held.contains(&k) {
                self.held.push(k);
                self.kept.push((k, false));
            }
            return Vec::new();
        }
        // It has typed, and the remote computer doesn't know of it.
        if self.kept.contains(&(k, true)) {
            self.kept.retain(|(kept, _)| *kept != k);
            self.held.retain(|h| *h != k);
            return Vec::new();
        }
        self.modifier(k, false)
    }

    /// What to send before the pointer does something with these buttons down. A Shift that has typed isn't meant for
    /// a mere move of it, which may only be knocked. It is for a button that goes down, is down or comes up.
    pub fn pointer(&mut self, buttons: u8) -> Vec<Stroke> {
        let before = std::mem::replace(&mut self.buttons, buttons);
        self.pass_shift_on(before != 0 || buttons != 0)
    }

    /// Press the Shift keys kept back: all of them, or only those that haven't typed anything.
    pub fn pass_shift_on(&mut self, typed_too: bool) -> Vec<Stroke> {
        let mut out = Vec::new();
        self.kept.retain(|(k, typed)| {
            let stays = *typed && !typed_too;
            if !stays {
                out.push(Stroke::Key(*k, true));
            }
            stays
        });
        out
    }

    /// What isn't a character, with Shift pressed before it when it is held.
    fn with_shift(&mut self, stroke: Stroke) -> Vec<Stroke> {
        let mut out = self.pass_shift_on(true);
        out.push(stroke);
        out
    }

    /// Before a character: let go of Shift and keep it back, where characters are sent without it.
    fn keep_shift(&mut self) -> Vec<Stroke> {
        let mut out = Vec::new();
        for k in self.held.iter().filter(|k| self.text_without_shift && k.is_shift()) {
            if let Some((_, typed)) = self.kept.iter_mut().find(|(kept, _)| kept == k) {
                *typed = true;
            } else {
                self.kept.push((*k, true));
                out.push(Stroke::Key(*k, false));
            }
        }
        out
    }

    fn named(&mut self, k: Key, down: bool) -> Vec<Stroke> {
        let stroke = Stroke::Key(k, true);
        if down {
            if !self.down.contains(&stroke) {
                self.down.push(stroke);
            }
            return self.with_shift(stroke);
        }
        self.down.retain(|d| *d != stroke);
        vec![Stroke::Key(k, false)]
    }

    fn character(&mut self, c: char, down: bool, mods: Mods) -> Vec<Stroke> {
        // Some systems report Ctrl+C as the control character it types.
        let c = match u32::from(c) {
            n @ 1..=26 if mods.ctrl => char::from_u32(n + 0x60).unwrap_or(c),
            _ => c,
        };
        if c.is_control() {
            return Vec::new();
        }
        // The same key, however Shift was held when it went down and came up.
        let same =
            |a: char, b: char| a == b || place_scancode(a).is_some_and(|s| Some(s) == place_scancode(b));
        if !down {
            let was = self.down.iter().position(|d| matches!(d, Stroke::Place(p, _) if same(*p, c)));
            return match was.map(|i| self.down.remove(i)) {
                Some(Stroke::Place(p, _)) => vec![Stroke::Place(p, false)],
                _ => Vec::new(),
            };
        }
        // Ctrl and Alt together are AltGr, which types; either alone, or the Windows key, is a shortcut.
        let shortcut = (mods.ctrl != mods.alt || mods.meta) && place_scancode(c).is_some();
        if shortcut {
            let stroke = Stroke::Place(c, true);
            if !self.down.iter().any(|d| matches!(d, Stroke::Place(p, _) if same(*p, c))) {
                self.down.push(stroke);
            }
            return self.with_shift(stroke);
        }
        // Typed with AltGr: the remote computer mustn't see Ctrl and Alt held while the character arrives.
        let lifted: Vec<Key> = self.held.iter().copied().filter(|k| k.is_ctrl_or_alt()).collect();
        let mut out = self.keep_shift();
        out.extend(lifted.iter().map(|k| Stroke::Key(*k, false)));
        out.push(Stroke::Text(c));
        out.extend(lifted.iter().map(|k| Stroke::Key(*k, true)));
        out
    }

    /// Sends strokes through `take`, which says whether they were taken. A session that is far behind refuses them,
    /// and what was done is lost. Where Shift is kept back, what they say of Shift isn't: that is said only when
    /// something needs it, so nothing would put it right later. The next strokes begin with it. Says whether all
    /// was taken.
    pub fn send(&mut self, strokes: Vec<Stroke>, take: impl FnOnce(Vec<Stroke>) -> bool) -> bool {
        let mut all = std::mem::take(&mut self.owed);
        all.extend(strokes);
        if all.is_empty() {
            return true;
        }
        let mut last: Vec<Stroke> = Vec::new();
        for stroke in &all {
            if let Stroke::Key(k, _) = stroke
                && k.is_shift()
                && self.text_without_shift
            {
                last.retain(|l| !matches!(l, Stroke::Key(said, _) if said == k));
                last.push(*stroke);
            }
        }
        let taken = take(all);
        if !taken {
            self.owed = last;
        }
        taken
    }

    /// Let go of everything held on the remote computer: when the keyboard leaves it.
    pub fn release_all(&mut self) -> Vec<Stroke> {
        self.kept.clear();
        let mut out: Vec<Stroke> = self
            .down
            .drain(..)
            .rev()
            .map(|d| match d {
                Stroke::Key(k, _) => Stroke::Key(k, false),
                Stroke::Place(c, _) => Stroke::Place(c, false),
                text @ Stroke::Text(_) => text,
            })
            .collect();
        out.extend(self.held.drain(..).rev().map(|k| Stroke::Key(k, false)));
        out
    }

    /// Whether anything is held on the remote computer, or kept back from it.
    pub fn holds_any(&self) -> bool {
        !self.held.is_empty() || !self.down.is_empty()
    }

    /// The strokes of keys pressed together and let go: what is held is let go first, so the remote computer
    /// sees exactly these keys.
    pub fn combo(&mut self, keys: &[Key]) -> Vec<Stroke> {
        let mut out = self.release_all();
        out.extend(keys.iter().map(|k| Stroke::Key(*k, true)));
        out.extend(keys.iter().rev().map(|k| Stroke::Key(*k, false)));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Mods = Mods { ctrl: false, alt: false, shift: false, meta: false };
    const CTRL: Mods = Mods { ctrl: true, ..NONE };
    const ALT_GR: Mods = Mods { ctrl: true, alt: true, ..NONE };
    const SHIFT: Mods = Mods { shift: true, ..NONE };

    #[test]
    fn text_is_sent_as_text_whatever_the_layout() {
        let mut t = Typist::default();
        assert_eq!(t.press(Pressed::Char('é'), true, NONE), [Stroke::Text('é')]);
        assert_eq!(t.press(Pressed::Char('é'), false, NONE), []);
        assert_eq!(t.press(Pressed::Char('ß'), true, NONE), [Stroke::Text('ß')]);
        assert_eq!(t.press(Pressed::Char('日'), true, NONE), [Stroke::Text('日')]);
        assert!(!t.holds_any());
    }

    #[test]
    fn a_character_with_ctrl_is_the_key_at_its_us_place() {
        let mut t = Typist::default();
        assert_eq!(t.press(Pressed::Key(Key::Control), true, CTRL), [Stroke::Key(Key::Control, true)]);
        assert_eq!(t.press(Pressed::Char('c'), true, CTRL), [Stroke::Place('c', true)]);
        // The control character itself, as some systems report it.
        assert_eq!(t.press(Pressed::Char('\u{16}'), true, CTRL), [Stroke::Place('v', true)]);
        assert_eq!(t.press(Pressed::Char('v'), false, CTRL), [Stroke::Place('v', false)]);
        // Ctrl is let go first: the key still comes up.
        assert_eq!(t.press(Pressed::Key(Key::Control), false, NONE), [Stroke::Key(Key::Control, false)]);
        assert_eq!(t.press(Pressed::Char('c'), false, NONE), [Stroke::Place('c', false)]);
        assert!(!t.holds_any());
        assert_eq!(place_scancode('c'), Some(0x2e));
        assert_eq!(place_scancode('C'), Some(0x2e));
        assert_eq!(place_scancode('@'), place_scancode('2'));
        assert_eq!(place_scancode('é'), None);
    }

    #[test]
    fn a_shortcut_key_comes_up_even_when_shift_changed_its_character() {
        let mut t = Typist::default();
        let both = Mods { shift: true, ..CTRL };
        assert_eq!(t.press(Pressed::Char('@'), true, both), [Stroke::Place('@', true)]);
        assert_eq!(t.press(Pressed::Char('2'), false, CTRL), [Stroke::Place('@', false)]);
        assert!(!t.holds_any());
    }

    #[test]
    fn a_character_typed_with_altgr_arrives_without_ctrl_and_alt() {
        let mut t = Typist::default();
        t.press(Pressed::Key(Key::Control), true, CTRL);
        t.press(Pressed::Key(Key::AltGr), true, ALT_GR);
        assert_eq!(
            t.press(Pressed::Char('@'), true, ALT_GR),
            [
                Stroke::Key(Key::Control, false),
                Stroke::Key(Key::AltGr, false),
                Stroke::Text('@'),
                Stroke::Key(Key::Control, true),
                Stroke::Key(Key::AltGr, true),
            ]
        );
    }

    /// All that is sent for these keys going down or coming up.
    fn sent(t: &mut Typist, keys: &[(Pressed, bool, Mods)]) -> Vec<Stroke> {
        keys.iter().flat_map(|(what, down, mods)| t.press(*what, *down, *mods)).collect()
    }

    #[test]
    fn over_rdp_a_character_is_sent_without_shift() {
        let mut t = Typist::new(Kind::Rdp, false);
        // Nothing is said of Shift yet: what comes next decides.
        assert_eq!(t.press(Pressed::Key(Key::Shift), true, SHIFT), []);
        assert_eq!(t.press(Pressed::Char('+'), true, SHIFT), [Stroke::Text('+')]);
        assert_eq!(t.press(Pressed::Char('+'), false, SHIFT), []);
        // A key without a character finds it pressed, and the next character doesn't.
        assert_eq!(
            t.press(Pressed::Key(Key::Left), true, SHIFT),
            [Stroke::Key(Key::Shift, true), Stroke::Key(Key::Left, true)]
        );
        assert_eq!(t.press(Pressed::Key(Key::Left), false, SHIFT), [Stroke::Key(Key::Left, false)]);
        assert_eq!(
            t.press(Pressed::Char('+'), true, SHIFT),
            [Stroke::Key(Key::Shift, false), Stroke::Text('+')]
        );
        assert_eq!(t.press(Pressed::Key(Key::Shift), false, NONE), []);
        assert!(!t.holds_any());
        assert_eq!(t.press(Pressed::Key(Key::Left), true, NONE), [Stroke::Key(Key::Left, true)]);
    }

    #[test]
    fn over_rdp_both_shift_keys_are_kept_from_a_character() {
        let mut t = Typist::new(Kind::Rdp, false);
        let (left, right) = (Pressed::Key(Key::Shift), Pressed::Key(Key::ShiftRight));
        let down = [(left, true, SHIFT), (right, true, SHIFT), (Pressed::Char('+'), true, SHIFT)];
        assert_eq!(sent(&mut t, &down), [Stroke::Text('+')]);
        assert_eq!(
            t.press(Pressed::Key(Key::Left), true, SHIFT),
            [Stroke::Key(Key::Shift, true), Stroke::Key(Key::ShiftRight, true), Stroke::Key(Key::Left, true)]
        );
        assert_eq!(
            t.press(Pressed::Char('+'), true, SHIFT),
            [Stroke::Key(Key::Shift, false), Stroke::Key(Key::ShiftRight, false), Stroke::Text('+')]
        );
        // One of them is let go: only the other is still held.
        assert_eq!(t.press(left, false, SHIFT), []);
        assert_eq!(
            t.press(Pressed::Key(Key::Up), true, SHIFT),
            [Stroke::Key(Key::ShiftRight, true), Stroke::Key(Key::Up, true)]
        );
    }

    #[test]
    fn over_rdp_shift_pressed_by_itself_is_passed_on_when_it_is_let_go() {
        let mut t = Typist::new(Kind::Rdp, false);
        let tap = [(Pressed::Key(Key::Shift), true, SHIFT), (Pressed::Key(Key::Shift), false, NONE)];
        let passed_on = [Stroke::Key(Key::Shift, true), Stroke::Key(Key::Shift, false)];
        // Twice in a row, as some programs ask for.
        assert_eq!(sent(&mut t, &tap), passed_on);
        assert_eq!(sent(&mut t, &tap), passed_on);
        // With Ctrl, which changes the input language on some computers.
        t.press(Pressed::Key(Key::Control), true, CTRL);
        assert_eq!(sent(&mut t, &tap), passed_on);
        assert_eq!(t.press(Pressed::Key(Key::Control), false, NONE), [Stroke::Key(Key::Control, false)]);
        assert!(!t.holds_any());
    }

    #[test]
    fn modifiers_pressed_without_another_key_arrive_as_they_were_pressed() {
        // Ctrl+Shift and Alt+Shift change the input language on some computers, both Shift keys lock capitals on
        // others. Whichever goes down first, and whichever comes up first.
        let others = [Key::Control, Key::ControlRight, Key::Alt, Key::AltGr, Key::Meta, Key::MetaRight];
        let mut pairs = vec![(Key::Shift, Key::ShiftRight)];
        pairs.extend([Key::Shift, Key::ShiftRight].into_iter().flat_map(|s| others.map(|o| (s, o))));
        for (one, other) in pairs.into_iter().flat_map(|(a, b)| [(a, b), (b, a)]) {
            for (first, last) in [(one, other), (other, one)] {
                let keys = [(one, true), (other, true), (first, false), (last, false)];
                for kind in [Kind::Rdp, Kind::Vnc] {
                    let mut t = Typist::new(kind, false);
                    let arrived = sent(&mut t, &keys.map(|(k, down)| (Pressed::Key(k), down, NONE)));
                    assert_eq!(arrived, keys.map(|(k, down)| Stroke::Key(k, down)), "{kind:?}");
                    assert!(!t.holds_any());
                }
            }
        }
    }

    #[test]
    fn over_rdp_shift_and_altgr_are_both_kept_from_a_character() {
        let mut t = Typist::new(Kind::Rdp, false);
        let all = Mods { shift: true, ..ALT_GR };
        t.press(Pressed::Key(Key::ShiftRight), true, SHIFT);
        t.press(Pressed::Key(Key::Control), true, all);
        t.press(Pressed::Key(Key::AltGr), true, all);
        assert_eq!(
            t.press(Pressed::Char('ẞ'), true, all),
            [
                Stroke::Key(Key::ShiftRight, false),
                Stroke::Key(Key::Control, false),
                Stroke::Key(Key::AltGr, false),
                Stroke::Text('ẞ'),
                Stroke::Key(Key::Control, true),
                Stroke::Key(Key::AltGr, true),
            ]
        );
        // Shift has typed: it isn't pressed again when AltGr comes up.
        assert_eq!(t.press(Pressed::Key(Key::Control), false, SHIFT), [Stroke::Key(Key::Control, false)]);
        assert_eq!(t.press(Pressed::Key(Key::AltGr), false, SHIFT), [Stroke::Key(Key::AltGr, false)]);
        assert_eq!(t.press(Pressed::Key(Key::ShiftRight), false, NONE), []);
        assert!(!t.holds_any());
    }

    #[test]
    fn keys_and_shortcuts_are_the_same_with_shift_however_text_is_sent() {
        let both = Mods { shift: true, ..CTRL };
        let keys = [
            (Pressed::Key(Key::Shift), true, SHIFT),
            (Pressed::Key(Key::Left), true, SHIFT),
            (Pressed::Key(Key::Left), false, SHIFT),
            (Pressed::Char(' '), true, SHIFT),
            (Pressed::Char(' '), false, SHIFT),
            (Pressed::Key(Key::Control), true, both),
            (Pressed::Char('C'), true, both),
            (Pressed::Char('C'), false, both),
            (Pressed::Key(Key::Shift), false, CTRL),
            (Pressed::Key(Key::Control), false, NONE),
            // Ctrl first, then Shift.
            (Pressed::Key(Key::Control), true, CTRL),
            (Pressed::Key(Key::ShiftRight), true, both),
            (Pressed::Char('V'), true, both),
            (Pressed::Char('V'), false, both),
            (Pressed::Key(Key::ShiftRight), false, CTRL),
            (Pressed::Key(Key::Control), false, NONE),
        ];
        let expected = [
            Stroke::Key(Key::Shift, true),
            Stroke::Key(Key::Left, true),
            Stroke::Key(Key::Left, false),
            Stroke::Key(Key::Space, true),
            Stroke::Key(Key::Space, false),
            Stroke::Key(Key::Control, true),
            Stroke::Place('C', true),
            Stroke::Place('C', false),
            Stroke::Key(Key::Shift, false),
            Stroke::Key(Key::Control, false),
            Stroke::Key(Key::Control, true),
            Stroke::Key(Key::ShiftRight, true),
            Stroke::Place('V', true),
            Stroke::Place('V', false),
            Stroke::Key(Key::ShiftRight, false),
            Stroke::Key(Key::Control, false),
        ];
        for kind in [Kind::Rdp, Kind::Vnc] {
            assert_eq!(sent(&mut Typist::new(kind, false), &keys), expected, "{kind:?}");
        }
    }

    #[test]
    fn over_rdp_leaving_lets_go_of_shift_once_whether_it_was_passed_on_or_not() {
        let (shift, left) = (Pressed::Key(Key::Shift), Pressed::Key(Key::Left));
        for keys in [
            &[(shift, true, SHIFT)][..],
            &[(shift, true, SHIFT), (Pressed::Char('A'), true, SHIFT)],
            &[(shift, true, SHIFT), (left, true, SHIFT), (left, false, SHIFT)],
        ] {
            let mut t = Typist::new(Kind::Rdp, false);
            sent(&mut t, keys);
            assert!(t.holds_any());
            assert_eq!(t.release_all(), [Stroke::Key(Key::Shift, false)], "{keys:?}");
            assert_eq!(t.release_all(), []);
            // Nothing of it is left for the next key.
            assert_eq!(t.press(left, true, NONE), [Stroke::Key(Key::Left, true)]);
        }
    }

    #[test]
    fn over_vnc_a_character_is_sent_alone_and_caps_lock_is_a_key() {
        let mut t = Typist::new(Kind::Vnc, false);
        t.press(Pressed::Key(Key::Shift), true, SHIFT);
        assert_eq!(t.press(Pressed::Char('+'), true, SHIFT), [Stroke::Text('+')]);
        assert_eq!(t.press(Pressed::Key(Key::CapsLock), true, SHIFT), [Stroke::Key(Key::CapsLock, true)]);
        assert_eq!(t.press(Pressed::Key(Key::CapsLock), false, SHIFT), [Stroke::Key(Key::CapsLock, false)]);
    }

    #[test]
    fn over_rdp_caps_lock_stays_on_this_computer() {
        let mut t = Typist::new(Kind::Rdp, false);
        assert_eq!(t.press(Pressed::Key(Key::CapsLock), true, NONE), []);
        assert_eq!(t.press(Pressed::Key(Key::CapsLock), false, NONE), []);
        assert!(!t.holds_any());
        assert_eq!(t.press(Pressed::Char('A'), true, NONE), [Stroke::Text('A')]);
    }

    #[test]
    fn leaving_lets_go_of_everything() {
        let mut t = Typist::default();
        t.press(Pressed::Key(Key::Shift), true, NONE);
        t.press(Pressed::Key(Key::Shift), true, NONE);
        t.press(Pressed::Key(Key::Down), true, NONE);
        t.press(Pressed::Char('x'), true, CTRL);
        assert!(t.holds_any());
        assert_eq!(
            t.release_all(),
            [Stroke::Place('x', false), Stroke::Key(Key::Down, false), Stroke::Key(Key::Shift, false)]
        );
        assert_eq!(t.release_all(), []);
    }

    #[test]
    fn the_windows_key_can_be_kept_here() {
        let mut t = Typist { keep_meta: true, ..Typist::default() };
        assert_eq!(t.press(Pressed::Key(Key::Meta), true, NONE), []);
        t.keep_meta = false;
        assert_eq!(t.press(Pressed::Key(Key::Meta), true, NONE), [Stroke::Key(Key::Meta, true)]);
    }

    #[test]
    fn ctrl_alt_del_is_three_keys_down_then_up() {
        let mut t = Typist::default();
        t.press(Pressed::Key(Key::Shift), true, NONE);
        let keys = super::super::Combo::CtrlAltDel.keys();
        assert_eq!(
            t.combo(keys),
            [
                Stroke::Key(Key::Shift, false),
                Stroke::Key(Key::Control, true),
                Stroke::Key(Key::Alt, true),
                Stroke::Key(Key::Delete, true),
                Stroke::Key(Key::Delete, false),
                Stroke::Key(Key::Alt, false),
                Stroke::Key(Key::Control, false),
            ]
        );
    }

    #[test]
    fn every_named_key_has_a_keysym_and_all_but_pause_a_scancode() {
        let keys =
            [Key::Enter, Key::Left, Key::F(1), Key::F(12), Key::F(24), Key::Meta, Key::AltGr, Key::Menu];
        for k in keys {
            assert!(scancode(k).is_some(), "{k:?}");
            assert!(keysym(k) > 0xff, "{k:?}");
        }
        assert_eq!(scancode(Key::F(1)), Some((0x3b, false)));
        assert_eq!(scancode(Key::F(10)), Some((0x44, false)));
        assert_eq!(scancode(Key::Delete), Some((0x53, true)));
        assert_eq!(scancode(Key::Pause), None);
        assert_eq!(keysym(Key::F(1)), 0xffbe);
        assert_eq!(char_keysym('a'), Some(0x61));
        assert_eq!(char_keysym('€'), Some(0x0100_20ac));
        assert_eq!(char_keysym('\u{7}'), None);
    }
}
