// SPDX-License-Identifier: GPL-3.0-only
//! The fuzzy matcher behind the command palette and every search box.
//!
//! A query fits when its letters appear in order. Letters at the start of words and letters in a row count
//! more; gaps count against. A query with capitals is case-sensitive. Words separated by spaces must all fit.

/// A query, prepared for matching many texts.
#[derive(Clone, Debug)]
pub struct Pattern {
    words: Vec<Vec<char>>,
    case_sensitive: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match {
    pub score: i64,
    /// Which characters matched (counted in characters, in order), for highlighting.
    pub indices: Vec<usize>,
}

const HIT: i32 = 16;
const WORD_START: i32 = 10;
const CAMEL: i32 = 8;
const IN_A_ROW: i32 = 8;
const FIRST: i32 = 6;
const GAP_START: i32 = -3;
const GAP_MORE: i32 = -1;
/// "Cannot be reached"; far from the edge so adding to it stays in range.
const NO: i32 = i32::MIN / 2;
/// Only this much of a text is matched.
const LONGEST: usize = 512;

/// How much a letter is worth because of where it stands.
fn bonus(before: Option<char>, here: char) -> i32 {
    match before {
        None => WORD_START + FIRST,
        Some(b) if !b.is_alphanumeric() && here.is_alphanumeric() => WORD_START,
        Some(b) if b.is_lowercase() && here.is_uppercase() => CAMEL,
        Some(b) if !b.is_numeric() && here.is_numeric() => CAMEL,
        Some(_) => 0,
    }
}

fn fold(c: char) -> char {
    if c.is_ascii() { c.to_ascii_lowercase() } else { c.to_lowercase().next().unwrap_or(c) }
}

/// Room to work in, kept between texts.
#[derive(Default)]
struct Space {
    /// Each character of the text, folded, with its bonus.
    text: Vec<(char, i32)>,
    /// Best score ending exactly here, for the current and previous letters of the query.
    end: Vec<i32>,
    previous_end: Vec<i32>,
    /// For finding the indices: the score table, one row per letter of the query.
    rows: Vec<Vec<i32>>,
}

impl Pattern {
    pub fn new(query: &str) -> Self {
        let case_sensitive = query.chars().any(char::is_uppercase);
        let prepare = |word: &str| word.chars().map(|c| if case_sensitive { c } else { fold(c) }).collect();
        Self { words: query.split_whitespace().map(prepare).collect(), case_sensitive }
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    /// How well `text` fits; None when it does not. An empty query fits everything equally.
    pub fn score(&self, text: &str) -> Option<i64> {
        self.score_in(text, &mut Space::default())
    }

    fn score_in(&self, text: &str, space: &mut Space) -> Option<i64> {
        if self.words.is_empty() {
            return Some(0);
        }
        if !self.words.iter().all(|word| self.in_order(word, text)) {
            return None;
        }
        self.load(text, space);
        let mut total = 0;
        for word in &self.words {
            total += i64::from(fill(word, space, false)?);
        }
        // Between equal fits, the shorter text is the closer one.
        Some(total - (space.text.len() as i64) / 8)
    }

    /// The score and the matching characters.
    pub fn find(&self, text: &str) -> Option<Match> {
        let mut space = Space::default();
        let score = self.score_in(text, &mut space)?;
        let mut indices = Vec::new();
        for word in &self.words {
            fill(word, &mut space, true)?;
            indices.extend(trace(&space)?);
        }
        indices.sort_unstable();
        indices.dedup();
        Some(Match { score, indices })
    }

    /// A quick test that throws out most texts.
    fn in_order(&self, word: &[char], text: &str) -> bool {
        let mut letters = text.chars().take(LONGEST);
        let same = |c: char, want: char| if self.case_sensitive { c == want } else { fold(c) == want };
        word.iter().all(|want| letters.any(|c| same(c, *want)))
    }

    fn load(&self, text: &str, space: &mut Space) {
        space.text.clear();
        let mut before = None;
        for c in text.chars().take(LONGEST) {
            space.text.push((if self.case_sensitive { c } else { fold(c) }, bonus(before, c)));
            before = Some(c);
        }
    }
}

/// Fill the score table for one word and give the best score. Rows are kept only when `keep` is set.
fn fill(word: &[char], space: &mut Space, keep: bool) -> Option<i32> {
    let size = space.text.len();
    space.rows.clear();
    let mut best = NO;
    for (row, want) in word.iter().enumerate() {
        std::mem::swap(&mut space.end, &mut space.previous_end);
        space.end.clear();
        // Best way to have matched the letters so far with a gap before this character.
        let mut gapped = NO;
        let mut diagonal = NO; // the previous row, one character back
        best = NO;
        let mut previous = space.previous_end.iter().copied();
        for (letter, bonus) in &space.text {
            let above = if row == 0 { NO } else { previous.next().unwrap_or(NO) };
            let score = if letter == want {
                let start = match row {
                    0 => *bonus,
                    // A letter in a row is worth at least that, or the start of a word if that is more.
                    _ => (diagonal + IN_A_ROW.max(*bonus)).max(gapped + bonus),
                };
                if start > NO / 2 { start + HIT } else { NO }
            } else {
                NO
            };
            space.end.push(score);
            best = best.max(score);
            gapped = (gapped + GAP_MORE).max(diagonal + GAP_START).max(NO);
            diagonal = above;
        }
        if best == NO {
            return None;
        }
        if keep {
            space.rows.push(space.end.clone());
        }
    }
    debug_assert_eq!(space.end.len(), size);
    Some(best)
}

/// Walk back through the kept rows: which character each letter of the word used.
fn trace(space: &Space) -> Option<Vec<usize>> {
    let mut used = Vec::with_capacity(space.rows.len());
    let last = space.rows.last()?;
    let best = last.iter().max()?;
    let mut at = last.iter().position(|s| s == best)?;
    used.push(at);
    for (row, above) in space.rows.iter().zip(space.rows.iter().skip(1)).rev() {
        let score = *above.get(at)? - HIT;
        let bonus = space.text.get(at)?.1;
        // Undo one step of `fill`: either the letter just before, or the gap that leads to this score.
        let beside = at.checked_sub(1).and_then(|n| row.get(n)).copied().unwrap_or(NO);
        at = if beside > NO / 2 && beside + IN_A_ROW.max(bonus) == score {
            at - 1
        } else {
            let gap = |n: usize| GAP_START + GAP_MORE * (at - n - 2) as i32;
            (0..at.saturating_sub(1))
                .rev()
                .find(|n| row.get(*n).is_some_and(|s| *s > NO / 2 && s + gap(*n) + bonus == score))?
        };
        used.push(at);
    }
    used.reverse();
    Some(used)
}

/// Something that can be found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item<'a> {
    pub text: &'a str,
    /// When it was last used, in seconds since 1970.
    pub last_used: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ranked {
    /// Which item.
    pub index: usize,
    pub score: i64,
    pub indices: Vec<usize>,
}

/// Extra points for things used lately.
fn recency(last_used: Option<i64>, now: i64) -> i64 {
    match last_used.map(|t| now.saturating_sub(t)) {
        Some(..3_600) => 12,
        Some(..86_400) => 9,
        Some(..604_800) => 6,
        Some(..2_592_000) => 3,
        _ => 0,
    }
}

/// The best `limit` items, best first. With an empty query: the most recently used first.
pub fn rank(query: &str, items: &[Item<'_>], now: i64, limit: usize) -> Vec<Ranked> {
    let pattern = Pattern::new(query);
    let mut space = Space::default();
    let mut found: Vec<(i64, i64, usize)> = Vec::new();
    for (index, item) in items.iter().enumerate() {
        if let Some(score) = pattern.score_in(item.text, &mut space) {
            found.push((score + recency(item.last_used, now), item.last_used.unwrap_or(i64::MIN), index));
        }
    }
    let by_best =
        |a: &(i64, i64, usize), b: &(i64, i64, usize)| (b.0, b.1).cmp(&(a.0, a.1)).then(a.2.cmp(&b.2));
    let by_recent = |a: &(i64, i64, usize), b: &(i64, i64, usize)| b.1.cmp(&a.1).then(a.2.cmp(&b.2));
    if pattern.is_empty() {
        found.sort_unstable_by(by_recent);
    } else {
        if found.len() > limit && limit > 0 {
            found.select_nth_unstable_by(limit - 1, by_best);
            found.truncate(limit);
        }
        found.sort_unstable_by(by_best);
    }
    found.truncate(limit);
    let show = |(score, _, index): (i64, i64, usize)| {
        let indices = items.get(index).and_then(|i| pattern.find(i.text)).map(|m| m.indices);
        Ranked { index, score, indices: indices.unwrap_or_default() }
    };
    found.into_iter().map(show).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn indices(query: &str, text: &str) -> Vec<usize> {
        Pattern::new(query).find(text).unwrap_or_else(|| panic!("{query} fits {text}")).indices
    }
    fn order<'a>(query: &str, texts: &[&'a str]) -> Vec<&'a str> {
        let items: Vec<_> = texts.iter().map(|text| Item { text, last_used: None }).collect();
        rank(query, &items, 0, 99).into_iter().map(|r| texts[r.index]).collect()
    }

