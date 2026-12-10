// SPDX-License-Identifier: GPL-3.0-only
//! Picks single values out of JSON that holds secrets. An ordinary parser copies every string into memory
//! that is never wiped; this one copies only what is asked for, into memory that is.

use crate::secret::Secret;
use std::ops::Range;
use zeroize::Zeroizing;

const MAX_DEPTH: usize = 32;

struct Reader<'a> {
    text: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn peek(&mut self) -> Option<u8> {
        while self.text.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1;
        }
        self.text.get(self.at).copied()
    }

    fn take(&mut self, c: u8) -> Option<()> {
        (self.peek()? == c).then(|| self.at += 1)
    }

    /// The inside of a string, still with its escapes.
    fn string(&mut self) -> Option<&'a [u8]> {
        self.take(b'"')?;
        let start = self.at;
        loop {
            match self.text.get(self.at)? {
                b'"' => break,
                b'\\' => self.at += 2,
                _ => self.at += 1,
            }
        }
        let s = self.text.get(start..self.at)?;
        self.at += 1;
        Some(s)
    }

    /// Skip any value and return its text.
    fn value(&mut self, depth: usize) -> Option<&'a [u8]> {
        let at = self.span(depth)?;
        self.text.get(at)
    }

    /// Skip any value and return where it is.
    fn span(&mut self, depth: usize) -> Option<Range<usize>> {
        if depth > MAX_DEPTH {
            return None;
        }
        let first = self.peek()?;
        let start = self.at;
        match first {
            b'"' => {
                self.string()?;
            }
            b'{' => {
                self.at += 1;
                if self.peek()? != b'}' {
                    loop {
                        self.string()?;
                        self.take(b':')?;
                        self.span(depth + 1)?;
                        if self.take(b',').is_none() {
                            break;
                        }
                    }
                }
                self.take(b'}')?;
            }
            b'[' => {
                self.at += 1;
                if self.peek()? != b']' {
                    loop {
                        self.span(depth + 1)?;
                        if self.take(b',').is_none() {
                            break;
                        }
                    }
                }
                self.take(b']')?;
            }
            _ => {
                let plain = |c: &u8| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'+' | b'.');
                while self.text.get(self.at).is_some_and(plain) {
                    self.at += 1;
                }
                if self.at == start {
                    return None;
                }
            }
        }
        Some(start..self.at)
    }
}

/// The text of one field of an object.
pub fn field<'a>(object: &'a [u8], name: &str) -> Option<&'a [u8]> {
    object.get(field_at(object, name)?)
}

/// Where one field of an object is in it.
pub fn field_at(object: &[u8], name: &str) -> Option<Range<usize>> {
    let mut r = Reader { text: object, at: 0 };
    r.take(b'{')?;
    loop {
        let key = r.string()?;
        r.take(b':')?;
        let value = r.span(0)?;
        if key == name.as_bytes() {
            return Some(value);
        }
        r.take(b',')?;
    }
}

/// Whether a text is one whole JSON object.
pub fn is_object(text: &[u8]) -> bool {
    let mut r = Reader { text, at: 0 };
    r.peek() == Some(b'{') && r.span(0).is_some() && r.peek().is_none()
}

/// The text of an array's first value, without reading the others.
pub fn first(array: &[u8]) -> Option<&[u8]> {
    let mut r = Reader { text: array, at: 0 };
    r.take(b'[')?;
    r.value(0)
}

/// The texts of an array's values.
pub fn items(array: &[u8]) -> Option<Vec<&[u8]>> {
    items_at_most(array, usize::MAX)
}

/// The texts of an array's values, if it has at most `most`: one that has more isn't read further.
pub fn items_at_most(array: &[u8], most: usize) -> Option<Vec<&[u8]>> {
    let mut r = Reader { text: array, at: 0 };
    r.take(b'[')?;
    let mut all = Vec::new();
    if r.peek()? == b']' {
        return Some(all);
    }
    loop {
        if all.len() == most {
            return None;
        }
        all.push(r.value(0)?);
        if r.take(b',').is_none() {
            return r.take(b']').map(|()| all);
        }
    }
}

