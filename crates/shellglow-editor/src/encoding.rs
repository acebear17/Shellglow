// SPDX-License-Identifier: GPL-3.0-only
//! Reading bytes as text and writing text back as the same bytes.
//!
//! A document remembers the encoding it was read in, whether it had a byte order mark, and how its lines end, and
//! is written back the same way. Nothing is ever replaced silently: bytes that are not valid in the encoding are
//! an error (the caller offers a read-only preview or asks which encoding to use), and a character the target
//! encoding cannot hold is an error that names where it is.

use crate::text::{Break, Text};
use std::fmt;

/// The encodings a document can be read and written in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Encoding {
    #[default]
    Utf8,
    Utf16Le,
    Utf16Be,
    /// ISO-8859-1: each byte is the code point of the same number.
    Latin1,
    /// Windows code page 1252: Latin-1 with printable characters in 0x80–0x9F.
    Windows1252,
}

impl Encoding {
    pub const ALL: [Encoding; 5] =
        [Encoding::Utf8, Encoding::Utf16Le, Encoding::Utf16Be, Encoding::Latin1, Encoding::Windows1252];

    /// A stable id, for settings and messages.
    pub fn id(self) -> &'static str {
        match self {
            Encoding::Utf8 => "utf-8",
            Encoding::Utf16Le => "utf-16le",
            Encoding::Utf16Be => "utf-16be",
            Encoding::Latin1 => "iso-8859-1",
            Encoding::Windows1252 => "windows-1252",
        }
    }

    /// The usual name shown to people.
    pub fn label(self) -> &'static str {
        match self {
            Encoding::Utf8 => "UTF-8",
            Encoding::Utf16Le => "UTF-16 LE",
            Encoding::Utf16Be => "UTF-16 BE",
            Encoding::Latin1 => "ISO-8859-1",
            Encoding::Windows1252 => "Windows-1252",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        let id = id.trim().to_ascii_lowercase().replace('_', "-");
        Self::ALL.into_iter().find(|e| e.id() == id || e.label().to_ascii_lowercase() == id).or(
            match id.as_str() {
                "utf8" => Some(Encoding::Utf8),
                "latin1" | "latin-1" | "iso8859-1" => Some(Encoding::Latin1),
                "cp1252" => Some(Encoding::Windows1252),
                _ => None,
            },
        )
    }

    fn bom(self) -> &'static [u8] {
        match self {
            Encoding::Utf8 => &[0xEF, 0xBB, 0xBF],
            Encoding::Utf16Le => &[0xFF, 0xFE],
            Encoding::Utf16Be => &[0xFE, 0xFF],
            Encoding::Latin1 | Encoding::Windows1252 => &[],
        }
    }

    /// Whether this encoding can start with a byte order mark.
    pub fn can_have_bom(self) -> bool {
        !self.bom().is_empty()
    }
}

impl fmt::Display for Encoding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// How lines end in a document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum LineEnding {
    #[default]
    Lf,
    CrLf,
    Cr,
}

impl LineEnding {
    pub const ALL: [LineEnding; 3] = [LineEnding::Lf, LineEnding::CrLf, LineEnding::Cr];

    pub fn as_str(self) -> &'static str {
        match self {
            LineEnding::Lf => "\n",
            LineEnding::CrLf => "\r\n",
            LineEnding::Cr => "\r",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            LineEnding::Lf => "LF",
            LineEnding::CrLf => "CRLF",
            LineEnding::Cr => "CR",
        }
    }

    /// What the system writes by default.
    pub fn native() -> Self {
        if cfg!(windows) { LineEnding::CrLf } else { LineEnding::Lf }
    }

    fn of(b: Break) -> Self {
        match b {
            Break::Lf => LineEnding::Lf,
            Break::CrLf => LineEnding::CrLf,
            Break::Cr => LineEnding::Cr,
        }
    }
}

/// How many lines end each way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LineEndings {
    pub lf: usize,
    pub crlf: usize,
    pub cr: usize,
}

impl LineEndings {
    /// Counts the line endings of a text. Reads every line once.
    pub fn count(text: &Text) -> Self {
        let mut n = Self::default();
        for line in 0..text.len_lines() {
            match text.line_break(line) {
                Some(Break::Lf) => n.lf += 1,
                Some(Break::CrLf) => n.crlf += 1,
                Some(Break::Cr) => n.cr += 1,
                None => {}
            }
        }
        n
    }

