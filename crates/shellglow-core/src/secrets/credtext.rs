// SPDX-License-Identifier: GPL-3.0-only
//! The text of a master password or PIN (ADR 0035, ADR 0039): the form a newly chosen one is used in, and
//! every other way the same text can be written.
//!
//! Nothing here keeps a copy of what was typed outside memory that is wiped. The `unicode-normalization` crate's
//! own `nfc()` and `nfd()` keep what they are working on in buffers of theirs that nothing wipes, so only its
//! tables are used (what one character decomposes to, what two compose to, a mark's class), a character at a
//! time, and the work is done here in buffers that are wiped and never grown.

use crate::secret::Secret;
use std::collections::HashMap;
use std::sync::OnceLock;
use unicode_normalization::char::{canonical_combining_class as class, compose, decompose_canonical};
use unicode_normalization::{IsNormalized, is_nfc_quick};
use zeroize::Zeroizing;

/// Characters in memory that is wiped. Made as large as it will ever be, so no part-copy is left behind by
/// growing.
type Chars = Zeroizing<Vec<char>>;

/// The most ways of writing a new master password or PIN that are tried against one chosen with Shellglow
/// 0.1.0 (ADR 0039). Each costs a hardening, which takes seconds on purpose.
pub(super) const MOST_SPELLINGS: usize = 32;
/// The longest text, decomposed, whose ways of writing are looked for. They are found a character at a time,
/// one call inside the other: a text of any length would run out of stack, which nothing can catch.
const MOST_LENGTH: usize = 256;

/// `text` fully decomposed, its marks in canonical order (NFD).
fn decomposed(text: &str) -> Chars {
    let mut room = 0usize;
    for c in text.chars() {
        decompose_canonical(c, |_| room += 1);
    }
    let mut out = Zeroizing::new(Vec::with_capacity(room));
    for c in text.chars() {
        decompose_canonical(c, |part| out.push(part));
    }
    order(&mut out);
    out
}

/// Canonical order: within a run of marks, by class, those of the same class staying as they were.
fn order(chars: &mut [char]) {
    for at in 1..chars.len() {
        let mut j = at;
        while j > 0 {
            let (Some(&before), Some(&this)) = (chars.get(j - 1), chars.get(j)) else { break };
            if class(this) == 0 || class(before) <= class(this) {
                break;
            }
            chars.swap(j - 1, j);
            j -= 1;
        }
    }
}

/// Decomposed characters composed again (NFC), in place.
fn composed(mut chars: Chars) -> Chars {
    // Where the last starter was put, the class of the last mark kept after it, and how many are kept.
    let (mut starter, mut last, mut kept) = (None::<usize>, None::<u8>, 0usize);
    for at in 0..chars.len() {
        let Some(&c) = chars.get(at) else { break };
        let c_class = class(c);
        // A mark of the same or a higher class in between keeps the two apart.
        let joined = match starter.and_then(|s| chars.get(s).copied()) {
            Some(base) if last.is_none_or(|l| l < c_class) => compose(base, c),
            _ => None,
        };
        if let (Some(joined), Some(place)) = (joined, starter.and_then(|s| chars.get_mut(s))) {
            *place = joined;
            continue;
        }
        if c_class == 0 {
            (starter, last) = (Some(kept), None);
        } else {
            last = Some(c_class);
        }
        if let Some(place) = chars.get_mut(kept) {
            *place = c;
        }
        kept += 1;
    }
    // What is cut off is wiped with the rest when this is dropped: the buffer keeps its size.
    chars.truncate(kept);
    chars
}

fn encoded(chars: &[char]) -> Zeroizing<String> {
    let mut out = Zeroizing::new(String::with_capacity(chars.iter().map(|c| c.len_utf8()).sum()));
    out.extend(chars.iter());
    out
}

fn text(chars: &[char]) -> Secret {
    Secret::new(std::mem::take(&mut *encoded(chars)))
}

/// A newly chosen master password or PIN as it is used: Unicode NFC (ADR 0035), nothing else changed.
#[must_use]
pub fn new_credential(typed: &Secret) -> Secret {
    if is_nfc_quick(typed.expose().chars()) == IsNormalized::Yes {
        return typed.clone();
    }
    text(&composed(decomposed(typed.expose())))
}

/// What is typed, under the input rule of the credential it is tried against.
pub(super) fn ruled(typed: &Secret, nfc: bool) -> Secret {
    if nfc { new_credential(typed) } else { typed.clone() }
}

/// Every character that can be written another way, by what it decomposes to: the longest of those, and for
/// each the characters that stand for it. Nothing secret: it is the same on every computer.
struct Written {
    longest: usize,
    by: HashMap<Vec<char>, Vec<char>>,
}

fn written() -> &'static Written {
    static WRITTEN: OnceLock<Written> = OnceLock::new();
    WRITTEN.get_or_init(|| {
        let mut by: HashMap<Vec<char>, Vec<char>> = HashMap::new();
        let mut parts = Vec::new();
        for c in (0..=u32::from(char::MAX)).filter_map(char::from_u32) {
            parts.clear();
            decompose_canonical(c, |part| parts.push(part));
            if parts.as_slice() != [c] {
                by.entry(parts.clone()).or_default().push(c);
            }
        }
        Written { longest: by.keys().map(Vec::len).max().unwrap_or(0), by }
    })
}

