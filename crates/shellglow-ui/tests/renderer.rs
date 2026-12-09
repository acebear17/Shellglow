// SPDX-License-Identifier: GPL-3.0-only
//! The renderer evaluation of ADR 0021 R4: it measures, it never switches. Each renderer in
//! `SHELLGLOW_RENDERERS` (values of `SLINT_BACKEND`; only a build with the `skia-eval` feature honours
//! `winit-skia`) runs the scenarios the harness can run by itself, alternating renderers after one discarded
//! warm-up run; the results go to a Markdown file with the raw data beside it as JSON lines. The scenarios and
//! gates it can't judge by itself are listed as such; `benches/renderer/README.md` says how they are run.
//!
//! - `the_harness_runs_end_to_end_with_the_software_renderer`: CI, three runs, software only.
//! - `owner_run` (ignored): the reference machines, thirty runs, both renderers.
//! - `collect` (ignored): every machine's file into `docs/benchmarks/renderer-skia.md`.
// A test fails by panicking.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

const SOFTWARE: &str = "winit-software";
const SKIA: &str = "winit-skia";

struct Config {
    renderers: Vec<String>,
    runs: usize,
    out: PathBuf,
    machine: String,
}

impl Config {
    fn from_env(runs: usize, out: PathBuf) -> Self {
        let renderers: Vec<String> = std::env::var("SHELLGLOW_RENDERERS")
            .unwrap_or_else(|_| SOFTWARE.into())
            .split(',')
            .map(|r| r.trim().to_string())
            .filter(|r| !r.is_empty())
            .collect();
        for r in &renderers {
            assert!(r == SOFTWARE || r == SKIA, "SHELLGLOW_RENDERERS: {r} is neither {SOFTWARE} nor {SKIA}");
        }
        Self {
            renderers,
            runs: std::env::var("SHELLGLOW_RENDERER_RUNS").ok().and_then(|n| n.parse().ok()).unwrap_or(runs),
            out: std::env::var_os("SHELLGLOW_RENDERER_RESULTS").map_or(out, PathBuf::from),
            machine: std::env::var("SHELLGLOW_RENDERER_MACHINE")
                .unwrap_or_else(|_| format!("CI, {} {}", std::env::consts::OS, std::env::consts::ARCH)),
        }
    }
}

/// Linux without a display can't show a window: the harness says so instead of failing.
fn no_screen() -> bool {
    cfg!(target_os = "linux")
        && std::env::var_os("DISPLAY").is_none()
        && std::env::var_os("WAYLAND_DISPLAY").is_none()
}

/// Launches the program with a renderer and waits for it to end; how long that took.
fn launch(renderer: &str, args: &[&std::ffi::OsStr]) -> Duration {
    let s = Instant::now();
    let ok = Command::new(env!("CARGO_BIN_EXE_shellglow"))
        .env("SLINT_BACKEND", renderer)
        .args(args)
        .status()
        .unwrap()
        .success();
    assert!(ok, "{renderer} {args:?}");
    s.elapsed()
}

/// Median, p95 and p99 by nearest rank.
fn stats(v: &[f64]) -> (f64, f64, f64) {
    let mut v = v.to_vec();
    v.sort_by(f64::total_cmp);
    let at = |p: f64| {
        let rank = ((p * v.len() as f64).ceil() as usize).clamp(1, v.len().max(1));
        v.get(rank - 1).copied().unwrap_or(f64::NAN)
    };
    (at(0.5), at(0.95), at(0.99))
}

/// How many pixels of two pictures differ by more than 16/255 in any channel, as a share of all; `None` when
/// their sizes differ (positions moved).
fn differing(a: &Path, b: &Path) -> Option<f64> {
    let read = |p: &Path| {
        let mut d = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(p).unwrap()));
        d.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut r = d.read_info().unwrap();
        let mut buf = vec![0; r.output_buffer_size().unwrap()];
        let info = r.next_frame(&mut buf).unwrap();
        buf.truncate(info.buffer_size());
        (info.width, info.height, info.color_type.samples(), buf)
    };
    let (wa, ha, ca, pa) = read(a);
    let (wb, hb, cb, pb) = read(b);
    if (wa, ha, ca) != (wb, hb, cb) {
        return None;
    }
    let pixels = pa.chunks(ca).zip(pb.chunks(cb));
    let total = (wa as usize * ha as usize).max(1);
    let off = pixels.filter(|(x, y)| x.iter().zip(y.iter()).any(|(p, q)| p.abs_diff(*q) > 16)).count();
    Some(off as f64 / total as f64)
}