    /// The most common ending, or `fallback` for a text without line breaks. Ties go LF, then CRLF.
    pub fn dominant(&self, fallback: LineEnding) -> LineEnding {
        if self.lf == 0 && self.crlf == 0 && self.cr == 0 {
            fallback
        } else if self.lf >= self.crlf && self.lf >= self.cr {
            LineEnding::Lf
        } else if self.crlf >= self.cr {
            LineEnding::CrLf
        } else {
            LineEnding::Cr
        }
    }

    /// More than one kind of line ending is used.
    pub fn mixed(&self) -> bool {
        [self.lf, self.crlf, self.cr].iter().filter(|&&n| n > 0).count() > 1
    }
}

/// Rewrites every line ending of `text` as `to`. Returns the new text.
pub fn convert_line_endings(text: &Text, to: LineEnding) -> String {
    let mut out = String::with_capacity(text.len_bytes());
    for line in 0..text.len_lines() {
        for chunk in text.line(line).chunks() {
            out.push_str(chunk);
        }
        if text.line_break(line).is_some() {
            out.push_str(to.as_str());
        }
    }
    out
}

/// The ending of one line, if it has one.
pub fn line_ending_of(text: &Text, line: usize) -> Option<LineEnding> {
    text.line_break(line).map(LineEnding::of)
}

/// What a document's bytes were read as.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Format {
    pub encoding: Encoding,
    pub bom: bool,
}

/// Text read from bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decoded {
    pub text: String,
    pub format: Format,
}

/// Why bytes could not be read as text.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DecodeError {
    #[error("the content looks like binary data")]
    Binary,
    #[error("the content is not valid {encoding} (first bad byte at offset {offset})")]
    Invalid { encoding: Encoding, offset: usize },
}

/// Why text could not be written in an encoding.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EncodeError {
    /// `count` characters can't be written; the first is `first` at char position `position`.
    #[error("{count} character(s) cannot be written in {encoding}; the first is U+{:04X} at position {position}", u32::from(*first))]
    Unrepresentable { encoding: Encoding, first: char, position: usize, count: usize },
}

/// Bytes 0x80–0x9F in Windows-1252 (0 where the code page has none).
const CP1252_HIGH: [u16; 32] = [
    0x20AC, 0, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039, 0x0152, 0,
    0x017D, 0, 0, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x02DC, 0x2122, 0x0161, 0x203A,
    0x0153, 0, 0x017E, 0x0178,
];

/// How much of the start of a file is looked at to guess whether it is text.
pub const SNIFF_LEN: usize = 8192;

/// Whether bytes (the start of a file is enough) are probably not text: a NUL byte outside UTF-16, or many
/// control characters.
pub fn looks_binary(prefix: &[u8]) -> bool {
    let prefix = prefix.get(..SNIFF_LEN.min(prefix.len())).unwrap_or(prefix);
    if bom_of(prefix).is_some_and(|e| e != Encoding::Utf8) || utf16_without_bom(prefix).is_some() {
        return false;
    }
    if prefix.contains(&0) {
        return true;
    }
    let control =
        prefix.iter().filter(|&&b| b < 0x20 && !matches!(b, b'\n' | b'\r' | b'\t' | 0x0C | 0x1B)).count();
    !prefix.is_empty() && control * 10 > prefix.len()
}

fn bom_of(bytes: &[u8]) -> Option<Encoding> {
    [Encoding::Utf8, Encoding::Utf16Le, Encoding::Utf16Be].into_iter().find(|e| bytes.starts_with(e.bom()))
}

/// UTF-16 without a byte order mark, guessed from NUL bytes in every other place (text that is mostly ASCII).
fn utf16_without_bom(bytes: &[u8]) -> Option<Encoding> {
    let n = bytes.len().min(SNIFF_LEN) / 2;
    if n < 4 {
        return None;
    }
    let (mut even, mut odd) = (0, 0);
    for [a, b] in bytes.as_chunks::<2>().0.iter().take(n) {
        even += usize::from(*a == 0);
        odd += usize::from(*b == 0);
    }
    if odd * 10 >= n * 7 && even * 10 <= n {
        Some(Encoding::Utf16Le)
    } else if even * 10 >= n * 7 && odd * 10 <= n {
        Some(Encoding::Utf16Be)
    } else {
        None
    }
}

