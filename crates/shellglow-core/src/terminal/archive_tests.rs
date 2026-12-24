// SPDX-License-Identifier: GPL-3.0-only
//! With old lines compacted, everything a terminal shows and says is what it is without (ADR 0059).

use super::render::{Overlay, Renderer};
use super::*;
use alacritty_terminal::grid::GridCell;

/// Numbers that look random and are the same at every run.
struct Dice(u64);
impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % sides as u64) as usize
    }
}

/// Two terminals given the same output: one left alone, one that compacts whenever it can.
struct Both {
    plain: Terminal,
    small: Terminal,
}

impl Both {
    fn new(cols: usize, scrollback: usize) -> Self {
        let make = || Terminal::new(cols, 8, TermOptions { scrollback, ..TermOptions::default() });
        Self { plain: make(), small: make() }
    }
    fn feed(&mut self, s: &str) {
        self.each(|t| t.feed(s.as_bytes()));
        self.compact();
    }
    fn compact(&mut self) {
        while self.small.compact(20) {}
    }
    fn each(&mut self, f: impl Fn(&mut Terminal)) {
        f(&mut self.plain);
        f(&mut self.small);
    }
    fn same<T: PartialEq + std::fmt::Debug>(&self, what: &str, f: impl Fn(&Terminal) -> T) -> T {
        let (a, b) = (f(&self.plain), f(&self.small));
        assert!(a == b, "{what}:\n{a:?}\n{b:?}");
        a
    }
    /// Every row, cell by cell.
    fn check(&self, what: &str) {
        self.check_but(what, false);
    }
    /// The same, `but` for blanks at the end of a line: made narrower, the grid loses a tab there, and an
    /// archive does not.
    fn check_but(&self, what: &str, but: bool) {
        assert!(!self.small.archive.is_empty(), "{what}: nothing was compacted");
        self.same(&format!("{what}: history"), Terminal::history);
        self.same(&format!("{what}: offset"), Terminal::offset);
        for l in self.plain.oldest().0..self.plain.size.rows as i32 {
            let look = |t: &Terminal| {
                let row = t.row(Line(l));
                let end = row[..].iter().rposition(|c| !c.is_empty()).map_or(0, |i| i + 1);
                let end = if but { end } else { row.len() };
                row[..]
                    .iter()
                    .take(end)
                    .map(|c| {
                        let mut c = c.clone();
                        if c.flags.contains(Flags::LEADING_WIDE_CHAR_SPACER) {
                            // Never drawn, and made anew when a line is wrapped.
                            c = Cell {
                                flags: c.flags & (Flags::LEADING_WIDE_CHAR_SPACER | Flags::WRAPLINE),
                                ..Cell::default()
                            };
                        }
                        c
                    })
                    .collect::<Vec<Cell>>()
            };
            self.same(&format!("{what}: line {l}"), look);
        }
        self.same(&format!("{what}: text"), |t| {
            let text = t.all_text();
            if but { text.lines().map(str::trim_end).collect::<Vec<_>>().join("\n") } else { text }
        });
    }
}

/// Output of every kind: colours, links, wide and combining characters, tabs, long lines, cursor moves.
fn noise(d: &mut Dice, lines: usize) -> String {
    let mut s = String::new();
    for i in 0..lines {
        match d.roll(16) {
            0 => s += &format!("\x1b[3{}mcolour {i}\x1b[0m plain", d.roll(8)),
            1 => s += &format!("\x1b[48;2;{};2;3m\x1b[K back \x1b[1;4mbold\x1b[0m", d.roll(255)),
            2 => s += &"漢字 wide ".repeat(d.roll(9)),
            3 => s += &format!("x{} 漢漢漢漢漢漢漢漢漢漢漢漢漢漢漢漢漢漢漢漢漢漢漢", "y".repeat(d.roll(40))),
            4 => s += "e\u{301}a\u{308} combining o\u{302}",
            5 => {
                s += &format!(
                    "\x1b]8;id=l{i};https://a.example/{}\x1b\\link {i}\x1b]8;;\x1b\\ after",
                    d.roll(9)
                )
            }
            6 => s += &format!("a\tb\t\tc{i}\t"),
            7 => s += &format!("long {}", "word (in) ".repeat(d.roll(60))),
            8 => {}
            9 => s += &format!("{i}          trailing          "),
            10 => s += "\x1b[4:3m\x1b[58;5;9munder\x1b[0m \x1b[7mturned\x1b[27m\x1b[41m   \x1b[0m",
            11 => s += &format!("over\r{i}\x1b[5C漢\x1b[2D!"),
            12 => s += &format!("\x1b[{}G漢\x1b[{}Gz", 30 + d.roll(12), 1 + d.roll(40)),
            13 => s += &format!("\x1b[38;5;{}m{}\x1b[m", d.roll(256), "=".repeat(d.roll(90))),
            _ => s += &format!("needle {i} in [brackets {}]", d.roll(1000)),
        }
        s += "\r\n";
    }
    s
}

