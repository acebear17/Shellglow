// SPDX-License-Identifier: GPL-3.0-only
//! How long things take in large documents, through the same session a window uses. The numbers in
//! docs/editor/performance.md are what this prints:
//!
//! `cargo test --release -p shellglow-editor-ui --test limits -- --nocapture --test-threads=1`
//!
//! A release build runs every size and holds typing and scrolling to one frame at 120 Hz (ADR 0004). A debug
//! build only checks, with small documents, that nothing grew out of proportion.
// A test fails by panicking.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use shellglow_editor::diff::{DiffOptions, diff};
use shellglow_editor::document::{Document, OpenOptions};
use shellglow_editor::provider::MemoryProvider;
use shellglow_editor_ui::clipboard::MemoryClipboard;
use shellglow_editor_ui::diff_session::{DiffSession, DiffSide};
use shellglow_editor_ui::keys::KeyPress;
use shellglow_editor_ui::session::{EditorSession, SessionOptions};
use std::sync::Arc;
use std::time::{Duration, Instant};

const MB: usize = 1024 * 1024;
const FRAME: Duration = Duration::from_micros(8_333);
const RELEASE: bool = !cfg!(debug_assertions);

/// How many keys are pressed to time one. A debug build is slow, and only looks for what is out of proportion.
const fn presses(release: usize) -> usize {
    if RELEASE { release } else { release / 10 }
}

/// One at a time: they measure the same computer.
static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn alone() -> std::sync::MutexGuard<'static, ()> {
    ONE.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn ms(d: Duration) -> String {
    let n = d.as_secs_f64() * 1000.0;
    if n < 10.0 { format!("{n:.2} ms") } else { format!("{n:.0} ms") }
}

/// The median, which is what is held to a frame, and the 95th percentile: the slowest few also measure what else
/// the computer was doing.
#[derive(Clone, Copy)]
struct Times(Duration, Duration);

fn times(mut v: Vec<Duration>) -> Times {
    v.sort();
    Times(v[v.len() / 2], v[(v.len() * 95).div_ceil(100).max(1) - 1])
}

impl std::fmt::Display for Times {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} / {}", ms(self.0), ms(self.1))
    }
}

/// The memory this program holds, in bytes, as the system counts it.
fn memory() -> Option<f64> {
    if cfg!(windows) {
        let ask = format!("(Get-Process -Id {}).PrivateMemorySize64", std::process::id());
        let out =
            std::process::Command::new("powershell").args(["-NoProfile", "-Command", &ask]).output().ok()?;
        String::from_utf8_lossy(&out.stdout).trim().parse().ok()
    } else {
        let s = std::fs::read_to_string("/proc/self/statm").ok()?;
        s.split_whitespace().nth(1)?.parse::<f64>().ok().map(|pages| pages * 4096.0)
    }
}

/// Lua of about this size.
fn code(bytes: usize) -> String {
    let mut s = String::with_capacity(bytes + 200);
    let mut n = 0;
    while s.len() < bytes {
        s.push_str(&format!(
            "local function step_{n}(path, options)\n  -- line {n} of a long example\n  if options.trim then\n    \
             return string.format(\"%s: %d\", path, {n})\n  end\nend\n\n"
        ));
        n += 1;
    }
    s
}

fn open(name: &str, text: String) -> (EditorSession, Duration, Duration) {
    let options =
        SessionOptions { clipboard: Box::new(MemoryClipboard::default()), ..SessionOptions::default() };
    let mut s = EditorSession::new(Document::untitled(""), options).unwrap();
    s.resize(1200.0, 900.0, 1.0);
    s.set_focused(true);
    s.render();
    let bytes = text.into_bytes();
    let size = bytes.len();
    let from = Instant::now();
    s.open(Arc::new(MemoryProvider::new(name, bytes)), OpenOptions::default());
    // The window's thread: the longest it was held up for.
    let mut held = Duration::ZERO;
    while s.busy() {
        let t = Instant::now();
        s.pump();
        if !s.busy() {
            s.render();
        }
        held = held.max(t.elapsed());
        std::thread::sleep(Duration::from_micros(200));
    }
    assert_eq!((s.document().name(), s.document().text().len_bytes()), (name, size), "{:?}", s.banner());
    (s, from.elapsed(), held)
}

/// A key, with everything the window does for it.
fn key(s: &mut EditorSession, k: &str) -> Duration {
    let k = KeyPress::parse(k).unwrap();
    let t = Instant::now();
    s.key(&k);
    s.pump();
    s.render();
    let _ = s.view();
    s.take_events();
    t.elapsed()
}

fn frame(what: &str, d: Duration) {
    if RELEASE {
        assert!(d <= FRAME, "{what}: {} is more than a frame", ms(d));
    } else {
        assert!(d <= FRAME * 60, "{what}: {}", ms(d));
    }
}

fn sizes() -> Vec<(&'static str, String)> {
    let mut v = vec![("1 MB, Lua", code(MB))];
    if RELEASE {
        v.push(("10 MB, Lua", code(10 * MB)));
        v.push(("100 MB, Lua", code(100 * MB)));
        v.push(("1,000,000 lines", "a line of text\n".repeat(1_000_000)));
    }
    v
}

