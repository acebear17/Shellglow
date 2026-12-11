// SPDX-License-Identifier: GPL-3.0-only
//! The performance regression gate (ADR 0004 #1).
//!
//! `budget_gate [--base base-run.json]... run.json...`
//!
//! The runs are of the change; each `--base` is a run of the commit it starts from, measured on the same machine
//! and in turns with it (`scripts/ci-performance.sh`): hosted machines differ far more than 5 % from each other.
//! Takes the best time of each metric on each side, as a busy machine only ever makes a run slower, and the
//! median of the memory readings. A metric more than 5 % worse than the base fails the gate, unless the difference is below what the measurement can
//! tell apart (`noise`). Without `--base` it only reports.

use std::collections::BTreeMap;
use std::process::ExitCode;

type Results = BTreeMap<String, f64>;

/// How much worse than the base a metric may get.
const ALLOWED: f64 = 0.05;

/// Differences this small are noise: how far runs of the same code on one machine can differ.
fn noise(metric: &str) -> f64 {
    match metric {
        // The CPU time of an idle process is counted in timer ticks of 10 ms (Linux) or 16 ms (Windows).
        "idle_cpu_ms" => 35.0,
        // Launching a process: the loader and the disk.
        "cold_start_ms" => 5.0,
        // The single slowest frame of a flood: one interrupted frame decides it.
        "flood_worst_frame_ms" => 2.0,
        "scroll_p95_ms" => 0.15,
        _ if metric.ends_with("_mb") => 0.1,
        _ => 0.05,
    }
}

/// One value for each metric from the runs that have it: the best (lowest) for times, the median for memory,
/// which a run can read too low as well as too high.
fn best(runs: &[Results]) -> Results {
    let mut values: BTreeMap<&str, Vec<f64>> = BTreeMap::new();
    for (k, v) in runs.iter().flatten() {
        values.entry(k).or_default().push(*v);
    }
    values
        .into_iter()
        .filter_map(|(k, mut v)| {
            v.sort_by(f64::total_cmp);
            let n = if k.ends_with("_mb") { v.len() / 2 } else { 0 };
            v.get(n).map(|v| (k.to_string(), *v))
        })
        .collect()
}

/// The metrics that got worse than allowed, as lines to print.
fn regressions(base: &Results, now: &Results) -> Vec<String> {
    now.iter()
        .filter_map(|(k, v)| {
            let b = *base.get(k)?;
            let worse = v - b;
            (worse > noise(k) && worse > b * ALLOWED).then(|| {
                format!(
                    "{k}: {v:.3} against {b:.3} on the base (+{:.1} %)",
                    worse / b.max(f64::EPSILON) * 100.0
                )
            })
        })
        .collect()
}

fn read(path: &str) -> Result<Results, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("{path}: {e}"))
}

fn read_all(paths: &[String]) -> Result<Vec<Results>, String> {
    paths.iter().map(|p| read(p)).collect()
}