/// Reads bytes as text. With `encoding` given, uses it (a matching byte order mark is still recognised and
/// dropped); otherwise finds it: a byte order mark, then UTF-16 by its NUL pattern, then UTF-8. Bytes that are
/// not valid UTF-8 are an error, never guessed as another encoding: the person chooses one.
pub fn decode(bytes: &[u8], encoding: Option<Encoding>) -> Result<Decoded, DecodeError> {
    let found = bom_of(bytes);
    let (encoding, bom) = match (encoding, found) {
        (Some(e), Some(b)) if e == b => (e, true),
        (Some(e), _) => (e, false),
        (None, Some(b)) => (b, true),
        (None, None) => {
            if let Some(e) = utf16_without_bom(bytes) {
                (e, false)
            } else if looks_binary(bytes) {
                return Err(DecodeError::Binary);
            } else {
                (Encoding::Utf8, false)
            }
        }
    };
    let body = if bom { bytes.get(encoding.bom().len()..).unwrap_or_default() } else { bytes };
    let text = match encoding {
        Encoding::Utf8 => match std::str::from_utf8(body) {
            Ok(s) => s.to_owned(),
            Err(e) => {
                let offset = e.valid_up_to() + if bom { 3 } else { 0 };
                return Err(DecodeError::Invalid { encoding, offset });
            }
        },
        Encoding::Utf16Le | Encoding::Utf16Be => {
            let start = if bom { 2 } else { 0 };
            if body.len() % 2 != 0 {
                return Err(DecodeError::Invalid { encoding, offset: start + body.len() - 1 });
            }
            let units = body.as_chunks::<2>().0.iter().map(|p| match (encoding, p) {
                (Encoding::Utf16Le, [a, b]) => u16::from_le_bytes([*a, *b]),
                (_, [a, b]) => u16::from_be_bytes([*a, *b]),
            });
            let mut s = String::with_capacity(body.len() / 2);
            let mut unit = 0;
            for c in char::decode_utf16(units) {
                match c {
                    Ok(c) => {
                        s.push(c);
                        unit += c.len_utf16();
                    }
                    Err(_) => return Err(DecodeError::Invalid { encoding, offset: start + unit * 2 }),
                }
            }
            s
        }
        Encoding::Latin1 => body.iter().map(|&b| char::from(b)).collect(),
        Encoding::Windows1252 => {
            let mut s = String::with_capacity(body.len());
            for (i, &b) in body.iter().enumerate() {
                let c = if (0x80..0xA0).contains(&b) {
                    let code = CP1252_HIGH.get(usize::from(b - 0x80)).copied().unwrap_or(0);
                    match char::from_u32(u32::from(code)) {
                        Some(c) if code != 0 => c,
                        _ => return Err(DecodeError::Invalid { encoding, offset: i }),
                    }
                } else {
                    char::from(b)
                };
                s.push(c);
            }
            s
        }
    };
    Ok(Decoded { text, format: Format { encoding, bom } })
}