    #[test]
    fn letters_must_appear_in_order() {
        let p = Pattern::new("osh");
        assert!(p.score("open ssh").is_some());
        assert!(p.score("hso").is_none() && p.score("").is_none() && p.score("os").is_none());
        assert_eq!(Pattern::new("").score("anything"), Some(0));
        assert_eq!(Pattern::new("  ").find("x").unwrap().indices, Vec::<usize>::new());
    }

    #[test]
    fn the_best_letters_are_chosen() {
        assert_eq!(indices("ns", "open new session"), [5, 9]);
        assert_eq!(indices("ses", "some new session"), [9, 10, 11]);
        assert_eq!(indices("ot", "openTerminal"), [0, 4]);
        assert_eq!(indices("p2", "web-prod2"), [4, 8]);
        assert_eq!(indices("éa", "xé-a"), [1, 3]);
        assert_eq!(indices("ss ne", "new session"), [0, 1, 6, 7]);
    }

    #[test]
    fn better_fits_come_first() {
        assert_eq!(
            order("prod", &["postgres old", "my-prod", "prod", "prod-db-1"])[..2],
            ["prod", "prod-db-1"]
        );
        assert_eq!(order("ns", &["instances", "New session"]), ["New session", "instances"]);
        assert_eq!(order("ot", &["robot", "openTerminal"]), ["openTerminal", "robot"]);
        assert_eq!(order("db", &["d-x-b", "adb", "db1"])[0], "db1");
        assert_eq!(order("web", &["web", "we-b", "w-e-b-x"])[0], "web");
    }

