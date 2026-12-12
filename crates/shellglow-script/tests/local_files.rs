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

/// Runs a script over `work`, with everything in `tries` read and then written to; says what came of each.
#[cfg(windows)]
async fn tried(b: &Bed, work: &std::path::Path, tries: &[String]) -> (serde_json::Value, serde_json::Value) {
    let src = format!(
        "-- @parameter tries string\n{HEAD}local r, w = {{}}, {{}}\nfor i, p in ipairs(shellglow.json.decode(shellglow.params.tries)) do\n  local t, e = shellglow.fs.read_text(p) r[i] = t or e.code\n  local ok, x = shellglow.fs.write_text(p, 'script') w[i] = ok or x.code\nend\nreturn {{ r, w }}"
    );
    let mut r = text(&src);
    r.params.insert("d".into(), json!(work.to_string_lossy()));
    r.params.insert("tries".into(), json!(json!(tries).to_string()));
    let mut out = b.ok(r).await;
    (out[0].take(), out[1].take())
}

/// `work` is approved; `other` and Shellglow's own `vault` lie beside it. Each holds `a.txt`.
#[cfg(windows)]
fn folders(b: &Bed) -> [std::path::PathBuf; 3] {
    ["work", "other", "vault"].map(|n| {
        let d = b.folder.path(n);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("a.txt"), n).unwrap();
        d
    })
}

#[cfg(windows)]
fn names(dir: &std::path::Path) -> Vec<String> {
    let mut all: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    all.sort();
    all
}

#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
async fn a_junction_out_of_the_folder_is_not_followed() {
    let b = bed();
    let [work, other, vault] = folders(&b);
    for (name, to) in [("out", &other), ("own", &vault)] {
        let made = std::process::Command::new("cmd")
            .args(["/d", "/c", "mklink", "/J"])
            .args([&work.join(name), to])
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
    }
    let tries = ["out\\a.txt", "out\\new.txt", "own\\a.txt", "own\\new.txt"];
    let tries = tries.map(|t| work.join(t).to_string_lossy().into_owned());
    let denied = json!(vec!["permission.denied"; 4]);
    assert_eq!(tried(&b, &work, &tries).await, (denied.clone(), denied.clone()));
    // Approving the folder around both opens the one, and still not Shellglow's own.
    let d = "permission.denied";
    let (read, wrote) = tried(&b, work.parent().unwrap(), &tries).await;
    assert_eq!(read, json!(["other", "not_found", d, d]));
    assert_eq!(wrote, json!(["file.exists", true, d, d]));
    assert_eq!(names(&vault), ["a.txt"]);
}

#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
async fn names_windows_reads_in_its_own_way_are_refused() {
    let b = bed();
    let [work, other, vault] = folders(&b);
    let (w, p) = (work.to_string_lossy().into_owned(), b.folder.path("").to_string_lossy().into_owned());
    let p = p.trim_end_matches('\\');
    let tries = [
        // Alternate data streams, and the long way to say "the folder itself".
        format!("{w}\\a.txt:hidden"),
        format!("{w}\\a.txt::$DATA"),
        format!("{w}::$INDEX_ALLOCATION\\a.txt"),
        format!("{p}\\vault::$INDEX_ALLOCATION\\a.txt"),
        // Devices, which exist in every folder.
        format!("{w}\\NUL"),
        format!("{w}\\con.txt"),
        format!("{w}\\Com1 .log"),
        format!("{w}\\LPT\u{b9}"),
        format!("{w}\\aux\\x.txt"),
        // Windows drops these at the end, so the file would be another one than was approved.
        format!("{w}\\b.txt."),
        format!("{w}\\b.txt "),
        format!("{p}\\vault.\\new.txt"),
        // Paths handed over as they are, and things that aren't files.
        format!("\\\\?\\{w}/../other/new.txt"),
        format!("\\\\?\\{w}\\..\\other\\new.txt"),
        "\\\\.\\pipe\\shellglow-test".into(),
        "\\\\.\\NUL".into(),
        format!("\\\\.\\{w}\\a.txt"),
        format!("\\\\?\\GLOBALROOT\\DosDevices\\{w}\\a.txt"),
        // No drive, or a drive without a folder: they depend on where the program happens to be.
        format!("{}\\a.txt", &w[2..]),
        "C:a.txt".into(),
    ];
    let denied = json!(vec!["permission.denied"; tries.len()]);
    // Also when everything around it was approved.
    for approved in [&work, work.parent().unwrap()] {
        assert_eq!(tried(&b, approved, &tries).await, (denied.clone(), denied.clone()), "{approved:?}");
    }
    for d in [&work, &other, &vault] {
        assert_eq!(names(d), ["a.txt"]);
    }
}

