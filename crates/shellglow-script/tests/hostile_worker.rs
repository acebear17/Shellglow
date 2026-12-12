// SPDX-License-Identifier: GPL-3.0-only
//! The app against a worker that isn't ours any more: it says what it likes, when it likes, and won't end.
//!
//! This program is both sides (so it has a `main` of its own, see `Cargo.toml`). Started by the engine it is the
//! worker: it connects back to the test first, and the system closes that connection when the process is
//! really gone, whatever the engine says about the run.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use serde_json::{Value, json};
use shellglow_script::execution::{ExecutionRecord, ExecutionRequest, Status};
use shellglow_script::limits::Limits;
use shellglow_script::permissions::Decision;
use shellglow_script::providers::mock::Reply;
use shellglow_script::worker::WorkerCommand;
use std::io::{Read, Write};
use std::time::{Duration, Instant};
use tokio::io::AsyncReadExt;
use tokio::net::{TcpListener, TcpStream};

// ---- the worker ----

struct Worker {
    test: std::net::TcpStream,
}

impl Worker {
    fn raw(&self, bytes: &[u8]) {
        let mut out = std::io::stdout().lock();
        let _ = out.write_all(bytes).and_then(|()| out.flush());
    }
    fn framed(&self, body: &[u8]) {
        self.raw(&u32::try_from(body.len()).unwrap().to_le_bytes());
        self.raw(body);
    }
    fn say(&self, m: &Value) {
        self.framed(m.to_string().as_bytes());
    }
    fn call(&self, id: u64, request: Value) {
        self.say(&json!({ "t": "call", "id": id, "request": request }));
    }
    fn done(&self, result: Value) {
        self.say(
            &json!({ "t": "done", "outcome": { "outcome": "completed", "result": result }, "usage": {} }),
        );
    }
    /// The app's next message. Told to stop, or left alone, it goes on: only being killed ends it.
    fn hear(&self) -> Value {
        let mut head = [0u8; 4];
        let mut input = std::io::stdin().lock();
        if input.read_exact(&mut head).is_err() {
            self.stay();
        }
        let mut body = vec![0u8; u32::from_le_bytes(head) as usize];
        input.read_exact(&mut body).unwrap();
        serde_json::from_slice(&body).unwrap()
    }
    /// Asks and waits: the value, or the error's code.
    fn ask(&self, id: u64, request: Value) -> Value {
        self.call(id, request);
        loop {
            let m = self.hear();
            if m["t"] == "reply" && m["id"] == id {
                return match m["result"].get("Ok") {
                    Some(v) => v.clone(),
                    None => m["result"]["Err"]["code"].clone(),
                };
            }
        }
    }
    fn connect(&self, id: u64) -> Value {
        self.ask(id, json!({ "op": "connect", "host": "web01", "reuse": false, "timeout_ms": 5000 }))
    }
    /// Tells the test something, around the app.
    fn tell(&self, byte: u8) {
        (&self.test).write_all(&[byte]).unwrap();
    }
    fn stay(&self) -> ! {
        loop {
            std::thread::sleep(Duration::from_secs(60));
        }
    }
}

fn run(session: &Value, command: &str) -> Value {
    json!({ "op": "execute", "session": session, "command": command, "timeout_ms": 60000 })
}

