// SPDX-License-Identifier: GPL-3.0-only
//! Headless snapshots of the RGB rows sent to Slint. Compare flat areas exactly, without
//! comparing the antialiasing of individual glyphs across CPU architectures.
#![allow(clippy::unwrap_used)] // A missing font, row or selection is a test failure.

use shellglow_core::terminal::{
    SelectKind, TermOptions, Terminal,
    highlight::{Colour, Highlighter, Rule},
    render::{Overlay, Renderer},
    theme,
};

#[test]
fn visual_terminal_palette_and_highlight_bounds() {
    for (name, background, red) in
        [("Yard Night", [21, 23, 28], [229, 100, 90]), ("Yard Day", [250, 247, 240], [179, 55, 44])]
    {
        for size in [14., 21., 28.] {
            for word in ["Error", "Erro", "Fehler", "Erreur"] {
                let mut t = Terminal::new(12, 2, TermOptions::default());
                let palette = theme::by_name(name);
                t.set_theme(palette.clone());
                let mut r = Renderer::new(size, 1., palette, None).unwrap();
                let rule =
                    Rule { background: Some(Colour::Rgb(7, 88, 133)), ..Rule::new("problem", word, 1) };
                r.set_highlighter(Some(Highlighter::new(&[rule]).0));
                t.feed(format!("\x1b[?25l {word} \x1b[41m \x1b[0m").as_bytes());
                let original = t.all_text();
                let (w, h) = r.cell();
                let rows =
                    r.paint(&mut t, Overlay { focused: false, cursor_on: false, bold_is_bright: false });
                let row = rows.iter().find(|row| row.row == 0).unwrap();
                assert_eq!(row.rgb.len(), 12 * w * h * 3);
                for (col, pixels) in row.rgb.chunks_exact(w * 3).take(12).enumerate() {
                    let expected = match col {
                        c if (1..=word.len()).contains(&c) => [7, 88, 133],
                        c if c == word.len() + 2 => red,
                        _ => background,
                    };
                    assert!(
                        pixels.as_chunks::<3>().0.iter().all(|p| *p == expected),
                        "{name} {word} {size} column {col}"
                    );
                }
                assert_eq!(t.all_text(), original);
                t.select_start(1, 0, false, SelectKind::Word);
                assert_eq!(t.selected_text().as_deref(), Some(word));
            }
        }
    }
}

#[test]
fn compacting_behind_an_alternate_screen_keeps_search_and_copy_after_reflow() {
    let make = || Terminal::new(32, 6, TermOptions::default());
    let (mut reference, mut compact) = (make(), make());
    let transcript =
        (0..2200).map(|i| format!("{i}: e\u{301} 東京 🦀 long wrapped output\r\n")).collect::<String>();
    for t in [&mut reference, &mut compact] {
        for chunk in transcript.as_bytes().chunks(17) {
            t.feed(chunk);
        }
        t.feed(b"\x1b[?1049h\x1b[Heditor");
        t.select_start(1, 0, false, SelectKind::Word);
    }
    assert!(compact.compact(0));
    assert_eq!(compact.selected_text().as_deref(), Some("editor"));
    for t in [&mut reference, &mut compact] {
        t.feed(b"\x1b[?1049l");
        t.resize(24, 8);
        t.scroll_to_top();
    }
    assert_eq!(compact.all_text(), reference.all_text());
    assert_eq!(compact.search("東京", false, true).unwrap(), reference.search("東京", false, true).unwrap());
    for t in [&mut reference, &mut compact] {
        t.search_clear();
        t.scroll_to_top();
        t.select_start(0, 0, false, SelectKind::Character);
        t.select_update(12, 3, true);
    }
    assert!(compact.selected_text().unwrap().contains("東京"));
    assert_eq!(compact.selected_text(), reference.selected_text());
}
