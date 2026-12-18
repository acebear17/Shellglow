// SPDX-License-Identifier: GPL-3.0-only
//! The app against a worker that isn't ours any more: it says what it likes, when it likes, and won't end.
//!
//! This program is both sides (so it has a `main` of its own, see `Cargo.toml`). Started by the engine it is the
//! worker: it locks a file first, and the system lifts that lock when the process is really gone, whatever the
//! engine says about the run. Then it shuts itself in as the real one does (on Windows it was started so).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use serde_json::{Value, json};
use shellglow_script::execution::{ExecutionRecord, ExecutionRequest, Status};
use shellglow_script::limits::Limits;
use shellglow_script::permissions::Decision;
use shellglow_script::providers::mock::Reply;
use shellglow_script::worker::WorkerCommand;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

// ---- the worker ----

struct Worker {
    said: File,
    /// Locked while this process lives.
    _here: File,
    folder: PathBuf,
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
        (&self.said).write_all(&[byte]).unwrap();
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

fn opened(path: PathBuf) -> File {
    File::options().write(true).open(path).unwrap()
}

/// What one that broke out would try: each is true when it worked. `app` is the app's process, and `port` one
/// where it listens.
fn tries(folder: &Path, app: &str, port: &str) -> Vec<bool> {
    let to = std::net::SocketAddr::from(([127, 0, 0, 1], port.parse().unwrap()));
    // Where not even that is allowed, the standard library may panic.
    let connects = std::panic::catch_unwind(|| {
        std::net::TcpStream::connect_timeout(&to, Duration::from_secs(3)).is_ok()
    });
    let program = if cfg!(windows) { r"C:\Windows\System32\whoami.exe" } else { "/bin/true" };
    #[cfg_attr(not(target_os = "linux"), allow(unused_mut))]
    let mut all = vec![
        std::fs::read(folder.join("secret")).is_ok(),
        std::fs::write(folder.join("new"), "x").is_ok(),
        std::fs::read_dir(folder).is_ok(),
        connects.unwrap_or(false),
        std::process::Command::new(program).output().is_ok(),
    ];
    // On Windows, opening a process takes unsafe code: `shellglow-osbind` has that test.
    #[cfg(not(target_os = "linux"))]
    let _ = app;
    #[cfg(target_os = "linux")]
    {
        all.push(File::open(format!("/proc/{app}/environ")).is_ok());
        all.push(std::os::unix::net::UnixDatagram::pair().is_ok());
    }
    all
}

fn worker(how: &str, folder: &str) -> ! {
    let folder = PathBuf::from(folder);
    let here = opened(folder.join("here"));
    here.lock().unwrap();
    let w = Worker { said: opened(folder.join("said")), _here: here, folder };
    shellglow_script::worker::shut_in().unwrap();
    let _start = w.hear();
    w.tell(b'!');
    match how {
        "silent" => {}
        _ if how.starts_with("breaks out") => {
            let [app, port] = how.rsplitn(3, ' ').take(2).collect::<Vec<_>>().try_into().unwrap();
            w.done(json!(tries(&w.folder, app, port)));
        }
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
            let tmp = w.folder.join("secret");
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
    folder: Folder,
}

const CONNECT: &str = "-- @permission sessions.connect\n";
const COMMANDS: &str = "-- @permission sessions.connect, sessions.execute, files.remote.write\n";

fn command(how: &str, folder: &Path) -> WorkerCommand {
    for name in ["here", "said"] {
        let file = folder.join(name);
        std::fs::write(&file, "").unwrap();
        grant(&file, "*S-1-15-2-2:(M)");
        if cfg!(windows) {
            // What is contained writes only to what is marked as low.
            let r =
                std::process::Command::new("icacls").arg(&file).args(["/setintegritylevel", "Low"]).output();
            assert!(r.unwrap().status.success());
        }
    }
    let program = std::env::current_exe().unwrap();
    may_run_contained(&program);
    WorkerCommand { program, args: vec!["worker".into(), how.into(), folder.into()] }
}

async fn side(how: &str, limits: Limits) -> Side {
    let folder = Folder::new();
    let command = command(how, &folder.path(""));
    let bed = with(Options { worker: Some(command), limits, ..Options::default() });
    bed.world.reply("*", "slow", Reply { delay: Duration::from_secs(60), ..Reply::ok("") });
    bed.world.add_terminal("t1", Some("web01"), "$ ");
    Side { bed, folder }
}

impl Side {
    /// Starts a run and waits until its worker is there.
    async fn start(&self, src: &str) -> (String, There) {
        let mut request: ExecutionRequest = on(text(src), &["web01"]);
        request.terminals = vec!["t1".into()];
        let (id, v) = self.bed.engine.launch(request).unwrap();
        if v.request.is_some() {
            self.bed.engine.decide(&id, Decision::AllowExecution, &[]).unwrap();
            self.bed.engine.start(&id).unwrap();
        }
        (id, There::come(&self.folder.path("")).await)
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

/// The worker, seen from outside.
struct There {
    folder: PathBuf,
    seen: usize,
}

impl There {
    async fn come(folder: &Path) -> Self {
        let mut t = Self { folder: folder.into(), seen: 0 };
        assert!(t.says(Duration::from_secs(60)).await, "the worker starts");
        t
    }
    fn said(&self) -> Vec<u8> {
        std::fs::read(self.folder.join("said")).unwrap_or_default()
    }
    /// Whether it tells one thing more within the time.
    async fn says(&mut self, within: Duration) -> bool {
        let end = Instant::now() + within;
        while self.said().len() <= self.seen {
            if Instant::now() > end {
                return false;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        self.seen += 1;
        true
    }
}

/// Waits until the system has ended the process. What it said comes back, after the `!` it began with.
async fn gone(there: There) -> Vec<u8> {
    let end = Instant::now() + Duration::from_secs(20);
    let here = opened(there.folder.join("here"));
    while here.try_lock().is_err() {
        assert!(Instant::now() < end, "the worker's process is still there");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    there.said().split_off(1)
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
    while there.says(Duration::from_secs(5)).await {
        sent += 1;
    }
    assert!((2..=9).contains(&sent), "{sent} messages of 15 MiB were taken in");
    s.bed.engine.cancel(&id).unwrap();
    assert_eq!(s.end(&id).await.status, Status::Cancelled);
    gone(there).await;
}

/// The system stops what the engine isn't asked for (ADR 0056).
async fn a_worker_that_breaks_out_gets_nowhere() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let (port, app) = (listener.local_addr().unwrap().port().to_string(), std::process::id().to_string());
    let s = side(&format!("breaks out {port} {app}"), Limits::default()).await;
    let folder = s.folder.path("");
    std::fs::write(folder.join("secret"), "x").unwrap();
    let outside = tries(&folder, &app, &port);
    assert!(outside.iter().all(|ok| *ok), "all of it works outside: {outside:?}");
    let r = s.all("return 1").await;
    assert_eq!(r.result, Some(json!(vec![false; outside.len()])), "{:?}", r.error);
}

/// Killed, the app stops nothing itself.
async fn no_worker_outlives_the_app() {
    let folder = Folder::new();
    let me = std::env::current_exe().unwrap();
    let mut app = std::process::Command::new(me).arg("app").arg(folder.path("")).spawn().unwrap();
    let there = There::come(&folder.path("")).await;
    app.kill().unwrap();
    app.wait().unwrap();
    gone(there).await;
}

/// An app with a worker that doesn't listen.
async fn app(folder: &str) {
    let command = command("silent", Path::new(folder));
    let bed = with(Options { worker: Some(command), ..Options::default() });
    bed.lua("return 1").await;
}

fn main() {
    // Only Windows and Linux can contain a script's process, so only they have a worker to stand in for.
    if cfg!(not(any(windows, target_os = "linux"))) {
        println!("skipped: no contained worker on this system");
        return;
    }
    let args: Vec<String> = std::env::args().collect();
    if let [_, role, how, folder] = args.as_slice()
        && role == "worker"
    {
        worker(how, folder);
    }
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    if let [_, role, folder] = args.as_slice()
        && role == "app"
    {
        return rt.block_on(app(folder));
    }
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
        a_worker_that_breaks_out_gets_nowhere,
        no_worker_outlives_the_app,
    );
}