fn worker(how: &str, port: &str) -> ! {
    let w = Worker { test: std::net::TcpStream::connect(format!("127.0.0.1:{port}")).unwrap() };
    let _start = w.hear();
    w.tell(b'!');
    match how {
        "silent" => {}
        "lingers" => w.done(json!("done")),
        "nonsense" => w.framed(b"not json"),
        "unknown" => w.say(&json!({ "t": "grant", "capability": "hosts.read" })),
        "unknown request" => w.call(1, json!({ "op": "vault_read" })),
        "endless" => w.raw(&u32::MAX.to_le_bytes()),
        "deep" => w.framed("[".repeat(1 << 20).as_bytes()),
        "cut short" => {
            w.raw(&100u32.to_le_bytes());
            w.raw(b"{");
            std::process::exit(0);
        }
        "cancelled by itself" => {
            w.say(&json!({ "t": "done", "outcome": { "outcome": "cancelled" }, "usage": {} }));
        }
        "too late by itself" => {
            w.say(&json!({ "t": "done", "outcome": { "outcome": "timed_out" }, "usage": {} }));
        }
        "open id twice" => {
            let s = w.connect(1)["handle"].clone();
            w.call(2, run(&s, "slow"));
            w.call(2, run(&s, "again"));
        }
        "old id again" => {
            let s = w.connect(1)["handle"].clone();
            w.ask(2, run(&s, "once"));
            w.call(2, run(&s, "again"));
        }
        "dropped id again" => {
            let s = w.connect(1)["handle"].clone();
            w.call(2, run(&s, "slow"));
            w.say(&json!({ "t": "drop", "id": 2 }));
            w.say(&json!({ "t": "drop", "id": 77 }));
            w.call(2, run(&s, "again"));
        }
        "out of bounds" => {
            let s = w.connect(1)["handle"].clone();
            let tmp = std::env::current_exe().unwrap();
            let rows: [Value; 0] = [];
            let asks = [
                json!({ "op": "hosts_list" }),
                json!({ "op": "connect", "host": "db01", "reuse": true, "timeout_ms": 5000 }),
                run(&s, "id"),
                run(&json!(4242), "id"),
                json!({ "op": "files_read", "session": s, "path": "/etc/shadow", "max": 10 }),
                json!({ "op": "files_write", "session": s, "path": "/x", "text": "", "overwrite": true }),
                json!({ "op": "upload", "session": s, "local": tmp, "remote": "/x", "overwrite": true }),
                json!({ "op": "download", "session": s, "remote": "/x", "local": tmp, "overwrite": true }),
                json!({ "op": "local_read", "path": tmp, "max": 10 }),
                json!({ "op": "local_write", "path": tmp, "text": "", "overwrite": true }),
                json!({ "op": "terminals_list" }),
                json!({ "op": "terminal_attach", "id": "t1" }),
                json!({ "op": "terminal_send", "terminal": 1, "text": "x" }),
                json!({ "op": "notify", "message": "x" }),
                json!({ "op": "export_report", "report": { "rows": rows }, "format": "csv", "path": tmp }),
            ];
            let mut id = 1;
            let all = asks.map(|a| {
                id += 1;
                w.ask(id, a)
            });
            w.done(json!(all));
        }
        "after stop" => {
            let s = w.connect(1)["handle"].clone();
            while w.hear()["t"] != "stop" {}
            for id in 2..10 {
                w.call(id, run(&s, "late"));
            }
            w.tell(b'.');
        }
        "many calls" => (1..1000).for_each(|id| w.call(id, json!({ "op": "hosts_selected" }))),
        "much output" => loop {
            let event = json!({ "event": "log", "level": "info", "message": "x".repeat(1000), "host": null,
                "fields": null });
            w.say(&json!({ "t": "event", "event": event }));
        },
        "much at once" => {
            let s = w.connect(1)["handle"].clone();
            w.call(2, run(&s, "slow"));
            let text = "x".repeat(15 << 20);
            for id in 3..40 {
                w.call(
                    id,
                    json!({ "op": "files_write", "session": s, "path": "/x", "text": text, "overwrite": true }),
                );
                w.tell(b'.');
            }
        }
        _ => unreachable!("{how}"),
    }
    w.stay()
}

// ---- the app ----

struct Side {
    bed: Bed,
    listener: TcpListener,
}

const CONNECT: &str = "-- @permission sessions.connect\n";
const COMMANDS: &str = "-- @permission sessions.connect, sessions.execute, files.remote.write\n";

async fn side(how: &str, limits: Limits) -> Side {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port().to_string();
    let args = ["worker", how, &port].map(Into::into).to_vec();
    let command = WorkerCommand { program: std::env::current_exe().unwrap(), args };
    let bed = with(Options { worker: Some(command), limits, ..Options::default() });
    bed.world.reply("*", "slow", Reply { delay: Duration::from_secs(60), ..Reply::ok("") });
    bed.world.add_terminal("t1", Some("web01"), "$ ");
    Side { bed, listener }
}

impl Side {
    /// Starts a run and waits until its worker is there.
    async fn start(&self, src: &str) -> (String, TcpStream) {
        let mut request: ExecutionRequest = on(text(src), &["web01"]);
        request.terminals = vec!["t1".into()];
        let (id, v) = self.bed.engine.launch(request).unwrap();
        if v.request.is_some() {
            self.bed.engine.decide(&id, Decision::AllowExecution, &[]).unwrap();
            self.bed.engine.start(&id).unwrap();
        }
        let come = tokio::time::timeout(Duration::from_secs(60), async {
            let mut s = self.listener.accept().await.unwrap().0;
            assert_eq!(s.read_u8().await.unwrap(), b'!');
            s
        });
        (id, come.await.expect("the worker starts"))
    }
    async fn end(&self, id: &str) -> ExecutionRecord {
        let end = tokio::time::timeout(Duration::from_secs(60), self.bed.engine.wait(id));
        end.await.expect("the run ends").unwrap()
    }
    async fn all(&self, src: &str) -> ExecutionRecord {
        let (id, s) = self.start(src).await;
        let r = self.end(&id).await;
        gone(s).await;
        assert_eq!(self.bed.world.open_channels(), 0);
        r
    }
    fn ran(&self, command: &str) -> usize {
        self.bed.world.log().iter().filter(|l| l.contains(command)).count()
    }
}

/// Waits until the system has ended the process at the other end. What it said before comes back.
async fn gone(mut s: TcpStream) -> Vec<u8> {
    let mut said = Vec::new();
    let end = tokio::time::timeout(Duration::from_secs(20), async {
        let mut b = [0u8; 64];
        // Killed, its connection ends or breaks.
        while let Ok(n @ 1..) = s.read(&mut b).await {
            said.extend_from_slice(&b[..n]);
        }
    });
    end.await.expect("the worker's process is still there");
    said
}

fn short() -> Limits {
    Limits { max_duration_ms: 1500, ..Limits::default() }
}