fn hex(text: &[u8], at: usize) -> Option<u32> {
    let digits = std::str::from_utf8(text.get(at..at + 4)?).ok()?;
    if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(digits, 16).ok()
}

/// The string a JSON text stands for.
pub fn string(value: &[u8]) -> Option<Secret> {
    let raw = Reader { text: value, at: 0 }.string()?;
    let raw = std::str::from_utf8(raw).ok()?;
    let bytes = raw.as_bytes();
    // What comes out is never longer than what goes in, so this never grows.
    let mut out = Zeroizing::new(String::with_capacity(raw.len()));
    let mut at = 0;
    while let Some(c) = raw.get(at..).and_then(|s| s.chars().next()) {
        if c != '\\' {
            out.push(c);
            at += c.len_utf8();
            continue;
        }
        let e = *bytes.get(at + 1)?;
        at += 2;
        match e {
            b'"' | b'\\' | b'/' => out.push(char::from(e)),
            b'b' => out.push('\u{8}'),
            b'f' => out.push('\u{c}'),
            b'n' => out.push('\n'),
            b'r' => out.push('\r'),
            b't' => out.push('\t'),
            b'u' => {
                let mut code = hex(bytes, at)?;
                at += 4;
                if (0xd800..0xdc00).contains(&code) {
                    if bytes.get(at..at + 2)? != b"\\u" {
                        return None;
                    }
                    let low = hex(bytes, at + 2)?;
                    if !(0xdc00..0xe000).contains(&low) {
                        return None;
                    }
                    code = 0x10000 + ((code - 0xd800) << 10) + (low - 0xdc00);
                    at += 6;
                }
                out.push(char::from_u32(code)?);
            }
            _ => return None,
        }
    }
    Some(Secret::new(std::mem::take(&mut *out)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn get(text: &str, name: &str) -> Option<String> {
        field(text.as_bytes(), name).and_then(string).map(|s| s.expose().to_string())
    }

    #[test]
    fn fields_are_found_and_unescaped() {
        let text = r#" { "a" : {"password":"no"}, "b":[1,{"x":"]"}], "n":-1.5e+3, "t":true,
            "password": "p\"w\n\u00e9\ud83d\ude00ok" } "#;
        assert_eq!(get(text, "password").unwrap(), "p\"w\n\u{e9}\u{1f600}ok");
        assert_eq!(get(text, "missing"), None);
        assert_eq!(get(text, "n"), None);
        assert_eq!(items(br#"[{"a":1}, [2], "x"]"#).unwrap().len(), 3);
        assert_eq!(items(b"[]").unwrap().len(), 0);
        assert_eq!(first(b" [ \"a\" , {} ]"), Some(&b"\"a\""[..]));
        assert_eq!(first(b"[]"), None);
        assert!(is_object(br#" {"totp": {"a": 1}} "#));
        assert!(!is_object(b"{not json") && !is_object(br#"{"a":1} x"#) && !is_object(b"hunter2"));
        let object = br#"{"a": 1, "b": {"c": [2]} }"#;
        assert_eq!(object.get(field_at(object, "b").unwrap()), Some(&br#"{"c": [2]}"#[..]));
        assert_eq!(items_at_most(b"[1,2,3]", 3).unwrap().len(), 3);
        assert!(items_at_most(b"[1,2,3,4]", 3).is_none());
    }

    #[test]
    fn broken_text_is_refused() {
        for bad in [
            "",
            "{",
            "{}",
            "[]",
            "{\"password\":}",
            "{\"password\":\"x",
            "{\"password\":\"\\q\"}",
            "{\"password\":\"\\ud800\"}",
            "{\"password\":\"\\u12\"}",
            "{\"password\":\"\\ud800\\u0041\"}",
            "{\"a\" \"password\":\"x\"}",
        ] {
            assert_eq!(get(bad, "password"), None, "{bad}");
        }
        assert!(field("[".repeat(100_000).as_bytes(), "a").is_none());
        assert!(items("[".repeat(100_000).as_bytes()).is_none());
    }
}
