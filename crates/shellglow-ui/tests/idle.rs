// SPDX-License-Identifier: GPL-3.0-only
//! Idle CPU (ADR 0004 #1): the release build with one local-shell tab, left alone, uses at most
//! 150 ms of CPU time in 30 s, half a percent of one core.
// A test fails by panicking.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../shellglow-core/tests/common/budget_file.rs"]
mod budget_file;

use std::process::{Child, Command};
use std::time::Duration;

/// The CPU time a process has used so far, in milliseconds.
fn cpu_ms(pid: u32) -> f64 {
    if cfg!(windows) {
        let out = Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command"])
            .arg(format!("(Get-Process -Id {pid}).TotalProcessorTime.TotalMilliseconds"))
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().replace(',', ".").parse().unwrap()
    } else {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
        // After the program's name, which may hold spaces: state is field 3, utime 14 and stime 15.
        let rest = stat.rsplit_once(')').unwrap().1;
        let f: Vec<&str> = rest.split_whitespace().collect();
        let ticks: f64 =
            f.get(11).unwrap().parse::<f64>().unwrap() + f.get(12).unwrap().parse::<f64>().unwrap();
        let out = Command::new("getconf").arg("CLK_TCK").output().unwrap();
        let per_second: f64 = String::from_utf8_lossy(&out.stdout).trim().parse().unwrap_or(100.0);
        ticks * 1000.0 / per_second
    }
}

/// The program and anything it started, gone.
fn stop(mut child: Child) {
    if cfg!(windows) {
        let _ = Command::new("taskkill").args(["/T", "/F", "/PID", &child.id().to_string()]).output();
    }
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn an_idle_window_with_one_shell_uses_under_half_a_percent_of_one_core() {
    if cfg!(debug_assertions) {
        println!("BUDGET idle CPU: skipped, debug build (the budget is for releases)");
        return;
    }
    if cfg!(target_os = "linux")
        && std::env::var_os("DISPLAY").is_none()
        && std::env::var_os("WAYLAND_DISPLAY").is_none()
    {
        println!("BUDGET idle CPU: skipped, no screen");
        return;
    }
    let profile = std::env::temp_dir().join(format!("shellglow-idle-{}", std::process::id()));
    let folder = std::env::temp_dir();
    let mut child = Command::new(env!("CARGO_BIN_EXE_shellglow"))
        .arg("--profile")
        .arg(&profile)
        .arg("--open-folder")
        .arg(&folder)
        .spawn()
        .unwrap();
    let pid = child.id();
    std::thread::sleep(Duration::from_secs(5));
    // Only one runs for each account (ADR 0058).
    assert!(
        child.try_wait().unwrap().is_none(),
        "it ended: close the Shellglow that is open, then try again"
    );
    let before = cpu_ms(pid);
    std::thread::sleep(Duration::from_secs(30));
    let used = cpu_ms(pid) - before;
    stop(child);
    let _ = std::fs::remove_dir_all(&profile);
    println!("BUDGET idle CPU: {used:.0} ms in 30 s (budget 150 ms)");
    budget_file::record("idle_cpu_ms", used);
    assert!(used <= 150.0, "{used} ms");
}
