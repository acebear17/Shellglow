// SPDX-License-Identifier: GPL-3.0-only
//! Files on this computer: never replaced by accident, and never anything but files.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use serde_json::json;

const HEAD: &str = "-- @permission files.local.read\n-- @permission files.local.write\n-- @parameter d directory\nlocal d = shellglow.params.d\n";

#[tokio::test(flavor = "multi_thread")]
async fn writing_replaces_only_when_told_to() {
    let b = bed();
    let dir = b.folder.path("w");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a"), "old").unwrap();
    let mut r = text(&format!(
        "{HEAD}local function w(n, o) local ok, e = shellglow.fs.write_text(d .. '/' .. n, 'new', o) return ok or e.code end\nreturn {{ w('a'), w('b'), w('b'), w('a', {{ overwrite = true }}) }}"
    ));
    r.params.insert("d".into(), json!(dir.to_string_lossy()));
    assert_eq!(b.ok(r).await, json!(["file.exists", true, "file.exists", true]));
    assert_eq!(std::fs::read_to_string(dir.join("a")).unwrap(), "new");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "nothing half-written is left");
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_pipe_is_refused_rather_than_waited_for() {
    let b = bed();
    let dir = b.folder.path("p");
    std::fs::create_dir_all(&dir).unwrap();
    assert!(std::process::Command::new("mkfifo").arg(dir.join("pipe")).status().unwrap().success());
    let mut r = text(&format!("{HEAD}local _, e = shellglow.fs.read_text(d .. '/pipe') return e.code"));
    r.params.insert("d".into(), json!(dir.to_string_lossy()));
    assert_eq!(b.ok(r).await, "file.failed");
}
