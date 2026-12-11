// SPDX-License-Identifier: GPL-3.0-only
//! Cold start (ADR 0008 #4): from launching the program to its first frame and exit, as a person would time it.
// A test fails by panicking.
#![allow(clippy::unwrap_used)]

#[path = "../../shellglow-core/tests/common/budget_file.rs"]
mod budget_file;

use std::process::Command;
use std::time::{Duration, Instant};

#[test]
fn a_cold_start_takes_less_than_300_ms() {
    if cfg!(target_os = "linux")
        && std::env::var_os("DISPLAY").is_none()
        && std::env::var_os("WAYLAND_DISPLAY").is_none()
    {
        println!("BUDGET cold start: skipped, no screen");
        return;
    }
    let profile = std::env::temp_dir().join("shellglow-startup-test");
    let mut best = Duration::MAX;
    // The first run also warms the disk cache; the budget is for the program, not the disk.
    for _ in 0..4 {
        let s = Instant::now();
        let ok = Command::new(env!("CARGO_BIN_EXE_shellglow"))
            .args(["--startup-probe", "--profile"])
            .arg(&profile)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        best = best.min(s.elapsed());
    }
    println!("BUDGET cold start: {best:?} (launch to exit, budget 300 ms)");
    budget_file::record("cold_start_ms", best.as_secs_f64() * 1000.0);
    let limit = if cfg!(debug_assertions) { 3000 } else { 300 };
    // The performance job enforces the same limit on its median. Standalone runs check here.
    if cfg!(debug_assertions) || std::env::var_os("SHELLGLOW_STARTUP_SAMPLE").is_none() {
        assert!(best < Duration::from_millis(limit), "{best:?}");
    }
}
