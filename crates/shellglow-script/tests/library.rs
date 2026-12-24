// SPDX-License-Identifier: GPL-3.0-only
//! The script library, and what is kept between two starts of the app.
// A failure here is a failed test.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;
use common::*;
use serde_json::json;
use shellglow_script::Error;
use shellglow_script::execution::*;
use shellglow_script::history::HistoryQuery;
use shellglow_script::permissions::{Decision, content_hash};
use shellglow_script::policy::ScriptPolicy;
use shellglow_script::providers::mock::MockWorld;
use shellglow_script::registry::*;
use std::path::Path;
use std::sync::{Arc, Mutex};

const ONE: &str = "-- @id acme.one\n-- @name One\n-- @version 1.0.0\n-- @api 1\nreturn 1\n";
const TWO: &str = "-- @id acme.one\n-- @name One\n-- @version 2.0.0\n-- @api 1\nreturn 2\n";

struct Shelf {
    lib: ScriptLibrary,
    policy: Arc<Mutex<ScriptPolicy>>,
    folder: Folder,
}

fn shelf() -> Shelf {
    let folder = Folder::new();
    let policy = Arc::new(Mutex::new(ScriptPolicy::default()));
    let lib = ScriptLibrary::open(folder.path("s"), policy.clone()).unwrap();
    Shelf { lib, policy, folder }
}

impl Shelf {
    fn again(&self) -> ScriptLibrary {
        ScriptLibrary::open(self.folder.path("s"), self.policy.clone()).unwrap()
    }
    fn mine(&self) -> Vec<ScriptInfo> {
        self.lib.list().unwrap().into_iter().filter(|s| s.origin != Origin::Builtin).collect()
    }
}

fn files_below(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            out.extend(files_below(&p));
        } else {
            out.push(p.file_name().unwrap().to_string_lossy().into_owned());
        }
    }
    out
}

#[test]
fn a_script_lives_as_a_plain_file_and_comes_back() {
    let s = shelf();
    let info = s.lib.create("Health: web/all", "Team/Web", ONE).unwrap();
    assert_eq!((info.name.as_str(), info.folder.as_str()), ("One", "Team/Web"));
    assert_eq!(info.file_name, "Health- web-all.lua");
    assert_eq!(
        std::fs::read_to_string(s.folder.path("s/library/Team/Web/Health- web-all.lua")).unwrap(),
        ONE
    );
    assert_eq!(info.content_hash, content_hash(ONE.as_bytes()));
    let same_name = s.lib.create("Health: web/all", "Team/Web", ONE).unwrap();
    assert_eq!(same_name.file_name, "Health- web-all 2.lua");
    let back = s.again().get(&info.id).unwrap();
    assert_eq!((back.info, back.source.as_str()), (info, ONE));
    assert_eq!(s.lib.folders().unwrap(), ["Team", "Team/Web"]);
    // Nothing half written stays behind.
    assert!(files_below(&s.folder.path("s")).iter().all(|f| !f.ends_with(".tmp")));
}

#[test]
fn saving_keeps_versions_and_never_overwrites_someone_elses_change() {
    let s = shelf();
    let a = s.lib.create("one", "", ONE).unwrap();
    let b = s.lib.save(&a.id, TWO, &a.content_hash).unwrap();
    assert_eq!((b.id.as_str(), b.meta.version.as_str()), (a.id.as_str(), "2.0.0"));
    // An editor that still has the first text.
    assert!(matches!(s.lib.save(&a.id, "return 3", &a.content_hash), Err(Error::Conflict(_))));
    assert_eq!(s.lib.get(&a.id).unwrap().source, TWO);
    let versions = s.lib.versions(&a.id).unwrap();
    assert_eq!(versions.len(), 1);
    assert_eq!((versions[0].version.as_str(), &versions[0].hash), ("1.0.0", &a.content_hash));
    assert_eq!(s.lib.version_source(&a.id, &a.content_hash).unwrap(), ONE);
    // A version changed behind the app's back isn't passed off as the old text.
    std::fs::write(
        s.folder.path("s/versions").join(&a.id).join(format!("{}.lua", a.content_hash)),
        "return 9",
    )
    .unwrap();
    assert!(s.lib.version_source(&a.id, &a.content_hash).is_err());
    assert!(matches!(s.lib.version_source(&a.id, "../../index"), Err(Error::NotFound(_))));
    // Versions are bounded.
    let mut hash = b.content_hash;
    for n in 0..60 {
        hash = s.lib.save(&a.id, &format!("return {n}"), &hash).unwrap().content_hash;
    }
    assert_eq!(s.lib.versions(&a.id).unwrap().len(), 50);
    assert_eq!(files_below(&s.folder.path("s/versions")).len(), 50);
}

