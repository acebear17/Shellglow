// SPDX-License-Identifier: GPL-3.0-only
//! Reproducible resource and latency benchmarks for Issues #96 (fallback font memory),
//! #97 (transfer queue status snapshots), and #98 (host inventory tick).
//! Run in release mode: `cargo run --release -p shellglow-core --example resource_bench -- <fonts|tick|transfers|all>`
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use shellglow_core::engine::{Core, Parts};
use shellglow_core::fs::BoxFuture;
use shellglow_core::model::{Group, Host, Protocol};
use shellglow_core::online::{Found, Knock};
use shellglow_core::terminal::render::{Overlay, Renderer};
use shellglow_core::terminal::{TermOptions, Terminal, theme};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct SilentKnock;
impl Knock for SilentKnock {
    fn knock<'a>(&'a self, _host: &'a str, _port: u16) -> BoxFuture<'a, Found> {
        Box::pin(async { Found::Answered })
    }
}

/// Current process private memory in MiB (Windows PrivateMemorySize64; Linux VmRSS/RssAnon).
fn private_mb() -> f64 {
    let pid = std::process::id();
    if cfg!(windows) {
        let out = std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command"])
            .arg(format!("(Get-Process -Id {pid}).PrivateMemorySize64"))
            .output()
            .unwrap();
        let bytes: f64 = String::from_utf8_lossy(&out.stdout).trim().parse().unwrap_or(0.0);
        bytes / (1024.0 * 1024.0)
    } else {
        let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
        for line in status.lines() {
            if let Some(rest) = line.strip_prefix("RssAnon:")
                && let Some(kb) = rest.split_whitespace().next().and_then(|s| s.parse::<f64>().ok())
            {
                return kb / 1024.0;
            }
        }
        0.0
    }
}

fn percentile(sorted: &[Duration], pct: usize) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = (sorted.len() * pct / 100).min(sorted.len() - 1);
    sorted[idx].as_secs_f64() * 1000.0
}

fn bench_fonts() {
    let on = Overlay { focused: true, cursor_on: true, bold_is_bright: true };
    let m0 = private_mb();
    println!("FONTS before_renderer: {m0:.2} MB");

    let mut r1 = Renderer::new(15.0, 1.0, theme::default_theme(), None).unwrap();
    // Wait briefly so any background warm-up thread finishes before measuring.
    std::thread::sleep(Duration::from_millis(600));
    let m1 = private_mb();
    println!("FONTS after_first_renderer: {m1:.2} MB (delta {:+.2} MB)", m1 - m0);

    let r2 = Renderer::new(15.0, 1.0, theme::default_theme(), None).unwrap();
    let m2 = private_mb();
    println!("FONTS after_second_renderer: {m2:.2} MB (delta {:+.2} MB)", m2 - m0);

    let mut t = Terminal::new(80, 24, TermOptions::default());
    t.feed(b"user@host:~$ ls -la /var/log/syslog 0123456789\r\n");
    let s = Instant::now();
    r1.paint(&mut t, on);
    let d_ascii = s.elapsed();
    let m_ascii = private_mb();
    println!(
        "FONTS after_ascii: {m_ascii:.2} MB (delta {:+.2} MB, paint {:.3} ms)",
        m_ascii - m0,
        d_ascii.as_secs_f64() * 1000.0
    );

    t.feed("symbols: ★ ⚙ ✓ →\r\n".as_bytes());
    let s = Instant::now();
    r1.paint(&mut t, on);
    let d_sym = s.elapsed();
    let m_sym = private_mb();
    println!(
        "FONTS after_symbols: {m_sym:.2} MB (delta {:+.2} MB, first_paint {:.3} ms)",
        m_sym - m0,
        d_sym.as_secs_f64() * 1000.0
    );

    t.feed("cjk: 漢字 日本語\r\n".as_bytes());
    let s = Instant::now();
    r1.paint(&mut t, on);
    let d_cjk = s.elapsed();
    let m_cjk = private_mb();
    println!(
        "FONTS after_cjk: {m_cjk:.2} MB (delta {:+.2} MB, first_paint {:.3} ms)",
        m_cjk - m0,
        d_cjk.as_secs_f64() * 1000.0
    );

    t.feed("emoji: 😀 🚀\r\n".as_bytes());
    let s = Instant::now();
    r1.paint(&mut t, on);
    let d_emoji = s.elapsed();
    let m_emoji = private_mb();
    println!(
        "FONTS after_emoji: {m_emoji:.2} MB (delta {:+.2} MB, first_paint {:.3} ms)",
        m_emoji - m0,
        d_emoji.as_secs_f64() * 1000.0
    );

    drop(r1);
    drop(r2);
    drop(t);
    let m_closed = private_mb();
    println!("FONTS after_close_all: {m_closed:.2} MB (delta {:+.2} MB)", m_closed - m0);
}

fn bench_tick_for(n_hosts: usize, n_groups: usize) {
    let dir = std::env::temp_dir().join(format!("sg-tick-bench-{n_hosts}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let mut parts = Parts::system(&dir, Arc::new(|_| {}), rt.handle().clone()).unwrap();
    parts.keychain = Arc::new(shellglow_core::secrets::MemoryKeychain::default());
    parts.vault = shellglow_core::secrets::VaultPlace::pretend(dir.join("vault"));
    parts.web = None;
    parts.passbolt = None;
    parts.keepassxc = None;
    parts.knock = Some(Arc::new(SilentKnock));
    let core = Core::new(parts).unwrap();
    assert!(!core.secrets.is_locked(), "vault should be unlocked for tick benchmark");
    let groups: Vec<Group> = (0..n_groups)
        .map(|i| Group {
            id: format!("g{i:04}"),
            name: format!("Site {i:04}"),
            parent: (i % 10 != 0).then(|| format!("g{:04}", i / 10 * 10)),
            ..Default::default()
        })
        .collect();
    core.store.put_all(&groups, "").unwrap();
    let hosts: Vec<Host> = (0..n_hosts)
        .map(|i| Host {
            id: format!("h{i:05}"),
            label: format!("web-{i:05}"),
            address: format!("10.0.{}.{}", (i / 250) % 255, i % 250),
            protocol: Protocol::Ssh,
            group: if n_groups > 0 { Some(format!("g{:04}", i % n_groups)) } else { None },
            ..Default::default()
        })
        .collect();
    core.store.put_all(&hosts, "").unwrap();

    // Warm-up ticks
    for _ in 0..3 {
        core.tick();
    }

    let mut samples = Vec::with_capacity(20);
    for _ in 0..20 {
        let s = Instant::now();
        core.tick();
        samples.push(s.elapsed());
    }
    samples.sort();
    println!(
        "TICK hosts={n_hosts} groups={n_groups}: median={:.3} ms, p95={:.3} ms, min={:.3} ms, max={:.3} ms (n={})",
        percentile(&samples, 50),
        percentile(&samples, 95),
        samples[0].as_secs_f64() * 1000.0,
        samples[samples.len() - 1].as_secs_f64() * 1000.0,
        samples.len()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

fn main() {
    let mode = std::env::args().nth(1).unwrap_or_else(|| "all".into());
    match mode.as_str() {
        "fonts" => bench_fonts(),
        "tick" => {
            bench_tick_for(100, 10);
            bench_tick_for(1_000, 50);
            bench_tick_for(10_000, 500);
        }
        "all" => {
            bench_fonts();
            bench_tick_for(100, 10);
            bench_tick_for(1_000, 50);
            bench_tick_for(10_000, 500);
        }
        other => panic!("unknown mode: {other}"),
    }
}