#[test]
fn ordinary_runs_stop_at_styles_links_and_wide_cells() {
    let mut b = Both::new(80, 5000);
    let line = concat!(
        "a long run of ordinary text \x1b[32mgreen text\x1b[0m ",
        "\x1b]8;id=sample;https://example.org\x1b\\link\x1b]8;;\x1b\\ ",
        "e\u{301} \u{6f22} more ordinary text \x1b[1m   \x1b[0m\r\n",
    );
    b.feed(&line.repeat(1200));
    b.check("styled blanks and runs");
    b.each(|t| t.resize(32, 8));
    b.check("rewrapped runs");
}

#[test]
fn compacted_lines_come_back_cell_by_cell() {
    for seed in 1..=6 {
        let mut b = Both::new(40, 100_000);
        let mut d = Dice(seed * 7919);
        for _ in 0..4 {
            b.feed(&noise(&mut d, 900));
        }
        b.check(&format!("seed {seed}"));
    }
}

#[test]
fn a_new_width_wraps_compacted_lines_as_it_wraps_the_others() {
    for seed in 1..=6 {
        let mut b = Both::new(40, 100_000);
        let mut d = Dice(seed * 104_729);
        b.feed(&noise(&mut d, 3000));
        for cols in [23, 97] {
            b.each(|t| t.resize(cols, 11));
            b.check_but(&format!("seed {seed}, {cols} columns"), true);
        }
    }
}

#[test]
fn finding_goes_over_compacted_lines() {
    let mut b = Both::new(40, 100_000);
    b.feed(&noise(&mut Dice(5), 4000));
    for (text, regex) in [
        ("needle 1", false),
        ("NEEDLE 10", false),
        ("漢字 wide 漢", false),
        ("plain ", false),
        ("漢漢漢", false),
        (r"word \(in\) word", true),
        ("[0-9]{4} in", true),
    ] {
        let (mut n, mut m) = (0, 0);
        for (t, n) in [(&mut b.plain, &mut n), (&mut b.small, &mut m)] {
            *n = t.search(text, regex, false).unwrap();
        }
        assert_eq!(n, m, "{text}");
        assert!(n > 10, "{text}: {n}");
        b.same(text, |t| t.matches.clone());
        for _ in 0..n + 1 {
            b.each(|t| {
                t.search_step(true);
            });
            b.same(text, |t| (t.offset(), t.focus, t.row_text(0)));
        }
    }
}

