// SPDX-License-Identifier: GPL-3.0-only
//! What keyword highlighting costs (ADR 0054 §6): the same frames painted with highlighting off, with the
//! built-in profiles, and with 10, 50 and 100 rules of a person's own. Release builds only report and record;
//! the budget is the frame of ADR 0004 #1.
// A test fails by panicking.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use shellglow_core::terminal::highlight::{Highlighter, Rule, built_in};
use shellglow_core::terminal::render::{Overlay, Renderer};
use shellglow_core::terminal::{TermOptions, Terminal, theme};
use std::time::{Duration, Instant};

mod common {
    pub mod budget_file;
}
use common::budget_file::record;

const ON: Overlay = Overlay { focused: true, cursor_on: true, bold_is_bright: true };
const FRAME_MS: f64 = 1000.0 / 120.0;
/// A debug build is slow, and only looks for what is out of proportion: it repeats everything less.
const fn times(release: usize) -> usize {
    if cfg!(debug_assertions) { release / 5 } else { release }
}

fn budget(release_ms: f64) -> Duration {
    Duration::from_secs_f64(release_ms / 1000.0 * if cfg!(debug_assertions) { 40.0 } else { 1.0 })
}

static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn alone() -> std::sync::MutexGuard<'static, ()> {
    ONE.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// `n` rules of the kinds people write: words, codes, hosts, addresses.
fn custom(n: usize) -> Vec<Rule> {
    let kinds = [
        r"(?i)\bcustomer-\d+\b",
        r"\bERR-[0-9]{4}\b",
        r"(?i)\b(primary|replica)\b",
        r"\b[a-z]+-prod-\d{2}\b",
        r"\bq[0-9]+\.example\.net\b",
        r"(?i)\bslow query\b",
        r"\b(?:\d{1,3}\.){3}\d{1,3}\b",
        r"\buser=[a-z]+\b",
        r"(?i)\bretry(ing)?\b",
        r"\b[0-9a-f]{12}\b",
    ];
    (0..n)
        .map(|i| {
            let base = kinds[i % kinds.len()];
            // Each rule its own: the same kind again looks for another word as well.
            let pattern = if i < kinds.len() { base.to_string() } else { format!(r"{base}|\bword{i}\b") };
            let rule =
                serde_json::json!({ "name": format!("r{i}"), "pattern": pattern, "color": (i % 15 + 1) });
            serde_json::from_value(rule).unwrap()
        })
        .collect()
}

fn scenarios() -> Vec<(&'static str, Option<Vec<Rule>>)> {
    vec![
        ("off", None),
        ("standard", Some(built_in("standard"))),
        ("network", Some(built_in("network"))),
        ("custom10", Some(custom(10))),
        ("custom50", Some(custom(50))),
        ("custom100", Some(custom(100))),
    ]
}

/// Lines like a busy server's: logs, addresses, states and plain words.
fn line(i: usize) -> String {
    let (m, s) = (i % 60, i % 250);
    match i % 6 {
        0 => format!(
            "2026-12-11T10:{m:02}:{m:02}.123Z INFO  web-prod-0{} request done status=200 in 12ms\r\n",
            i % 9
        ),
        1 => format!("{i:06} the quick brown fox jumps over the lazy dog \x1b[32mok\x1b[0m\r\n"),
        2 => format!("GigabitEthernet1/0/{} is up, line protocol is up  10.{s}.{}.1/24\r\n", i % 48, i % 200),
        3 => format!(
            "Dec 11 10:00:{m:02} host sshd[{i}]: Failed password for root from 192.0.2.{s} port 52{:03}\r\n",
            i % 1000
        ),
        4 => format!("WARNING: disk /var/lib/docker at {}% used, retrying customer-{i}\r\n", i % 100),
        _ => format!("drwxr-xr-x  2 ana ana 4096 Dec 11 10:00 /home/ana/projects/item{i}\r\n"),
    }
}