/// A link under the name asked for is something else than the script, whatever it leads to: never replaced.
#[cfg(unix)]
#[test]
fn a_link_under_the_new_name_is_never_replaced() {
    fn find(dir: &Path, name: &str) -> Option<std::path::PathBuf> {
        std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).find_map(|p| {
            if p.is_dir() { find(&p, name) } else { p.file_name().is_some_and(|n| n == name).then_some(p) }
        })
    }
    let s = shelf();
    let a = s.lib.create("one", "", ONE).unwrap();
    let file = find(&s.folder.path("s"), "one.lua").unwrap();
    for (name, leads_to) in [("Linked", "one.lua"), ("Nowhere", "nothing-here")] {
        let link = file.with_file_name(format!("{name}.lua"));
        std::os::unix::fs::symlink(leads_to, &link).unwrap();
        assert!(matches!(s.lib.rename(&a.id, name, ""), Err(Error::Conflict(_))), "{name}");
        // Where the file system ignores case, another case of the link's name finds the link.
        if cfg!(target_os = "macos") {
            assert!(
                matches!(s.lib.rename(&a.id, &name.to_uppercase(), ""), Err(Error::Conflict(_))),
                "{name}"
            );
        }
        assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink(), "{name}");
        assert_eq!(std::fs::read_link(&link).unwrap(), Path::new(leads_to));
    }
    assert!(file.is_file());
}

#[test]
fn rename_duplicate_and_delete() {
    let s = shelf();
    let a = s.lib.create("one", "", ONE).unwrap();
    let other = s.lib.create("other", "", ONE).unwrap();
    let moved = s.lib.rename(&a.id, "first", "Kept").unwrap();
    assert_eq!(
        (moved.id.as_str(), moved.folder.as_str(), moved.file_name.as_str()),
        (a.id.as_str(), "Kept", "first.lua")
    );
    assert_eq!(moved.content_hash, a.content_hash);
    assert!(matches!(s.lib.rename(&a.id, "other", ""), Err(Error::Conflict(_))));
    assert_eq!(s.lib.rename(&a.id, "First", "Kept").unwrap().file_name, "First.lua");
    // Not a folder's case: where the file system ignores it, the file would stay under the folder's old name.
    if cfg!(any(windows, target_os = "macos")) {
        assert!(matches!(s.lib.rename(&a.id, "First", "kept"), Err(Error::Conflict(_))));
    }
    let copy = s.lib.duplicate(&other.id, "copy", "").unwrap();
    assert_ne!(copy.id, other.id);
    assert!(matches!(s.lib.delete_folder("Kept"), Err(Error::Conflict(_))));
    s.lib.save(&a.id, TWO, &a.content_hash).unwrap();
    s.lib.delete(&a.id).unwrap();
    s.lib.delete_folder("Kept").unwrap();
    assert!(matches!(s.lib.get(&a.id), Err(Error::NotFound(_))));
    assert!(!s.folder.path("s/versions").join(&a.id).exists());
    assert_eq!(s.mine().len(), 2);
}

#[test]
fn built_in_scripts_are_there_and_cannot_be_changed() {
    let s = shelf();
    let all = s.lib.list().unwrap();
    assert_eq!(all.len(), builtins().count());
    let id = "builtin:uptime";
    let hash = s.lib.get(id).unwrap().info.content_hash;
    assert!(s.lib.save(id, ONE, &hash).is_err());
    assert!(s.lib.rename(id, "x", "").is_err());
    assert!(s.lib.delete(id).is_err());
    assert_eq!(s.lib.duplicate(id, "My uptime", "").unwrap().origin, Origin::Created);
    for (_, source) in TEMPLATES {
        let (_, problems) = shellglow_script::metadata::parse(source);
        assert!(problems.is_empty(), "{problems:?}");
    }
}

#[test]
fn names_cannot_lead_out_of_the_library() {
    let s = shelf();
    for folder in
        ["..", "a/../..", "/..", "C:", "a/.hidden", "a/CON", "a\\..\\b", "x/y:z", "1/2/3/4/5/6/7/8/9"]
    {
        assert!(matches!(s.lib.create("x", folder, ONE), Err(Error::Invalid(_))), "{folder}");
        assert!(s.lib.create_folder(folder).is_err(), "{folder}");
    }
    for (name, file) in [
        ("../../evil", "-..-evil.lua"),
        ("nul", "nul-script.lua"),
        ("COM1.x", "COM1-script.x.lua"),
        ("  ", "script.lua"),
        ("a\0b\n", "a-b.lua"),
        ("dots...", "dots.lua"),
    ] {
        assert_eq!(s.lib.create(name, "", ONE).unwrap().file_name, file);
    }
    for name in ["../x", "a/b", "a\\b", "", ".", "a..b", "C:x", "a.b.", "shellglow"] {
        assert!(s.lib.save_module(name, "return 1", None).is_err(), "{name}");
    }
    assert_eq!(files_below(&s.folder.path("")).iter().filter(|f| f.contains("evil")).count(), 1);
}