/// The text as UTF-8, replacing what is invalid. Only for a read-only preview of bytes that failed to decode:
/// the preview says so and can never be saved.
pub fn decode_lossy_preview(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn encode_char(encoding: Encoding, c: char, out: &mut Vec<u8>) -> bool {
    match encoding {
        Encoding::Utf8 => {
            let mut buf = [0; 4];
            out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
        }
        Encoding::Utf16Le | Encoding::Utf16Be => {
            let mut buf = [0; 2];
            for u in c.encode_utf16(&mut buf) {
                out.extend_from_slice(&if encoding == Encoding::Utf16Le {
                    u.to_le_bytes()
                } else {
                    u.to_be_bytes()
                });
            }
        }
        Encoding::Latin1 => match u8::try_from(u32::from(c)) {
            Ok(b) => out.push(b),
            Err(_) => return false,
        },
        Encoding::Windows1252 => {
            let code = u32::from(c);
            if code < 0x80 || (0xA0..0x100).contains(&code) {
                out.push(code as u8);
            } else if let Some(i) = CP1252_HIGH.iter().position(|&h| h != 0 && u32::from(h) == code) {
                out.push(0x80 + i as u8);
            } else {
                return false;
            }
        }
    }
    true
}

/// Writes text as bytes, with a byte order mark when `format.bom` (and the encoding has one). A character the
/// encoding can't hold is an error: nothing is replaced.
pub fn encode(text: &Text, format: Format) -> Result<Vec<u8>, EncodeError> {
    let encoding = format.encoding;
    let mut out = Vec::with_capacity(text.len_bytes() + 3);
    if format.bom {
        out.extend_from_slice(encoding.bom());
    }
    if encoding == Encoding::Utf8 {
        for chunk in text.rope().chunks() {
            out.extend_from_slice(chunk.as_bytes());
        }
        return Ok(out);
    }
    let mut bad: Option<(char, usize)> = None;
    let mut count = 0;
    for (i, c) in text.rope().chars().enumerate() {
        if !encode_char(encoding, c, &mut out) {
            count += 1;
            bad.get_or_insert((c, i));
        }
    }
    match bad {
        Some((first, position)) => Err(EncodeError::Unrepresentable { encoding, first, position, count }),
        None => Ok(out),
    }
}

/// Whether every character of the text can be written in `encoding`.
pub fn can_encode(text: &Text, encoding: Encoding) -> Result<(), EncodeError> {
    encode(text, Format { encoding, bom: false }).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round(bytes: &[u8]) {
        let d = decode(bytes, None).expect("decodes");
        let back = encode(&Text::from(d.text.as_str()), d.format).expect("encodes");
        assert_eq!(back, bytes);
    }

    #[test]
    fn every_unicode_format_round_trips() {
        round("plain ascii\r\nline\n".as_bytes());
        round("\u{FEFF}com BOM, açúcar 漢字 😀\r\n".as_bytes());
        let mut le = vec![0xFF, 0xFE];
        let mut be = vec![0xFE, 0xFF];
        for u in "olá 😀\r\nmundo".encode_utf16() {
            le.extend_from_slice(&u.to_le_bytes());
            be.extend_from_slice(&u.to_be_bytes());
        }
        round(&le);
        round(&be);
        assert_eq!(decode(&le, None).expect("le").format, Format { encoding: Encoding::Utf16Le, bom: true });
    }

    #[test]
    fn utf16_without_bom_is_recognised() {
        let mut le = Vec::new();
        for u in "hello world, this is text".encode_utf16() {
            le.extend_from_slice(&u.to_le_bytes());
        }
        let d = decode(&le, None).expect("decodes");
        assert_eq!(d.format, Format { encoding: Encoding::Utf16Le, bom: false });
        assert_eq!(d.text, "hello world, this is text");
    }

    #[test]
    fn invalid_utf8_is_an_error_not_a_guess() {
        let e = decode(b"caf\xe9 au lait", None).expect_err("not utf-8");
        assert_eq!(e, DecodeError::Invalid { encoding: Encoding::Utf8, offset: 3 });
        let d = decode(b"caf\xe9", Some(Encoding::Latin1)).expect("latin-1");
        assert_eq!(d.text, "café");
        let d = decode(b"\x80 \x93q\x94", Some(Encoding::Windows1252)).expect("cp1252");
        assert_eq!(d.text, "€ “q”");
        assert!(decode(b"\x81", Some(Encoding::Windows1252)).is_err());
    }

    #[test]
    fn binary_is_detected() {
        assert_eq!(decode(b"\x7fELF\x02\x01\x01\0\0\0\0", None), Err(DecodeError::Binary));
        assert!(looks_binary(&[0, 1, 2, 3, 4, 5, 6, 7]));
        assert!(!looks_binary(b"just text\n"));
    }

    #[test]
    fn unrepresentable_characters_are_never_replaced() {
        let t = Text::from("ok € and 漢 and 😀");
        let e = encode(&t, Format { encoding: Encoding::Latin1, bom: false }).expect_err("can't");
        assert_eq!(
            e,
            EncodeError::Unrepresentable { encoding: Encoding::Latin1, first: '€', position: 3, count: 3 }
        );
        let e = encode(&t, Format { encoding: Encoding::Windows1252, bom: false }).expect_err("can't");
        assert!(matches!(e, EncodeError::Unrepresentable { first: '漢', count: 2, .. }));
    }

    #[test]
    fn line_endings_are_counted_and_converted() {
        let t = Text::from("a\r\nb\r\nc\nd");
        let n = LineEndings::count(&t);
        assert_eq!(n, LineEndings { lf: 1, crlf: 2, cr: 0 });
        assert!(n.mixed());
        assert_eq!(n.dominant(LineEnding::Lf), LineEnding::CrLf);
        assert_eq!(convert_line_endings(&t, LineEnding::Lf), "a\nb\nc\nd");
        assert_eq!(LineEndings::default().dominant(LineEnding::Cr), LineEnding::Cr);
    }
}
