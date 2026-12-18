// SPDX-License-Identifier: GPL-3.0-only
//! The first scripts people open ("Getting started"), run as shipped. Each asks for no permission, reaches
//! nothing, and ends the way its own text says it does.
// A failure here is a failed test.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;
use common::*;
use serde_json::{Value, json};
use shellglow_script::execution::*;
use shellglow_script::metadata;
use shellglow_script::protocol::Level;
use shellglow_script::registry::{EXAMPLES, STARTERS, STARTERS_FOLDER, builtins};

fn request(name: &str, hosts: &[&str], params: Value) -> ExecutionRequest {
    let mut r = ExecutionRequest::new(ScriptSource::Library(format!("builtin:{name}")));
    r.params = params.as_object().unwrap().clone().into_iter().collect();
    on(r, hosts)
}

fn names() -> impl Iterator<Item = &'static str> {
    STARTERS.iter().map(|b| b.file_name.trim_end_matches(".lua"))
}

#[test]
fn every_starter_is_clean_described_and_asks_for_no_permission() {
    let mut ids = std::collections::BTreeSet::new();
    for b in STARTERS {
        let name = b.file_name.trim_end_matches(".lua");
        let (meta, diagnostics) = metadata::parse(b.source);
        assert!(diagnostics.is_empty(), "{name}: {diagnostics:?}");
        assert_eq!(meta.id.as_deref(), Some(format!("shellglow.start.{name}").as_str()));
        assert!(ids.insert(meta.id.clone().unwrap()), "{name}: id used twice");
        assert!(!meta.name.is_empty() && !meta.description.is_empty() && !meta.tags.is_empty(), "{name}");
        assert!(meta.read_only, "{name}");
        assert!(meta.requested().is_empty(), "{name} asks for {:?}", meta.requested());
        assert_eq!(b.folder, STARTERS_FOLDER);
    }
    // One name means one script, whichever list it is in.
    let all: Vec<&str> = builtins().map(|b| b.file_name).collect();
    let unique: std::collections::BTreeSet<&str> = all.iter().copied().collect();
    assert_eq!(all.len(), unique.len());
    assert_eq!(all.len(), STARTERS.len() + EXAMPLES.len());
}

