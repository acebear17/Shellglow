// SPDX-License-Identifier: GPL-3.0-only
//! The performance regression gate (ADR 0004 #1).
//!
//! `budget_gate [--base main.json] [--write median.json] run1.json run2.json run3.json`
//!
//! Takes the median of each metric over the runs, writes it with `--write`, and compares it with `main`'s file
//! from `--base`. A metric more than 5 % worse than `main` fails the gate, unless the difference is noise: under
//! 0.05 ms for times (`_ms`), under 0.1 MB for memory (`_mb`). Without a readable base it only reports.

use std::collections::BTreeMap;
use std::process::ExitCode;

type Results = BTreeMap<String, f64>;

/// How much worse than `main` a metric may get.
const ALLOWED: f64 = 0.05;

/// Differences this small are noise.
fn noise(metric: &str) -> f64 {
    if metric.ends_with("_mb") { 0.1 } else { 0.05 }
}

/// The median of each metric over the runs that have it.
fn median(runs: &[Results]) -> Results {
    let mut values: BTreeMap<&str, Vec<f64>> = BTreeMap::new();
    for run in runs {
        for (k, v) in run {
            values.entry(k).or_default().push(*v);
        }
    }
    values
        .into_iter()
        .filter_map(|(k, mut v)| {
            v.sort_by(f64::total_cmp);
            let n = v.len();
            let m = if n % 2 == 1 {
                v.get(n / 2).copied()
            } else {
                Some((v.get(n / 2 - 1)? + v.get(n / 2)?) / 2.0)
            };
            m.map(|m| (k.to_string(), m))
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
                format!("{k}: {v:.3} against {b:.3} on main (+{:.1} %)", worse / b.max(f64::EPSILON) * 100.0)
            })
        })
        .collect()
}

fn read(path: &str) -> Result<Results, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("{path}: {e}"))
}

fn startup_budget(runs: &[Results]) -> Result<(), &'static str> {
    let [a, b, c] = runs else { return Err("cold start requires three runs") };
    let sample = |run: &Results| run.get("cold_start_ms").copied().ok_or("missing cold start measurement");
    let mut samples = [sample(a)?, sample(b)?, sample(c)?];
    samples.sort_by(f64::total_cmp);
    let [_, median, _] = samples;
    if median < 300.0 { Ok(()) } else { Err("median cold start reached the 300 ms limit") }
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let (mut base, mut write, mut runs) = (None, None, Vec::new());
    while let Some(a) = args.next() {
        match a.as_str() {
            "--base" => base = args.next(),
            "--write" => write = args.next(),
            _ => runs.push(a),
        }
    }
    let mut results = Vec::new();
    for r in &runs {
        match read(r) {
            Ok(v) => results.push(v),
            Err(e) => {
                eprintln!("can't read a run: {e}");
                return ExitCode::FAILURE;
            }
        }
    }
    if results.is_empty() {
        eprintln!("no runs given");
        return ExitCode::FAILURE;
    }
    let now = median(&results);
    for (k, v) in &now {
        println!("{k}: {v:.3}");
    }
    if let Err(reason) = startup_budget(&results) {
        eprintln!("{reason}");
        return ExitCode::FAILURE;
    }
    if let Some(w) = write {
        let written = serde_json::to_vec_pretty(&now)
            .map_err(|e| e.to_string())
            .and_then(|b| std::fs::write(&w, b).map_err(|e| format!("{w}: {e}")));
        if let Err(e) = written {
            eprintln!("can't write the median: {e}");
            return ExitCode::FAILURE;
        }
    }
    let Some(base) = base.and_then(|b| {
        read(&b).map_err(|e| println!("no results from main to compare with ({e}): reporting only")).ok()
    }) else {
        return ExitCode::SUCCESS;
    };
    let worse = regressions(&base, &now);
    if worse.is_empty() {
        println!("within 5 % of main");
        ExitCode::SUCCESS
    } else {
        for w in &worse {
            eprintln!("slower than main: {w}");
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
    fn startup_needs_three_samples_and_a_median_below_300_ms() {
        let run = |ms| results(&[("cold_start_ms", ms)]);
        assert!(startup_budget(&[run(50.0), run(900.0), run(80.0)]).is_ok());
        assert!(startup_budget(&[run(50.0), run(300.0), run(900.0)]).is_err());
        assert!(startup_budget(&[run(50.0), Results::new(), run(80.0)]).is_err());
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
    fn the_median_of_three_runs_is_taken() {
        let runs = [
            results(&[("a_ms", 3.0), ("b_ms", 1.0)]),
            results(&[("a_ms", 1.0), ("b_ms", 9.0)]),
            results(&[("a_ms", 2.0)]),
        ];
        let m = median(&runs);
        assert_eq!(m.get("a_ms"), Some(&2.0));
        assert_eq!(m.get("b_ms"), Some(&5.0));
    }
}