/// Keep the absolute startup budget independent of the best-time comparison with the base.
fn startup_budget(runs: &[Results]) -> Result<(), &'static str> {
    let mut samples = [0.0; 5];
    if samples.len() != runs.len() {
        return Err("cold start requires five runs");
    }
    for (sample, run) in samples.iter_mut().zip(runs) {
        *sample = *run.get("cold_start_ms").ok_or("missing cold start measurement")?;
    }
    samples.sort_by(f64::total_cmp);
    let [_, _, median, _, _] = samples;
    if median < 300.0 { Ok(()) } else { Err("median cold start reached the 300 ms limit") }
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let (mut base, mut runs) = (Vec::new(), Vec::new());
    while let Some(a) = args.next() {
        match a.as_str() {
            "--base" => base.extend(args.next()),
            _ => runs.push(a),
        }
    }
    let (base, now) = match (read_all(&base), read_all(&runs)) {
        (Ok(b), Ok(n)) => {
            if let Err(reason) = startup_budget(&n) {
                eprintln!("{reason}");
                return ExitCode::FAILURE;
            }
            (best(&b), best(&n))
        }
        (Err(e), _) | (_, Err(e)) => {
            eprintln!("can't read a run: {e}");
            return ExitCode::FAILURE;
        }
    };
    if now.is_empty() {
        eprintln!("no results given");
        return ExitCode::FAILURE;
    }
    for (k, v) in &now {
        match base.get(k) {
            Some(b) => println!("{k}: {v:.3} (base {b:.3})"),
            None => println!("{k}: {v:.3}"),
        }
    }
    if base.is_empty() {
        println!("no base to compare with: reporting only");
        return ExitCode::SUCCESS;
    }
    let worse = regressions(&base, &now);
    if worse.is_empty() {
        println!("within 5 % of the base, or the noise of the measurement");
        ExitCode::SUCCESS
    } else {
        for w in &worse {
            eprintln!("slower than the base: {w}");
        }
        ExitCode::FAILURE
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // Tests: a failure is the finding.
mod tests {
    use super::*;

    fn results(pairs: &[(&str, f64)]) -> Results {
        pairs.iter().map(|(k, v)| ((*k).to_string(), *v)).collect()
    }

    #[test]
    fn startup_needs_five_samples_and_a_median_below_300_ms() {
        let run = |ms| results(&[("cold_start_ms", ms)]);
        assert!(startup_budget(&[run(50.0), run(900.0), run(80.0), run(70.0), run(400.0)]).is_ok());
        assert!(startup_budget(&[run(50.0), run(300.0), run(900.0), run(70.0), run(400.0)]).is_err());
        assert!(startup_budget(&[run(50.0), run(50.0), run(50.0), run(50.0), Results::new()]).is_err());
        assert!(startup_budget(&[run(50.0)]).is_err());
    }

    #[test]
    fn a_ten_percent_slowdown_fails_the_gate() {
        let main = results(&[("scroll_p95_ms", 2.0), ("idle_tab_mb", 9.0)]);
        let slower = results(&[("scroll_p95_ms", 2.2), ("idle_tab_mb", 9.0)]);
        assert_eq!(regressions(&main, &slower).len(), 1);
        let heavier = results(&[("scroll_p95_ms", 2.0), ("idle_tab_mb", 9.9)]);
        assert_eq!(regressions(&main, &heavier).len(), 1);
    }

    #[test]
    fn small_changes_and_noise_pass() {
        let main = results(&[("keystroke_p99_ms", 0.10), ("cold_start_ms", 200.0), ("idle_tab_mb", 1.0)]);
        // 4 % worse, a 0.04 ms difference (40 % of a tiny number) and 0.09 MB: all pass.
        let now = results(&[("keystroke_p99_ms", 0.14), ("cold_start_ms", 208.0), ("idle_tab_mb", 1.09)]);
        assert!(regressions(&main, &now).is_empty());
        // A metric main doesn't have yet is reported, not judged.
        assert!(regressions(&main, &results(&[("idle_cpu_ms", 999.0)])).is_empty());
    }

    #[test]
    fn the_best_of_the_runs_is_taken() {
        let runs = [
            results(&[("a_ms", 3.0), ("b_ms", 1.0)]),
            results(&[("a_ms", 1.0), ("b_ms", 9.0)]),
            results(&[("a_ms", 2.0)]),
        ];
        assert_eq!(best(&runs), results(&[("a_ms", 1.0), ("b_ms", 1.0)]));
    }

    #[test]
    fn the_scatter_of_identical_builds_passes() {
        let base = results(&[
            ("scroll_p95_ms", 0.47),
            ("flood_worst_frame_ms", 5.8),
            ("idle_cpu_ms", 46.9),
            ("cold_start_ms", 55.0),
        ]);
        let now = results(&[
            ("scroll_p95_ms", 0.56),
            ("flood_worst_frame_ms", 7.2),
            ("idle_cpu_ms", 62.5),
            ("cold_start_ms", 59.0),
        ]);
        assert!(regressions(&base, &now).is_empty(), "{:?}", regressions(&base, &now));
    }

    // Seen on Windows: the first process of a job read 5.4 MB, the nine after it 7.0 MB.
    #[test]
    fn one_low_memory_reading_does_not_set_the_base() {
        let run = |mb| results(&[("idle_tab_mb", mb)]);
        let base = best(&[run(5.4), run(7.0), run(7.0), run(7.0), run(7.0)]);
        let now = best(&[run(7.0), run(7.0), run(7.0), run(7.0), run(7.0)]);
        assert!(regressions(&base, &now).is_empty(), "{:?}", regressions(&base, &now));
    }
}
