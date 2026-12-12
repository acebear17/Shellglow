// SPDX-License-Identifier: GPL-3.0-only
//! Scripts over the real app: core's own sign-in, host keys, vault and SFTP, against an SSH server started here.
// A failure here is a failed test.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;
use common::{Bed, Folder, Options as BedOptions, code, on, text};
use serde_json::json;
use shellglow_core::access::SystemClock;
use shellglow_core::engine::{Core, Parts};
use shellglow_core::live::State;
use shellglow_core::model::{Host, Options};
use shellglow_core::secret::Secret;
use shellglow_core::secrets::{MemoryKeychain, NoRunner, VaultPlace};
use shellglow_core::servers::{
    self, ServerConfig, ServerGuard, ServerHandle, ServerKind, Shell, ShellIo, ShellRequest,
};
use shellglow_core::session::{Answer, Question, net::Tcp};
use shellglow_core::store::Store;
use shellglow_script::execution::*;
use shellglow_script::permissions::Decision;
use shellglow_script::providers::core::CoreProviders;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};

const PASSWORD: &str = "correct horse";

/// Answers the commands these tests send, and echoes in a terminal.
struct Scripted;

impl Shell for Scripted {
    fn open(&self, request: ShellRequest) -> shellglow_core::Result<ShellIo> {
        let (input, mut typed) = mpsc::channel::<Vec<u8>>(16);
        let (printed, output) = mpsc::channel(16);
        let (done, exit) = oneshot::channel();
        tokio::spawn(async move {
            let mut status = 0;
            match request.command.as_deref() {
                Some("cat /proc/uptime") => drop(printed.send(b"93784.11 180000.00\n".to_vec()).await),
                Some("hang") => tokio::time::sleep(Duration::from_secs(60)).await,
                // Until whoever asked is gone.
                Some("stay") => while typed.recv().await.is_some() {},
                Some(_) => status = 127,
                None => {
                    while let Some(data) = typed.recv().await {
                        if printed.send(data).await.is_err() {
                            break;
                        }
                    }
                }
            }
            drop(printed);
            let _ = done.send(status);
        });
        Ok(ShellIo { input, output, resize: Box::new(|_, _| {}), exit, keep: Box::new(()) })
    }
}

struct App {
    core: Arc<Core>,
    bed: Bed,
    host: String,
    _server: ServerHandle,
    files: Folder,
}

async fn app() -> App {
    let files = Folder::new();
    std::fs::create_dir_all(files.path("srv")).unwrap();
    std::fs::write(files.path("srv/hello.txt"), "hello there").unwrap();
    let mut cfg = ServerConfig::new(ServerKind::Ssh, files.path("srv"));
    cfg.user = Some("ana".into());
    cfg.password = Some(Secret::new(PASSWORD));
    cfg.read_only = false;
    cfg.shell = Some(Arc::new(Scripted));
    let server = servers::start(cfg, ServerGuard::loopback_only()).await.unwrap();
    let core = Core::new(Parts {
        store: Store::memory().unwrap(),
        policy: Default::default(),
        keychain: Arc::new(MemoryKeychain::new()),
        vault: VaultPlace::pretend(files.path("vault")),
        runner: Arc::new(NoRunner),
        dialer: Arc::new(Tcp::default()),
        clock: Arc::new(SystemClock::new()),
        profile: files.path("profile"),
        claims: None,
        tell: Arc::new(|_| {}),
        runtime: tokio::runtime::Handle::current(),
        web: None,
        passbolt: None,
        keepassxc: None,
        knock: None,
    })
    .unwrap();
    core.create_vault(&Secret::new("correct horse battery")).unwrap();
    let password = core.keep_secret("ana", Secret::new(PASSWORD)).await.unwrap();
    let options = Options {
        port: Some(server.addr().port()),
        username: Some("ana".into()),
        password: Some(password),
        agent_auth: Some(false),
        ..Options::default()
    };
    let host = core
        .save_host(Host { label: "test".into(), address: "127.0.0.1".into(), options, ..Host::default() })
        .unwrap();
    let world = shellglow_script::providers::mock::MockWorld::new();
    let providers = CoreProviders::new(core.clone()).providers(Arc::new(world), None);
    let bed = common::over(BedOptions::default(), providers);
    App { core, bed, host, _server: server, files }
}

