// SPDX-License-Identifier: GPL-3.0-only
//! Escape-sequence fixtures: each `tests/fixtures/terminal/<name>.bin` is fed to a 20×6
//! terminal and must give the grid in `<name>.grid.txt`: the text of each row, the runs of cells with a
//! colour or style, and the links. `SHELLGLOW_BLESS=1` writes the grids instead (read them before keeping).

use super::*;
use std::fmt::Write as _;
use std::path::Path;

const COLS: usize = 20;
const ROWS: usize = 6;

/// What the screen holds, as text a person can check.
fn grid(t: &Terminal) -> String {
    let g = t.term.grid();
    let mut out = String::new();
    let (col, row) = t.cursor();
    let _ = writeln!(out, "size {COLS}x{ROWS} alternate {} cursor row {row} column {col}", t.alt_screen());
    let mut styles = String::new();
    let mut links = String::new();
    for r in 0..ROWS {
        let line = Line(r as i32);
        let mut text = String::new();
        // (first column, look) of the run being collected.
        let mut run: Option<(usize, String)> = None;
        let mut link: Option<(usize, String)> = None;
        for c in 0..=COLS {
            let cell = (c < COLS).then(|| &g[line][Column(c)]);
            let look = cell.and_then(|cell| {
                let flags = cell
                    .flags
                    .difference(Flags::WIDE_CHAR_SPACER | Flags::WRAPLINE | Flags::LEADING_WIDE_CHAR_SPACER);
                let plain = format!("{:?}", cell.fg) == "Named(Foreground)"
                    && format!("{:?}", cell.bg) == "Named(Background)"
                    && flags.is_empty();
                (!plain).then(|| format!("fg={:?} bg={:?} {:?}", cell.fg, cell.bg, flags))
            });
            if run.as_ref().map(|(_, l)| Some(l)) != Some(look.as_ref()) {
                if let Some((from, l)) = run.take() {
                    let _ = writeln!(styles, "{r}:{from}-{} {l}", c - 1);
                }
                run = look.map(|l| (c, l));
            }
            let uri = cell.and_then(|cell| cell.hyperlink()).map(|h| h.uri().to_string());
            if link.as_ref().map(|(_, u)| Some(u)) != Some(uri.as_ref()) {
                if let Some((from, u)) = link.take() {
                    let _ = writeln!(links, "{r}:{from}-{} {u}", c - 1);
                }
                link = uri.map(|u| (c, u));
            }
            if let Some(cell) = cell
                && !cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
            {
                text.push(cell.c);
                for z in cell.zerowidth().unwrap_or_default() {
                    text.push(*z);
                }
            }
        }
        let _ = writeln!(out, "{r}|{}", text.trim_end());
    }
    format!("{out}styles\n{styles}links\n{links}")
}

#[test]
fn every_escape_sequence_fixture_gives_its_grid() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/terminal");
    let bless = std::env::var_os("SHELLGLOW_BLESS").is_some();
    let mut names: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "bin"))
        .collect();
    names.sort();
    let wanted = ["alt-screen-left", "alt-screen-open", "colours", "osc8-links", "scroll-region", "wide"];
    for w in wanted {
        assert!(names.iter().any(|p| p.file_stem().is_some_and(|s| s == w)), "{w}.bin is missing");
    }
    for bin in names {
        let mut t = Terminal::new(COLS, ROWS, TermOptions::default());
        t.feed(&std::fs::read(&bin).unwrap());
        let got = grid(&t);
        let expected = bin.with_extension("grid.txt");
        if bless {
            std::fs::write(&expected, &got).unwrap();
            continue;
        }
        let want = std::fs::read_to_string(&expected).unwrap().replace("\r\n", "\n");
        assert_eq!(got, want, "{}", bin.display());
    }
}
