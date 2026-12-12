// SPDX-License-Identifier: GPL-3.0-only
//! The described API is the real one, and the committed files are what the code writes.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use shellglow_script::documentation as docs;
use shellglow_script::error::code as codes;
use shellglow_script::permissions::Capability;
use std::collections::BTreeSet;
use std::path::Path;

/// Set `SHELLGLOW_WRITE_API=1` to write the files instead of checking them.
#[test]
fn the_committed_files_are_current() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    for (file, want) in [
        ("api/shellglow-api.json", docs::json()),
        ("api/editor-catalog.json", docs::editor_catalog()),
        ("types/shellglow.lua", docs::annotations()),
        ("../../docs/scripting/api.md", docs::markdown()),
    ] {
        let path = root.join(file);
        if std::env::var_os("SHELLGLOW_WRITE_API").is_some() {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, &want).unwrap();
        }
        let have = std::fs::read_to_string(&path).unwrap_or_default().replace("\r\n", "\n");
        assert!(have == want, "{file} is out of date: see the top of src/documentation.rs");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn every_function_is_described_and_every_description_exists() {
    let b = bed();
    b.world.add_terminal("t1", None, "$ ");
    let src = r#"
-- @permission sessions.connect
-- @permission sessions.interactive
local names = {}
local function walk(prefix, t)
    for k, v in pairs(t) do
        if type(v) == "function" then names[#names + 1] = prefix .. "." .. k
        elseif type(v) == "table" and k ~= "params" and k ~= "script" then walk(prefix .. "." .. k, v) end
    end
end
walk("shellglow", shellglow)
local values = {}
for k, v in pairs(shellglow) do if type(v) ~= "function" then values[k] = true end end
local session = shellglow.sessions.connect("web01")
local objects = {
    Session = session, Files = session:files(), Report = shellglow.report.new(),
    Terminal = shellglow.terminal.attach("t1"), Timer = shellglow.timer(),
}
local missing = {}
for _, m in ipairs(shellglow.json.decode(METHODS)) do
    if type(objects[m[1]][m[2]]) ~= "function" then missing[#missing + 1] = m[1] .. ":" .. m[2] end
end
return { names = names, missing = missing, nothing = #missing == 0, values = values }
"#;
    let methods: Vec<_> =
        docs::api().functions.iter().filter(|f| f.method).map(|f| f.name.split_once(':').unwrap()).collect();
    let src = src.replace("METHODS", &format!("{:?}", serde_json::to_string(&methods).unwrap()));
    let mut r = on(text(&src), &["web01"]);
    r.terminals = vec!["t1".into()];
    let out = b.ok(r).await;
    assert_eq!(out["nothing"], true, "{}", out["missing"]);
    let installed: BTreeSet<&str> =
        out["names"].as_array().unwrap().iter().map(|n| n.as_str().unwrap()).collect();
    let described: BTreeSet<&str> =
        docs::api().functions.iter().filter(|f| !f.method).map(|f| f.name.as_str()).collect();
    assert_eq!(installed, described);
    for v in &docs::api().values {
        assert_eq!(out["values"][&v.name], true, "{}", v.name);
    }
}

#[test]
fn the_description_holds_together() {
    let api = docs::api();
    for f in &api.functions {
        assert!(!f.description.is_empty() && !f.example.is_empty(), "{}", f.name);
        assert!(f.permissions.iter().all(|p| Capability::parse(p).is_some()), "{}", f.name);
        shellglow_script::vm::check_syntax(&f.example, "example")
            .unwrap_or_else(|e| panic!("{}: {e:?}", f.name));
    }
    shellglow_script::vm::check_syntax(&docs::annotations(), "annotations").unwrap();
    for c in [codes::TIMED_OUT, codes::LIMIT_MEMORY, codes::SECRET_INPUT, codes::LIMIT_SIZE, codes::SIGNATURE]
    {
        assert!(api.error_codes.iter().any(|x| x == c), "{c}");
    }
    assert_eq!(docs::function("shellglow.hosts.find").unwrap().signature(), "shellglow.hosts.find(filter?)");
    assert_eq!(docs::completions("shellglow.hosts.").len(), 4);
}

#[test]
fn the_editor_catalogue_holds_every_function() {
    let c: serde_json::Value = serde_json::from_str(&docs::editor_catalog()).unwrap();
    assert_eq!((&c["format"], &c["language"]), (&serde_json::json!(1), &serde_json::json!("lua")));
    let mut names = BTreeSet::new();
    let list = |v: &serde_json::Value| v.as_array().cloned().unwrap_or_default();
    for m in list(&c["modules"]) {
        for f in list(&m["functions"]) {
            names.insert(format!("{}.{}", m["name"].as_str().unwrap(), f["name"].as_str().unwrap()));
        }
        for t in list(&m["types"]) {
            for f in list(&t["methods"]) {
                names.insert(format!("{}:{}", t["name"].as_str().unwrap(), f["name"].as_str().unwrap()));
            }
        }
    }
    assert_eq!(names, docs::api().functions.iter().map(|f| f.name.clone()).collect());
}