/// The Slint version the build uses, from the lock file.
fn slint_version() -> String {
    let lock = include_str!("../../../Cargo.lock");
    lock.split("[[package]]")
        .find(|p| p.contains("\nname = \"slint\"\n"))
        .and_then(|p| p.lines().find_map(|l| l.strip_prefix("version = \"")))
        .map(|v| v.trim_end_matches('"').to_string())
        .unwrap_or_default()
}

/// Runs what the harness can run, writes the results and returns their text.
fn run(cfg: &Config) -> String {
    let tmp = std::env::temp_dir().join(format!("shellglow-renderer-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let profile = tmp.join("profile");
    let mut raw = String::new();
    let mut s1: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    // S1, cold start: one warm-up run each, discarded, then the renderers alternate.
    for round in 0..=cfg.runs {
        let mut order = cfg.renderers.clone();
        if round % 2 == 1 {
            order.reverse();
        }
        for r in &order {
            let t = launch(r, &["--startup-probe".as_ref(), "--profile".as_ref(), profile.as_os_str()]);
            if round > 0 {
                let ms = t.as_secs_f64() * 1000.0;
                let _ = writeln!(
                    raw,
                    "{{\"scenario\":\"S1\",\"renderer\":\"{r}\",\"run\":{round},\"ms\":{ms:.3}}}"
                );
                s1.entry(r.clone()).or_default().push(ms);
            }
        }
    }
    // S9: the program (both renderers are in one build; packages are compared by hand).
    let exe = std::fs::metadata(env!("CARGO_BIN_EXE_shellglow")).map(|m| m.len()).unwrap_or(0);
    let _ = writeln!(raw, "{{\"scenario\":\"S9\",\"bytes\":{exe}}}");
    // S12: the screenshot scene with each renderer.
    let mut pictures = Vec::new();
    for r in &cfg.renderers {
        let file = tmp.join(format!("{r}.png"));
        launch(r, &["--screenshot".as_ref(), file.as_os_str(), "--profile".as_ref(), profile.as_os_str()]);
        assert!(file.exists(), "{r}: no picture");
        pictures.push((r.clone(), file));
    }
    let mut g9 = None;
    if let [(_, first), rest @ ..] = pictures.as_slice() {
        for (r, file) in rest {
            let d = differing(first, file);
            let _ = writeln!(
                raw,
                "{{\"scenario\":\"S12\",\"renderer\":\"{r}\",\"differing\":{}}}",
                d.unwrap_or(1.0)
            );
            g9 = Some(d);
        }
    }

    let release = !cfg!(debug_assertions);
    let mut md = String::new();
    let _ = writeln!(md, "<!-- SPDX-License-Identifier: GPL-3.0-only -->");
    let _ = writeln!(md, "# Renderer evaluation: {}\n", cfg.machine);
    let _ = writeln!(
        md,
        "Slint {}, {} {}, {} build, {} runs per renderer after one warm-up. Renderers: {}.\n",
        slint_version(),
        std::env::consts::OS,
        std::env::consts::ARCH,
        if release { "release" } else { "debug" },
        cfg.runs,
        cfg.renderers.join(", ")
    );
    let _ = writeln!(md, "## Results\n\n| Scenario | Renderer | Median | p95 | p99 |\n|---|---|---|---|---|");
    for (r, v) in &s1 {
        let (m, p95, p99) = stats(v);
        let _ = writeln!(md, "| S1 cold start (ms) | {r} | {m:.1} | {p95:.1} | {p99:.1} |");
    }
    let _ = writeln!(md, "| S9 program (bytes) | all | {exe} | | |");
    for (r, file) in &pictures {
        let _ =
            writeln!(md, "| S12 screenshot | {r} | {} | | |", file.file_name().unwrap().to_string_lossy());
    }
    let _ = writeln!(md, "\n## Gates\n\n| Gate | Result |\n|---|---|");
    let p95 = |r: &str| s1.get(r).map(|v| stats(v).1);
    let g1 = match (p95(SOFTWARE), p95(SKIA)) {
        _ if !release => "not judged: debug build".to_string(),
        (Some(s), Some(k)) => {
            let pass = s < 300.0 && k < 300.0 && k <= s * 1.10;
            format!("{}: software p95 {s:.1} ms, Skia p95 {k:.1} ms", if pass { "pass" } else { "FAIL" })
        }
        (Some(s), None) => format!("software only: p95 {s:.1} ms (budget 300 ms); Skia not run"),
        _ => "not run".into(),
    };
    let _ = writeln!(md, "| G1 cold start | {g1} |");
    let g9 = match g9 {
        None => "Skia not run".to_string(),
        Some(None) => "FAIL: the pictures differ in size".to_string(),
        Some(Some(d)) => format!(
            "{}: {:.3} % of pixels differ by more than 16/255 (positions read through the testing backend: by hand)",
            if d <= 0.005 { "pass" } else { "FAIL" },
            d * 100.0
        ),
    };
    let _ = writeln!(md, "| G9 no visual change (pixels) | {g9} |");
    for gate in ["G2", "G3", "G4", "G5", "G6", "G7", "G8", "G10", "G11"] {
        let _ = writeln!(md, "| {gate} | not judged by the harness: see benches/renderer/README.md |");
    }
    let _ = writeln!(
        md,
        "\n## Outcome\n\nThe software renderer stays unless every gate passes on every reference machine and the benefit \
         criterion is met (ADR 0021 R4). This harness never changes the shipped renderer.\n"
    );
    if let Some(folder) = cfg.out.parent() {
        std::fs::create_dir_all(folder).unwrap();
    }
    std::fs::write(&cfg.out, &md).unwrap();
    std::fs::write(cfg.out.with_extension("jsonl"), &raw).unwrap();
    let _ = std::fs::remove_dir_all(&tmp);
    md
}

#[test]
fn the_harness_runs_end_to_end_with_the_software_renderer() {
    if no_screen() {
        println!("renderer harness: skipped, no screen");
        return;
    }
    let cfg = Config::from_env(3, PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("renderer-skia.md"));
    let md = run(&cfg);
    println!("{md}");
    assert!(md.contains("| S1 cold start (ms) | winit-software |"), "{md}");
    assert!(md.contains("| G1 cold start |") && md.contains("| G11 |"));
    let raw = std::fs::read_to_string(cfg.out.with_extension("jsonl")).unwrap();
    assert_eq!(raw.lines().filter(|l| l.contains("\"S1\"")).count(), cfg.runs * cfg.renderers.len());
}

/// The reference machines (W1-W3, L1, L2): `SHELLGLOW_RENDERERS=winit-software,winit-skia`, thirty runs, the
/// results in `docs/benchmarks/renderer-skia-<machine>.md`.
#[test]
#[ignore = "run by the maintainer on each reference machine (benches/renderer/README.md)"]
fn owner_run() {
    assert!(!no_screen(), "the reference runs need a screen");
    let id = std::env::var("SHELLGLOW_RENDERER_ID").expect("SHELLGLOW_RENDERER_ID: W1, W2, W3, L1 or L2");
    let out =
        Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../docs/benchmarks/renderer-skia-{id}.md"));
    let cfg = Config::from_env(30, out);
    println!("{}", run(&cfg));
}

/// Every machine's results into `docs/benchmarks/renderer-skia.md`.
#[test]
#[ignore = "run by the maintainer once every reference machine has its results (benches/renderer/README.md)"]
fn collect() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/benchmarks");
    let mut parts: Vec<PathBuf> = std::fs::read_dir(&folder)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("renderer-skia-") && n.ends_with(".md"))
        })
        .collect();
    parts.sort();
    assert!(!parts.is_empty(), "no docs/benchmarks/renderer-skia-<machine>.md yet");
    let mut md = String::from(
        "<!-- SPDX-License-Identifier: GPL-3.0-only -->\n# Skia evaluation (ADR 0021 R4)\n\n\
         Collected from each reference machine's results; the raw data is in the `.jsonl` file beside each.\n",
    );
    for p in &parts {
        let text = std::fs::read_to_string(p).unwrap();
        let body = text.lines().skip_while(|l| l.starts_with("<!--")).collect::<Vec<_>>().join("\n");
        let _ = write!(md, "\n{}\n", body.replace("\n## ", "\n### ").replacen("# ", "## ", 1));
    }
    std::fs::write(folder.join("renderer-skia.md"), md).unwrap();
}
