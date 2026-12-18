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

/// With old lines compacted (ADR 0059): a step of it holds the terminal for less than 8 ms, scrolling through them
/// stays within a frame, and finding text takes about as long as it did.
#[test]
fn compacted_lines_scroll_as_smoothly() {
    let _one = alone();
    let mut t = Terminal::new(160, 40, TermOptions { scrollback: 100_000, ..TermOptions::default() });
    let mut r = renderer();
    let mut text = String::new();
    for i in 0..100_100 {
        text.push_str(&format!("{i:06} the quick brown fox jumps over the lazy dog \x1b[32mok\x1b[0m\r\n"));
    }
    t.feed(text.as_bytes());
    let find = |t: &mut Terminal| {
        let s = Instant::now();
        assert_eq!(t.search("099999 the", false, false).unwrap(), 1);
        s.elapsed()
    };
    let before = find(&mut t);
    let mut steps = Vec::new();
    loop {
        let s = Instant::now();
        if !t.compact(shellglow_core::terminal::FRESH) {
            break;
        }
        steps.push(s.elapsed());
    }
    steps.sort();
    let step = steps[steps.len() * 95 / 100];
    assert!(steps.len() >= 90 && t.history() == 100_000);
    let after = find(&mut t);
    report("finding in 100,000 lines", format!("{before:?}, compacted {after:?}"));
    report("compacting step p95", format!("{step:?} of {} (budget 8 ms)", steps.len()));
    record("compact_step_p95_ms", ms(step));
    r.paint(&mut t, ON);
    let mut all = Vec::new();
    for i in 0..400 {
        let s = Instant::now();
        t.scroll(if i % 2 == 0 { 480 } else { -3 });
        assert_eq!(r.paint(&mut t, ON).len(), 40);
        all.push(s.elapsed());
    }
    assert!(t.offset() > 90_000);
    all.sort();
    let p95 = all[all.len() * 95 / 100];
    report("scroll compacted lines p95", format!("{p95:?} (budget {FRAME_MS:.2} ms)"));
    record("scroll_compacted_p95_ms", ms(p95));
    assert!(step < budget(8.0), "{step:?}");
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
    } else if cfg!(target_os = "linux") {
        let s = std::fs::read_to_string("/proc/self/statm").unwrap();
        s.split_whitespace().nth(1).unwrap().parse::<u64>().unwrap() * 4096
    } else {
        // Without /proc (macOS): what `ps` says, in kilobytes.
        let out =
            std::process::Command::new("ps").args(["-o", "rss=", "-p", &pid.to_string()]).output().unwrap();
        String::from_utf8_lossy(&out.stdout).trim().parse::<u64>().unwrap() * 1024
    }
}

// ---- remote desktops (ADR 0038 §3) ----
// Measured against a VNC server inside this process that sends uncompressed pictures, the most bytes a
// picture can be. Nothing here is a real network or a real server: it is what Shellglow's own side costs.

use shellglow_core::vnc::{VncEvent, VncOptions, VncSession};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream, WriteHalf};
use tokio::sync::mpsc;

const SIZES: [(&str, u16, u16); 3] = [("1080p", 1920, 1080), ("1440p", 2560, 1440), ("4K", 3840, 2160)];

type RemoteScreen = (VncSession, mpsc::Receiver<VncEvent>, WriteHalf<DuplexStream>);

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().build().unwrap()
}

/// A session with a screen of this size and the server's end of it. What the client asks is read and dropped.
async fn remote_screen(width: u16, height: u16) -> RemoteScreen {
    let (client, mut server) = tokio::io::duplex(1 << 22);
    let o = VncOptions { timeout: Duration::from_secs(20), ..VncOptions::new("localhost") };
    let hello = async {
        let mut buf = [0u8; 16];
        server.write_all(b"RFB 003.008\n").await.unwrap();
        server.read_exact(&mut buf[..12]).await.unwrap();
        // One way to sign in: none.
        server.write_all(&[1, 1]).await.unwrap();
        server.read_exact(&mut buf[..1]).await.unwrap();
        server.write_all(&[0; 4]).await.unwrap();
        server.read_exact(&mut buf[..1]).await.unwrap();
        let mut init = Vec::new();
        init.extend(width.to_be_bytes());
        init.extend(height.to_be_bytes());
        init.extend([0u8; 16]);
        init.extend(4u32.to_be_bytes());
        init.extend(b"desk");
        server.write_all(&init).await.unwrap();
        server
    };
    let (connected, server) = tokio::join!(VncSession::connect(Box::new(client), o), hello);
    let (session, events) = connected.unwrap();
    let (mut asks, send) = tokio::io::split(server);
    tokio::spawn(async move {
        let mut buf = vec![0u8; 4096];
        while asks.read(&mut buf).await.is_ok_and(|n| n > 0) {}
    });
    (session, events, send)
}

