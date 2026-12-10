// SPDX-License-Identifier: GPL-3.0-only
//! Turns keys and mouse actions into the bytes a program expects.

use alacritty_terminal::term::TermMode;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
}
impl Mods {
    fn code(self) -> u8 {
        1 + u8::from(self.shift) + 2 * u8::from(self.alt) + 4 * u8::from(self.ctrl)
    }
    fn any(self) -> bool {
        self.shift || self.alt || self.ctrl
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Key {
    Text(String),
    Enter,
    Tab,
    Backspace,
    Escape,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Insert,
    Delete,
    F(u8),
}

#[derive(Clone, Copy, Debug, Default)]
pub struct KeyOptions {
    pub backspace_is_ctrl_h: bool,
    /// Send LF after CR.
    pub newline: bool,
}

fn ctrl(c: char) -> Option<u8> {
    Some(match c.to_ascii_lowercase() {
        c @ 'a'..='z' => c as u8 - b'a' + 1,
        ' ' | '2' | '@' => 0,
        '[' | '3' => 27,
        '\\' | '4' => 28,
        ']' | '5' => 29,
        '^' | '6' => 30,
        '_' | '7' | '/' | '-' => 31,
        '8' | '?' => 127,
        _ => return None,
    })
}

/// The bytes for a key press, or nothing when the key means nothing to a program.
pub fn encode_key(key: &Key, mods: Mods, mode: TermMode, opt: KeyOptions) -> Vec<u8> {
    let app = mode.contains(TermMode::APP_CURSOR);
    let kitty = mode.contains(TermMode::DISAMBIGUATE_ESC_CODES);
    let esc = |s: &str| if mods.alt { format!("\x1b{s}").into_bytes() } else { s.as_bytes().to_vec() };
    let arrow = |c: char| {
        let s = if mods.any() {
            format!("\x1b[1;{}{c}", mods.code())
        } else if app {
            format!("\x1bO{c}")
        } else {
            format!("\x1b[{c}")
        };
        s.into_bytes()
    };
    let tilde = |n: u8| {
        let s = if mods.any() { format!("\x1b[{n};{}~", mods.code()) } else { format!("\x1b[{n}~") };
        s.into_bytes()
    };
    match key {
        Key::Text(t) => {
            let mut it = t.chars();
            if let (Some(c), None, true) = (it.next(), it.next(), mods.ctrl) {
                if kitty && (mods.shift || ctrl(c).is_none()) {
                    return format!("\x1b[{};{}u", c.to_ascii_lowercase() as u32, mods.code()).into_bytes();
                }
                return match ctrl(c) {
                    Some(b) if mods.alt => vec![0x1b, b],
                    Some(b) => vec![b],
                    None => Vec::new(),
                };
            }
            esc(t)
        }
        Key::Enter if kitty && mods.any() => format!("\x1b[13;{}u", mods.code()).into_bytes(),
        Key::Enter => esc(if opt.newline { "\r\n" } else { "\r" }),
        Key::Tab if mods.shift => b"\x1b[Z".to_vec(),
        Key::Tab if mods.ctrl => Vec::new(),
        Key::Tab => esc("\t"),
        Key::Backspace => esc(if opt.backspace_is_ctrl_h ^ mods.ctrl { "\x08" } else { "\x7f" }),
        Key::Escape if kitty => b"\x1b[27u".to_vec(),
        Key::Escape => esc("\x1b"),
        Key::Up => arrow('A'),
        Key::Down => arrow('B'),
        Key::Right => arrow('C'),
        Key::Left => arrow('D'),
        Key::Home => arrow('H'),
        Key::End => arrow('F'),
        Key::Insert => tilde(2),
        Key::Delete => tilde(3),
        Key::PageUp => tilde(5),
        Key::PageDown => tilde(6),
        Key::F(n @ 1..=4) => {
            let c = (b'P' + n - 1) as char;
            let s = if mods.any() { format!("\x1b[1;{}{c}", mods.code()) } else { format!("\x1bO{c}") };
            s.into_bytes()
        }
        Key::F(n) => match n {
            5 => tilde(15),
            6..=10 => tilde(n + 11),
            11 | 12 => tilde(n + 12),
            _ => Vec::new(),
        },
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mouse {
    Press(u8),
    Release(u8),
    /// Moved with this button held (3: none).
    Move(u8),
    WheelUp,
    WheelDown,
}

/// The mouse report a program asked for; nothing when it asked for none.
pub fn encode_mouse(m: Mouse, col: usize, row: usize, mods: Mods, mode: TermMode) -> Vec<u8> {
    let wanted = match m {
        Mouse::Move(3) => mode.contains(TermMode::MOUSE_MOTION),
        Mouse::Move(_) => mode.intersects(TermMode::MOUSE_MOTION | TermMode::MOUSE_DRAG),
        _ => mode.intersects(TermMode::MOUSE_MODE),
    };
    if !wanted {
        return Vec::new();
    }
    let extra = 4 * u32::from(mods.shift) + 8 * u32::from(mods.alt) + 16 * u32::from(mods.ctrl);
    let (b, up) = match m {
        Mouse::Press(b) => (u32::from(b), false),
        Mouse::Release(b) => (u32::from(b), true),
        Mouse::Move(b) => (32 + u32::from(b), false),
        Mouse::WheelUp => (64, false),
        Mouse::WheelDown => (65, false),
    };
    if mode.contains(TermMode::SGR_MOUSE) {
        let end = if up { 'm' } else { 'M' };
        return format!("\x1b[<{};{};{}{end}", b + extra, col.saturating_add(1), row.saturating_add(1))
            .into_bytes();
    }
    let b = if up { 3 } else { b };
    // The old report has one byte for each; what does not fit is not sent.
    let byte = |v: u32| u8::try_from(v).ok();
    let (Some(code), Some(x), Some(y)) =
        (byte(32 + b + extra), byte(33 + col.min(255) as u32), byte(33 + row.min(255) as u32))
    else {
        return Vec::new();
    };
    vec![0x1b, b'[', b'M', code, x, y]
}

#[cfg(test)]
mod tests {
    use super::*;
    fn k(key: Key, mods: Mods, mode: TermMode) -> Vec<u8> {
        encode_key(&key, mods, mode, KeyOptions::default())
    }
    const C: Mods = Mods { shift: false, alt: false, ctrl: true };
    const S: Mods = Mods { shift: true, alt: false, ctrl: false };
    const A: Mods = Mods { shift: false, alt: true, ctrl: false };
    #[test]
    fn common_keys() {
        let n = Mods::default();
        let e = TermMode::empty();
        assert_eq!(k(Key::Text("c".into()), C, e), [3]);
        assert_eq!(k(Key::Text(" ".into()), C, e), [0]);
        assert_eq!(k(Key::Text("x".into()), A, e), b"\x1bx");
        assert_eq!(k(Key::Up, n, e), b"\x1b[A");
        assert_eq!(k(Key::Up, n, TermMode::APP_CURSOR), b"\x1bOA");
        assert_eq!(k(Key::Left, C, TermMode::APP_CURSOR), b"\x1b[1;5D");
        assert_eq!(k(Key::Tab, S, e), b"\x1b[Z");
        assert_eq!(k(Key::F(5), n, e), b"\x1b[15~");
        assert_eq!(k(Key::F(6), n, e), b"\x1b[17~");
        assert_eq!(k(Key::F(12), n, e), b"\x1b[24~");
        assert_eq!(k(Key::F(1), S, e), b"\x1b[1;2P");
        assert_eq!(k(Key::Backspace, n, e), [0x7f]);
        assert_eq!(k(Key::Enter, S, TermMode::DISAMBIGUATE_ESC_CODES), b"\x1b[13;2u");
        let h = KeyOptions { backspace_is_ctrl_h: true, newline: false };
        assert_eq!(encode_key(&Key::Backspace, n, e, h), [8]);
    }
    #[test]
    fn mouse_reports_only_when_asked() {
        let m = Mods::default();
        assert!(encode_mouse(Mouse::Press(0), 1, 1, m, TermMode::empty()).is_empty());
        let sgr = TermMode::MOUSE_REPORT_CLICK | TermMode::SGR_MOUSE;
        assert_eq!(encode_mouse(Mouse::Press(0), 1, 2, m, sgr), b"\x1b[<0;2;3M");
        assert_eq!(encode_mouse(Mouse::Release(0), 1, 2, m, sgr), b"\x1b[<0;2;3m");
        assert!(encode_mouse(Mouse::Move(0), 1, 2, m, sgr).is_empty());
        assert_eq!(encode_mouse(Mouse::WheelUp, 0, 0, m, TermMode::MOUSE_REPORT_CLICK), b"\x1b[M`!!");
    }
    #[test]
    fn mouse_codes_too_big_for_a_byte_are_not_sent() {
        let all = Mods { shift: true, alt: true, ctrl: true };
        let click = TermMode::MOUSE_REPORT_CLICK | TermMode::MOUSE_MOTION;
        assert!(encode_mouse(Mouse::Press(250), 0, 0, all, click).is_empty());
        assert!(encode_mouse(Mouse::Move(250), 0, 0, all, click).is_empty());
        assert!(encode_mouse(Mouse::Press(0), 223, 0, all, click).is_empty());
        assert_eq!(encode_mouse(Mouse::Press(0), 222, 222, Mods::default(), click), b"\x1b[M \xff\xff");
        let sgr = click | TermMode::SGR_MOUSE;
        assert_eq!(encode_mouse(Mouse::Move(250), 0, 0, all, sgr), b"\x1b[<310;1;1M");
        assert_eq!(
            encode_mouse(Mouse::Press(0), usize::MAX, 0, Mods::default(), sgr),
            format!("\x1b[<0;{};1M", usize::MAX).as_bytes()
        );
    }
}
