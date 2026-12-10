// SPDX-License-Identifier: GPL-3.0-only
//! Text and bytes built up piece by piece without leaving copies behind. A buffer that has to grow is moved
//! to a larger one, and the allocator keeps the old one as it was: here it is wiped before it is let go.
//! For what may hold a secret a server printed, on its way to being cleaned (ADR 0010).

use zeroize::Zeroize;

/// Adds `more` to the end of `to`; when it has to grow, the old buffer is wiped.
pub fn extend(to: &mut Vec<u8>, more: &[u8]) {
    extend_within(to, more, usize::MAX);
}

/// As [`extend`], never past `most` bytes: `false`, and nothing added, when `more` doesn't fit. A buffer that has
/// to grow is never given room past `most`.
pub fn extend_within(to: &mut Vec<u8>, more: &[u8], most: usize) -> bool {
    let need = to.len().saturating_add(more.len());
    if need > most {
        return false;
    }
    if need > to.capacity() {
        let mut bigger = Vec::with_capacity(need.max(to.capacity().saturating_mul(2)).min(most));
        bigger.extend_from_slice(to);
        bigger.extend_from_slice(more);
        std::mem::replace(to, bigger).zeroize();
        return true;
    }
    to.extend_from_slice(more);
    true
}

/// Adds `more` to the end of `to`; when it has to grow, the old buffer is wiped.
pub fn push_str(to: &mut String, more: &str) {
    let need = to.len().saturating_add(more.len());
    if need > to.capacity() {
        let mut bigger = String::with_capacity(need.max(to.capacity().saturating_mul(2)));
        bigger.push_str(to);
        bigger.push_str(more);
        std::mem::replace(to, bigger).zeroize();
        return;
    }
    to.push_str(more);
}

/// Adds one character to the end of `to`; when it has to grow, the old buffer is wiped.
pub fn push(to: &mut String, c: char) {
    push_str(to, c.encode_utf8(&mut [0; 4]));
}

/// What `shown` writes, at the size it ends up: counted first, then written into a buffer of that size. Should
/// it write more the second time, the buffer that grows is wiped as it does.
pub fn shown(text: &dyn std::fmt::Display) -> zeroize::Zeroizing<String> {
    use std::fmt::Write;
    /// Counts what would be written.
    struct Count(usize);
    impl Write for Count {
        fn write_str(&mut self, s: &str) -> std::fmt::Result {
            self.0 = self.0.saturating_add(s.len());
            Ok(())
        }
    }
    /// Writes, wiping a buffer that has to grow.
    struct Fill(zeroize::Zeroizing<String>);
    impl Write for Fill {
        fn write_str(&mut self, s: &str) -> std::fmt::Result {
            push_str(&mut self.0, s);
            Ok(())
        }
    }
    let mut count = Count(0);
    let _ = write!(count, "{text}");
    let mut out = Fill(zeroize::Zeroizing::new(String::with_capacity(count.0)));
    let _ = write!(out, "{text}");
    out.0
}

/// The text in `bytes`, each run of what isn't UTF-8 shown as U+FFFD (as `String::from_utf8_lossy` does),
/// made in one buffer of the size it ends up, so no copy is left behind as it grows.
pub fn lossy(bytes: &[u8]) -> String {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_string();
    }
    let size = bytes
        .utf8_chunks()
        .map(|c| c.valid().len() + if c.invalid().is_empty() { 0 } else { '\u{fffd}'.len_utf8() })
        .sum();
    let mut text = String::with_capacity(size);
    for chunk in bytes.utf8_chunks() {
        text.push_str(chunk.valid());
        if !chunk.invalid().is_empty() {
            text.push('\u{fffd}');
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn growing_keeps_everything_in_order() {
        let mut b = Vec::with_capacity(2);
        for part in [&b"ab"[..], b"cde", b"", b"fghijklmnop"] {
            extend(&mut b, part);
        }
        assert_eq!(b, b"abcdefghijklmnop");
        let mut s = String::with_capacity(1);
        for part in ["ab", "cdé", "", "fghijklmnop"] {
            push_str(&mut s, part);
        }
        push(&mut s, '→');
        assert_eq!(s, "abcdéfghijklmnop→");
    }

    #[test]
    fn growing_takes_a_buffer_of_its_own() {
        // A buffer that was full is replaced, not stretched in place, so the old one could be wiped.
        let mut b = Vec::with_capacity(4);
        extend(&mut b, b"abcd");
        let before = b.as_ptr();
        extend(&mut b, b"e");
        assert_ne!(before, b.as_ptr());
        assert!(b.capacity() >= 8);
    }

    #[test]
    fn growing_within_a_limit_stops_at_it() {
        let mut b = Vec::with_capacity(4);
        assert!(extend_within(&mut b, b"abcd", 10));
        assert!(extend_within(&mut b, b"efg", 10));
        assert!(b.capacity() <= 10, "never more room than the limit");
        assert!(!extend_within(&mut b, b"hijk", 10), "past the limit");
        assert_eq!(b, b"abcdefg", "nothing added past it");
        assert!(extend_within(&mut b, b"hij", 10));
        assert_eq!(b, b"abcdefghij");
    }

    #[test]
    fn what_isn_t_text_reads_as_lossy_does() {
        for bytes in [&b"plain"[..], b"a\xffb", b"\xff\xfe", b"caf\xc3", b"\xe2\x82x\xf0\x9f\x98\x80"] {
            let ours = lossy(bytes);
            assert_eq!(ours, String::from_utf8_lossy(bytes), "{bytes:?}");
            // Made in one go: no room left over that a copy would need.
            assert_eq!(ours.capacity(), ours.len(), "{bytes:?}");
        }
    }

    /// Written in many small pieces, as a long error message from the system may be.
    struct Pieces(&'static str);
    impl std::fmt::Display for Pieces {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            for (i, word) in self.0.split(' ').enumerate() {
                write!(f, "{}{word}", if i == 0 { "" } else { " " })?;
            }
            Ok(())
        }
    }

    #[test]
    fn text_shown_is_written_at_its_final_size() {
        let said = Pieces(
            "the server said the password is hunter2 and then a great deal more after that, on and on",
        );
        let ours = shown(&said);
        assert_eq!(*ours, said.to_string());
        // Never grown on the way, so no copy of it is left behind.
        assert_eq!(ours.capacity(), ours.len());
        assert_eq!(*shown(&""), "");
    }
}
