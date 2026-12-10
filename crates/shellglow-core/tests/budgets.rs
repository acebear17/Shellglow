// SPDX-License-Identifier: GPL-3.0-only
//! The performance budgets of ADR 0008 #4, as tests. Debug builds get more room: the budget is for releases.
// A test fails by panicking.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use shellglow_core::live::{Live, State};
use shellglow_core::model::Protocol;
use shellglow_core::session::{FromRemote, link};
use shellglow_core::terminal::render::{Overlay, Renderer};
use shellglow_core::terminal::{TermOptions, Terminal, theme};
use std::sync::Arc;
use std::time::{Duration, Instant};

mod common {
    pub mod budget_file;
}
use common::budget_file::record;

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

/// Debug code is much slower: the budget applies to release builds (`cargo test --release`).
fn budget(release_ms: f64) -> Duration {
    Duration::from_secs_f64(release_ms / 1000.0 * if cfg!(debug_assertions) { 40.0 } else { 1.0 })
}
const ON: Overlay = Overlay { focused: true, cursor_on: true, bold_is_bright: true };
const FRAME_MS: f64 = 1000.0 / 120.0;

fn renderer() -> Renderer {
    Renderer::new(15.0, 1.0, theme::default_theme(), None).unwrap()
}

/// One at a time: they measure the same computer.
static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn alone() -> std::sync::MutexGuard<'static, ()> {
    ONE.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn report(name: &str, value: String) {
    println!("BUDGET {name}: {value}");
}

#[test]
fn a_keystroke_reaches_pixels_within_one_frame() {
    let _one = alone();
    let mut t = Terminal::new(200, 60, TermOptions::default());
    let mut r = renderer();
    t.feed("ana@web:~$ ".as_bytes());
    r.paint(&mut t, ON);
    let mut worst = Duration::ZERO;
    let mut all = Vec::new();
    for i in 0..300u32 {
        let c = char::from(b'a' + (i % 26) as u8);
        let s = Instant::now();
        // What an echo costs: parse it, paint the rows it touched.
        t.feed(c.to_string().as_bytes());
        let rows = r.paint(&mut t, ON);
        let d = s.elapsed();
        assert!(rows.len() <= 2);
        all.push(d);
        worst = worst.max(d);
    }
    all.sort();
    let p99 = all[all.len() * 99 / 100];
    report("keystroke to pixels p99", format!("{p99:?} (worst {worst:?}, budget {FRAME_MS:.2} ms)"));
    record("keystroke_p99_ms", ms(p99));
    assert!(p99 < budget(FRAME_MS), "{p99:?}");
}

#[test]
fn a_hundred_thousand_lines_scroll_smoothly() {
    let _one = alone();
    let mut t = Terminal::new(120, 40, TermOptions { scrollback: 100_000, ..TermOptions::default() });
    let mut r = renderer();
    let mut text = String::new();
    for i in 0..100_100 {
        text.push_str(&format!("{i:06} the quick brown fox jumps over the lazy dog \x1b[32mok\x1b[0m\r\n"));
    }
    t.feed(text.as_bytes());
    assert_eq!(t.history(), 100_000);
    r.paint(&mut t, ON);
    let mut all = Vec::new();
    for i in 0..200 {
        let s = Instant::now();
        t.scroll(if i % 2 == 0 { 480 } else { -3 });
        assert_eq!(r.paint(&mut t, ON).len(), 40);
        all.push(s.elapsed());
    }
    all.sort();
    let p95 = all[all.len() * 95 / 100];
    report("scroll one frame p95", format!("{p95:?} (budget {FRAME_MS:.2} ms)"));
    record("scroll_p95_ms", ms(p95));
    assert!(p95 < budget(FRAME_MS), "{p95:?}");
}

#[test]
fn a_hundred_megabytes_never_freeze_the_window() {
    let _one = alone();
    tokio::runtime::Runtime::new().unwrap().block_on(flood());
}

async fn flood() {
    let live = Live::new(
        "1",
        "flood",
        None,
        Protocol::Shell,
        (120, 40),
        TermOptions { scrollback: 10_000, ..TermOptions::default() },
        Arc::new(|_, _| {}),
    );
    let (l, end) = link();
    let total = if cfg!(debug_assertions) { 10 << 20 } else { 100 << 20 };
    tokio::spawn(async move {
        let line = b"0123456789 abcdefghijklmnopqrstuvwxyz ABCDEFGHIJKLMNOPQRSTUVWXYZ some log text here\r\n";
        let chunk: Vec<u8> = line.iter().copied().cycle().take(line.len() * 380).collect();
        let mut sent = 0;
        while sent < total {
            end.tx.send(FromRemote::Data(chunk.clone())).await.unwrap();
            sent += chunk.len();
        }
        end.tx.send(FromRemote::Closed { code: Some(0), reason: "done".into() }).await.unwrap();
    });
    let started = Instant::now();
    let l2 = live.clone();
    let job = tokio::spawn(async move { l2.serve(l, &String::new).await });
    // A window that draws as fast as it can, on its own thread, like the real one.
    let l3 = live.clone();
    let painter = std::thread::spawn(move || {
        let mut r = renderer();
        let mut worst = Duration::ZERO;
        let mut frames = 0u32;
        while l3.state() != State::Ended("x".into()) {
            let s = Instant::now();
            l3.painting();
            l3.with(|t| r.paint(t, ON));
            worst = worst.max(s.elapsed());
            frames += 1;
            std::thread::sleep(Duration::from_millis(4));
        }
        (worst, frames)
    });
    job.await.unwrap();
    let took = started.elapsed();
    live.set_state(State::Ended("x".into()));
    let (worst, frames) = painter.join().unwrap();
    let mb = total as f64 / f64::from(1 << 20);
    report("100 MB flood", format!("{mb:.0} MB in {took:?}, slowest frame {worst:?}, {frames} frames"));
    record("flood_worst_frame_ms", ms(worst));
    // "Never freezes": no frame takes longer than a person notices.
    assert!(worst < budget(100.0), "{worst:?}");
}

#[test]
fn an_idle_tab_stays_under_fifteen_megabytes() {
    let _one = alone();
    // What one idle tab holds: the grid, its glyphs, and one painted screen.
    let n = 20usize;
    let before = resident();
    let mut keep = Vec::new();
    for _ in 0..n {
        let mut t = Terminal::new(160, 50, TermOptions::default());
        let mut r = renderer();
        t.feed(b"Last login: today\r\nana@web:~$ ");
        let rows = r.paint(&mut t, ON);
        keep.push((t, r, rows));
    }
    let each = resident().saturating_sub(before) as f64 / n as f64 / f64::from(1 << 20);
    report("memory per idle tab", format!("{each:.1} MB (budget 15 MB)"));
    record("idle_tab_mb", each);
    assert!(each < 15.0, "{each}");
    assert_eq!(keep.len(), n);
}

/// This process's memory in bytes.
fn resident() -> u64 {
    let pid = std::process::id();
    if cfg!(windows) {
        let out = std::process::Command::new("tasklist")
            .args(["/fi", &format!("PID eq {pid}"), "/fo", "csv", "/nh"])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        let last = text.trim().rsplit("\",\"").next().unwrap_or("").to_string();
        let digits: String = last.chars().filter(char::is_ascii_digit).collect();
        digits.parse::<u64>().unwrap() * 1024
    } else {
        let s = std::fs::read_to_string("/proc/self/statm").unwrap();
        s.split_whitespace().nth(1).unwrap().parse::<u64>().unwrap() * 4096
    }
}