#[test]
fn selecting_and_copying_goes_over_compacted_lines() {
    let mut b = Both::new(40, 100_000);
    b.feed(&noise(&mut Dice(11), 3000));
    let mut d = Dice(99);
    for i in 0..400 {
        let kind = [SelectKind::Character, SelectKind::Word, SelectKind::Line, SelectKind::Block][i % 4];
        let history = b.plain.history();
        // Now and then across the place where compacted lines end.
        let near = if i % 3 == 0 { b.small.term.grid().history_size() } else { d.roll(history) };
        let (from, to) = ((near + d.roll(9)).min(history), near.saturating_sub(d.roll(30)));
        let (c1, r1, h1, c2, r2, h2) =
            (d.roll(40), d.roll(8), d.roll(2) == 0, d.roll(40), d.roll(8), d.roll(2) == 0);
        b.each(|t| {
            t.scroll_to_offset(from);
            t.select_start(c1, r1, h1, kind);
        });
        b.same(&format!("{i} {kind:?} start"), |t| (t.selected_text(), t.has_selection()));
        b.each(|t| {
            t.scroll_to_offset(to);
            t.select_update(c2, r2, h2);
        });
        b.same(&format!("{i} {kind:?}"), |t| (t.selected_text(), t.has_selection()));
        b.same(&format!("{i} {kind:?} cells"), |t| t.selection());
    }
    b.each(Terminal::select_all);
    b.same("all", Terminal::selected_text);
    // It stays on the same text while output arrives and more is compacted, whichever way it was dragged.
    for back in [false, true] {
        b.each(|t| {
            t.scroll_to_offset(30);
            t.select_start(3, if back { 6 } else { 1 }, false, SelectKind::Character);
            t.select_update(20, if back { 1 } else { 6 }, true);
        });
        let before = b.same("marked", Terminal::selected_text);
        assert!(before.is_some());
        b.feed(&"more\r\n".repeat(1500));
        assert!(b.small.pick.is_some_and(|p| p.far), "it is in compacted lines now");
        assert_eq!(b.same("still marked", Terminal::selected_text), before);
        b.each(Terminal::select_clear);
        b.same("cleared", Terminal::has_selection);
    }
}

#[test]
fn the_picture_is_the_same_wherever_the_view_is() {
    let mut b = Both::new(40, 100_000);
    b.feed(&noise(&mut Dice(21), 2600));
    let overlay = Overlay { focused: true, cursor_on: true, bold_is_bright: false };
    let renderer = || Renderer::new(13.0, 1.0, theme::default_theme(), None).unwrap();
    let mut draw = [renderer(), renderer()];
    b.each(|t| {
        t.search("needle", false, false).unwrap();
        t.select_all();
    });
    for offset in [0, 10, 25, 900, 1800, b.plain.history()] {
        b.each(|t| t.scroll_to_offset(offset));
        let [p, q] = &mut draw;
        let (x, y) = (p.paint(&mut b.plain, overlay), q.paint(&mut b.small, overlay));
        assert_eq!(x.len(), y.len(), "{offset}");
        for (x, y) in x.iter().zip(&y) {
            assert!(x.row == y.row && x.rgb == y.rgb, "row {} at {offset}", x.row);
        }
        for row in 0..8 {
            b.same("link", |t| t.link_at(2, row));
            b.same("line", |t| t.wrapped_row_text(row, 4096));
        }
    }
}

#[test]
fn scrolled_back_the_view_stays_on_its_text() {
    let mut b = Both::new(40, 4000);
    b.feed(&noise(&mut Dice(31), 1500));
    b.each(|t| t.scroll_to_offset(1200));
    for i in 0..30 {
        b.feed(&noise(&mut Dice(i + 1), 60));
        b.same(&format!("step {i}"), |t| {
            (t.offset(), t.history(), (0..8).map(|r| t.row_text(r)).collect::<Vec<_>>())
        });
    }
    // Well past the most lines a terminal keeps.
    for i in 0..8 {
        b.feed(&noise(&mut Dice(i + 77), 700));
        b.same("full", |t| (t.offset(), t.history()));
    }
    b.check("full");
    b.each(Terminal::scroll_to_bottom);
    b.check("at the bottom");
}

#[test]
fn far_back_a_new_size_keeps_the_place() {
    for rows in [4, 8, 20] {
        for cols in [40, 31] {
            let mut b = Both::new(40, 100_000);
            b.feed(&noise(&mut Dice(41), 3000));
            b.each(|t| {
                t.scroll_to_offset(1500);
                t.resize(cols, rows);
            });
            b.same("top row", |t| t.row_text(0));
            b.check(&format!("{cols}x{rows}"));
        }
    }
}