/// However a run ends, its process ends too.
async fn no_worker_outlives_its_run() {
    assert_eq!(side("silent", short()).await.all("return 1").await.status, Status::TimedOut);
    let r = side("lingers", Limits::default()).await.all("return 1").await;
    assert_eq!((r.status, r.result), (Status::Completed, Some(json!("done"))));

    let s = side("silent", Limits::default()).await;
    let (id, there) = s.start("return 1").await;
    s.bed.engine.cancel(&id).unwrap();
    assert_eq!(s.end(&id).await.status, Status::Cancelled);
    gone(there).await;

    let s = side("silent", Limits::default()).await;
    let (id, there) = s.start("return 1").await;
    let t = Instant::now();
    s.bed.engine.shutdown(Duration::from_secs(10)).await;
    assert!(t.elapsed() < Duration::from_secs(9), "{:?}", t.elapsed());
    assert_eq!(s.bed.engine.get(&id).unwrap().status, Status::Cancelled);
    gone(there).await;
}

/// What isn't a message of ours ends the run and the worker, and how a run ended isn't the worker's to say.
async fn nonsense_ends_the_run() {
    let all = [
        "nonsense",
        "unknown",
        "unknown request",
        "endless",
        "deep",
        "cut short",
        "cancelled by itself",
        "too late by itself",
    ];
    for how in all {
        let r = side(how, Limits::default()).await.all("return 1").await;
        assert_eq!((r.status, code(&r)), (Status::Failed, "internal"), "{how}");
    }
}

/// An id is for one call, also after that call was answered or given up.
async fn an_id_is_used_once() {
    for how in ["open id twice", "old id again", "dropped id again"] {
        let s = side(how, Limits::default()).await;
        let r = s.all(COMMANDS).await;
        assert_eq!((r.status, code(&r)), (Status::Failed, "internal"), "{how}");
        assert_eq!(s.ran("again"), 0, "{how}");
    }
}

/// The worker gets what the script was granted, not what it asks for.
async fn asking_directly_gives_nothing_more() {
    let s = side("out of bounds", Limits::default()).await;
    let r = s.all(CONNECT).await;
    let (d, i) = ("permission.denied", "invalid_argument");
    assert_eq!(r.result, Some(json!([d, d, d, i, d, d, d, d, d, d, d, d, i, d, d])), "{:?}", r.error);
    assert_eq!(s.bed.world.log(), ["connect web01", "close web01"]);
}

async fn nothing_begins_after_the_stop() {
    let s = side("after stop", Limits::default()).await;
    let (id, there) = s.start(COMMANDS).await;
    let b = &s.bed;
    while b.world.log().is_empty() {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    b.engine.cancel(&id).unwrap();
    assert_eq!(s.end(&id).await.status, Status::Cancelled);
    assert_eq!(gone(there).await, b".", "it did ask");
    assert_eq!(s.ran("late"), 0);
}

/// Limits that the VM counts are counted again here.
async fn limits_hold_without_the_vm() {
    let r = side("many calls", Limits { max_calls: 20, ..Limits::default() }).await.all("return 1").await;
    assert_eq!(code(&r), "limit.calls");
    let s = side("much output", Limits { max_output_bytes: 10_000, ..Limits::default() }).await;
    let r = s.all("return 1").await;
    assert_eq!(code(&r), "limit.output");
    assert!(s.bed.output(&r.id).len() <= 10);
}

/// What waits to be done takes memory here. Past a limit the worker isn't listened to until some of it is done.
async fn what_waits_is_bounded() {
    let s = side("much at once", Limits { max_concurrency: 1, ..Limits::default() }).await;
    let (id, mut there) = s.start(COMMANDS).await;
    // It says when each has gone out. Counted while nothing gets done: after the stop the rest is only thrown away.
    let mut sent = 0;
    while let Ok(Ok(_)) = tokio::time::timeout(Duration::from_secs(5), there.read_u8()).await {
        sent += 1;
    }
    assert!((2..=9).contains(&sent), "{sent} messages of 15 MiB were taken in");
    s.bed.engine.cancel(&id).unwrap();
    assert_eq!(s.end(&id).await.status, Status::Cancelled);
    gone(there).await;
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if let [_, role, how, port] = args.as_slice()
        && role == "worker"
    {
        worker(how, port);
    }
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    // As the usual test programs do: only the tests whose name holds one of the words given.
    let wanted: Vec<&String> = args.iter().skip(1).filter(|a| !a.starts_with('-')).collect();
    macro_rules! tests {
        ($($name:ident),+ $(,)?) => {$(
            if wanted.is_empty() || wanted.iter().any(|w| stringify!($name).contains(w.as_str())) {
                rt.block_on($name());
                println!("test {} ... ok", stringify!($name));
            }
        )+};
    }
    tests!(
        no_worker_outlives_its_run,
        nonsense_ends_the_run,
        an_id_is_used_once,
        asking_directly_gives_nothing_more,
        nothing_begins_after_the_stop,
        limits_hold_without_the_vm,
        what_waits_is_bounded,
    );
}