/// Trusts the server's key when asked, as a person would the first time.
fn trusting(core: &Arc<Core>) {
    let c = core.clone();
    tokio::spawn(async move {
        loop {
            for q in c.questions().into_iter().filter(|q| matches!(q.question, Question::HostKey { .. })) {
                c.answer(q.id, Answer::Trust);
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    });
}

const CONNECT: &str = "-- @permission sessions.connect, sessions.execute, files.remote.read, files.remote.write\n\
    local s, err = shellglow.sessions.connect(shellglow.hosts.selected()[1], { timeout = 5 })\n\
    if not s then shellglow.error(err.code, err.message) end\n";

#[tokio::test(flavor = "multi_thread")]
async fn a_script_runs_commands_and_moves_files_with_the_saved_login() {
    let a = app().await;
    trusting(&a.core);
    let body = r#"
        local out = s:execute("cat /proc/uptime", { timeout = 5 })
        local bad = s:execute("nothing", { timeout = 5 })
        local _, slow = s:execute("hang", { timeout = 0.5 })
        local f = s:files()
        f:write_text("/new.txt", "written")
        f:write_text("/new.txt", "again", { overwrite = true })
        local _, there = f:write_text("/hello.txt", "x")
        f:mkdir("/dir"); f:rename("/new.txt", "/dir/new.txt")
        return { out.stdout, out.exit_code, bad.exit_code, slow.code, f:read_text("/hello.txt"), there.code,
            f:stat("/hello.txt").size, f:checksum("/hello.txt") == shellglow.hash.sha256("hello there"),
            f:read_text("/dir/new.txt"), s.host.name }"#;
    let r = a.bed.ok(on(text(&format!("{CONNECT}{body}")), &[a.host.as_str()])).await;
    assert_eq!(
        r,
        json!([
            "93784.11 180000.00\n",
            0,
            127,
            "timeout",
            "hello there",
            "file.exists",
            11,
            true,
            "again",
            "test"
        ])
    );
    assert_eq!(std::fs::read_to_string(a.files.path("srv/dir/new.txt")).unwrap(), "again");

    let r = ExecutionRequest::new(ScriptSource::Library("builtin:uptime".into()));
    let r = a.bed.ok(on(r, &[a.host.as_str()])).await;
    assert_eq!((&r["rows"][0]["uptime"], &r["failed"]), (&json!("1 days 02:03"), &json!(0)));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_script_cannot_trust_a_server_for_the_person() {
    let a = app().await;
    let script = CONNECT.replace("timeout = 5", "timeout = 1");
    let r = a.bed.run(on(text(&script), &[a.host.as_str()])).await;
    assert_eq!(code(&r), "timeout", "{:?}", r.error);
    assert!(a.core.store.all::<shellglow_core::model::KnownHost>().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_locked_vault_keeps_scripts_out() {
    let a = app().await;
    trusting(&a.core);
    a.core.secrets.lock();
    let (id, _) = a.bed.engine.launch(on(text(CONNECT), &[a.host.as_str()])).unwrap();
    let refused = a
        .bed
        .engine
        .decide(&id, Decision::AllowExecution, &[])
        .and_then(|_| a.bed.engine.start(&id))
        .unwrap_err();
    assert!(refused.to_string().starts_with("vault.locked"), "{refused}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_chosen_terminal_can_be_driven_and_stays_open() {
    let a = app().await;
    trusting(&a.core);
    let live = a.core.open_host(&a.host, (80, 24)).unwrap();
    let other = a.core.open_host(&a.host, (80, 24)).unwrap();
    for _ in 0..400 {
        if live.state() == State::Ready && other.state() == State::Ready {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let script = r#"-- @permission sessions.interactive, sessions.output
        local list = shellglow.terminal.list()
        local t = shellglow.terminal.attach(list[1].id)
        t:send("ping pong")
        local hit = t:wait_for("ping pong", { timeout = 5 })
        return { #list, list[1].id, hit.text, t:read():find("ping pong", 1, true) ~= nil }"#;
    let mut r = text(script);
    r.terminals = vec![live.id.clone()];
    assert_eq!(a.bed.ok(r).await, json!([1, live.id, "ping pong", true]));
    assert_eq!((live.state(), other.state()), (State::Ready, State::Ready));
    assert!(!other.with(|t| t.all_text()).contains("ping"));
}

/// What the server shows is all there is to go by, through the real terminal.
#[tokio::test(flavor = "multi_thread")]
async fn a_terminal_that_asks_for_a_password_is_left_alone() {
    let a = app().await;
    trusting(&a.core);
    let live = a.core.open_host(&a.host, (20, 10)).unwrap();
    for _ in 0..400 {
        if live.state() == State::Ready {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    // The server here prints what is typed, so typing a question makes it ask that.
    let script = r#"-- @permission sessions.interactive, sessions.output
        local t = shellglow.terminal.attach(shellglow.terminal.list()[1].id)
        t:send("Password for ana@EXAMPLE.ORG: ")
        local _, waited
        for _ = 1, 100 do
            _, waited = t:wait_for("never", { timeout = 0.1 })
            if waited.code ~= "timeout" then break end
        end
        local _, read = t:read()
        local _, sent = t:send("guess")
        return { waited.code, read and read.code, sent and sent.code }"#;
    let mut r = text(script);
    r.terminals = vec![live.id.clone()];
    let s = "terminal.secret_input";
    assert_eq!(a.bed.ok(r).await, json!([s, s, s]));
    assert!(!live.with(|t| t.all_text()).contains("guess"));
}

/// A run that is cancelled lets go of its own connection at once, and of no other.
#[tokio::test(flavor = "multi_thread")]
async fn cancelling_closes_only_the_scripts_own_connection() {
    let a = app().await;
    trusting(&a.core);
    let live = a.core.open_host(&a.host, (80, 24)).unwrap();
    for _ in 0..400 {
        if live.state() == State::Ready {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    for reuse in [false, true] {
        let script = CONNECT.replace("timeout = 5", &format!("timeout = 5, reuse = {reuse}"));
        let script = format!("{script}print('in') s:execute('hang', {{ timeout = 60 }}) print('after')");
        let (id, _) = a.bed.engine.launch(on(text(&script), &[a.host.as_str()])).unwrap();
        a.bed.engine.decide(&id, Decision::AllowExecution, &[]).unwrap();
        a.bed.engine.start(&id).unwrap();
        let begun = tokio::time::timeout(Duration::from_secs(20), async {
            while a.bed.output(&id).is_empty() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        });
        begun.await.expect("it connects");
        a.bed.engine.cancel(&id).unwrap();
        let end = tokio::time::timeout(Duration::from_secs(10), a.bed.engine.wait(&id)).await;
        assert_eq!(end.expect("it ends").unwrap().status, Status::Cancelled);
        assert_eq!(a.bed.output(&id), ["in"]);
        assert_eq!(live.state(), State::Ready, "reuse = {reuse}");
        assert!(live.send(b"still here".to_vec()));
    }
}

/// Stopped in the middle of sending a file, a script leaves nothing of it on the server.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_a_script_was_still_sending_is_cleaned_up() {
    let a = app().await;
    trusting(&a.core);
    let body = "local f, big = s:files(), string.rep('x', 8 * 1024 * 1024)\n\
        while true do f:write_text('/big.bin', big, { overwrite = true }) end";
    let others = || {
        let all = std::fs::read_dir(a.files.path("srv")).unwrap().map(|e| e.unwrap().file_name());
        all.filter(|n| n != "hello.txt" && n != "big.bin").count()
    };
    let (id, _) = a.bed.engine.launch(on(text(&format!("{CONNECT}{body}")), &[a.host.as_str()])).unwrap();
    a.bed.engine.decide(&id, Decision::AllowExecution, &[]).unwrap();
    a.bed.engine.start(&id).unwrap();
    let begun = tokio::time::timeout(Duration::from_secs(20), async {
        while others() == 0 {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    });
    begun.await.expect("it sends");
    a.bed.engine.cancel(&id).unwrap();
    let end = tokio::time::timeout(Duration::from_secs(10), a.bed.engine.wait(&id)).await;
    assert_eq!(end.expect("it ends").unwrap().status, Status::Cancelled);
    for _ in 0..200 {
        if others() == 0 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("what was sent stays on the server");
}