#[test]
fn importing_asks_about_what_is_there_already() {
    let s = shelf();
    let a = s.lib.import("one.lua", "", ONE, None, &OnConflict::Stop).unwrap();
    assert_eq!(a.origin, Origin::Imported);
    // The same @id under another file name, and the same file name.
    assert!(matches!(s.lib.import("new.lua", "", TWO, None, &OnConflict::Stop), Err(Error::Conflict(_))));
    assert!(matches!(
        s.lib.import("ONE.lua", "", "return 5", None, &OnConflict::Stop),
        Err(Error::Conflict(_))
    ));
    let both = s.lib.import("one.lua", "", TWO, None, &OnConflict::KeepBoth).unwrap();
    assert_eq!(both.file_name, "one 2.lua");
    s.lib.delete(&both.id).unwrap();
    let stale = OnConflict::Replace { id: a.id.clone(), expected_hash: content_hash(b"something else") };
    assert!(matches!(s.lib.import("one.lua", "", TWO, None, &stale), Err(Error::Conflict(_))));
    let other = OnConflict::Replace { id: "another".into(), expected_hash: a.content_hash.clone() };
    assert!(matches!(s.lib.import("one.lua", "", TWO, None, &other), Err(Error::Conflict(_))));
    let seen = OnConflict::Replace { id: a.id.clone(), expected_hash: a.content_hash.clone() };
    let new = s.lib.import("one.lua", "", TWO, Some("{}"), &seen).unwrap();
    assert_eq!((new.id.as_str(), new.signed), (a.id.as_str(), true));
    assert_eq!(s.lib.versions(&a.id).unwrap().len(), 1);
    let out = s.lib.export(&a.id).unwrap();
    assert_eq!(
        (out.file_name.as_str(), out.source.as_str(), out.signature.as_deref()),
        ("one.lua", TWO, Some("{}"))
    );
    // Editing takes the signature away: it was for other text.
    assert!(!s.lib.save(&a.id, ONE, &new.content_hash).unwrap().signed);
    assert_eq!(s.lib.export(&a.id).unwrap().signature, None);
    // Not text.
    assert!(s.lib.import("b.lua", "", "\x1bLua", None, &OnConflict::Stop).is_err());
    assert!(s.lib.import("b.lua", "", &"-".repeat(MAX_SOURCE + 1), None, &OnConflict::Stop).is_err());
}

#[test]
fn finding_favourites_tags_and_presets() {
    let s = shelf();
    let source = "-- @name Fleet check\n-- @api 1\n-- @tags linux\n-- @parameter count integer 3 min=1 max=9\nreturn 1\n";
    let a = s.lib.create("a", "", source).unwrap();
    s.lib.create("b", "", ONE).unwrap();
    s.lib.set_tags(&a.id, vec!["nightly".into(), "linux".into()]).unwrap();
    s.lib.set_favourite(&a.id, true).unwrap();
    s.lib.set_favourite("builtin:uptime", true).unwrap();
    assert_eq!(s.lib.get(&a.id).unwrap().info.tags, ["linux", "nightly"]);
    let found = |text: &str| s.lib.search(text).unwrap().into_iter().map(|i| i.name).collect::<Vec<_>>();
    assert_eq!(found("FLEET nightly"), ["Fleet check"]);
    assert_eq!(found("no such words"), Vec::<String>::new());
    assert!(found("proxmox").contains(&"Proxmox nodes".to_string()));

    let values = |v: serde_json::Value| v.as_object().unwrap().clone().into_iter().collect::<Values>();
    s.lib.save_preset(&a.id, "Few", values(json!({"count": 2}))).unwrap();
    assert!(s.lib.save_preset(&a.id, "Many", values(json!({"count": 99}))).is_err());
    assert!(s.lib.save_preset(&a.id, "Other", values(json!({"password": "x"}))).is_err());
    assert!(s.lib.save_preset(&a.id, " ", values(json!({}))).is_err());

    let again = s.again();
    let kept = again.get(&a.id).unwrap().info;
    assert!(kept.favourite && again.get("builtin:uptime").unwrap().info.favourite);
    assert_eq!(again.presets(&a.id)["Few"], values(json!({"count": 2})));
    again.delete_preset(&a.id, "Few").unwrap();
    assert!(again.presets(&a.id).is_empty());
}