/// One update of the remote screen: this rectangle, uncompressed.
fn picture(x: u16, y: u16, width: u16, height: u16) -> Vec<u8> {
    let mut m = vec![0, 0, 0, 1];
    for v in [x, y, width, height] {
        m.extend(v.to_be_bytes());
    }
    m.extend(0i32.to_be_bytes());
    let pixels = usize::from(width) * usize::from(height);
    m.extend((0..pixels).flat_map(|i| [(i % 251) as u8, (i % 241) as u8, (i % 239) as u8, 0]));
    m
}

/// Sends updates one after another, each when the last was drawn. How long each took, shortest first.
async fn draw(s: &mut RemoteScreen, message: &[u8], times: usize) -> Vec<Duration> {
    let mut all = Vec::with_capacity(times);
    for _ in 0..times {
        let start = Instant::now();
        s.2.write_all(message).await.unwrap();
        loop {
            match tokio::time::timeout(Duration::from_secs(60), s.1.recv()).await.unwrap().unwrap() {
                VncEvent::Damage(_) => break,
                VncEvent::Closed(why) => panic!("{why:?}"),
                _ => {}
            }
        }
        all.push(start.elapsed());
    }
    all.sort();
    all
}

fn a_second(each: Duration) -> f64 {
    1.0 / each.as_secs_f64()
}

#[test]
fn a_remote_screen_is_drawn_faster_than_it_is_shown() {
    let _one = alone();
    let rt = runtime();
    for (name, width, height) in SIZES {
        let (whole, small, bytes) = rt.block_on(async {
            let mut s = remote_screen(width, height).await;
            let whole = draw(&mut s, &picture(0, 0, width, height), 20).await;
            let small = draw(&mut s, &picture(width / 2, height / 2, 64, 64), 300).await;
            let bytes = s.0.with_frame(|f| f.rgba.len());
            s.0.close();
            (whole, small, bytes)
        });
        let (mid, small_mid, small_p99) =
            (whole[whole.len() / 2], small[small.len() / 2], small[small.len() * 99 / 100]);
        report(
            &format!("remote screen {name}, whole picture uncompressed"),
            format!("{mid:?} median, {:.0} a second", a_second(mid)),
        );
        report(
            &format!("remote screen {name}, 64x64 change"),
            format!("{small_mid:?} median, {small_p99:?} p99"),
        );
        report(
            &format!("remote screen {name}, picture kept"),
            format!("{:.1} MB", bytes as f64 / f64::from(1 << 20)),
        );
        // A change the size of a typed word is in the picture well within one frame of the display.
        assert!(small_mid < budget(1000.0 / 60.0), "{name}: {small_mid:?}");
        // A whole picture with no compression is the most there is to do: still more than ten a second.
        assert!(mid < budget(100.0), "{name}: {mid:?}");
    }
}

#[test]
fn four_remote_screens_at_once_keep_their_pace() {
    let _one = alone();
    let rt = runtime();
    let message = Arc::new(picture(0, 0, 1920, 1080));
    let times: Vec<Duration> = rt.block_on(async {
        let mut tasks = Vec::new();
        for _ in 0..4 {
            let message = message.clone();
            tasks.push(tokio::spawn(async move {
                let mut s = remote_screen(1920, 1080).await;
                let all = draw(&mut s, &message, 30).await;
                s.0.close();
                all[all.len() / 2]
            }));
        }
        let mut out = Vec::new();
        for t in tasks {
            out.push(t.await.unwrap());
        }
        out
    });
    let worst = times.iter().copied().max().unwrap();
    report(
        "four 1080p remote screens at once, whole picture uncompressed",
        format!("{worst:?} median on the slowest, {:.0} a second each", a_second(worst)),
    );
    assert!(worst < budget(100.0), "{times:?}");
}