/// Every way `chosen` can be written that is the same text to Unicode (canonically equivalent), itself among
/// them: with each accented letter as one character or as a letter and its marks, with marks that don't
/// interact in either order, and with the characters that only stand for another. None when there are more
/// than [`MOST_SPELLINGS`], or the text is longer than [`MOST_LENGTH`].
///
/// A master password or PIN chosen with Shellglow 0.1.0 is known only by the hardened form of the exact bytes
/// typed then. Whether a new one is the same text can only be told by hardening each of these and comparing.
pub(super) fn spellings(chosen: &Secret) -> Option<Vec<Secret>> {
    let d = decomposed(chosen.expose());
    if d.len() > MOST_LENGTH {
        return None;
    }
    let mut orders = Vec::new();
    let mut so_far = Zeroizing::new(Vec::with_capacity(d.len()));
    if !mark_orders(&d, &mut vec![false; d.len()], &mut so_far, &mut orders) {
        return None;
    }
    let mut out = Vec::new();
    for e in &orders {
        if !writings(e, 0, &mut so_far, &mut out) {
            return None;
        }
    }
    Some(out)
}

/// Every order the marks of `d` may have been typed in to end up as they are: within a run of marks, those of
/// one class keep their order, the others may come in any. False once there are too many.
fn mark_orders(d: &[char], used: &mut [bool], so_far: &mut Chars, out: &mut Vec<Chars>) -> bool {
    let Some(first) = used.iter().position(|u| !u) else {
        out.push(Zeroizing::new(so_far.to_vec()));
        return out.len() <= MOST_SPELLINGS;
    };
    let class_at = |i: usize| d.get(i).map_or(0, |c| class(*c));
    // A starter stays where it is; a mark may be any of its run's that no earlier one of its class waits before.
    let end = if class_at(first) == 0 {
        first + 1
    } else {
        (first..d.len()).find(|i| class_at(*i) == 0).unwrap_or(d.len())
    };
    let mut tried = Vec::new();
    for i in first..end {
        if used.get(i).copied().unwrap_or(true) || tried.contains(&class_at(i)) {
            continue;
        }
        tried.push(class_at(i));
        let Some(&c) = d.get(i) else { continue };
        if let Some(u) = used.get_mut(i) {
            *u = true;
        }
        so_far.push(c);
        let more = mark_orders(d, used, so_far, out);
        so_far.pop();
        if let Some(u) = used.get_mut(i) {
            *u = false;
        }
        if !more {
            return false;
        }
    }
    true
}