#[test]
fn files_put_there_by_hand_are_found_and_a_damaged_index_loses_no_script() {
    let s = shelf();
    let a = s.lib.create("one", "", ONE).unwrap();
    std::fs::write(s.folder.path("s/library/by hand.lua"), "return 1").unwrap();
    std::fs::write(s.folder.path("s/library/notes.txt"), "no").unwrap();
    std::fs::write(s.folder.path("s/library/latin1.lua"), b"-- \xe9").unwrap();
    let mine = s.mine();
    assert_eq!(mine.len(), 2);
    assert!(mine.iter().any(|i| i.origin == Origin::Found && i.name == "by hand"));
    std::fs::remove_file(s.folder.path("s/library/one.lua")).unwrap();
    s.lib.refresh().unwrap();
    assert!(matches!(s.lib.get(&a.id), Err(Error::NotFound(_))));

    std::fs::write(s.folder.path("s/index.json"), "{ not json").unwrap();
    let again = s.again();
    assert_eq!(again.list().unwrap().iter().filter(|i| i.origin == Origin::Found).count(), 1);
    assert!(s.folder.path("s/index.json.damaged").exists());
}

#[test]
fn policy_decides_what_may_be_done_to_scripts() {
    let s = shelf();
    let a = s.lib.create("one", "", ONE).unwrap();
    let set = |change: fn(&mut ScriptPolicy)| {
        let mut p = ScriptPolicy::default();
        change(&mut p);
        *s.policy.lock().unwrap() = p;
    };
    let refused = |r: Result<(), Error>| assert!(matches!(r, Err(Error::Policy(_))), "{r:?}");
    set(|p| p.allow_create = false);
    refused(s.lib.create("x", "", ONE).map(drop));
    refused(s.lib.duplicate(&a.id, "x", "").map(drop));
    set(|p| p.allow_edit = false);
    refused(s.lib.save(&a.id, TWO, &a.content_hash).map(drop));
    refused(s.lib.rename(&a.id, "x", "").map(drop));
    refused(s.lib.delete(&a.id));
    refused(s.lib.save_module("m", "return 1", None));
    // An import can't be a way round it.
    let replace = OnConflict::Replace { id: a.id.clone(), expected_hash: a.content_hash.clone() };
    refused(s.lib.import("one.lua", "", TWO, None, &replace).map(drop));
    set(|p| p.allow_import = false);
    refused(s.lib.import("x.lua", "", "return 1", None, &OnConflict::Stop).map(drop));
    set(|p| p.allow_export = false);
    refused(s.lib.export(&a.id).map(drop));
    set(|p| p.enabled = false);
    refused(s.lib.create("x", "", ONE).map(drop));
    assert_eq!(s.lib.get(&a.id).unwrap().source, ONE);
}

#[test]
fn modules_are_kept_by_name() {
    let s = shelf();
    s.lib.save_module("acme.net", "return {}", Some("{}")).unwrap();
    s.lib.save_module("util", "return 1", None).unwrap();
    assert_eq!(s.lib.modules().unwrap(), ["acme.net", "util"]);
    let m = s.lib.module("acme.net").unwrap();
    assert_eq!((m.source.as_str(), m.signature.as_deref()), ("return {}", Some("{}")));
    s.lib.save_module("acme.net", "return 2", None).unwrap();
    assert_eq!(s.lib.module("acme.net").unwrap().signature, None);
    s.lib.delete_module("util").unwrap();
    assert!(matches!(s.lib.module("util"), Err(Error::NotFound(_))));
}

const UPTIME: &str = "-- @name u\n-- @api 1\n-- @permission sessions.connect\nlocal s = shellglow.sessions.connect(shellglow.hosts.selected()[1])\nerror('secret answer')\n";