    #[test]
    fn capitals_make_it_case_sensitive() {
        assert!(Pattern::new("open").score("OPEN").is_some());
        assert!(Pattern::new("Open").score("open").is_none());
        assert!(Pattern::new("Open").score("Open it").is_some());
        assert!(Pattern::new("é").score("É").is_some());
    }

    #[test]
    fn every_word_must_fit_in_any_order() {
        let p = Pattern::new("prod db");
        assert!(p.score("db prod").is_some() && p.score("prod api").is_none());
    }

    #[test]
    fn recent_things_move_up() {
        let now = 10_000_000;
        let items = [
            Item { text: "web-1", last_used: None },
            Item { text: "web-2", last_used: Some(now - 60) },
            Item { text: "web-3", last_used: Some(now - 200_000) },
        ];
        let got = |q| rank(q, &items, now, 2).iter().map(|r| r.index).collect::<Vec<_>>();
        assert_eq!(got("web"), [1, 2]);
        assert_eq!(got(""), [1, 2]);
        assert_eq!(got("web1"), [0], "a much better fit still wins");
        assert!(rank("web", &items, now, 0).is_empty());
    }

    #[test]
    fn scores_and_indices_always_agree() {
        let mut seed = 11u32;
        let mut next = |n: u32| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 16) % n
        };
        let letters = ['a', 'b', 'A', '-', ' ', '1'];
        for _ in 0..5000 {
            let mut make = |n: u32| (0..next(n)).map(|_| letters[next(6) as usize]).collect::<String>();
            let (query, text) = (make(5), make(14));
            let p = Pattern::new(&query);
            let found = p.find(&text);
            assert_eq!(found.as_ref().map(|m| m.score), p.score(&text), "{query:?} {text:?}");
            let Some(found) = found else { continue };
            assert!(found.indices.is_sorted() && found.indices.iter().all(|i| *i < text.chars().count()));
            if p.words.len() == 1 {
                assert_eq!(found.indices.len(), p.words[0].len(), "{query:?} {text:?}");
            }
        }
    }

    #[test]
    fn ten_thousand_items_are_quick() {
        let texts: Vec<String> = (0..10_000)
            .map(|n| format!("production-{}-server-{n}.example.com", ["web", "db", "cache"][n % 3]))
            .collect();
        let items: Vec<_> = texts.iter().map(|text| Item { text, last_used: None }).collect();
        let best = (0..5)
            .map(|_| {
                let start = std::time::Instant::now();
                assert_eq!(rank("prodweb", &items, 0, 50).len(), 50);
                start.elapsed()
            })
            .min()
            .unwrap();
        println!("ranking 10,000 items took {best:?}");
        // The goal is 5 ms when optimised; tests usually run unoptimised and on busy machines.
        assert!(best.as_millis() < if cfg!(debug_assertions) { 1000 } else { 25 }, "{best:?}");
    }
}