#[tokio::test(flavor = "multi_thread")]
async fn every_starter_runs_as_shipped_without_a_question_or_a_host() {
    let bed = bed();
    for name in names() {
        let (id, v) = bed.engine.launch(request(name, &[], json!({}))).unwrap();
        assert!(v.request.is_none(), "{name} asked for a permission");
        assert!(v.diagnostics.is_empty(), "{name}: {:?}", v.diagnostics);
        let r = bed.engine.wait(&id).await.unwrap();
        assert_eq!(r.status, Status::Completed, "{name}: {:?}", r.error);
        assert!(r.granted.is_empty(), "{name}");
        assert!(bed.world.log().is_empty(), "{name} reached something: {:?}", bed.world.log());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn hello_world_writes_its_lines_and_returns_a_value() {
    let bed = bed();
    let (id, _) = bed.engine.launch(request("hello-world", &[], json!({}))).unwrap();
    let r = bed.engine.wait(&id).await.unwrap();
    assert_eq!(r.result.unwrap(), json!({ "greeting": "hello", "api": 1 }));
    assert_eq!(bed.output(&id), ["Hello from Hello, world", "print() writes to the output too"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn format_data_shows_one_table() {
    let bed = bed();
    let result = bed.ok(request("format-data", &[], json!({}))).await;
    assert_eq!(result, json!({ "services": 3 }));
    let reports = bed.world.reports();
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].title, "Services");
    assert_eq!(reports[0].columns, ["name", "state", "restarts", "memory_mb"]);
    assert_eq!(reports[0].rows.len(), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_log_summary_counts_by_path_and_puts_what_fails_first() {
    let bed = bed();
    let (id, _) = bed.engine.launch(request("log-summary", &[], json!({}))).unwrap();
    let r = bed.engine.wait(&id).await.unwrap();
    assert_eq!(r.status, Status::Completed, "{:?}", r.error);
    assert_eq!(r.result.unwrap(), json!({ "requests": 14, "errors": 2, "skipped": 1, "paths": 4 }));
    let reports = bed.world.reports();
    assert_eq!(reports.len(), 1);
    let rows: Vec<Value> = reports[0].rows.iter().cloned().map(Value::Object).collect();
    assert_eq!(
        rows[0],
        json!({ "path": "/api/reports/monthly", "requests": 3, "errors": 1, "slow": 3,
            "average ms": 11350, "worst ms": 30000, "state": "failing" })
    );
    assert_eq!(rows[1]["path"], "/api/orders");
    // Two customers are one kind of request.
    let customers = rows.iter().find(|r| r["path"] == "/api/customers/:id").unwrap();
    assert_eq!((&customers["requests"], &customers["state"]), (&json!(3), &json!("ok")));
    let logs = bed.engine.logs(&id, &Default::default()).unwrap();
    assert!(logs.iter().any(|l| l.level == Level::Warn && l.message.contains("this line is not a request")));
    assert!(
        logs.iter().any(|l| l.level == Level::Error && l.message == "Failing most: /api/reports/monthly")
    );

    // The parameter changes what counts as slow.
    let result = bed.ok(request("log-summary", &[], json!({ "slow_ms": 40000 }))).await;
    assert_eq!(result["requests"], 14);
    let rows = &bed.world.reports()[1].rows;
    assert!(rows.iter().all(|r| r["slow"] == 0));
}

#[tokio::test(flavor = "multi_thread")]
async fn parameters_arrive_typed_and_a_wrong_one_is_refused_before_anything_runs() {
    let bed = bed();
    let result = bed.ok(request("parameters", &[], json!({}))).await;
    assert_eq!(
        result,
        json!({ "service": "nginx", "threshold": 80, "window_minutes": 15, "samples": 5, "over_threshold": 2 })
    );
    let given =
        json!({ "service": "sshd", "threshold": "50", "window": "2h", "format": "json", "verbose": true });
    let result = bed.ok(request("parameters", &[], given)).await;
    assert_eq!((&result["service"], &result["over_threshold"]), (&json!("sshd"), &json!(4)));
    assert_eq!(result["window_minutes"], 120);

    for wrong in [json!({ "threshold": 101 }), json!({ "format": "xml" }), json!({ "window": "soon" })] {
        let (id, v) = bed.engine.launch(request("parameters", &[], wrong.clone())).unwrap();
        assert_eq!(v.status, Status::Failed, "{wrong}");
        let r = bed.engine.get(&id).unwrap();
        assert_eq!(code(&r), "invalid_argument", "{wrong}");
        assert!(r.started_at.is_none(), "{wrong}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn selected_hosts_shows_the_chosen_ones_and_connects_to_nothing() {
    let bed = bed();
    let result = bed.ok(request("selected-hosts", &["web01", "db01"], json!({}))).await;
    assert_eq!(result, json!({ "hosts": 2 }));
    let reports = bed.world.reports();
    assert_eq!(reports[0].rows.len(), 2);
    assert_eq!(reports[0].rows[0]["name"], "web01");
    assert!(bed.world.log().is_empty(), "{:?}", bed.world.log());
    assert_eq!(bed.ok(request("selected-hosts", &[], json!({}))).await, json!({ "hosts": 0 }));
}

#[tokio::test(flavor = "multi_thread")]
async fn error_handling_ends_well_or_fails_on_the_line_it_says() {
    let bed = bed();
    assert_eq!(bed.ok(request("error-handling", &[], json!({}))).await, json!({ "handled": 3 }));
    let (id, _) = bed.engine.launch(request("error-handling", &[], json!({ "fail": true }))).unwrap();
    let r = bed.engine.wait(&id).await.unwrap();
    assert_eq!(r.status, Status::Failed);
    let e = r.error.unwrap();
    assert_eq!(e.code, "disk.full");
    assert!(e.message.contains("99% full"), "{}", e.message);
}

#[tokio::test(flavor = "multi_thread")]
async fn long_running_work_stops_when_told_and_its_pcall_does_not_catch_that() {
    let bed = bed();
    let slow = json!({ "steps": 120, "pause": 5 });
    let (id, _) = bed.engine.launch(request("long-running", &[], slow)).unwrap();
    let mut events = bed.engine.subscribe();
    // Once it has said its first step it is inside the wait.
    loop {
        let e = events.recv().await.unwrap();
        if e.execution_id == id && matches!(e.kind, shellglow_script::events::EventKind::Log(_)) {
            break;
        }
    }
    bed.engine.cancel(&id).unwrap();
    let r = bed.engine.wait(&id).await.unwrap();
    assert_eq!(r.status, Status::Cancelled);
    assert_eq!(code(&r), "cancelled");
    assert!(!bed.output(&id).iter().any(|l| l == "the wait failed"), "the stop was caught");
    // And the short one gets to its end.
    let quick = json!({ "steps": 2, "pause": 0.1 });
    assert_eq!(bed.ok(request("long-running", &[], quick)).await, json!({ "steps": 2 }));
}