#[test]
fn opening_typing_and_scrolling() {
    let _one = alone();
    println!("\n| Document | Open to first rows | Window held up | Key | Page | Jump to end | Memory |");
    println!("| --- | --- | --- | --- | --- | --- | --- |");
    for (name, text) in sizes() {
        let before = memory();
        let (mut s, opened, held) = open("a.lua", text);
        let lines = s.document().text().len_lines();
        s.run("editor.go_to_line");
        s.act("pick-text", &format!("{}", lines / 2), 0);
        s.act("pick-take", "", -1);
        s.render();
        let keys =
            times((0..presses(200)).map(|i| key(&mut s, if i % 10 == 9 { "Enter" } else { "x" })).collect());
        let pages = times((0..presses(200)).map(|_| key(&mut s, "PageDown")).collect());
        let end = key(&mut s, "Ctrl+End");
        let held_by = match (before, memory()) {
            (Some(a), Some(b)) => format!("{:.0} MB", (b - a).max(0.0) / MB as f64),
            _ => "?".into(),
        };
        println!(
            "| {name} | {} | {} | {} | {} | {} | {held_by} |",
            ms(opened),
            ms(held),
            keys,
            pages,
            ms(end)
        );
        frame(&format!("{name}: a key"), keys.0);
        frame(&format!("{name}: a page"), pages.0);
    }
}

#[test]
fn very_long_lines() {
    let _one = alone();
    let mut v = vec![("1 MB in one line", MB)];
    if RELEASE {
        v.push(("10 MB in one line", 10 * MB));
    }
    println!("\n| Line | Open to first rows | Key at the start | Key at the end | Key, wrapped |");
    println!("| --- | --- | --- | --- | --- |");
    for (name, bytes) in v {
        let (mut s, opened, _) = open("a.json", format!("[{}0]", "1234, ".repeat(bytes / 6)));
        let start = times((0..presses(50)).map(|_| key(&mut s, "x")).collect());
        key(&mut s, "Ctrl+End");
        let end = times((0..presses(50)).map(|_| key(&mut s, "x")).collect());
        s.run("editor.word_wrap");
        let wrapped = times((0..presses(20)).map(|_| key(&mut s, "x")).collect());
        println!("| {name} | {} | {} | {} | {} |", ms(opened), start, end, wrapped);
        frame(&format!("{name}: a key at its start"), start.0);
        frame(&format!("{name}: a key at its end"), end.0);
        // 10 MB wrapped takes longer than a frame: docs/editor/performance.md says so.
        if bytes <= MB {
            frame(&format!("{name}: a key, wrapped"), wrapped.0);
        }
    }
}

#[test]
fn large_selections_clipboard_and_undo() {
    let _one = alone();
    let text = code(if RELEASE { 10 * MB } else { MB / 2 });
    let (mut s, ..) = open("a.lua", text.clone());
    println!("\n| In a document of {} MB | Time |\n| --- | --- |", text.len() / MB);
    let row = |what: &str, d: Duration| println!("| {what} | {} |", ms(d));
    row("Select all", key(&mut s, "Ctrl+A"));
    row("Copy all", key(&mut s, "Ctrl+C"));
    row("Cut all", key(&mut s, "Ctrl+X"));
    row("Paste all", key(&mut s, "Ctrl+V"));
    row("Undo the paste", key(&mut s, "Ctrl+Z"));
    row("Undo the cut", key(&mut s, "Ctrl+Z"));
    assert_eq!(s.document().text().len_bytes(), text.len());
    key(&mut s, "Ctrl+Home");
    for _ in 0..presses(1000) {
        key(&mut s, "x");
        key(&mut s, "Left");
    }
    let t = Instant::now();
    let mut steps = 0u32;
    while s.document().can_undo() {
        key(&mut s, "Ctrl+Z");
        steps += 1;
    }
    assert!(steps > 0);
    let undo = t.elapsed() / steps;
    row(&format!("Each of {steps} undos"), undo);
    let t = Instant::now();
    for _ in 0..steps {
        key(&mut s, "Ctrl+Y");
    }
    let redo = t.elapsed() / steps;
    row(&format!("Each of {steps} redos"), redo);
    if RELEASE {
        frame("a step of undo", undo);
        frame("a step of redo", redo);
    }
}