/// Every text that decomposes to exactly `e`, from `at` on: each character as it is, or the one that stands
/// for it and those after it. False once there are too many.
fn writings(e: &[char], at: usize, so_far: &mut Chars, out: &mut Vec<Secret>) -> bool {
    let Some(&c) = e.get(at) else {
        out.push(text(so_far));
        return out.len() <= MOST_SPELLINGS;
    };
    so_far.push(c);
    let more = writings(e, at + 1, so_far, out);
    so_far.pop();
    if !more {
        return false;
    }
    let written = written();
    for len in 1..=written.longest {
        let Some(part) = e.get(at..at + len) else { break };
        for stands in written.by.get(part).into_iter().flatten() {
            so_far.push(*stands);
            let more = writings(e, at + len, so_far, out);
            so_far.pop();
            if !more {
                return false;
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)] // Tests: a failure is the finding.
    use super::*;
    use unicode_normalization::UnicodeNormalization;

    fn s(v: &str) -> Secret {
        Secret::new(v)
    }

    fn check(sample: &str) {
        let nfc: String = sample.nfc().collect();
        let nfd: String = sample.nfd().collect();
        assert_eq!(new_credential(&s(sample)).expose(), nfc, "{:?}", sample.escape_unicode().to_string());
        let ours: String = decomposed(sample).iter().collect();
        assert_eq!(ours, nfd, "{:?}", sample.escape_unicode().to_string());
    }

    /// The normalising done here in wiped memory gives what the crate's own gives: for every character there
    /// is, alone and among marks, and for made-up runs of the characters that are hardest to get right.
    #[test]
    fn nfc_and_nfd_made_here_are_the_crate_s() {
        let mut sample = String::new();
        for c in (0..=u32::from(char::MAX)).filter_map(char::from_u32) {
            for around in
                [("", ""), ("a", "\u{301}"), ("\u{323}", "\u{307}\u{323}"), ("\u{1100}", "\u{11a8}")]
            {
                sample.clear();
                sample.push_str(around.0);
                sample.push(c);
                sample.push_str(around.1);
                check(&sample);
            }
        }
        // Starters that compose, marks of several classes, Hangul parts, a letter with two marks, a blocked mark.
        let pool: Vec<char> = "aeo\u{e9}\u{1eb7}\u{301}\u{300}\u{323}\u{307}\u{328}\u{327}\u{308}\u{5b0}\u{5b1}\
                               \u{1100}\u{1161}\u{11a8}\u{ac00}\u{ac01}\u{915}\u{93c}\u{958}\u{212b}\u{3a9}\u{2126}\
                               \u{bc6}\u{bbe}\u{bca}\u{f71}\u{f72}\u{f73}\u{1e0b}\u{1e0d}"
            .chars()
            .collect();
        let mut seed = 0x2545_f491_4f6c_dd1d_u64;
        for _ in 0..200_000 {
            sample.clear();
            for _ in 0..1 + (seed >> 60) {
                seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                sample.push(pool[usize::try_from(seed >> 33).unwrap() % pool.len()]);
            }
            check(&sample);
        }
    }

    /// Nothing typed is ever copied by a buffer that grows: each is made as large as it will be.
    #[test]
    fn the_buffers_a_credential_passes_through_never_grow() {
        let typed = "cafe\u{301} \u{1eb7}\u{1100}\u{1161}\u{11a8} e\u{323}\u{307}\u{301}";
        let d = decomposed(typed);
        let (room, at) = (d.capacity(), d.as_ptr());
        assert_eq!(room, d.len());
        let c = composed(d);
        assert_eq!((c.capacity(), c.as_ptr()), (room, at), "composed where it was");
        assert_eq!(encoded(&c).capacity(), encoded(&c).len());
    }

    fn all(chosen: &str) -> Vec<String> {
        let mut all: Vec<String> =
            spellings(&s(chosen)).unwrap().iter().map(|s| s.expose().escape_unicode().to_string()).collect();
        all.sort();
        all
    }

    fn escaped(texts: &[&str]) -> Vec<String> {
        let mut all: Vec<String> = texts.iter().map(|t| t.escape_unicode().to_string()).collect();
        all.sort();
        all
    }

    #[test]
    fn every_way_of_writing_the_same_text_is_found() {
        assert_eq!(all("plain 123"), escaped(&["plain 123"]));
        assert_eq!(
            all("\u{ea}\u{ea}"),
            escaped(&["\u{ea}\u{ea}", "e\u{302}\u{ea}", "\u{ea}e\u{302}", "e\u{302}e\u{302}"])
        );
        // The acute accent has a second character of its own, which only stands for it.
        assert_eq!(all("\u{e9}"), escaped(&["\u{e9}", "e\u{301}", "e\u{341}"]));
        // A character that only stands for another: the Kelvin sign for K, the ohm sign for omega.
        assert_eq!(
            all("K\u{3a9}"),
            escaped(&["K\u{3a9}", "\u{212a}\u{3a9}", "K\u{2126}", "\u{212a}\u{2126}"])
        );
        // Two marks that don't interact come in either order, with or without the composed letter of either.
        assert_eq!(
            all("\u{1e0d}\u{307}"),
            escaped(&["\u{1e0d}\u{307}", "\u{1e0b}\u{323}", "d\u{323}\u{307}", "d\u{307}\u{323}"])
        );
        // A Hangul syllable, or its parts.
        assert_eq!(all("\u{ac01}"), escaped(&["\u{ac01}", "\u{ac00}\u{11a8}", "\u{1100}\u{1161}\u{11a8}"]));
        // Each of them is the same text, and no two are the same.
        for chosen in ["\u{e9}\u{e9}", "K\u{3a9}", "\u{1e0d}\u{307}", "\u{ac01}", "\u{1eb7}x\u{f4}"] {
            let found = spellings(&s(chosen)).unwrap();
            for one in &found {
                assert_eq!(new_credential(one).expose(), new_credential(&s(chosen)).expose());
            }
            let mut apart: Vec<&str> = found.iter().map(Secret::expose).collect();
            apart.sort_unstable();
            apart.dedup();
            assert_eq!(apart.len(), found.len());
        }
    }

    /// The ways are found one call inside the other, a character at a time: a text of any length is not
    /// gone into, whatever it is made of.
    #[test]
    fn a_text_too_long_to_go_through_is_not_listed() {
        assert_eq!(all(&"a".repeat(MOST_LENGTH)).len(), 1);
        assert!(spellings(&s(&"a".repeat(MOST_LENGTH + 1))).is_none());
        // Counted as it is gone through, decomposed: each of these is two.
        assert!(spellings(&s(&"\u{e9}".repeat(MOST_LENGTH / 2 + 1))).is_none());
        assert!(spellings(&s(&"a".repeat(2_000_000))).is_none());
    }

    #[test]
    fn too_many_ways_of_writing_are_not_listed() {
        assert_eq!(spellings(&s("\u{ea}\u{eb}\u{e7}\u{e3}\u{fb}")).unwrap().len(), MOST_SPELLINGS);
        assert!(spellings(&s("\u{ea}\u{eb}\u{e7}\u{e3}\u{fb}\u{f4}")).is_none());
        assert!(spellings(&s("\u{e9}\u{e8}\u{e1}\u{e0}")).is_none(), "three ways each");
    }
}