fn filled(scrollback: usize, lines: usize) -> Terminal {
    let mut t = Terminal::new(120, 40, TermOptions { scrollback, ..TermOptions::default() });
    let mut text = String::new();
    for i in 0..lines {
        text.push_str(&line(i));
    }
    t.feed(text.as_bytes());
    t
}

fn renderer(rules: Option<&Vec<Rule>>) -> Renderer {
    let mut r = Renderer::new(15.0, 1.0, theme::default_theme(), None).unwrap();
    r.set_highlighter(rules.map(|x| Highlighter::new(x).0));
    r
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

/// A whole screen repainted while scrolling through 100k lines, for each set of rules.
#[test]
fn highlighting_keeps_scrolling_within_a_frame() {
    let _one = alone();
    let mut t = filled(100_000, 100_100);
    for (name, rules) in scenarios() {
        let mut r = renderer(rules.as_ref());
        r.paint(&mut t, ON);
        let mut all = Vec::new();
        for i in 0..times(120) {
            let s = Instant::now();
            t.scroll(if i % 2 == 0 { 480 } else { -3 });
            assert_eq!(r.paint(&mut t, ON).len(), 40);
            all.push(s.elapsed());
        }
        all.sort();
        let p95 = all[all.len() * 95 / 100];
        println!("BUDGET highlight scroll p95 [{name}]: {p95:?}");
        record(&format!("highlight_scroll_p95_ms_{name}"), ms(p95));
        assert!(p95 < budget(FRAME_MS), "{name}: {p95:?}");
        t.scroll(-200_000);
    }
}

/// Output pouring in, painted after each chunk as the window does.
#[test]
fn highlighting_keeps_up_with_fast_output() {
    let _one = alone();
    let mut chunk = String::new();
    for i in 0..600 {
        chunk.push_str(&line(i));
    }
    let chunks = times(200);
    for (name, rules) in scenarios() {
        let mut took = Duration::MAX;
        for _ in 0..if cfg!(debug_assertions) { 1 } else { 3 } {
            let options = TermOptions { scrollback: 10_000, ..TermOptions::default() };
            let mut t = Terminal::new(120, 40, options);
            let mut r = renderer(rules.as_ref());
            let s = Instant::now();
            for _ in 0..chunks {
                t.feed(chunk.as_bytes());
                r.paint(&mut t, ON);
            }
            took = took.min(s.elapsed());
        }
        let mb = (chunk.len() * chunks) as f64 / 1_000_000.0;
        println!(
            "BUDGET highlight throughput [{name}]: {:.1} MB/s ({took:?} for {mb:.1} MB)",
            mb / took.as_secs_f64()
        );
        // Lower is better in the gate's file: time per megabyte.
        record(&format!("highlight_flood_ms_per_mb_{name}"), ms(took) / mb);
    }
}

/// The cost of finding the spans of one line, without drawing.
#[test]
fn spans_of_a_line() {
    let _one = alone();
    let ascii: Vec<String> = (0..times(6000)).map(|i| line(i).trim_end().to_string()).collect();
    // One letter that isn't ASCII used to cost a line a hundred times as much.
    let accented: Vec<String> = ascii.iter().step_by(6).map(|l| format!("{l} é")).collect();
    let tree: Vec<String> = (0..times(1000)).map(|i| format!("├── módulo-{i} ligação concluída")).collect();
    for (name, rules) in scenarios() {
        let Some(rules) = rules else { continue };
        let h = Highlighter::new(&rules).0;
        for (text, lines) in [("", &ascii), ("_accented", &accented), ("_tree", &tree)] {
            // The best of several passes: what else the computer does only ever makes one slower.
            let mut best = Duration::MAX;
            let mut n = 0;
            for _ in 0..if cfg!(debug_assertions) { 1 } else { 15 } {
                let s = Instant::now();
                n = lines.iter().map(|l| h.spans(l).len()).sum::<usize>();
                best = best.min(s.elapsed());
            }
            let per = best.as_nanos() as f64 / lines.len() as f64;
            println!("BUDGET highlight spans [{name}{text}]: {per:.0} ns a line ({n} spans)");
            record(&format!("highlight_spans_ns_{name}{text}"), per);
        }
    }
}
