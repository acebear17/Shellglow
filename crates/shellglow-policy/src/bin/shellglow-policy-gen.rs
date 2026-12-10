// SPDX-License-Identifier: GPL-3.0-only
//! Writes the files generated from `policy/schema.toml`. With `--check` it changes nothing and
//! fails when a committed file is out of date. `--root <folder>` picks another repository.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use shellglow_policy::{Schema, generate};

fn main() -> ExitCode {
    let mut check = false;
    let mut root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--check" => check = true,
            "--root" => match arguments.next() {
                Some(folder) => root = PathBuf::from(folder),
                None => return usage(),
            },
            _ => return usage(),
        }
    }
    if Schema::embedded().settings().is_empty() {
        eprintln!("policy/schema.toml does not parse; run the tests to see why");
        return ExitCode::FAILURE;
    }
    let mut failed = false;
    for (path, text) in generate::all(Schema::embedded()) {
        let target = root.join(path);
        if check {
            let committed = std::fs::read_to_string(&target).unwrap_or_default();
            if committed.replace("\r\n", "\n") != text {
                eprintln!("{path} is out of date; run shellglow-policy-gen");
                failed = true;
            }
        } else if let Err(error) = write(&target, &text) {
            eprintln!("{path}: {error}");
            failed = true;
        } else {
            println!("wrote {path}");
        }
    }
    if failed { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}

fn usage() -> ExitCode {
    eprintln!("usage: shellglow-policy-gen [--check] [--root <folder>]");
    ExitCode::from(2)
}

fn write(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::write(path, text)
}
