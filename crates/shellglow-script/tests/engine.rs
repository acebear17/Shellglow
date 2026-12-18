// SPDX-License-Identifier: GPL-3.0-only
//! The life of an execution: validating, asking, running, stopping, recording.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use serde_json::json;
use shellglow_core::fs::BoxFuture;
use shellglow_script::audit::{AuditEvent, ScriptAudit};
use shellglow_script::broker::{RuntimeApprover, RuntimeQuestion};
use shellglow_script::error::Error;
use shellglow_script::events::{EventKind, LogFilter};
use shellglow_script::execution::{ExecutionRequest, Status, Trigger};
use shellglow_script::history::HistoryQuery;
use shellglow_script::limits::Limits;
use shellglow_script::permissions::{Authority, Capability, Decision};
use shellglow_script::protocol::{Answer, Level};
use shellglow_script::providers::mock::Reply;
use std::sync::Arc;
use std::time::{Duration, Instant};

const UPTIME: &str = r#"
-- @name Uptime
-- @version 1.0.0
-- @api 1
-- @permission sessions.connect
-- @permission sessions.execute
local out = {}
for _, h in ipairs(shellglow.hosts.selected()) do
    local s, err = shellglow.sessions.connect(h)
    if not s then return { error = err.code } end
    local r, e = s:execute("uptime")
    out[#out + 1] = r and r.stdout or e.code
end
return out
"#;

fn uptime_bed() -> Bed {
    let b = bed();
    b.world.reply("*", "uptime", Reply::ok("up 3 days"));
    b
}

fn scheduled(mut r: ExecutionRequest) -> ExecutionRequest {
    r.trigger = Trigger::Scheduled { schedule: "s1".into() };
    r
}

fn with_param(mut r: ExecutionRequest, name: &str, value: serde_json::Value) -> ExecutionRequest {
    r.params.insert(name.into(), value);
    r
}

async fn soon(what: impl Fn() -> bool) {
    for _ in 0..1000 {
        if what() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("it didn't happen");
}

#[tokio::test(flavor = "multi_thread")]
async fn syntax_and_runtime_errors_say_where() {
    let b = bed();
    let id = b.engine.create(text("-- @name x\n\nlocal x = = 1")).unwrap();
    let v = b.engine.validate(&id).unwrap();
    assert_eq!(v.status, Status::Failed);
    assert!(v.diagnostics.iter().any(|d| d.line == 3 && d.code == "syntax"), "{:?}", v.diagnostics);

    let r = b.lua("\nlocal t = nil\nreturn t.x").await;
    assert_eq!((r.status, code(&r)), (Status::Failed, "runtime"));
    assert!(r.error.unwrap().message.contains("test:3:"));

    let e = b.lua("shellglow.error('my.code', 'nope')").await.error.unwrap();
    assert_eq!((e.code.as_str(), e.message.as_str()), ("my.code", "nope"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_script_without_permissions_just_runs() {
    let b = bed();
    let mut events = b.engine.subscribe();
    let src = "print('hi', 2) shellglow.log.warn('careful', { host = 'web01' }) shellglow.progress(1, 2, 'half') return { a = 1 }";
    let r = b.lua(src).await;
    assert_eq!((r.status, r.result), (Status::Completed, Some(json!({ "a": 1 }))));
    assert_eq!(b.output(&r.id), ["hi\t2", "careful"]);
    assert_eq!(r.progress.unwrap().total, Some(2));
    assert!(r.started_at.is_some() && r.finished_at.is_some());
    let warn = LogFilter { min_level: Some(Level::Warn), host: Some("web01".into()), text: None };
    assert_eq!(b.engine.logs(&r.id, &warn).unwrap().len(), 1);
    use Status as S;
    let mut seen = Vec::new();
    while seen.last() != Some(&S::Completed) {
        if let EventKind::Status { status } = events.recv().await.unwrap().kind {
            seen.push(status);
        }
    }
    assert_eq!(seen, [S::Validating, S::Pending, S::Running, S::Completed]);
}

#[tokio::test(flavor = "multi_thread")]
async fn permissions_are_asked_and_refusal_runs_nothing() {
    let b = uptime_bed();
    let (id, v) = b.engine.launch(on(text(UPTIME), &["web01"])).unwrap();
    assert_eq!(v.status, Status::AwaitingPermission);
    let q = v.request.unwrap();
    assert_eq!(q.hosts[0].label, "web01");
    assert!(q.high_authority());
    assert!(
        q.required
            .iter()
            .any(|c| c.capability == Capability::SessionsExecute && c.authority == Authority::High)
    );
    assert!(matches!(b.engine.start(&id), Err(Error::State(_))), "not before the decision");
    assert_eq!(b.engine.decide(&id, Decision::Deny, &[]).unwrap(), Status::Cancelled);
    assert!(matches!(b.engine.start(&id), Err(Error::State(_))));
    assert!(matches!(b.engine.decide(&id, Decision::AllowExecution, &[]), Err(Error::State(_))));
    assert_eq!(code(&b.engine.get(&id).unwrap()), "permission.denied");
    assert!(b.world.log().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn an_undeclared_permission_is_never_there() {
    let b = uptime_bed();
    let src = "-- @permission hosts.read\nlocal s, e = shellglow.sessions.connect('web01') return e.code";
    assert_eq!(b.ok(on(text(src), &["web01"])).await, "permission.denied");
    assert!(b.world.log().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn an_optional_permission_may_be_left_out() {
    let b = bed();
    let src =
        "-- @optional_permission hosts.read\nlocal h, e = shellglow.hosts.list() return h and #h or e.code";
    let (id, v) = b.engine.launch(text(src)).unwrap();
    assert_eq!(v.request.unwrap().optional.len(), 1);
    b.engine.decide(&id, Decision::AllowExecution, &[]).unwrap();
    b.engine.start(&id).unwrap();
    assert_eq!(b.engine.wait(&id).await.unwrap().result, Some(json!("permission.denied")));
    assert_eq!(b.ok(text(src)).await, 5);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_approval_is_for_one_exact_version_scope_and_policy() {
    let b = uptime_bed();
    let lib = b.engine.library();
    let s = lib.create("uptime", "", UPTIME).unwrap();
    let run = |hosts: &[&str]| on(ExecutionRequest::script(&s.id), hosts);
    let asks = |hosts: &[&str]| {
        let (id, v) = b.engine.launch(run(hosts)).unwrap();
        let _ = b.engine.cancel(&id);
        v.status == Status::AwaitingPermission
    };
    let (id, _) = b.engine.launch(run(&["web01", "web02"])).unwrap();
    b.engine.decide(&id, Decision::AllowVersion, &[]).unwrap();
    b.engine.start(&id).unwrap();
    assert_eq!(b.engine.wait(&id).await.unwrap().result, Some(json!(["up 3 days", "up 3 days"])));

    assert!(!asks(&["web01", "web02"]));
    assert!(!asks(&["web01"]), "a narrower scope was approved with it");
    assert!(asks(&["web01", "db01"]), "another host is a new question");

    b.policy.lock().unwrap().max_targets = 7;
    assert!(asks(&["web01"]), "another policy");
    b.policy.lock().unwrap().max_targets = shellglow_script::policy::ScriptPolicy::default().max_targets;
    assert!(!asks(&["web01"]));
    b.policy.lock().unwrap().allow_persistent_approvals = false;
    assert!(asks(&["web01"]), "kept approvals turned off");
    b.policy.lock().unwrap().allow_persistent_approvals = true;

    // Another text, even a comment, saved here or changed on disk.
    let saved = lib.save(&s.id, &format!("{UPTIME}\n-- v2"), &s.content_hash).unwrap();
    assert!(asks(&["web01"]));
    lib.save(&s.id, UPTIME, &saved.content_hash).unwrap();
    assert!(!asks(&["web01"]), "back to the approved text, the approval fits again");
    let file = b.folder.path("scripts").join("library").join("uptime.lua");
    std::fs::write(&file, format!("{UPTIME} ")).unwrap();
    assert!(asks(&["web01"]));
    std::fs::write(&file, UPTIME).unwrap();
    assert!(!asks(&["web01"]));

    assert_eq!(b.engine.revoke(&s.id).unwrap(), 1);
    assert!(asks(&["web01"]));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_changed_module_needs_a_new_approval() {
    let b = bed();
    let lib = b.engine.library();
    lib.save_module("tools.count", "return { n = function(t) return #t end }", None).unwrap();
    let src =
        "-- @permission hosts.read\nlocal c = require('tools.count')\nreturn c.n(shellglow.hosts.list())";
    let s = lib.create("count", "", src).unwrap();
    let launch = || b.engine.launch(ExecutionRequest::script(&s.id)).unwrap();
    let (id, v) = launch();
    assert_eq!(v.request.unwrap().dependencies.len(), 1);
    b.engine.decide(&id, Decision::AllowVersion, &[]).unwrap();
    b.engine.start(&id).unwrap();
    assert_eq!(b.engine.wait(&id).await.unwrap().result, Some(json!(5)));
    assert_eq!(launch().1.status, Status::Pending);
    lib.save_module("tools.count", "return { n = function(t) return 0 end }", None).unwrap();
    assert_eq!(launch().1.status, Status::AwaitingPermission);
    // A module can't bring in a permission the script doesn't show.
    lib.save_module("tools.count", "-- @permission sessions.execute\nreturn {}", None).unwrap();
    let v = launch().1;
    assert_eq!(v.status, Status::Failed);
    assert!(v.diagnostics.iter().any(|d| d.message.contains("sessions.execute")), "{:?}", v.diagnostics);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_runs_is_what_was_approved() {
    let b = bed();
    let lib = b.engine.library();
    let s = lib.create("x", "", "-- @permission hosts.read\nreturn 'approved'").unwrap();
    let (id, _) = b.engine.launch(ExecutionRequest::script(&s.id)).unwrap();
    lib.save(&s.id, "-- @permission hosts.read\nreturn 'swapped'", &s.content_hash).unwrap();
    b.engine.decide(&id, Decision::AllowExecution, &[]).unwrap();
    b.engine.start(&id).unwrap();
    assert_eq!(b.engine.wait(&id).await.unwrap().result, Some(json!("approved")));
}

struct Says(Decision);
impl RuntimeApprover for Says {
    fn ask<'a>(&'a self, _: &'a RuntimeQuestion) -> BoxFuture<'a, Decision> {
        Box::pin(async move { self.0 })
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_host_outside_the_scope_is_asked_about_or_refused() {
    let src = "-- @permission sessions.connect\nlocal o = {}\nfor i = 1, 2 do local s, e = shellglow.sessions.connect('db01') o[i] = s and 'in' or e.code end return o";
    for (says, want, asked) in [
        (None, "permission.denied", 0),
        (Some(Decision::Deny), "permission.denied", 2),
        (Some(Decision::AllowOnce), "in", 2),
        (Some(Decision::AllowExecution), "in", 1),
    ] {
        let approver = says.map(|d| Arc::new(Says(d)) as Arc<dyn RuntimeApprover>);
        let b = with(Options { approver, ..Options::default() });
        assert_eq!(b.ok(on(text(src), &["web01"])).await, json!([want, want]), "{says:?}");
        let audit = b.engine.audit().read().unwrap();
        let n = audit.iter().filter(|r| matches!(r.event, AuditEvent::RuntimePermission { .. })).count();
        assert_eq!(n, asked, "{says:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn local_files_stay_inside_the_approved_folders() {
    let b = bed();
    let (inside, outside, vault) = (b.folder.path("work"), b.folder.path("other"), b.folder.path("vault"));
    for d in [&inside, &outside, &vault] {
        std::fs::create_dir_all(d).unwrap();
        std::fs::write(d.join("a.txt"), "data").unwrap();
    }
    let src = r#"
-- @permission files.local.read
-- @permission files.local.write
-- @parameter base directory
-- @parameter tries string
local out = {}
for _, p in ipairs(shellglow.json.decode(shellglow.params.tries)) do
    local t, e = shellglow.fs.read_text(p)
    out[#out + 1] = t and "read" or e.code
end
for _, n in ipairs({ "/new.txt", "/new.txt" }) do
    local w, e = shellglow.fs.write_text(shellglow.params.base .. n, "new")
    out[#out + 1] = w and "wrote" or e.code
end
return out
"#;
    let p = |p: &std::path::Path| p.to_string_lossy().into_owned();
    let tries = json!([
        p(&inside.join("a.txt")),
        p(&outside.join("a.txt")),
        format!("{}/../other/a.txt", p(&inside)),
        "relative.txt",
        p(&vault.join("a.txt")),
        p(&b.folder.path("scripts").join("index.json")),
    ]);
    let r = with_param(text(src), "tries", json!(tries.to_string()));
    let d = "permission.denied";
    let out = b.ok(with_param(r.clone(), "base", json!(p(&inside)))).await;
    assert_eq!(out, json!(["read", d, d, d, d, d, "wrote", "file.exists"]));
    assert_eq!(std::fs::read_to_string(inside.join("new.txt")).unwrap(), "new");
    // Shellglow's own folders stay shut even when a person approves a folder around them.
    let out = b.ok(with_param(r, "base", json!(p(outside.parent().unwrap())))).await;
    assert_eq!(out, json!(["read", "read", d, d, d, d, "wrote", "file.exists"]));
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_link_out_of_the_folder_is_not_followed() {
    let b = bed();
    let inside = b.folder.path("work");
    std::fs::create_dir_all(&inside).unwrap();
    std::fs::write(b.folder.path("out.txt"), "outside").unwrap();
    std::os::unix::fs::symlink(b.folder.path("out.txt"), inside.join("link")).unwrap();
    let src = "-- @permission files.local.read\n-- @parameter d directory\nlocal t, e = shellglow.fs.read_text(shellglow.params.d .. '/link') return t or e.code";
    assert_eq!(b.ok(with_param(text(src), "d", json!(inside.to_string_lossy()))).await, "permission.denied");
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelling_stops_the_script_and_closes_its_sessions() {
    let b = bed();
    b.world.reply("*", "sleep 60", Reply { delay: Duration::from_secs(60), ..Reply::ok("") });
    let src = "-- @permission sessions.connect\n-- @permission sessions.execute\nlocal s = shellglow.sessions.connect('web01')\nprint('in')\npcall(function() s:execute('sleep 60') end)\nprint('after')";
    let (id, _) = b.engine.launch(on(text(src), &["web01"])).unwrap();
    b.engine.decide(&id, Decision::AllowExecution, &[]).unwrap();
    b.engine.start(&id).unwrap();
    soon(|| b.world.log().len() == 2).await;
    let t = Instant::now();
    assert_eq!(b.engine.cancel(&id).unwrap(), Status::Cancelling);
    let r = b.engine.wait(&id).await.unwrap();
    assert!(t.elapsed() < Duration::from_secs(1));
    assert_eq!(r.status, Status::Cancelled);
    assert_eq!(b.output(&id), ["in"]);
    assert_eq!(b.world.open_channels(), 0);
    assert!(r.error.unwrap().message.contains("stays done"));
    assert_eq!(b.engine.cancel(&id).unwrap(), Status::Cancelled);
}

#[tokio::test(flavor = "multi_thread")]
async fn sessions_left_open_are_closed_and_terminals_are_not() {
    let b = bed();
    b.world.add_terminal("t1", Some("web01"), "web01$ ");
    b.world.add_terminal("t2", Some("web02"), "web02$ ");
    b.world.echo("t1", "uptime", "up 1 day\nweb01$ ");
    let src = r#"
-- @permission sessions.connect
-- @permission sessions.interactive
-- @permission sessions.output
shellglow.sessions.connect("web01")
local all = shellglow.terminal.list()
local other, e = shellglow.terminal.attach("t2")
local t = shellglow.terminal.attach("t1")
t:send_line("uptime")
local m = t:wait_for("up 1 day", { timeout = 5 })
return { #all, e.code, m.text }
"#;
    let mut r = on(text(src), &["web01"]);
    r.terminals = vec!["t1".into()];
    assert_eq!(b.ok(r).await, json!([1, "permission.denied", "up 1 day"]));
    assert_eq!(b.world.open_channels(), 0);
    assert!(!b.world.log().iter().any(|l| l.contains("t2")));
    assert_eq!(b.world.controlled(), [("t1".to_string(), true), ("t1".to_string(), false)]);
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_typed_or_read_at_a_password_prompt() {
    let b = bed();
    b.world.add_terminal("t1", Some("web01"), "Password: ");
    b.world.asks_password("t1", true);
    let src = "-- @permission sessions.interactive\n-- @permission sessions.output\nlocal t = shellglow.terminal.attach('t1')\nlocal _, a = t:send_line('x') local _, b = t:read() return { a.code, b.code }";
    let mut r = text(src);
    r.terminals = vec!["t1".into()];
    assert_eq!(b.ok(r).await, json!(["terminal.secret_input", "terminal.secret_input"]));
}

#[tokio::test(flavor = "multi_thread")]
async fn locking_the_vault_ends_a_wait_for_a_terminal() {
    let b = bed();
    b.world.add_terminal("t1", Some("web01"), "$ ");
    let src = "-- @permission sessions.output\nlocal t = shellglow.terminal.attach('t1')\nprint('in')\nlocal _, e = t:wait_for('never', { timeout = 30 }) return e.code";
    let mut r = text(src);
    r.terminals = vec!["t1".into()];
    let (id, _) = b.engine.launch(r).unwrap();
    b.engine.decide(&id, Decision::AllowExecution, &[]).unwrap();
    b.engine.start(&id).unwrap();
    soon(|| !b.output(&id).is_empty()).await;
    b.world.lock_vault(true);
    let t = Instant::now();
    assert_eq!(b.engine.wait(&id).await.unwrap().result, Some(json!("vault.locked")));
    assert!(t.elapsed() < Duration::from_secs(10));
}

#[tokio::test(flavor = "multi_thread")]
async fn cancel_all_and_shutdown_end_everything() {
    let b = with(Options { max_running: 2, ..Options::default() });
    let forever = "while true do shellglow.sleep(1) end";
    let ids: Vec<String> = (0..5).map(|_| b.engine.launch(text(forever)).unwrap().0).collect();
    let running = || b.engine.list().iter().filter(|r| r.status == Status::Running).count();
    soon(|| running() == 2).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(running(), 2, "the others wait");
    assert_eq!(b.engine.cancel_all(), 5);
    for id in &ids {
        assert_eq!(b.engine.wait(id).await.unwrap().status, Status::Cancelled);
    }
    let (id, _) = b.engine.launch(text("while true do end")).unwrap();
    b.engine.shutdown(Duration::from_secs(5)).await;
    assert_eq!(b.engine.get(&id).unwrap().status, Status::Cancelled);
    assert!(matches!(b.engine.create(text("return 1")), Err(Error::State(_))));
}

#[tokio::test(flavor = "multi_thread")]
async fn what_waits_for_its_turn_is_checked_again() {
    let b = with(Options { max_running: 1, ..Options::default() });
    let (first, _) = b.engine.launch(text("while true do shellglow.sleep(1) end")).unwrap();
    soon(|| b.engine.get(&first).unwrap().status == Status::Running).await;
    let (second, _) = b.engine.launch(text("print('ran')")).unwrap();
    b.policy.lock().unwrap().enabled = false;
    b.engine.cancel(&first).unwrap();
    let r = b.engine.wait(&second).await.unwrap();
    assert_eq!((r.status, code(&r), r.started_at), (Status::PolicyDenied, "policy.denied", None));
    assert!(b.output(&second).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_launch_that_cannot_start_leaves_nothing_waiting() {
    let b = bed();
    b.world.lock_vault(true);
    assert!(b.engine.launch(text("return 1")).is_err());
    assert!(b.engine.list().iter().all(|r| r.status.is_final()));
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelling_twice_waits_for_the_end() {
    let b = bed();
    let (id, _) = b.engine.launch(text("print('in') while true do shellglow.sleep(1) end")).unwrap();
    soon(|| !b.output(&id).is_empty()).await;
    let engines: Vec<_> = (0..8).map(|_| (b.engine.clone(), id.clone())).collect();
    let all: Vec<_> =
        engines.into_iter().map(|(e, id)| std::thread::spawn(move || e.cancel(&id).unwrap())).collect();
    for t in all {
        t.join().unwrap();
    }
    let r = b.engine.wait(&id).await.unwrap();
    assert_eq!(r.status, Status::Cancelled);
    assert!(r.error.unwrap().message.contains("stays done"), "the run ended it, not the second cancel");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_terminal_stays_marked_until_the_last_script_lets_go() {
    let b = bed();
    b.world.add_terminal("t1", Some("web01"), "$ ");
    let hold = |s: &str| {
        let src = format!(
            "-- @permission sessions.interactive\nlocal t = shellglow.terminal.attach('t1') print('in') shellglow.sleep({s}) t:release()"
        );
        let mut r = text(&src);
        r.terminals = vec!["t1".into()];
        let (id, _) = b.engine.launch(r).unwrap();
        b.engine.decide(&id, Decision::AllowExecution, &[]).unwrap();
        b.engine.start(&id).unwrap();
        id
    };
    let long = hold("30");
    soon(|| !b.output(&long).is_empty()).await;
    let short = hold("0");
    b.engine.wait(&short).await.unwrap();
    assert!(b.world.controlled().iter().all(|(_, on)| *on), "{:?}", b.world.controlled());
    b.engine.cancel(&long).unwrap();
    b.engine.wait(&long).await.unwrap();
    assert_eq!(b.world.controlled().last(), Some(&("t1".to_string(), false)));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_script_cannot_choose_what_history_keeps() {
    let b = bed();
    b.lua("shellglow.error('policy.denied', 'what the server said')").await;
    b.lua("shellglow.error('what the server said', 'x')").await;
    let h = format!("{:?}", b.engine.history(&HistoryQuery::default()));
    assert!(h.contains("policy.denied") && !h.contains("what the server said"), "{h}");
}

#[tokio::test(flavor = "multi_thread")]
async fn items_share_the_loading_of_a_module_and_circles_are_refused() {
    let b = bed();
    let lib = b.engine.library();
    lib.save_module("slow", "shellglow.sleep(0.05) print('loaded') return { n = 1 }", None).unwrap();
    lib.save_module("a", "return (pcall(require, 'b'))", None).unwrap();
    lib.save_module("b", "return require('a')", None).unwrap();
    let src = "local r = shellglow.parallel({ 1, 2, 3 }, {}, function() return require('slow').n end) return { r[1], r[2], r[3], require('a') }";
    let r = b.lua(src).await;
    assert_eq!(r.result, Some(json!([1, 1, 1, false])), "{:?}", r.error);
    assert_eq!(b.output(&r.id), ["loaded"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_locked_vault_stops_scripts() {
    let b = uptime_bed();
    let (id, _) = b.engine.launch(on(text(UPTIME), &["web01"])).unwrap();
    b.engine.decide(&id, Decision::AllowExecution, &[]).unwrap();
    b.world.lock_vault(true);
    assert!(b.engine.start(&id).is_err());
    assert_eq!(b.engine.get(&id).unwrap().status, Status::Pending);
    b.world.lock_vault(false);
    b.engine.start(&id).unwrap();
    assert_eq!(b.engine.wait(&id).await.unwrap().status, Status::Completed);

    // Locked while it runs: every call is refused until it is unlocked.
    let src = "print('up') for i = 1, 500 do local h, e = shellglow.hosts.selected() if e then return e.code end shellglow.sleep(0.02) end";
    let (id, _) = b.engine.launch(text(src)).unwrap();
    soon(|| !b.output(&id).is_empty()).await;
    b.world.lock_vault(true);
    assert_eq!(b.engine.wait(&id).await.unwrap().result, Some(json!("vault.locked")));
}

#[tokio::test(flavor = "multi_thread")]
async fn policy_wins_over_everything() {
    let b = uptime_bed();
    let set = |f: &dyn Fn(&mut shellglow_script::policy::ScriptPolicy)| {
        let mut p = b.policy.lock().unwrap();
        *p = Default::default();
        f(&mut p);
    };
    let denied = |r: ExecutionRequest| {
        let (id, v) = b.engine.launch(r).unwrap();
        let rec = b.engine.get(&id).unwrap();
        assert_eq!((v.status, code(&rec)), (Status::PolicyDenied, "policy.denied"));
    };
    set(&|p| p.enabled = false);
    denied(text("return 1"));
    set(&|p| p.allow_remote_execution = false);
    denied(on(text(UPTIME), &["web01"]));
    set(&|p| p.require_signed = true);
    denied(text("return 1"));
    set(&|p| p.require_process_isolation = true);
    denied(text("return 1"));
    set(&|p| p.allow_create = false);
    denied(text("return 1"));
    set(&|p| p.allow_scheduled = false);
    denied(scheduled(ExecutionRequest::script("builtin:uptime")));
    set(&|p| p.max_targets = 1);
    denied(on(text(UPTIME), &["web01", "web02"]));
    set(&|_| {});
    denied(scheduled(text("return 1")));
    set(&|p| p.max_duration_secs = 1);
    assert_eq!(b.lua("while true do end").await.status, Status::TimedOut);

    // Tightened between the approval and the start.
    set(&|_| {});
    let (id, _) = b.engine.launch(on(text(UPTIME), &["web01"])).unwrap();
    b.engine.decide(&id, Decision::AllowExecution, &[]).unwrap();
    set(&|p| p.allow_remote_execution = false);
    assert!(matches!(b.engine.start(&id), Err(Error::Policy(_))));
    assert!(b.world.log().is_empty());
    let audit = b.engine.audit().read().unwrap();
    assert_eq!(audit.iter().filter(|r| matches!(r.event, AuditEvent::PolicyDenied { .. })).count(), 8);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_scheduled_run_asks_nobody() {
    let b = with(Options { approver: Some(Arc::new(Says(Decision::AllowExecution))), ..Options::default() });
    b.world.reply("*", "uptime", Reply::ok("up"));
    let s = b.engine.library().create("uptime", "", UPTIME).unwrap();
    let r = || on(ExecutionRequest::script(&s.id), &["web01"]);
    let (id, v) = b.engine.launch(scheduled(r())).unwrap();
    assert_eq!((v.status, v.request), (Status::Failed, None));
    assert_eq!(code(&b.engine.get(&id).unwrap()), "approval.required");
    let (id, _) = b.engine.launch(r()).unwrap();
    b.engine.decide(&id, Decision::AllowVersion, &[]).unwrap();
    assert_eq!(b.run(scheduled(r())).await.status, Status::Completed);

    // Questions have no one to answer them, and nobody is asked to allow more.
    let src = "-- @permission sessions.connect\nlocal _, a = shellglow.ui.confirm('?') local _, c = shellglow.sessions.connect('db01') return { a.code, c.code, shellglow.interactive }";
    let s = b.engine.library().create("ask", "", src).unwrap();
    let (id, _) = b.engine.launch(on(ExecutionRequest::script(&s.id), &["web01"])).unwrap();
    b.engine.decide(&id, Decision::AllowVersion, &[]).unwrap();
    let out = b.ok(scheduled(on(ExecutionRequest::script(&s.id), &["web01"]))).await;
    assert_eq!(out, json!(["interaction.unavailable", "permission.denied", false]));
}

#[tokio::test(flavor = "multi_thread")]
async fn parameters_are_checked() {
    let b = bed();
    let src = "-- @parameter days integer 30 min=1 max=90\n-- @parameter wait duration 5m\n-- @parameter env choice dev options=dev|prod\nreturn shellglow.params";
    assert_eq!(b.ok(text(src)).await, json!({ "days": 30, "wait": 300, "env": "dev" }));
    for (k, v) in [("days", json!(91)), ("env", json!("test")), ("nope", json!(1))] {
        assert_eq!(code(&b.run(with_param(text(src), k, v)).await), "invalid_argument", "{k}");
    }
    for bad in ["password string", "api_token string", "x secret"] {
        let r = b.lua(&format!("-- @parameter {bad}\nreturn 1")).await;
        assert_eq!(code(&r), "script.invalid", "{bad}");
    }
    let r = text("-- @parameter k string\nreturn 1");
    for secret in ["-----BEGIN OPENSSH PRIVATE KEY-----", "password=hunter2hunter2"] {
        assert_eq!(code(&b.run(with_param(r.clone(), "k", json!(secret))).await), "invalid_argument");
    }
    assert_eq!(b.run(with_param(r, "k", json!("nginx and 'quotes' — ok"))).await.status, Status::Completed);
}

#[tokio::test(flavor = "multi_thread")]
async fn host_and_group_parameters_are_the_scope() {
    let b = bed();
    let src = "-- @permission hosts.read\n-- @permission sessions.connect\n-- @parameter g group\nlocal n = 0 for _, h in ipairs(shellglow.hosts.find({ group = shellglow.params.g })) do if shellglow.sessions.connect(h) then n = n + 1 end end return n";
    let r = with_param(text(src), "g", json!("Production"));
    let (_, v) = b.engine.launch(r.clone()).unwrap();
    assert_eq!(v.request.unwrap().hosts.len(), 3);
    assert_eq!(b.ok(r).await, 3);
    assert_eq!(code(&b.run(with_param(text(src), "g", json!("Nothing"))).await), "not_found");
}

#[tokio::test(flavor = "multi_thread")]
async fn versions_and_protocols_are_checked() {
    let b = bed();
    assert_eq!(code(&b.lua("-- @shellglow 1.3.0\nreturn 1").await), "unsupported");
    assert_eq!(b.lua("-- @shellglow 1.2.3\nreturn 1").await.status, Status::Completed);
    assert_eq!(code(&b.lua("-- @api 2\nreturn 1").await), "script.invalid");
    assert_eq!(code(&b.run(on(text("-- @protocol telnet\nreturn 1"), &["web01"])).await), "unsupported");
}

#[tokio::test(flavor = "multi_thread")]
async fn parallel_keeps_order_and_isolates_failures() {
    let b = bed();
    b.world.slow_connect("web01", Duration::from_millis(80));
    b.world.slow_connect("db01", Duration::from_secs(30));
    b.world.unreachable("web02");
    let src = r#"
-- @permission sessions.connect
local results, summary = shellglow.parallel(shellglow.hosts.selected(), { concurrency = 4, timeout = 0.5 }, function(h)
    local s, e = shellglow.sessions.connect(h, { timeout = 60 })
    if not s then shellglow.error(e.code, e.message) end
    return { ok = true, name = h.name }
end)
local out = {}
for i, r in ipairs(results) do out[i] = r.ok and r.name or r.error.code end
return { out = out, n = { summary.completed, summary.failed, summary.timed_out } }
"#;
    let r = b.ok(on(text(src), &["web01", "web02", "db01", "dev01"])).await;
    assert_eq!(r["out"], json!(["web01", "connection.failed", "timeout", "dev01"]));
    assert_eq!(r["n"], json!([2, 1, 1]));
    assert_eq!(b.world.open_channels(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_item_that_timed_out_holds_no_turn() {
    let limits = Limits { max_concurrency: 1, ..Limits::default() };
    let b = with(Options { limits, ..Options::default() });
    b.world.reply("*", "slow", Reply { delay: Duration::from_secs(60), ..Reply::ok("") });
    b.world.reply("*", "quick", Reply::ok("done"));
    let src = "-- @permission sessions.connect\n-- @permission sessions.execute\nlocal s = shellglow.sessions.connect('web01')\nshellglow.parallel({ 1, 2 }, { timeout = 0.05 }, function() return s:execute('slow') end)\nreturn s:execute('quick', { timeout = 5 }).stdout";
    let t = Instant::now();
    assert_eq!(b.ok(on(text(src), &["web01"])).await, "done");
    assert!(t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
}

#[tokio::test(flavor = "multi_thread")]
async fn secrets_are_cleaned_from_everything_shown() {
    let b = bed();
    let src = "local s = 'password=hunter2hunter2' print(s) shellglow.log.info('x', { v = s, host = s })\nlocal t = shellglow.report.new() t:add({ [s] = s }) t:show() return { s }";
    let r = b.lua(src).await;
    assert_eq!(r.status, Status::Completed, "{:?}", r.error);
    let logs = b.engine.logs(&r.id, &Default::default()).unwrap();
    assert!(logs.iter().any(|l| l.host.is_some()));
    let all = format!("{:?} {logs:?} {:?}", r.result, b.engine.reports(&r.id).unwrap());
    assert!(!all.contains("hunter2"), "{all}");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_record_holds_decisions_and_no_output() {
    let b = uptime_bed();
    let r = b.run(on(text(UPTIME), &["web01"])).await;
    let f = b.lua("error('what the server said')").await;
    let audit = b.engine.audit().read().unwrap();
    let of: Vec<_> = audit.iter().filter(|a| a.execution_id == r.id).collect();
    assert!(matches!(
        of[0].event,
        AuditEvent::Permission { decision: Decision::AllowExecution, kept: false, .. }
    ));
    assert!(matches!(of[1].event, AuditEvent::Started { scheduled: false, .. }));
    assert!(matches!(of[2].event, AuditEvent::Finished { status: Status::Completed, .. }));
    assert_eq!((&of[0].targets[0][..], &of[0].content_hash), ("web01", &r.content_hash));
    let h = b.engine.history(&HistoryQuery::default());
    assert_eq!(h.len(), 2);
    assert_eq!(h[0].execution_id, f.id);
    let text = format!("{audit:?}{h:?}");
    assert!(!text.contains("what the server said") && !text.contains("up 3 days"), "{text}");
    b.policy.lock().unwrap().history_days = 0;
    b.engine.prune_history().unwrap();
    assert!(b.engine.history(&HistoryQuery::default()).is_empty());
}

struct Full;
impl shellglow_core::access::AuditSink for Full {
    fn append(&self, _: &str) -> Result<(), shellglow_core::Error> {
        Err(shellglow_core::Error::Io(std::io::Error::other("disk full")))
    }
    fn lines(&self) -> Result<Vec<String>, shellglow_core::Error> {
        Ok(Vec::new())
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_execution_that_cannot_be_recorded_does_not_run() {
    let b = with(Options { audit: ScriptAudit::new(Arc::new(Full)), ..Options::default() });
    let r = b.lua("print('ran')").await;
    assert_eq!((r.status, code(&r)), (Status::Failed, "internal"));
    assert!(!b.output(&r.id).contains(&"ran".to_string()));
}

#[tokio::test(flavor = "multi_thread")]
async fn answers_are_checked_and_a_picked_path_is_allowed() {
    let b = bed();
    let file = b.folder.path("picked.txt");
    std::fs::write(&file, "data").unwrap();
    b.world.answer(Answer::Text("sshd".into()));
    b.world.answer(Answer::Choice("not offered".into()));
    b.world.answer(Answer::Path(file.to_string_lossy().into_owned()));
    let src = "-- @permission files.local.read\nlocal n = shellglow.ui.input('Name')\nlocal c, e = shellglow.ui.select('Which', { 'a', 'b' })\nlocal p = shellglow.ui.file('Open')\nlocal d, gone = shellglow.ui.confirm('Sure?')\nreturn { n, e.code, shellglow.fs.read_text(p), gone.code }";
    assert_eq!(b.ok(text(src)).await, json!(["sshd", "internal", "data", "interaction.cancelled"]));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_editors_check_runs_nothing() {
    let b = bed();
    let d = b.engine.check("shellglow.hosts.list()\nlocal x =\n");
    assert!(d.iter().any(|d| d.code == "syntax"));
    assert!(d.iter().any(|d| d.code == "permission" && d.line == 1), "{d:?}");
    let d = b.engine.check("return 'shellglow.hosts.list(' -- shellglow.hosts.list()\n");
    assert!(!d.iter().any(|d| d.code == "permission"), "{d:?}");
    assert!(b.engine.list().is_empty());
}