#[tokio::test(flavor = "multi_thread")]
async fn approvals_and_history_survive_a_restart_and_keep_no_output() {
    let data = Folder::new();
    let open =
        || with(Options { world: MockWorld::fleet(), data: Some(data.path("d")), ..Options::default() });
    let id = {
        let bed = open();
        let id = bed.engine.library().create("u", "", UPTIME).unwrap().id;
        let (run, v) = bed
            .engine
            .launch(on(ExecutionRequest::new(ScriptSource::Library(id.clone())), &["web01"]))
            .unwrap();
        assert!(v.request.is_some(), "the first run asks");
        bed.engine.decide(&run, Decision::AllowVersion, &[]).unwrap();
        bed.engine.start(&run).unwrap();
        let r = bed.engine.wait(&run).await.unwrap();
        assert_eq!(r.status, Status::Failed);
        assert!(r.error.unwrap().message.contains("secret answer"), "whoever watches sees it");
        id
    };
    let bed = open();
    assert_eq!(bed.engine.approvals().len(), 1);
    let old = bed.engine.history(&HistoryQuery { script_id: Some(id.clone()), ..Default::default() });
    assert_eq!(
        (old.len(), old[0].status, old[0].targets.as_slice()),
        (1, Status::Failed, ["web01".to_string()].as_slice())
    );
    let (run, v) =
        bed.engine.launch(on(ExecutionRequest::new(ScriptSource::Library(id.clone())), &["web01"])).unwrap();
    assert!(v.request.is_none(), "the approval is remembered");
    bed.engine.wait(&run).await.unwrap();
    // Another version asks again.
    let now = bed.engine.library().get(&id).unwrap().info;
    bed.engine.library().save(&id, &format!("{UPTIME}-- more\n"), &now.content_hash).unwrap();
    let (_, v) =
        bed.engine.launch(on(ExecutionRequest::new(ScriptSource::Library(id.clone())), &["web01"])).unwrap();
    assert!(v.request.is_some());
    bed.engine.cancel_all();

    let kept = std::fs::read_to_string(data.path("d/history.jsonl")).unwrap();
    assert!(kept.contains(&id) && kept.contains("\"runtime\""), "{kept}");
    assert!(!kept.contains("secret answer"), "{kept}");
    bed.engine.delete_script(&id).unwrap();
    assert!(bed.engine.approvals().is_empty());
    bed.engine.clear_history().unwrap();
    assert!(bed.engine.history(&HistoryQuery::default()).is_empty());

    // Damaged files only mean asking again.
    std::fs::write(data.path("d/approvals.json"), "[{").unwrap();
    std::fs::write(data.path("d/history.jsonl"), "[{\n").unwrap();
    assert!(open().engine.approvals().is_empty());
    assert!(data.path("d/approvals.json.damaged").exists() && data.path("d/history.jsonl.damaged").exists());
}

#[test]
fn a_text_is_checked_without_an_engine_and_nothing_of_it_runs() {
    use shellglow_script::metadata::Severity;
    let s = shelf();
    let check = |text: &str| check_source(&s.lib, "1.0.0", text);
    let wrong = |d: &[shellglow_script::metadata::Diagnostic]| {
        d.iter().filter(|x| x.severity == Severity::Error).map(|x| x.code.clone()).collect::<Vec<_>>()
    };
    // A mistake is found, on a line of the text.
    let d = check("-- @name Broken\n-- @version 1.0.0\n-- @api 1\nlocal x = \nreturn x +\n");
    assert_eq!(wrong(&d), ["syntax"], "{d:?}");
    assert!(d.iter().any(|x| x.code == "syntax" && x.line >= 4), "{d:?}");
    // Text that would never end, and would fail if it did, has nothing wrong with it: it is read, not run.
    let d = check("-- @name Endless\n-- @version 1.0.0\n-- @api 1\nwhile true do end\nerror('ran')\n");
    assert!(wrong(&d).is_empty(), "{d:?}");
    // What a script uses without saying so in its header is pointed out.
    let quiet =
        "-- @name Quiet\n-- @version 1.0.0\n-- @api 1\nlocal s = shellglow.sessions.connect('web01')\n";
    let d = check(quiet);
    assert!(d.iter().any(|x| x.message.contains("sessions.connect")), "{d:?}");
    let said = quiet.replace("-- @api 1\n", "-- @api 1\n-- @permission sessions.connect\n");
    assert!(!check(&said).iter().any(|x| x.message.contains("sessions.connect")));
    // So is a module the library doesn't have.
    let d = check("-- @name Needs\n-- @version 1.0.0\n-- @api 1\nlocal m = require('acme.missing')\n");
    assert!(d.iter().any(|x| x.message.contains("acme.missing")), "{d:?}");
    // And a script written for a newer Shellglow.
    let d = check_source(
        &s.lib,
        "0.1.0",
        "-- @name New\n-- @version 1.0.0\n-- @api 1\n-- @min_shellglow 99.0.0\nreturn 1\n",
    );
    assert!(wrong(&d).contains(&"metadata".to_string()), "{d:?}");
}