#[test]
fn finding_and_replacing() {
    let _one = alone();
    let mut v = vec![("1 MB", MB)];
    if RELEASE {
        v.push(("10 MB", 10 * MB));
        v.push(("100 MB", 100 * MB));
    }
    println!(
        "\n| Document | Find all, plain | Matches | Find all, regex | Matches | Window held up | Replace all |"
    );
    println!("| --- | --- | --- | --- | --- | --- | --- |");
    for (name, bytes) in v {
        let (mut s, ..) = open("a.lua", code(bytes));
        let mut held = Duration::ZERO;
        let mut find = |s: &mut EditorSession, pattern: &str| {
            let from = Instant::now();
            s.act("find-text", pattern, 0);
            loop {
                let t = Instant::now();
                s.pump();
                s.render();
                let v = s.view().find;
                held = held.max(t.elapsed());
                if !v.busy {
                    return (from.elapsed(), v);
                }
                assert!(from.elapsed() < Duration::from_secs(60));
                std::thread::sleep(Duration::from_micros(300));
            }
        };
        s.run("editor.find");
        let (plain, a) = find(&mut s, "string.format");
        s.act("find-option", "regex", 0);
        let (regex, b) = find(&mut s, r"step_\d+5\(");
        assert!(a.count > 0 && b.count > 0, "{name}: {} and {} found", a.count, b.count);
        let shown = |v: &shellglow_editor_ui::view_model::FindView| {
            format!("{}{}", v.count, if v.more { "+" } else { "" })
        };
        let replaced = if s.document().read_only().is_none() {
            s.act("replace-text", "done(", 0);
            let t = Instant::now();
            s.act("replace-all", "", 0);
            while s.view().find.replacing_all {
                assert!(t.elapsed() < Duration::from_secs(60), "{name}: it never ends");
                s.pump();
                std::thread::sleep(Duration::from_micros(300));
            }
            s.render();
            let took = t.elapsed();
            let made = s.document().text().to_string().matches("done(").count();
            assert_eq!(made, b.count as usize, "{name}: replaced");
            ms(took)
        } else {
            "read-only".into()
        };
        println!(
            "| {name} | {} | {} | {} | {} | {} | {replaced} |",
            ms(plain),
            shown(&a),
            ms(regex),
            shown(&b),
            ms(held)
        );
    }
}

#[test]
fn colouring() {
    use shellglow_editor::syntax::{Highlighter, LanguageRegistry};
    use shellglow_editor::text::Text;
    let _one = alone();
    let text = Text::from(code(if RELEASE { 10 * MB } else { MB / 2 }).as_str());
    let lua = LanguageRegistry::builtin().get("lua").unwrap().clone();
    let mut h = Highlighter::new(lua);
    let t = Instant::now();
    for line in 0..60 {
        h.spans(&text, line);
    }
    let first = t.elapsed();
    // Asking for the last line is what sets the rest going.
    h.spans(&text, text.len_lines() - 1);
    let t = Instant::now();
    let (mut steps, mut longest) = (0u32, Duration::ZERO);
    while h.pending() && steps < 10_000 {
        let one = Instant::now();
        h.advance(&text, 20_000);
        longest = longest.max(one.elapsed());
        steps += 1;
    }
    println!("\n| Colouring {} MB of Lua | Time |\n| --- | --- |", text.len_bytes() / MB);
    println!("| The first 60 rows | {} |", ms(first));
    println!("| The rest, in {steps} steps | {} |", ms(t.elapsed()));
    println!("| The longest step | {} |", ms(longest));
}

#[test]
fn comparing() {
    let _one = alone();
    let mut v = vec![("10,000 lines, 1 in 100 changed", 10_000usize)];
    if RELEASE {
        v.push(("100,000 lines, 1 in 100 changed", 100_000));
        v.push(("1,000,000 lines, 1 in 100 changed", 1_000_000));
    }
    println!(
        "\n| Comparison | Comparing | Changes | Coarser | A row step |\n| --- | --- | --- | --- | --- |"
    );
    for (name, n) in v {
        let side = |changed: bool| {
            let mut s = String::new();
            for i in 0..n {
                let mark = if changed && i % 100 == 50 { "changed" } else { "same" };
                s.push_str(&format!("line {i} is {mark} in both\n"));
            }
            s
        };
        let (a, b) = (side(false), side(true));
        let t = Instant::now();
        let r = diff(&a, &b, &DiffOptions::default());
        let took = t.elapsed();
        if RELEASE {
            // Two seconds is when it settles for a coarser answer, and that has to be made too.
            assert!(took < Duration::from_millis(2_500), "{name}: {}", ms(took));
        }
        let mut s = DiffSession::new(
            DiffSide::read_only("a", &a),
            DiffSide::editable("b", &b),
            DiffOptions::default(),
            &shellglow_editor::config::EditorConfig::default(),
            "plain",
            &shellglow_editor::syntax::LanguageRegistry::builtin(),
            Box::new(MemoryClipboard::default()),
        )
        .unwrap();
        s.resize(700.0, 900.0, 1.0);
        while s.busy() {
            s.pump();
            std::thread::sleep(Duration::from_millis(1));
        }
        let steps = times(
            (0..50)
                .map(|_| {
                    let t = Instant::now();
                    s.step(true);
                    s.render();
                    let _ = s.view();
                    t.elapsed()
                })
                .collect(),
        );
        let coarse = r.degraded.map_or("no".to_string(), |d| format!("{d:?}"));
        println!("| {name} | {} | {} | {coarse} | {} |", ms(took), r.hunks.len(), steps);
        if n <= 100_000 {
            assert_eq!(r.hunks.len(), n / 100);
        }
    }
}
