// SPDX-License-Identifier: GPL-3.0-only
//! A terminal is as big as its pane from its first moment, also one asked for on the command line, which is read
//! before there is a window: a shell may wrap all of its first line by the width it was opened with (FreeBSD's `sh`
//! does). With the real program, its window, and a Telnet server that is told the size.
// A test fails by panicking.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// A program that ends with the test.
struct Running(Child);
impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A screen of its own, and its name.
fn screen() -> Option<(Running, String)> {
    let mut x = Command::new("Xvfb");
    x.args(["-displayfd", "1", "-screen", "0", "1400x900x24", "-nolisten", "tcp"]);
    let mut x = Running(x.stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?);
    let mut number = String::new();
    BufReader::new(x.0.stdout.take()?).read_line(&mut number).ok()?;
    (!number.trim().is_empty()).then(|| (x, format!(":{}", number.trim())))
}

#[test]
fn a_terminal_asked_for_on_the_command_line_opens_as_big_as_it_stays() {
    // With a profile of its own, the program still uses its account's vault, and what it is started with goes to a
    // Shellglow that is open there. Its window may take the keyboard, too.
    if std::env::var_os("CI").is_none() {
        println!("skipped: only where the account is the test's own, as in CI");
        return;
    }
    let mut app = Command::new(env!("CARGO_BIN_EXE_shellglow"));
    let screen = cfg!(target_os = "linux").then(|| screen().expect("Xvfb must start (scripts/ci-linux.sh)"));
    if let Some((_, name)) = &screen {
        // Without a desktop's tray, which is reached over this bus.
        app.env("DISPLAY", name).env_remove("WAYLAND_DISPLAY");
        app.env("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nonexistent");
    }
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    server.set_nonblocking(true).unwrap();
    let profile = std::env::temp_dir().join(format!("shellglow-first-size-{}", std::process::id()));
    app.arg("--profile").arg(&profile).arg("--connect");
    let mut app = Running(app.arg(format!("telnet://{}", server.local_addr().unwrap())).spawn().unwrap());
    let start = Instant::now();
    let mut line = loop {
        if let Ok((line, _)) = server.accept() {
            break line;
        }
        assert!(app.0.try_wait().unwrap().is_none(), "the program ended");
        assert!(start.elapsed() < Duration::from_secs(60), "it never connected");
        std::thread::sleep(Duration::from_millis(5));
    };
    line.set_nonblocking(false).unwrap();
    // Asked for the size of its window, it says it at once, and again whenever that changes.
    line.write_all(&[255, 253, 31]).unwrap();
    line.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    let (mut said, mut part) = (Vec::new(), [0; 256]);
    while let Ok(n @ 1..) = line.read(&mut part) {
        said.extend(part.iter().take(n));
    }
    drop(app);
    let _ = std::fs::remove_dir_all(&profile);
    let sizes: Vec<_> = said
        .windows(7)
        .filter_map(|w| match *w {
            [255, 250, 31, a, b, c, d] => Some((u16::from_be_bytes([a, b]), u16::from_be_bytes([c, d]))),
            _ => None,
        })
        .collect();
    assert_eq!(sizes.len(), 1, "columns and rows, as told: {sizes:?}");
}