#[test]
fn clearing_the_scrollback_clears_what_was_compacted() {
    let full = || {
        let mut b = Both::new(40, 100_000);
        b.feed(&noise(&mut Dice(51), 2500));
        assert!(!b.small.archive.is_empty());
        b
    };
    let gone = |b: &Both, how: &str| {
        b.same(how, |t| (t.history(), t.offset(), t.all_text()));
        assert!(b.small.archive.is_empty(), "{how}");
    };
    for how in [
        "\x1b[3J",
        "\x1b[H\x1b[2J\x1b[3Jprompt",
        "\x1bc",
        "\x1b[?1049h\x1bc",
        "\x1b[?2026h\x1b[3Jx\x1b[?2026l",
        "\x1b[3;1J",
    ] {
        let mut b = full();
        b.each(|t| {
            t.scroll_to_top();
            t.feed(how.as_bytes());
        });
        gone(&b, how);
    }
    // In pieces, and held back until its time is over.
    let mut b = full();
    b.each(|t| {
        for x in b"\x1b[3J" {
            t.feed(&[*x]);
        }
    });
    gone(&b, "in pieces");
    let mut b = full();
    b.each(Terminal::clear_scrollback);
    gone(&b, "asked for");
    let mut b = full();
    b.each(Terminal::reset);
    gone(&b, "reset");
    // None of these clears it.
    for how in ["\x1b[2J", "\x1b[?3J", "\x1b[?1049h\x1b[3J\x1b[?1049l", "\x1b]0;\x1b[3\x1b\\J"] {
        let mut b = full();
        b.each(|t| t.feed(how.as_bytes()));
        b.check(how);
    }
}

#[test]
fn lines_behind_a_full_screen_program_are_compacted_too() {
    let mut b = Both::new(40, 100_000);
    b.each(|t| t.feed(noise(&mut Dice(61), 3000).as_bytes()));
    b.each(|t| t.feed("\x1b7shell\x1b[?1049h\x1b[>1u\x1b[2;5r\x1b[Hprogram \x1b[31mred\x1b[4;4H".as_bytes()));
    b.each(|t| t.select_start(0, 0, false, SelectKind::Word));
    b.compact();
    assert!(b.small.grid_history < 1100 && b.small.archive.rows() > 1500);
    b.same("program", |t| (t.history(), t.offset(), t.cursor(), t.mode(), t.selected_text()));
    b.same("program's screen", |t| (0..8).map(|r| t.row_text(r)).collect::<Vec<_>>());
    b.feed("more\r\n\r\n\r\nscrolled");
    b.same("goes on", |t| (0..8).map(|r| t.row_text(r)).collect::<Vec<_>>());
    b.feed("\x1b[?1049l");
    b.same("back", |t| (t.mode(), t.cursor()));
    b.check("back");
    b.feed("typed \x1b8here");
    b.check("cursor put back");
}

#[test]
fn a_line_without_an_end_is_compacted_in_pieces() {
    let mut b = Both::new(40, 100_000);
    b.feed(&format!("start\r\n{}", "0123456789".repeat(40_000)));
    b.check("endless");
    assert!(b.small.archive.rows() > 7_000);
    b.same("typed at", Terminal::input_area);
}

#[test]
fn compact_lines_take_little_and_say_how_much() {
    let mut t = Terminal::new(160, 50, TermOptions::default());
    for i in 0..60_000 {
        t.feed(
            format!("{i:06} \x1b[32mok\x1b[0m a line of about sixty-five characters, as most are\r\n")
                .as_bytes(),
        );
    }
    let before = t.weight();
    assert!(before > 60_000 * 160 * 24, "{before}");
    while t.compact(FRESH) {}
    let after = t.weight();
    assert!(t.grid_history < FRESH + 1_000);
    assert!(after < before / 6, "{after} of {before}");
    let archive = t.archive.bytes();
    assert!(archive < 55_000 * 130, "{archive}");
}

#[test]
fn only_asked_to_lets_the_oldest_go_and_says_so() {
    let mut b = Both::new(40, 100_000);
    b.feed(&"a line\r\n".repeat(5000));
    b.small.scroll_to_top();
    assert!(!b.small.shows_cut());
    b.small.select_all();
    let before = b.small.history();
    assert!(b.small.let_oldest_go());
    assert!(b.small.history() <= before - 1000);
    assert!(b.small.shows_cut(), "the view is at the top, where lines are missing");
    assert!(b.small.selected_text().unwrap().lines().count() >= b.small.history());
    b.small.scroll(-5);
    assert!(!b.small.shows_cut());
    while b.small.let_oldest_go() {}
    assert_eq!(b.small.history(), b.small.term.grid().history_size());
    b.small.clear_scrollback();
    assert!(!b.small.shows_cut());
}