#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
async fn one_file_has_one_permission_however_it_is_written() {
    let b = bed();
    let [work, other, vault] = folders(&b);
    let s = |p: &std::path::Path| p.join("a.txt").to_string_lossy().into_owned();
    let tries = [
        s(&work).to_uppercase(),
        s(&work).replace('\\', "/"),
        format!("\\\\?\\{}", s(&work)),
        s(&other).to_uppercase(),
        s(&vault).to_uppercase(),
        format!("\\\\?\\{}", s(&vault)),
    ];
    let (d, e) = ("permission.denied", "file.exists");
    assert_eq!(
        tried(&b, &work, &tries).await,
        (json!(["work", "work", "work", d, d, d]), json!([e, e, e, d, d, d]))
    );
    assert_eq!(
        tried(&b, work.parent().unwrap(), &tries).await,
        (json!(["work", "work", "work", "other", d, d]), json!([e, e, e, e, d, d]))
    );
}

/// Says yes to everything, and remembers what it was asked.
#[cfg(windows)]
#[derive(Default)]
struct Yes(std::sync::Mutex<Vec<String>>);

#[cfg(windows)]
impl shellglow_script::broker::RuntimeApprover for Yes {
    fn ask<'a>(
        &'a self,
        q: &'a shellglow_script::broker::RuntimeQuestion,
    ) -> shellglow_script::providers::BoxFuture<'a, shellglow_script::permissions::Decision> {
        self.0.lock().unwrap().push(q.resource.clone());
        Box::pin(std::future::ready(shellglow_script::permissions::Decision::AllowExecution))
    }
}

/// Windows signs in to a server as soon as a path names it, with what the person signed in with. So a script
/// can't even have one looked at, and nobody is asked about it.
#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
async fn a_script_cannot_name_a_network_share() {
    let yes = std::sync::Arc::new(Yes::default());
    let b = with(Options { approver: Some(yes.clone()), ..Options::default() });
    let [work, ..] = folders(&b);
    let w = work.to_string_lossy().into_owned();
    let tries = [
        "\\\\shellglow-test.invalid\\share\\a.txt".into(),
        "//shellglow-test.invalid/share/a.txt".into(),
        "\\\\?\\UNC\\shellglow-test.invalid\\share\\a.txt".into(),
        // This computer, as a server: also the way around to Shellglow's own folders.
        format!("\\\\localhost\\{}\\a.txt", w.replacen(':', "$", 1)),
    ];
    let denied = json!(vec!["permission.denied"; 4]);
    assert_eq!(tried(&b, &work, &tries).await, (denied.clone(), denied));
    assert!(yes.0.lock().unwrap().is_empty(), "{:?}", yes.0.lock().unwrap());
    // Nor can its header, whose defaults are looked at before anyone approved anything.
    let src = "-- @parameter f file \\\\shellglow-test.invalid\\share\\a.txt\nreturn 1";
    let (id, v) = b.engine.create(text(src)).map(|id| (id.clone(), b.engine.validate(&id).unwrap())).unwrap();
    assert!(v.request.is_none() && b.engine.get(&id).unwrap().status.is_final());
}

/// Every local path goes through the same check, not only the two functions the tests above use.
#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
async fn every_way_to_a_local_file_is_checked() {
    let b = bed();
    let [work, other, _] = folders(&b);
    let src = r#"
-- @permission sessions.connect, transfers.upload, transfers.download
-- @permission files.local.read, files.local.write, reports.export
-- @parameter d directory
-- @parameter tries string
local s = shellglow.sessions.connect("web01")
local f = s:files()
local out = {}
local function note(ok, e) out[#out + 1] = ok and "done" or e.code end
for _, p in ipairs(shellglow.json.decode(shellglow.params.tries)) do
    note(shellglow.fs.list(p))
    note(f:upload(p, "/tmp/x"))
    note(f:download("/etc/hostname", p))
    note(shellglow.report.new({ columns = { "a" } }):export_csv(p))
end
return out
"#;
    let made = std::process::Command::new("cmd")
        .args(["/d", "/c", "mklink", "/J"])
        .args([&work.join("out"), &other])
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
    let w = work.to_string_lossy().into_owned();
    let tries = json!([format!("{w}\\out\\n"), format!("{w}\\a.txt:n"), format!("{w}\\NUL")]);
    let mut r = on(text(src), &["web01"]);
    r.params.insert("d".into(), json!(w));
    r.params.insert("tries".into(), json!(tries.to_string()));
    assert_eq!(b.ok(r).await, json!(vec!["permission.denied"; 12]));
    assert_eq!(names(&other), ["a.txt"]);
}
