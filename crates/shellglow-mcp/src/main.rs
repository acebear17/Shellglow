// SPDX-License-Identifier: GPL-3.0-only
//! The program an assistant starts to reach the running Shellglow.

use shellglow_core::words;
use shellglow_mcp::bridge;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

const USAGE: &str = "\
Connects an AI assistant to the running Shellglow app over standard input and output.

Usage: shellglow-mcp [--profile FOLDER]

Turn AI access on in Shellglow first. FOLDER is Shellglow's own folder, when it isn't the usual one.";

fn main() -> ExitCode {
    words::use_system_language();
    let mut profile = shellglow_core::engine::default_profile();
    let mut args = std::env::args_os().skip(1);
    while let Some(a) = args.next() {
        match a.to_str() {
            Some("--help" | "-h") => {
                println!("{}", words::say(USAGE));
                return ExitCode::SUCCESS;
            }
            Some("--version" | "-V") => {
                println!("shellglow-mcp {}", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            Some("--profile") if profile_from(&mut args, &mut profile) => {}
            _ => {
                eprintln!("{}", words::say(USAGE));
                return ExitCode::from(64);
            }
        }
    }
    let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("shellglow-mcp: {e}");
            return ExitCode::FAILURE;
        }
    };
    // Set by the program's own settings when Shellglow connected it: it tells Shellglow which program this is.
    // Wiped when it is let go.
    let key = std::env::var(shellglow_core::access::programs::KEY_VARIABLE)
        .ok()
        .map(zeroize::Zeroizing::new)
        .filter(|k| !k.is_empty());
    let done = runtime.block_on(bridge::run(
        &profile,
        key.as_ref().map(|k| k.as_str()),
        tokio::io::stdin(),
        tokio::io::stdout(),
    ));
    // Reading standard input can't be interrupted; don't wait for it.
    runtime.shutdown_timeout(Duration::from_millis(100));
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("shellglow-mcp: {e}");
            ExitCode::FAILURE
        }
    }
}

fn profile_from(args: &mut impl Iterator<Item = std::ffi::OsString>, profile: &mut PathBuf) -> bool {
    match args.next() {
        Some(p) => {
            *profile = p.into();
            true
        }
        None => false,
    }
}
