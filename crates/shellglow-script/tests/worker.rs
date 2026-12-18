// SPDX-License-Identifier: GPL-3.0-only
//! The same engine with scripts in a process of their own.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
// Only Windows and Linux can contain a script's process, so only they have a worker to test.
#![cfg(any(windows, target_os = "linux"))]

mod common;

use common::*;
use serde_json::json;
use shellglow_script::execution::Status;
use shellglow_script::limits::Limits;
use shellglow_script::providers::mock::Reply;
use shellglow_script::worker::WorkerCommand;
use std::time::{Duration, Instant};

fn worker(limits: Limits) -> Bed {
    let command = common::worker();
    let mut o = Options { worker: Some(command), limits, ..Options::default() };
    o.policy.require_process_isolation = true;
    with(o)
}

fn quick() -> Limits {
    Limits { max_duration_ms: 500, ..Limits::default() }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_script_works_the_same_in_a_worker() {
    let b = worker(Limits::default());
    b.world.reply("*", "uptime", Reply::ok("up"));
    let src = "-- @permission sessions.connect\n-- @permission sessions.execute\nprint('hé')\nlocal r = shellglow.parallel(shellglow.hosts.selected(), {}, function(h) local s = shellglow.sessions.connect(h) return s:execute('uptime').stdout end)\nlocal _, e = shellglow.sessions.connect('dev01')\nreturn { r, e.code }";
    let r = b.run(on(text(src), &["web01", "db01"])).await;
    assert_eq!((r.status, r.result), (Status::Completed, Some(json!([["up", "up"], "permission.denied"]))));
    assert!(r.isolated && r.usage.instructions < 1_000_000 && r.usage.calls > 4);
    assert_eq!(b.output(&r.id), ["hé"]);
    assert_eq!(b.world.open_channels(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn errors_and_limits_come_back() {
    // The time limit includes starting the process, so only the check that needs a short one has it.
    let b = worker(Limits { memory_bytes: 8 << 20, max_output_bytes: 10_000, ..Limits::default() });
    let r = b.lua("\nerror('x')").await;
    assert_eq!((r.status, code(&r)), (Status::Failed, "runtime"));
    assert!(r.error.unwrap().message.contains("test:2:"));
    assert_eq!(worker(quick()).lua("while true do end").await.status, Status::TimedOut);
    assert_eq!(code(&b.lua("local s = 'x' while true do s = s .. s end").await), "limit.memory");
    assert_eq!(code(&b.lua("while true do pcall(print, ('x'):rep(100)) end").await), "limit.output");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_worker_that_cannot_stop_is_killed() {
    let b = worker(quick());
    let t = Instant::now();
    let r = b.lua("return (('a'):rep(5000)):find(('.-'):rep(5) .. 'b')").await;
    assert_eq!(r.status, Status::TimedOut);
    assert!(t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelling_reaches_the_worker() {
    let b = worker(Limits::default());
    let (id, _) = b.engine.launch(text("print('in') while true do end")).unwrap();
    let begun = async {
        while b.output(&id).is_empty() {
            let r = b.engine.get(&id).unwrap();
            assert!(!r.status.is_final(), "it ended before it began: {:?}", r.error);
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(60), begun).await.expect("the worker starts");
    b.engine.cancel(&id).unwrap();
    assert_eq!(b.engine.wait(&id).await.unwrap().status, Status::Cancelled);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_an_item_gave_up_on_is_not_done_later() {
    let b = worker(Limits { max_concurrency: 2, max_nesting: 3, ..Limits::default() });
    b.world.reply("*", "slow", Reply { delay: Duration::from_millis(2000), ..Reply::ok("") });
    let src = r#"
-- @permission sessions.connect
-- @permission sessions.execute
local s = shellglow.sessions.connect('web01')
-- Two slow commands take both turns first, and nobody waits long enough for the third to get one.
local late
shellglow.parallel({ 1, 2 }, {}, function(i)
    if i == 1 then return s:execute('slow') end
    shellglow.parallel({ 1, 2 }, {}, function(j)
        if j == 1 then return s:execute('slow') end
        shellglow.sleep(0.5)
        late = shellglow.parallel({ 1 }, { timeout = 0.1 }, function() return s:execute('late') end)
    end)
end)
return late[1].error.code
"#;
    let r = b.run(on(text(src), &["web01"])).await;
    assert_eq!(r.result, Some(json!("timeout")), "{:?}", r.error);
    assert!(!b.world.log().iter().any(|l| l.contains("late")), "{:?}", b.world.log());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_worker_that_is_not_one_fails_cleanly() {
    for program in ["/no/such/program", env!("CARGO")] {
        let command = WorkerCommand { program: program.into(), args: vec!["--version".into()] };
        let b = with(Options { worker: Some(command), ..Options::default() });
        let r = b.lua("return 1").await;
        assert_eq!((r.status, code(&r)), (Status::Failed, "internal"), "{program}");
    }
}

/// The app may crash, or be ended by the system: nobody is left to kill the worker then.
#[test]
fn without_the_app_the_worker_ends_by_itself() {
    use std::io::Write;
    use std::process::{Command, Stdio};
    for source in ["while true do end", "return (('a'):rep(5000)):find(('.-'):rep(5) .. 'b')"] {
        let mut c = Command::new(env!("CARGO_BIN_EXE_shellglow-script-worker"));
        let mut worker = c.stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
        let job = json!({ "t": "start", "job": { "source": source } }).to_string();
        let mut to = worker.stdin.take().unwrap();
        to.write_all(&u32::try_from(job.len()).unwrap().to_le_bytes()).unwrap();
        to.write_all(job.as_bytes()).unwrap();
        to.flush().unwrap();
        std::thread::sleep(Duration::from_millis(500));
        assert!(worker.try_wait().unwrap().is_none(), "it runs: {source}");
        drop(to);
        let end = Instant::now() + Duration::from_secs(10);
        while worker.try_wait().unwrap().is_none() {
            if Instant::now() > end {
                worker.kill().unwrap();
                panic!("still there: {source}");
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn policy_holds_in_a_worker_too() {
    let b = worker(Limits::default());
    let set = |change: &dyn Fn(&mut shellglow_script::policy::ScriptPolicy)| {
        let mut p = b.policy.lock().unwrap();
        *p = Default::default();
        p.require_process_isolation = true;
        change(&mut p);
    };
    set(&|p| p.max_duration_secs = 1);
    assert_eq!(b.lua("while true do end").await.status, Status::TimedOut);
    set(&|p| p.max_output_kb = 1);
    assert_eq!(code(&b.lua("while true do print(('x'):rep(100)) end").await), "limit.output");
    set(&|p| p.max_memory_mb = 2);
    assert_eq!(code(&b.lua("local s = 'x' while true do s = s .. s end").await), "limit.memory");
    set(&|p| p.allow_remote_execution = false);
    let src = "-- @permission sessions.connect\n-- @optional-permission sessions.execute\nlocal s = shellglow.sessions.connect('web01') local _, e = s:execute('id') return e.code";
    let r = b.run(on(text(src), &["web01"])).await;
    assert!(matches!(code(&r), "policy.denied") || r.result == Some(json!("policy.denied")), "{r:?}");
    assert!(!b.world.log().iter().any(|l| l.contains("exec")), "{:?}", b.world.log());
}

/// A script the person didn't write runs in a contained process or not at all.
#[tokio::test(flavor = "multi_thread")]
async fn a_stranger_s_script_needs_a_worker() {
    use shellglow_script::execution::{ExecutionRequest, ScriptSource};
    use shellglow_script::registry::OnConflict;
    for has_worker in [false, true] {
        let b = with(Options { worker: has_worker.then(common::worker), ..Options::default() });
        let lib = b.engine.library();
        let own = lib.create("own", "", "return 1").unwrap();
        let imported = lib.import("other.lua", "", "return 1", None, &OnConflict::Stop).unwrap();
        let copy = lib.duplicate(&imported.id, "copy", "").unwrap();
        let replaced = lib.create("replaced", "", "return 2").unwrap();
        let over = OnConflict::Replace { id: replaced.id.clone(), expected_hash: replaced.content_hash };
        lib.import("replaced.lua", "", "return 1", None, &over).unwrap();
        std::fs::write(b.folder.path("scripts/library/dropped.lua"), "return 1").unwrap();
        let dropped = lib.list().unwrap().into_iter().find(|s| s.file_name == "dropped.lua").unwrap();
        let saved = |id: &str| ScriptSource::Library(id.into());
        let edited =
            ScriptSource::Text { id: Some(imported.id.clone()), name: "x".into(), source: "return 1".into() };
        assert_eq!(b.run(ExecutionRequest::new(saved(&own.id))).await.status, Status::Completed);
        for source in [saved(&imported.id), saved(&copy.id), saved(&replaced.id), saved(&dropped.id), edited]
        {
            let r = b.run(ExecutionRequest::new(source.clone())).await;
            if has_worker {
                assert_eq!(r.status, Status::Completed, "{source:?} {:?}", r.error);
            } else {
                assert_eq!((r.status, code(&r)), (Status::Failed, "unsupported"), "{source:?}");
            }
        }
    }
}
