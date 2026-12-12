// SPDX-License-Identifier: GPL-3.0-only
//! Finding a sequence exactly as it is, read once from front to back (Knuth–Morris–Pratt): the time grows with
//! what is searched, not with how much of it nearly matches, and nothing read has to be kept.

/// What to find.
pub(crate) struct Needle<T> {
    items: Vec<T>,
    /// For each length matched, the longest shorter one that also ends there.
    back: Vec<u32>,
}

impl<T: PartialEq> Needle<T> {
    pub fn new(items: Vec<T>) -> Self {
        let mut needle = Self { back: vec![0; items.len()], items };
        let mut n = 0;
        for i in 1..needle.items.len() {
            n = needle.items.get(i).map_or(0, |item| needle.step(n, item));
            if let Some(b) = needle.back.get_mut(i) {
                *b = n as u32;
            }
        }
        needle
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// How much is matched after `item`, with `n` matched before it. All of it when that is [`Self::len`]; then
    /// go on with [`Self::overlap`].
    pub fn step(&self, mut n: usize, item: &T) -> usize {
        loop {
            if self.items.get(n) == Some(item) {
                return n + 1;
            }
            if n == 0 {
                return 0;
            }
            n = self.back.get(n - 1).map_or(0, |b| *b as usize);
        }
    }

    /// How much of the next match the end of a whole one already is.
    pub fn overlap(&self) -> usize {
        self.back.last().map_or(0, |b| *b as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_what_a_plain_search_does() {
        let hay = b"aaabaabaaabaaab";
        for needle in [&b"aab"[..], b"aaab", b"abaa", b"b", b"c", b"aaabaabaaabaaab"] {
            let k = Needle::new(needle.to_vec());
            let mut n = 0;
            let mut found = Vec::new();
            for (i, b) in hay.iter().enumerate() {
                n = k.step(n, b);
                if n == k.len() {
                    found.push(i + 1 - n);
                    n = k.overlap();
                }
            }
            let plain: Vec<usize> =
                (0..hay.len()).filter(|&i| hay.get(i..).is_some_and(|h| h.starts_with(needle))).collect();
            assert_eq!(found, plain);
        }
    }
}
