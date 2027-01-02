// SPDX-License-Identifier: GPL-3.0-only
//! Transfers through the whole app, with a real SFTP server on this computer: policy, and going on after the app
//! ended in the middle.
// Test helpers may panic: a failure here is a failed test.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use shellglow_core::Error;
use shellglow_core::access::SystemClock;
use shellglow_core::engine::{Core, Event, Parts, Toast};
use shellglow_core::fs::join;
use shellglow_core::model::{Host, Options, Protocol};
use shellglow_core::secret::Secret;
use shellglow_core::secrets::MemoryKeychain;
use shellglow_core::servers::{self, ServerConfig, ServerGuard, ServerHandle, ServerKind};
use shellglow_core::session::{Answer, Question, net::Tcp};
use shellglow_core::store::Store;
use shellglow_core::transfer::queue::{
    Bandwidth, ConflictPolicy, JobId, JobOptions, JobState, JobStatus, TransferRequest,
};
use shellglow_core::transfer::verify::VerifyPolicy;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tokio::runtime::{Builder, Runtime};

const PASSWORD: &str = "correct horse";

fn runtime() -> Runtime {
    Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap()
}

/// The app on this profile, as it starts each time. A person answers what it asks.
fn app(root: &Path, rt: &Runtime) -> Arc<Core> {
    app_telling(root, rt, Arc::new(|_| {}))
}

fn app_telling(root: &Path, rt: &Runtime, tell: Arc<dyn Fn(Event) + Send + Sync>) -> Arc<Core> {
    let core = app_not_keeping(root, rt, tell);
    core.keep_transfers();
    core
}