#[test]
fn typing_stays_within_a_frame_beside_remote_screens() {
    let _one = alone();
    let rt = runtime();
    let stop = Arc::new(AtomicBool::new(false));
    let drawn = Arc::new(AtomicUsize::new(0));
    let message = Arc::new(picture(0, 0, 1920, 1080));
    let mut busy = Vec::new();
    for _ in 0..2 {
        let (stop, drawn, message) = (stop.clone(), drawn.clone(), message.clone());
        busy.push(rt.spawn(async move {
            let mut s = remote_screen(1920, 1080).await;
            while !stop.load(Ordering::Relaxed) {
                draw(&mut s, &message, 1).await;
                drawn.fetch_add(1, Ordering::Relaxed);
            }
            s.0.close();
        }));
    }
    while drawn.load(Ordering::Relaxed) < 2 {
        std::thread::sleep(Duration::from_millis(5));
    }
    let mut t = Terminal::new(200, 60, TermOptions::default());
    let mut r = renderer();
    t.feed("ana@web:~$ ".as_bytes());
    r.paint(&mut t, ON);
    let (began, before) = (Instant::now(), drawn.load(Ordering::Relaxed));
    let mut all = Vec::new();
    for i in 0..300u32 {
        let c = char::from(b'a' + (i % 26) as u8);
        let s = Instant::now();
        t.feed(c.to_string().as_bytes());
        r.paint(&mut t, ON);
        all.push(s.elapsed());
        // Typing leaves gaps: the remote screens keep being drawn in them.
        std::thread::sleep(Duration::from_millis(2));
    }
    let pace = (drawn.load(Ordering::Relaxed) - before) as f64 / began.elapsed().as_secs_f64();
    stop.store(true, Ordering::Relaxed);
    for b in busy {
        rt.block_on(b).unwrap();
    }
    all.sort();
    let p99 = all[all.len() * 99 / 100];
    report(
        "keystroke to pixels p99 beside two 1080p remote screens",
        format!("{p99:?} while {pace:.0} whole pictures a second were drawn (budget {FRAME_MS:.2} ms)"),
    );
    assert!(pace > 0.0);
    assert!(p99 < budget(FRAME_MS), "{p99:?}");
}

/// What the Hosts page asks of the core each time it shows its list: thousands of hosts, hundreds of groups.
#[test]
fn a_large_inventory_is_listed_within_the_hard_limit() {
    use shellglow_core::hosts::{Filter, GroupTree, find};
    use shellglow_core::model::{Group, Host};
    let _one = alone();
    let groups: Vec<Group> = (0..500)
        .map(|i| Group {
            id: format!("g{i:04}"),
            name: format!("Site {i:04}"),
            parent: (i % 10 != 0).then(|| format!("g{:04}", i / 10 * 10)),
            ..Default::default()
        })
        .collect();
    let mut hosts: Vec<Host> = (0..10_000)
        .map(|i| Host {
            id: format!("h{i:05}"),
            label: format!("web-{i:05}"),
            address: format!("10.0.{}.{}", i / 250, i % 250),
            group: Some(format!("g{:04}", i % 500)),
            ..Default::default()
        })
        .collect();
    let listed = |hosts: &[Host]| {
        let mut all: Vec<Duration> = (0..20)
            .map(|_| {
                let s = Instant::now();
                let tree = GroupTree::new(groups.clone());
                let counts = tree.counts(hosts);
                assert_eq!(counts.values().sum::<usize>(), 10_000 + 9_000);
                for h in find(&Filter::default(), hosts, &tree) {
                    std::hint::black_box((tree.username(h), tree.path(h.group.as_deref())));
                }
                s.elapsed()
            })
            .collect();
        all.sort();
        all[all.len() / 2]
    };
    let p50 = listed(&hosts);
    // As people's hosts are: in no order, so that sorting them is work.
    for (i, h) in hosts.iter_mut().enumerate() {
        h.label = format!("web-{:05}", i * 7919 % 10_000);
    }
    let unsorted = listed(&hosts);
    report("large inventory listed p50", format!("{p50:?}, {unsorted:?} unsorted (budget 50 ms)"));
    record("large_inventory_ms", ms(p50));
    record("large_inventory_unsorted_ms", ms(unsorted));
    assert!(p50 < budget(50.0), "{p50:?}");
    assert!(unsorted < budget(50.0), "{unsorted:?}");
}
