// SPDX-License-Identifier: GPL-3.0-only
//! The performance regression gate (ADR 0004 #1).
//!
//! `budget_gate [--base base-run.json]... run.json...`
//!
//! The runs are of the change; each `--base` is a run of the commit it starts from, measured on the same machine
//! and in turns with it (`scripts/ci-performance.sh`): hosted machines differ far more than 5 % from each other.
//! A metric more than 5 % worse than the base fails the gate, unless the difference is below what the measurement
//! can tell apart (`noise`). Times must be worse in both their best run and their median: one lucky run moves the
//! best, and a machine that is slow for a while moves the median, but a slower program moves both. Memory is judged
//! by its median alone. Without `--base` it only reports.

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
        // A step over compacted scrollback lasts about 2 ms on a hosted machine, and its 95th percentile moves by up
        // to 0.2 ms (best and median) and 0.25 ms (scrolling, median) between base and change runs of code that
        // doesn't touch the terminal.
        "compact_step_p95_ms" => 0.25,
        "scroll_compacted_p95_ms" => 0.3,
        _ if metric.ends_with("_mb") => 0.1,
        _ => 0.05,
    }
}

/// One value for each metric from the runs that have it: the one at the place `at` gives for the metric and its
/// number of runs, lowest first.
fn one_of(runs: &[Results], at: impl Fn(&str, usize) -> usize) -> Results {
    let mut values: BTreeMap<&str, Vec<f64>> = BTreeMap::new();
    for (k, v) in runs.iter().flatten() {
        values.entry(k).or_default().push(*v);
    }
    values
        .into_iter()
        .filter_map(|(k, mut v)| {
            v.sort_by(f64::total_cmp);
            v.get(at(k, v.len())).map(|v| (k.to_string(), *v))
        })
        .collect()
}

fn median(runs: &[Results]) -> Results {
    one_of(runs, |_, n| n / 2)
}

/// The lowest time. Memory has no best run, as a run can read it too low as well as too high: its median again.
fn best(runs: &[Results]) -> Results {
    one_of(runs, |k, n| if k.ends_with("_mb") { n / 2 } else { 0 })
}