/// The app before it has opened the queue's file.
fn app_not_keeping(root: &Path, rt: &Runtime, tell: Arc<dyn Fn(Event) + Send + Sync>) -> Arc<Core> {
    std::fs::create_dir_all(root.join("profile")).unwrap();
    let _in = rt.enter();
    let core = Core::new(Parts {
        store: Store::open(&root.join("profile/shellglow.db")).unwrap(),
        policy: Default::default(),
        keychain: Arc::new(MemoryKeychain::new()),
        vault: shellglow_core::secrets::VaultPlace::pretend(root.join("vault")),
        runner: Arc::new(shellglow_core::secrets::NoRunner),
        dialer: Arc::new(Tcp::default()),
        clock: Arc::new(SystemClock::new()),
        profile: root.join("profile"),
        claims: None,
        tell,
        runtime: rt.handle().clone(),
        web: None,
        passbolt: None,
        keepassxc: None,
        knock: None,
    })
    .unwrap();
    let c = Arc::downgrade(&core);
    rt.spawn(async move {
        while let Some(core) = c.upgrade() {
            for q in core.questions() {
                let text = |v: &str| Secret::new(v);
                match q.question {
                    Question::HostKey { .. } => core.answer(q.id, Answer::Trust),
                    Question::SignIn { .. } => {
                        core.answer(q.id, Answer::Text(vec![text("ana"), text(PASSWORD)]));
                    }
                    Question::Password { .. } => core.answer(q.id, Answer::Text(vec![text(PASSWORD)])),
                    _ => {}
                }
            }
            drop(core);
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    });
    core
}

fn server(root: &Path, rt: &Runtime) -> ServerHandle {
    std::fs::create_dir_all(root.join("srv")).unwrap();
    let mut cfg = ServerConfig::new(ServerKind::Ssh, root.join("srv"));
    cfg.user = Some("ana".into());
    cfg.password = Some(Secret::new(PASSWORD));
    cfg.read_only = false;
    rt.block_on(servers::start(cfg, ServerGuard::loopback_only())).unwrap()
}

fn root() -> PathBuf {
    std::env::temp_dir().join(format!("sy-transfers-{}", shellglow_core::model::new_id()))
}

fn host(core: &Core, server: &ServerHandle) -> String {
    host_at(core, server.addr().port())
}

fn host_at(core: &Core, port: u16) -> String {
    core.save_host(Host {
        label: "test".into(),
        address: "127.0.0.1".into(),
        protocol: Protocol::Sftp,
        options: Options {
            port: Some(port),
            username: Some("ana".into()),
            agent_auth: Some(false),
            ..Options::default()
        },
        ..Host::default()
    })
    .unwrap()
}

fn until(core: &Core, id: JobId, done: impl Fn(&JobStatus) -> bool) -> JobStatus {
    for _ in 0..3_000 {
        let s = core.transfers.status(id).unwrap();
        if done(&s) {
            return s;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("never came about: {:?}", core.transfers.status(id));
}

async fn upload(core: &Core, host: &str, local: &Path) -> TransferRequest {
    let to = core.files(host).await.unwrap();
    TransferRequest {
        from: core.local_files(),
        from_path: local.to_string_lossy().replace('\\', "/"),
        to_path: join(&to.home().await.unwrap(), "big.bin"),
        to,
        policy: ConflictPolicy::Ask,
        preserve_dates: true,
    }
}

/// Snapshot of `profile/transfers/` and its `queue.db` / `queue.lock` state for failure diagnostics.
fn describe_transfers_dir(dir: &Path) -> String {
    let entries = match std::fs::read_dir(dir) {
        Ok(rd) => {
            let mut list: Vec<String> = rd
                .map(|entry| match entry {
                    Ok(e) => {
                        let name = e.file_name().to_string_lossy().into_owned();
                        match e.metadata() {
                            Ok(m) if m.is_file() => format!("{name} ({} bytes)", m.len()),
                            Ok(m) if m.is_dir() => format!("{name}/"),
                            Ok(_) => format!("{name} (other)"),
                            Err(err) => format!("{name} (meta err: {err})"),
                        }
                    }
                    Err(err) => format!("<entry err: {err}>"),
                })
                .collect();
            list.sort();
            format!("{list:?}")
        }
        Err(err) => format!("<read_dir err: {err}>"),
    };
    let db_path = dir.join("queue.db");
    let db_state = match std::fs::metadata(&db_path) {
        Ok(m) => format!("present ({} bytes)", m.len()),
        Err(err) => format!("unavailable ({err})"),
    };
    let lock_path = dir.join("queue.lock");
    let lock_state = match std::fs::OpenOptions::new().write(true).open(&lock_path) {
        Ok(file) => match file.try_lock() {
            Ok(()) => "present, unlocked".to_string(),
            Err(std::fs::TryLockError::WouldBlock) => "present, locked (WouldBlock)".to_string(),
            Err(std::fs::TryLockError::Error(err)) => format!("present, try_lock err ({err})"),
        },
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => "absent".to_string(),
        Err(err) => format!("open err ({err})"),
    };
    format!("entries={entries}, queue.db={db_state}, queue.lock={lock_state}")
}

#[test]
fn an_upload_goes_on_after_the_app_ended_in_the_middle() {
    let root = root();
    let servers = runtime();
    let server = server(&root, &servers);
    let data: Vec<u8> = (0..12_000_000u32).map(|i| (i % 253) as u8).collect();
    std::fs::write(root.join("big.bin"), &data).unwrap();

    let first = runtime();
    let core = app(&root, &first);
    let host = host(&core, &server);
    core.transfers.set_bandwidth(Bandwidth { total: 4_000_000, ..Bandwidth::default() });
    let request = first.block_on(upload(&core, &host, &root.join("big.bin")));
    let options = JobOptions { verify: VerifyPolicy::Always, ..JobOptions::default() };
    let id = core.transfers.add_with(request, options);
    let before = until(&core, id, |s| s.bytes > 3_000_000);
    assert_eq!(before.state, JobState::Running);
    // Everything the app was doing stops where it is.
    drop(core);
    first.shutdown_timeout(Duration::from_secs(5));
    assert!(!root.join("srv/big.bin").exists());

    let second = runtime();
    let events = Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = events.clone();
    let core = app_telling(&root, &second, Arc::new(move |e| seen.lock().unwrap().push(e)));
    let s = match core.transfers.status(id) {
        Ok(s) => s,
        Err(e) => {
            let captured = events.lock().unwrap().clone();
            let dir = describe_transfers_dir(&root.join("profile/transfers"));
            panic!(
                "transfer {id} missing after restart: {e:?}; \
                 has_store={}; captured_events={captured:?}; profile/transfers: {dir}",
                core.transfers.has_store(),
            );
        }
    };
    assert_eq!((s.state, s.total_bytes), (JobState::Interrupted, 12_000_000));
    core.transfers.resume(id).unwrap();
    let going = until(&core, id, |s| s.state.is_over() || s.bytes > 0);
    assert!(going.bytes > 2_000_000, "from where it was: {going:?}");
    let s = until(&core, id, |s| s.state.is_over());
    assert_eq!((s.state, s.verification.verified), (JobState::Completed, 1), "{:?}", s.error);
    assert_eq!(std::fs::read(root.join("srv/big.bin")).unwrap(), data);
    let left: Vec<_> =
        std::fs::read_dir(root.join("srv")).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(left, ["big.bin"]);
    assert_eq!(core.transfers.history("big", 5).unwrap().len(), 1);
    // Nothing secret went into the queue's file.
    let kept = std::fs::read(root.join("profile/transfers/queue.db")).unwrap();
    assert!(!kept.windows(PASSWORD.len()).any(|w| w == PASSWORD.as_bytes()));
    drop(core);
    second.shutdown_timeout(Duration::from_secs(5));
    let _ = std::fs::remove_dir_all(&root);
}

/// A way to the server that can be cut: its port, what cuts every connection there is, and how many were made.
fn cuttable(port: u16, rt: &Runtime) -> (u16, Arc<tokio::sync::Notify>, Arc<AtomicUsize>) {
    let made = Arc::new(AtomicUsize::new(0));
    let count = made.clone();
    let cut = Arc::new(tokio::sync::Notify::new());
    let listener = rt.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
    let (at, cut2) = (listener.local_addr().unwrap().port(), cut.clone());
    rt.spawn(async move {
        while let Ok((mut near, _)) = listener.accept().await {
            count.fetch_add(1, Ordering::SeqCst);
            let cut = cut2.clone();
            tokio::spawn(async move {
                let mut far = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
                tokio::select! {
                    _ = tokio::io::copy_bidirectional(&mut near, &mut far) => {}
                    () = cut.notified() => {}
                }
            });
        }
    });
    (at, cut, made)
}

#[test]
fn a_connection_lost_in_the_middle_is_made_again_and_the_file_goes_on() {
    let root = root();
    let servers = runtime();
    let server = server(&root, &servers);
    let data: Vec<u8> = (0..12_000_000u32).map(|i| (i % 253) as u8).collect();
    std::fs::write(root.join("big.bin"), &data).unwrap();
    let (port, cut, made) = cuttable(server.addr().port(), &servers);
    let rt = runtime();
    let core = app(&root, &rt);
    let host = host_at(&core, port);
    let down = |core: &Arc<Core>| {
        rt.block_on(async {
            let from = core.files(&host).await.unwrap();
            TransferRequest {
                from_path: join(&from.home().await.unwrap(), "big.bin"),
                from,
                to: core.local_files(),
                to_path: root.join("back.bin").to_string_lossy().replace('\\', "/"),
                policy: ConflictPolicy::Ask,
                preserve_dates: true,
            }
        })
    };
    for up in [true, false] {
        let request = if up { rt.block_on(upload(&core, &host, &root.join("big.bin"))) } else { down(&core) };
        core.transfers.set_bandwidth(Bandwidth { total: 4_000_000, ..Bandwidth::default() });
        let options = JobOptions { verify: VerifyPolicy::Always, ..JobOptions::default() };
        let id = core.transfers.add_with(request, options);
        until(&core, id, |s| s.bytes > 3_000_000);
        let before = made.load(Ordering::SeqCst);
        cut.notify_waiters();
        until(&core, id, |s| s.next_try.is_some() || s.state.is_over());
        core.transfers.set_bandwidth(Bandwidth::default());
        let s = until(&core, id, |s| s.state.is_over());
        assert_eq!((s.state, s.verification.verified), (JobState::Completed, 1), "{up}: {:?}", s.error);
        assert_eq!(s.bytes, 12_000_000);
        // By another try, or by the next piece: either way over a connection made after the cut.
        assert!(made.load(Ordering::SeqCst) > before, "{up}: it was cut off and connected again");
    }
    assert!(std::fs::read(root.join("srv/big.bin")).unwrap() == data);
    assert!(std::fs::read(root.join("back.bin")).unwrap() == data);
    drop(core);
    rt.shutdown_timeout(Duration::from_secs(5));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn policy_reaches_a_server_s_files_however_they_are_opened() {
    use shellglow_policy::Value;
    let root = root();
    let servers = runtime();
    let server = server(&root, &servers);
    std::fs::write(root.join("srv/keep.txt"), "keep").unwrap();
    let rt = runtime();
    let core = app(&root, &rt);
    let host = host(&core, &server);
    core.settings.set("transfer.allow_remote_delete", Value::Bool(false)).unwrap();
    core.settings.set("transfer.allow_upload", Value::Bool(false)).unwrap();
    core.transfer_settings_changed();
    rt.block_on(async {
        let fs = core.files(&host).await.unwrap();
        let keep = join(&fs.home().await.unwrap(), "keep.txt");
        assert!(matches!(fs.remove(&keep, false).await, Err(Error::Denied(_))));
        std::fs::write(root.join("big.bin"), "x").unwrap();
        let id = core.transfers.add(upload(&core, &host, &root.join("big.bin")).await);
        for _ in 0..200 {
            if core.transfers.status(id).unwrap().state == JobState::AwaitingPolicyApproval {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(core.transfers.status(id).unwrap().state, JobState::AwaitingPolicyApproval);
        core.settings.set("transfer.allow_upload", Value::Bool(true)).unwrap();
        core.transfer_settings_changed();
        for _ in 0..500 {
            if core.transfers.status(id).unwrap().state.is_over() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(core.transfers.status(id).unwrap().state, JobState::Completed);
    });
    assert!(root.join("srv/keep.txt").exists() && root.join("srv/big.bin").exists());
    drop(core);
    rt.shutdown_timeout(Duration::from_secs(5));
    let _ = std::fs::remove_dir_all(&root);
}

/// What is in the folder besides `f.txt`: a copy that waits under a name of its own.
fn waiting_in(folder: &Path) -> Vec<PathBuf> {
    let all = std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().path());
    all.filter(|p| p.file_name().unwrap().to_string_lossy() != "f.txt").collect()
}

#[test]
fn a_copy_that_vanished_before_it_was_in_place_is_never_called_done() {
    let root = root();
    let servers = runtime();
    let server = server(&root, &servers);
    std::fs::write(root.join("srv/f.txt"), "old").unwrap();
    let rt = runtime();
    let core = app(&root, &rt);
    let host = host(&core, &server);
    rt.block_on(async {
        let fs = core.files(&host).await.unwrap();
        let path = join(&fs.home().await.unwrap(), "f.txt");
        fs.write(&path, 0, b"new").await.unwrap();
        // Asked for to check the copy, as a transfer does before it puts it in place.
        assert!(fs.staged(&path).await.unwrap().is_some());
        for p in waiting_in(&root.join("srv")) {
            std::fs::remove_file(p).unwrap();
        }
        assert!(fs.finish(&path).await.is_err(), "the old file is not the new one");
        assert_eq!(std::fs::read_to_string(root.join("srv/f.txt")).unwrap(), "old");
        // Sent again, it goes in place, and only once.
        fs.write(&path, 0, b"new").await.unwrap();
        assert!(fs.staged(&path).await.unwrap().is_some());
        fs.finish(&path).await.unwrap();
        assert_eq!(std::fs::read_to_string(root.join("srv/f.txt")).unwrap(), "new");
        assert!(waiting_in(&root.join("srv")).is_empty());
        fs.finish(&path).await.unwrap();
    });
    drop(core);
    rt.shutdown_timeout(Duration::from_secs(5));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn cancelling_between_two_servers_cleans_up_and_leaves_both_usable() {
    let (one, two) = (root(), root());
    let servers = runtime();
    let (from, to) = (server(&one, &servers), server(&two, &servers));
    let data = vec![7u8; 12_000_000];
    std::fs::write(one.join("srv/big.bin"), &data).unwrap();
    let rt = runtime();
    let core = app(&one, &rt);
    let (a, b) = (host(&core, &from), host(&core, &to));
    let request = || {
        rt.block_on(async {
            let (from, to) = (core.files(&a).await.unwrap(), core.files(&b).await.unwrap());
            TransferRequest {
                from_path: join(&from.home().await.unwrap(), "big.bin"),
                to_path: join(&to.home().await.unwrap(), "copy.bin"),
                from,
                to,
                policy: ConflictPolicy::Ask,
                preserve_dates: true,
            }
        })
    };
    core.transfers.set_bandwidth(Bandwidth { total: 4_000_000, ..Bandwidth::default() });
    let id = core.transfers.add(request());
    until(&core, id, |s| s.bytes > 1_000_000);
    core.transfers.cancel(id).unwrap();
    assert_eq!(until(&core, id, |s| s.state.is_over()).state, JobState::Cancelled);
    assert_eq!(std::fs::read_dir(two.join("srv")).unwrap().count(), 0, "nothing half-written is left");
    assert_eq!(std::fs::metadata(one.join("srv/big.bin")).unwrap().len(), 12_000_000);
    // The sessions are shared with the rest of the app: the next transfer uses the same ones.
    core.transfers.set_bandwidth(Bandwidth::default());
    let options = JobOptions { verify: VerifyPolicy::Always, ..JobOptions::default() };
    let id = core.transfers.add_with(request(), options);
    let s = until(&core, id, |s| s.state.is_over());
    assert_eq!((s.state, s.verification.verified), (JobState::Completed, 1), "{:?}", s.error);
    assert!(std::fs::read(two.join("srv/copy.bin")).unwrap() == data);
    drop(core);
    rt.shutdown_timeout(Duration::from_secs(5));
    for dir in [one, two] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn keeping_transfers_can_be_turned_on_later() {
    use shellglow_policy::Value;
    let root = root();
    let first = runtime();
    let core = app(&root, &first);
    core.settings.set("transfer.keep_queue", Value::Bool(false)).unwrap();
    core.transfers.close();
    drop(core);
    // What the app began at its start can have it, and so the open file, a little longer, and Windows deletes no
    // open file. This waits until all of that has ended.
    drop(first);
    let file = root.join("profile/transfers/queue.db");
    std::fs::remove_dir_all(root.join("profile/transfers")).unwrap();

    let rt = runtime();
    let core = app(&root, &rt);
    assert!(!file.exists(), "nothing is made while nothing may be kept");
    std::fs::write(root.join("a"), "a").unwrap();
    let local = |name: &str| root.join(name).to_string_lossy().replace('\\', "/");
    let copy = |to: &str| TransferRequest {
        from: core.local_files(),
        from_path: local("a"),
        to: core.local_files(),
        to_path: local(to),
        policy: ConflictPolicy::Ask,
        preserve_dates: true,
    };
    core.transfers.pause_all();
    // Added before there was a file to keep it in.
    let id = core.transfers.add(copy("b"));
    core.settings.set("transfer.keep_queue", Value::Bool(true)).unwrap();
    core.transfer_settings_changed();
    assert!(file.exists());
    core.transfers.close();
    drop(core);

    let core = app(&root, &rt);
    assert_eq!(core.transfers.status(id).unwrap().state, JobState::Paused);
    core.transfers.close();
    drop(core);
    rt.shutdown_timeout(Duration::from_secs(5));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_transfer_added_while_the_kept_ones_are_read_comes_after_them() {
    let root = root();
    let rt = runtime();
    let local = |name: &str| root.join(name).to_string_lossy().replace('\\', "/");
    let copy = |core: &Core, to: &str| TransferRequest {
        from: core.local_files(),
        from_path: local("a"),
        to: core.local_files(),
        to_path: local(to),
        policy: ConflictPolicy::Ask,
        preserve_dates: true,
    };
    let core = app(&root, &rt);
    std::fs::write(root.join("a"), "a").unwrap();
    core.transfers.pause_all();
    let old = core.transfers.add(copy(&core, "b"));
    core.transfers.close();
    drop(core);

    let core = app_not_keeping(&root, &rt, Arc::new(|_| {}));
    core.transfers.pause_all();
    let opening = core.transfers.opening();
    let adding = std::thread::spawn({
        let (queue, request) = (core.transfers.clone(), copy(&core, "c"));
        move || queue.add(request)
    });
    std::thread::sleep(Duration::from_millis(50));
    assert!(!adding.is_finished(), "it waits for the file");
    core.keep_transfers();
    drop(opening);
    let new = adding.join().unwrap();
    assert!(new > old, "{new} after {old}");
    assert!(core.transfers.status(old).is_ok() && core.transfers.status(new).is_ok());
    core.transfers.close();
    drop(core);

    // As the app itself starts.
    let core = app_not_keeping(&root, &rt, Arc::new(|_| {}));
    core.keep_transfers_soon();
    core.transfers.wait_opened();
    assert!(core.transfers.status(old).is_ok() && core.transfers.status(new).is_ok());
    core.transfers.close();
    drop(core);
    rt.shutdown_timeout(Duration::from_secs(5));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_kept_queue_that_can_not_be_read_is_said() {
    let root = root();
    let rt = runtime();
    std::fs::create_dir_all(root.join("profile/transfers")).unwrap();
    std::fs::write(root.join("profile/transfers/queue.db"), "this is no database, whatever its name")
        .unwrap();
    let told = Arc::new(std::sync::Mutex::new(Vec::new()));
    let here = told.clone();
    let core = app_telling(
        &root,
        &rt,
        Arc::new(move |e| {
            if let Event::Toast(Toast::Warning(text)) = e {
                here.lock().unwrap().push(text);
            }
        }),
    );
    let said = told.lock().unwrap().clone();
    assert!(said.iter().any(|t| t.contains("transfers from before")), "{said:?}");
    drop(core);
    rt.shutdown_timeout(Duration::from_secs(5));
    let _ = std::fs::remove_dir_all(&root);
}

/// Waits until this holds.
fn soon(what: &str, f: impl Fn() -> bool) {
    for _ in 0..2000 {
        if f() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("never: {what}");
}

#[test]
fn a_stop_of_ai_use_holds_and_is_saved_once_it_can_be() {
    const SETTINGS: [&str; 2] = ["ai_access.enabled", "ai_assist.enabled"];
    let root = root();
    let rt = runtime();
    let told = Arc::new(std::sync::Mutex::new(Vec::new()));
    let hears = told.clone();
    let core = app_telling(
        &root,
        &rt,
        Arc::new(move |e| {
            if let Event::StopsUnsaved(on) = e {
                hears.lock().unwrap().push(on);
            }
        }),
    );
    core.set_ai(true).unwrap();
    core.settings.set("ai_assist.enabled", shellglow_policy::Value::Bool(true)).unwrap();
    let file = root.join("profile/shellglow.db");
    let other = rusqlite::Connection::open(&file).unwrap();
    let block = "CREATE TRIGGER full BEFORE INSERT ON setting BEGIN SELECT RAISE(ABORT, 'full'); END;";
    let saved = |key: &str| {
        let again =
            shellglow_core::settings::Settings::load(&Store::open(&file).unwrap(), Default::default());
        again.unwrap().bool(key)
    };
    other.execute_batch(block).unwrap();
    core.stop_ai().unwrap();
    for key in SETTINGS {
        assert!(!core.settings.bool(key), "{key} is off at once");
        assert!(saved(key), "{key} can't be written yet");
    }
    assert!(core.stops_unsaved());
    assert_eq!(*told.lock().unwrap(), [true], "said once for both");
    // Written by itself once that works again.
    other.execute_batch("DROP TRIGGER full").unwrap();
    soon("saved", || !core.stops_unsaved());
    assert!(SETTINGS.iter().all(|key| !saved(key)));
    soon("told", || *told.lock().unwrap() == [true, false]);

    // Turned on again meanwhile, by a person: nothing turns it off behind their back.
    core.set_ai(true).unwrap();
    other.execute_batch(block).unwrap();
    core.set_ai(false).unwrap();
    other.execute_batch("DROP TRIGGER full").unwrap();
    core.set_ai(true).unwrap();
    soon("nothing waits", || !core.stops_unsaved());
    assert!(core.settings.bool(SETTINGS[0]) && saved(SETTINGS[0]));

    // The end of the app is the last try.
    other.execute_batch(block).unwrap();
    core.set_ai(false).unwrap();
    other.execute_batch("DROP TRIGGER full").unwrap();
    rt.block_on(core.shut_down());
    assert!(!core.stops_unsaved() && !saved(SETTINGS[0]));
    core.transfers.close();
    drop((core, other));
    rt.shutdown_timeout(Duration::from_secs(5));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn changes_to_the_queue_that_can_not_be_saved_are_told_once() {
    let root = root();
    let rt = runtime();
    let told = Arc::new(std::sync::Mutex::new(Vec::new()));
    let hears = told.clone();
    let core = app_telling(
        &root,
        &rt,
        Arc::new(move |e| {
            if let Event::TransfersUnsaved(on) = e {
                hears.lock().unwrap().push(on);
            }
        }),
    );
    std::fs::write(root.join("a"), "a").unwrap();
    let local = |name: &str| root.join(name).to_string_lossy().replace('\\', "/");
    let copy = |to: &str| TransferRequest {
        from: core.local_files(),
        from_path: local("a"),
        to: core.local_files(),
        to_path: local(to),
        policy: ConflictPolicy::Ask,
        preserve_dates: true,
    };
    let other = rusqlite::Connection::open(root.join("profile/transfers/queue.db")).unwrap();
    let block = "CREATE TRIGGER full BEFORE INSERT ON job BEGIN SELECT RAISE(ABORT, 'full'); END;";
    other.execute_batch(block).unwrap();
    core.transfers.pause_all();
    core.transfers.add(copy("b"));
    soon("told", || *told.lock().unwrap() == [true]);
    core.transfers.add(copy("c"));
    assert!(core.transfers.unsaved().unwrap().contains("full"));
    other.execute_batch("DROP TRIGGER full").unwrap();
    soon("told that it is over", || *told.lock().unwrap() == [true, false]);
    assert_eq!(core.transfers.unsaved(), None);
    // What is lost at the end is known after it.
    other.execute_batch(block).unwrap();
    core.transfers.add(copy("d"));
    core.transfers.close();
    assert!(core.transfers.unsaved().is_some());
    drop((core, other));
    rt.shutdown_timeout(Duration::from_secs(5));
    let _ = std::fs::remove_dir_all(&root);
}