/// The metrics that got worse than allowed, as lines to print.
fn regressions(base: &[Results], now: &[Results]) -> Vec<String> {
    let worse = |metric: &str, base: &Results, now: &Results| {
        let (b, v) = (*base.get(metric)?, *now.get(metric)?);
        (v - b > noise(metric) && v - b > b * ALLOWED).then(|| {
            format!("{v:.3} against {b:.3} on the base (+{:.1} %)", (v - b) / b.max(f64::EPSILON) * 100.0)
        })
    };
    let (base_median, now_median) = (median(base), median(now));
    let (base_best, now_best) = (best(base), best(now));
    now_median
        .keys()
        .filter_map(|k| {
            let median = worse(k, &base_median, &now_median)?;
            let best = worse(k, &base_best, &now_best)?;
            Some(format!("{k}: median {median}, best {best}"))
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
            (b, n)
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
    for (kind, base, now) in [("median", median(&base), median(&now)), ("best", best(&base), best(&now))] {
        for (k, v) in &now {
            match base.get(k) {
                Some(b) => println!("{k}, {kind}: {v:.3} (base {b:.3})"),
                None => println!("{k}, {kind}: {v:.3}"),
            }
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
        assert_eq!(regressions(std::slice::from_ref(&main), &[slower]).len(), 1);
        let heavier = results(&[("scroll_p95_ms", 2.0), ("idle_tab_mb", 9.9)]);
        assert_eq!(regressions(&[main], &[heavier]).len(), 1);
    }

    #[test]
    fn small_changes_and_noise_pass() {
        let main = results(&[("keystroke_p99_ms", 0.10), ("cold_start_ms", 200.0), ("idle_tab_mb", 1.0)]);
        // 4 % worse, a 0.04 ms difference (40 % of a tiny number) and 0.09 MB: all pass.
        let now = results(&[("keystroke_p99_ms", 0.14), ("cold_start_ms", 208.0), ("idle_tab_mb", 1.09)]);
        assert!(regressions(std::slice::from_ref(&main), &[now]).is_empty());
        // A metric main doesn't have yet is reported, not judged.
        assert!(regressions(&[main], &[results(&[("idle_cpu_ms", 999.0)])]).is_empty());
    }

    fn runs(metric: &str, values: [f64; 5]) -> Vec<Results> {
        values.iter().map(|v| results(&[(metric, *v)])).collect()
    }

    // The numbers of these three tests are from CI.
    #[test]
    fn one_fast_run_of_the_base_does_not_fail_the_change() {
        let base = runs("flood_worst_frame_ms", [4.24, 6.59, 6.90, 6.80, 6.43]);
        let now = runs("flood_worst_frame_ms", [6.87, 6.63, 6.92, 6.82, 7.16]);
        assert!(regressions(&base, &now).is_empty(), "{:?}", regressions(&base, &now));
    }

    #[test]
    fn a_machine_that_is_slow_for_a_while_does_not_fail_the_change() {
        // The slow spell covered three runs of the change and one of the base.
        let base = runs("scroll_p95_ms", [0.43, 0.43, 0.43, 0.84, 0.43]);
        let now = runs("scroll_p95_ms", [0.43, 0.43, 0.85, 0.85, 0.85]);
        assert!(regressions(&base, &now).is_empty(), "{:?}", regressions(&base, &now));
    }

    #[test]
    fn the_compacted_scrollback_s_own_scatter_does_not_fail_the_change() {
        // Windows, a change that doesn't touch the terminal: +8.8 % median, +6.3 % best.
        let base = runs("compact_step_p95_ms", [1.80, 1.92, 1.83, 2.30, 1.88]);
        let now = runs("compact_step_p95_ms", [1.99, 2.37, 2.68, 1.92, 2.05]);
        assert!(regressions(&base, &now).is_empty(), "{:?}", regressions(&base, &now));
        // A real slowdown of the step still fails it.
        let slower = runs("compact_step_p95_ms", [2.30, 2.40, 2.35, 2.80, 2.38]);
        assert_eq!(regressions(&base, &slower).len(), 1);
    }

    #[test]
    fn a_change_slower_in_every_run_fails_the_gate() {
        let base = runs("cold_start_ms", [67.06, 67.56, 67.73, 68.14, 83.90]);
        let now = runs("cold_start_ms", [88.34, 88.50, 89.19, 89.22, 91.61]);
        assert_eq!(regressions(&base, &now).len(), 1);
    }

    #[test]
    fn the_best_and_the_middle_of_the_runs_are_taken() {
        let runs = [
            results(&[("a_ms", 3.0), ("b_ms", 1.0)]),
            results(&[("a_ms", 1.0), ("b_ms", 9.0)]),
            results(&[("a_ms", 2.0)]),
        ];
        assert_eq!(best(&runs), results(&[("a_ms", 1.0), ("b_ms", 1.0)]));
        assert_eq!(median(&runs), results(&[("a_ms", 2.0), ("b_ms", 9.0)]));
    }

    #[test]
    fn the_scatter_of_identical_builds_passes() {
        let base = [results(&[
            ("scroll_p95_ms", 0.47),
            ("flood_worst_frame_ms", 5.8),
            ("idle_cpu_ms", 46.9),
            ("cold_start_ms", 55.0),
        ])];
        let now = [results(&[
            ("scroll_p95_ms", 0.56),
            ("flood_worst_frame_ms", 7.2),
            ("idle_cpu_ms", 62.5),
            ("cold_start_ms", 59.0),
        ])];
        assert!(regressions(&base, &now).is_empty(), "{:?}", regressions(&base, &now));
    }

    // Seen on Windows: the first process of a job read 5.4 MB, the nine after it 7.0 MB.
    #[test]
    fn one_low_memory_reading_does_not_set_the_base() {
        let run = |mb| results(&[("idle_tab_mb", mb)]);
        let base = [run(5.4), run(7.0), run(7.0), run(7.0), run(7.0)];
        let now = [run(7.0), run(7.0), run(7.0), run(7.0), run(7.0)];
        assert!(regressions(&base, &now).is_empty(), "{:?}", regressions(&base, &now));
    }
}
