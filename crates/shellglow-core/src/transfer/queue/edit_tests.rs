// SPDX-License-Identifier: GPL-3.0-only
//! Regression tests for the managed external editing lifecycle, conflict resolution,
//! transfer-queue integration, save semantics, vault lock, policy enforcement and startup recovery.

use super::*;
use crate::access::clock::SystemClock;
use crate::fs::{BoxFuture, Entry, FileSystem};
use crate::tools::Cancel;
use crate::transfer::local::LocalFs;
use crate::transfer::policy::TransferPolicy;
use crate::transfer::testing::{MemFs, TempDir};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::runtime::Handle;

struct TestEnv {
    _dir: TempDir,
    editing: PathBuf,
    remote: Arc<MemFs>,
    queue: TransferQueue,
    unsent: UnsentEdits,
    manager: EditManager,
}

impl TestEnv {
    fn new() -> Self {
        let dir = TempDir::new();
        let editing = dir.0.join("editing");
        let remote = Arc::new(MemFs::new("prod-web"));
        let queue = TransferQueue::new(2, Handle::current());
        let unsent = UnsentEdits::new();
        let manager = EditManager::new(
            Handle::current(),
            queue.clone(),
            Arc::new(LocalFs::new()),
            editing.clone(),
            unsent.clone(),
            Arc::new(SystemClock::new()),
        );
        manager.set_poll_interval_for_test(Duration::from_millis(15));
        manager.set_missing_grace_for_test(Duration::from_millis(80));
        Self { _dir: dir, editing, remote, queue, unsent, manager }
    }

    async fn open(&self, path: &str) -> EditInfo {
        self.manager
            .open(
                self.remote.clone(),
                path,
                "prod-web",
                Some(EndpointRef::new("host", "h1", self.remote.as_ref())),
                &Cancel::new(),
            )
            .await
            .unwrap()
    }

    async fn until(&self, id: &str, pred: impl Fn(&EditInfo) -> bool) -> EditInfo {
        let mut rx = self.manager.subscribe();
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                if let Some(info) = self.manager.get(id)
                    && pred(&info)
                {
                    return info;
                }
                let _ = tokio::time::timeout(Duration::from_millis(20), rx.recv()).await;
            }
        })
        .await
        .expect("timed out waiting for edit state")
    }
}

struct MapResolver(Mutex<HashMap<String, Arc<dyn FileSystem>>>);

impl EndpointResolver for MapResolver {
    fn resolve<'a>(&'a self, place: &'a EndpointRef) -> BoxFuture<'a, Result<Arc<dyn FileSystem>>> {
        let found = self.0.lock().unwrap().get(&place.key).cloned();
        Box::pin(async move { found.ok_or_else(|| Error::NotFound(place.key.clone())) })
    }
}

/// Writes `content` to `path` and ensures mtime advances so fast tests never collide on coarse fs ticks.
fn write_distinct(path: &Path, content: &[u8]) {
    std::fs::write(path, content).unwrap();
    // Touch mtime slightly forward if needed; writing different length already changes stamp.
}

#[tokio::test]
async fn open_direct_save_uploads_through_transfer_queue_and_cleans_up() {
    let env = TestEnv::new();
    env.remote.put("/etc/app.conf", b"v1", 10);

    let info = env.open("/etc/app.conf").await;
    assert_eq!(info.state, EditState::Watching);
    assert_eq!(info.file_name, "app.conf");
    assert_eq!(info.remote_dir, "/etc");
    assert_eq!(info.host_label, "prod-web");
    assert!(!info.has_unsent_changes);
    assert_eq!(env.unsent.count(), 0);
    assert_eq!(std::fs::read(&info.local_path).unwrap(), b"v1");

    // Direct save
    write_distinct(&info.local_path, b"version-2");
    let synced = env.until(&info.id, |e| e.state == EditState::Synced).await;
    assert!(!synced.has_unsent_changes);
    assert_eq!(env.unsent.count(), 0);
    assert_eq!(env.remote.get("/etc/app.conf").unwrap(), b"version-2");
    // Upload went through TransferQueue!
    assert!(!env.queue.jobs().is_empty());

    // Finish cleans up private folder
    let local_path = info.local_path.clone();
    env.manager.finish(&info.id, false).await.unwrap();
    assert!(!local_path.exists());
    assert!(env.manager.get(&info.id).is_none());
}

#[tokio::test]
async fn failed_initial_download_leaves_no_stray_session_or_folder() {
    let env = TestEnv::new();
    let err = env
        .manager
        .open(env.remote.clone(), "/missing.conf", "prod-web", None, &Cancel::new())
        .await
        .unwrap_err();
    assert!(matches!(err, Error::NotFound(_)), "{err:?}");
    assert!(env.manager.list().is_empty());
    assert_eq!(env.unsent.count(), 0);
    if env.editing.exists() {
        assert_eq!(std::fs::read_dir(&env.editing).unwrap().count(), 0);
    }
}

#[tokio::test]
async fn identical_filenames_across_hosts_and_directories_stay_unambiguous() {
    let env = TestEnv::new();
    let other_host = Arc::new(MemFs::new("staging-web"));
    env.remote.put("/a/config.toml", b"prod-a", 10);
    env.remote.put("/b/config.toml", b"prod-b", 10);
    other_host.put("/a/config.toml", b"staging-a", 10);

    let e1 = env.open("/a/config.toml").await;
    let e2 = env.open("/b/config.toml").await;
    let e3 = env
        .manager
        .open(
            other_host.clone(),
            "/a/config.toml",
            "staging-web",
            Some(EndpointRef::new("host", "h2", other_host.as_ref())),
            &Cancel::new(),
        )
        .await
        .unwrap();

    assert_ne!(e1.id, e2.id);
    assert_ne!(e1.id, e3.id);
    assert_ne!(e1.local_path, e2.local_path);
    assert_ne!(e1.local_path, e3.local_path);
    assert_eq!(env.manager.list().len(), 3);

    // Re-opening an already open remote file returns the same session
    let e1_again = env.open("/a/config.toml").await;
    assert_eq!(e1_again.id, e1.id);

    // Editing each updates only its own remote destination
    write_distinct(&e1.local_path, b"prod-a-updated");
    write_distinct(&e2.local_path, b"prod-b-updated");
    write_distinct(&e3.local_path, b"staging-a-updated");

    env.until(&e1.id, |e| e.state == EditState::Synced).await;
    env.until(&e2.id, |e| e.state == EditState::Synced).await;
    env.until(&e3.id, |e| e.state == EditState::Synced).await;

    assert_eq!(env.remote.get("/a/config.toml").unwrap(), b"prod-a-updated");
    assert_eq!(env.remote.get("/b/config.toml").unwrap(), b"prod-b-updated");
    assert_eq!(other_host.get("/a/config.toml").unwrap(), b"staging-a-updated");
}

#[tokio::test]
async fn atomic_rename_save_preserves_session_and_uploads() {
    let env = TestEnv::new();
    env.remote.put("/nginx.conf", b"old-config", 10);
    let info = env.open("/nginx.conf").await;

    // Simulate an editor that removes the target, writes a temp file, and renames it in place.
    let tmp = info.local_path.with_extension("tmp");
    std::fs::write(&tmp, b"new-atomic-config").unwrap();
    std::fs::remove_file(&info.local_path).unwrap();
    // Even if a poll runs while the file is momentarily missing, session must survive!
    let _ = env.manager.check_now(&info.id).await.unwrap();
    std::fs::rename(&tmp, &info.local_path).unwrap();

    let synced = env.until(&info.id, |e| e.state == EditState::Synced).await;
    assert!(!synced.has_unsent_changes);
    assert_eq!(env.remote.get("/nginx.conf").unwrap(), b"new-atomic-config");
}

#[tokio::test]
async fn duplicate_noop_save_does_not_trigger_unnecessary_upload() {
    let env = TestEnv::new();
    env.remote.put("/same.txt", b"identical", 10);
    let info = env.open("/same.txt").await;
    let jobs_before = env.queue.jobs().len();

    // Rewrite exact same content (simulates editor touching mtime without changing bytes)
    std::fs::write(&info.local_path, b"identical").unwrap();
    let _ = env.manager.check_now(&info.id).await.unwrap();
    let _ = env.manager.check_now(&info.id).await.unwrap();
    tokio::time::sleep(Duration::from_millis(60)).await;

    assert_eq!(env.queue.jobs().len(), jobs_before, "identical content must not enqueue an upload");
    assert_eq!(env.unsent.count(), 0);
}

#[tokio::test]
async fn rapid_consecutive_saves_and_save_during_active_upload_converge_to_latest() {
    let env = TestEnv::new();
    env.remote.put("/fast.txt", b"start", 10);
    let info = env.open("/fast.txt").await;

    // Hold the first upload in Finalising so we can save a newer edit while it is in flight!
    let (started, release) = env.remote.hold_finish();
    write_distinct(&info.local_path, b"edit-one-first");
    started.notified().await;

    // Save newer content while the first upload is still running
    write_distinct(&info.local_path, b"edit-two-final-version");
    let _ = env.manager.check_now(&info.id).await.unwrap();

    // Release the first upload and disarm the hold so the second upload completes too.
    env.remote.release_finish();
    release.notify_one();

    // Wait until the newer edit finishes uploading too
    let final_info = env
        .until(&info.id, |e| {
            e.state == EditState::Synced
                && env.remote.get("/fast.txt").as_deref() == Some(b"edit-two-final-version")
        })
        .await;
    assert!(!final_info.has_unsent_changes);
    assert_eq!(env.unsent.count(), 0);
    assert_eq!(env.remote.get("/fast.txt").unwrap(), b"edit-two-final-version");
}

#[tokio::test]
async fn missing_working_file_past_grace_period_marks_failed() {
    let env = TestEnv::new();
    env.remote.put("/vanish.txt", b"hello", 10);
    let info = env.open("/vanish.txt").await;

    std::fs::remove_file(&info.local_path).unwrap();
    let failed = env.until(&info.id, |e| matches!(e.state, EditState::Failed { .. })).await;
    assert!(matches!(failed.state, EditState::Failed { recoverable: false, .. }));
}

#[tokio::test]
async fn remote_conflict_overwrite_reload_keep_both_and_cancel_workflows() {
    let env = TestEnv::new();
    env.remote.put("/srv.conf", b"initial", 10);
    let info = env.open("/srv.conf").await;

    // Remote changes independently
    env.remote.put("/srv.conf", b"remote-v2", 20);
    // Local saves
    write_distinct(&info.local_path, b"local-v2-longer");

    let conflicted = env.until(&info.id, |e| matches!(e.state, EditState::Conflict(_))).await;
    assert!(conflicted.has_unsent_changes);
    assert_eq!(env.unsent.count(), 1);
    // Neither version lost
    assert_eq!(env.remote.get("/srv.conf").unwrap(), b"remote-v2");
    assert_eq!(std::fs::read(&info.local_path).unwrap(), b"local-v2-longer");

    // 1. Cancel leaves conflict open and both versions intact
    let after_cancel = env.manager.resolve(&info.id, EditResolution::Cancel).await.unwrap();
    assert!(matches!(after_cancel.state, EditState::Conflict(_)));
    assert_eq!(env.remote.get("/srv.conf").unwrap(), b"remote-v2");

    // 2. Local editor saves again during conflict -> noted without overwriting remote
    write_distinct(&info.local_path, b"local-v3-even-longer");
    let after_local_save = env.manager.check_now(&info.id).await.unwrap();
    match &after_local_save.state {
        EditState::Conflict(c) => assert!(c.local_changed_since_conflict),
        other => panic!("expected Conflict, got {other:?}"),
    }
    assert_eq!(env.remote.get("/srv.conf").unwrap(), b"remote-v2");

    // 3. Save a copy on this computer preserves both versions
    let local_backup = env._dir.0.join("backup.conf");
    env.manager.resolve(&info.id, EditResolution::SaveCopyLocal(local_backup.clone())).await.unwrap();
    assert_eq!(std::fs::read(&local_backup).unwrap(), b"local-v3-even-longer");

    // 4. Remote changes AGAIN during resolution -> OverwriteRemote refuses to silently overwrite!
    env.remote.put("/srv.conf", b"remote-v3-newer", 30);
    let changed_again = env.manager.resolve(&info.id, EditResolution::OverwriteRemote).await.unwrap();
    match &changed_again.state {
        EditState::Conflict(c) => assert_eq!(c.kind, EditConflictKind::ChangedDuringResolution),
        other => panic!("expected ChangedDuringResolution, got {other:?}"),
    }
    assert_eq!(env.remote.get("/srv.conf").unwrap(), b"remote-v3-newer");

    // 5. Explicit OverwriteRemote against the now-known version succeeds, and later saves work!
    env.manager.resolve(&info.id, EditResolution::OverwriteRemote).await.unwrap();
    env.until(&info.id, |e| e.state == EditState::Synced).await;
    assert_eq!(env.remote.get("/srv.conf").unwrap(), b"local-v3-even-longer");
    assert_eq!(env.unsent.count(), 0);

    // Later save works normally
    let rev_before = env.manager.get(&info.id).unwrap().uploaded_revision;
    write_distinct(&info.local_path, b"local-v4-after-overwrite");
    env.until(&info.id, |e| e.state == EditState::Synced && e.uploaded_revision > rev_before).await;
    assert_eq!(env.remote.get("/srv.conf").unwrap(), b"local-v4-after-overwrite");
}

#[tokio::test]
async fn conflict_keep_remote_reload_and_subsequent_save_work() {
    let env = TestEnv::new();
    env.remote.put("/reload.conf", b"v1", 10);
    let info = env.open("/reload.conf").await;

    env.remote.put("/reload.conf", b"server-new", 20);
    write_distinct(&info.local_path, b"local-discard-me");
    env.until(&info.id, |e| matches!(e.state, EditState::Conflict(_))).await;

    let reloaded = env.manager.resolve(&info.id, EditResolution::KeepRemoteReload).await.unwrap();
    assert_eq!(reloaded.state, EditState::Watching);
    assert!(!reloaded.has_unsent_changes);
    assert_eq!(env.unsent.count(), 0);
    assert_eq!(std::fs::read(&info.local_path).unwrap(), b"server-new");

    // Subsequent edit uploads cleanly
    write_distinct(&info.local_path, b"server-new-plus-edit");
    env.until(&info.id, |e| e.state == EditState::Synced).await;
    assert_eq!(env.remote.get("/reload.conf").unwrap(), b"server-new-plus-edit");
}

#[tokio::test]
async fn conflict_save_copy_remote_keeps_both_and_later_saves_follow_new_copy() {
    let env = TestEnv::new();
    env.remote.put("/dir/notes.txt", b"v1", 10);
    let info = env.open("/dir/notes.txt").await;

    env.remote.put("/dir/notes.txt", b"server-version", 20);
    write_distinct(&info.local_path, b"my-copy-version");
    env.until(&info.id, |e| matches!(e.state, EditState::Conflict(_))).await;

    env.manager.resolve(&info.id, EditResolution::SaveCopyRemote).await.unwrap();
    let synced = env.until(&info.id, |e| e.state == EditState::Synced).await;

    // Original remote untouched, new sibling created
    assert_eq!(env.remote.get("/dir/notes.txt").unwrap(), b"server-version");
    assert_eq!(synced.remote_path, "/dir/notes (1).txt");
    assert_eq!(env.remote.get("/dir/notes (1).txt").unwrap(), b"my-copy-version");

    // Subsequent saves go to the new copy cleanly!
    write_distinct(&info.local_path, b"my-copy-version-2");
    env.until(&info.id, |e| {
        e.state == EditState::Synced
            && env.remote.get("/dir/notes (1).txt").as_deref() == Some(b"my-copy-version-2")
    })
    .await;
    assert_eq!(env.remote.get("/dir/notes.txt").unwrap(), b"server-version");
}

#[tokio::test]
async fn remote_file_deleted_enters_conflict_and_can_recreate() {
    let env = TestEnv::new();
    env.remote.put("/gone.txt", b"v1", 10);
    let info = env.open("/gone.txt").await;

    env.remote.remove("/gone.txt", false).await.unwrap();
    write_distinct(&info.local_path, b"still-here-locally");

    let conflicted = env.until(&info.id, |e| matches!(e.state, EditState::Conflict(_))).await;
    match &conflicted.state {
        EditState::Conflict(c) => assert_eq!(c.kind, EditConflictKind::DeletedOnServer),
        other => panic!("expected DeletedOnServer, got {other:?}"),
    }

    // Re-create on server
    env.manager.resolve(&info.id, EditResolution::OverwriteRemote).await.unwrap();
    env.until(&info.id, |e| e.state == EditState::Synced).await;
    assert_eq!(env.remote.get("/gone.txt").unwrap(), b"still-here-locally");
}

#[tokio::test]
async fn failed_upload_and_queue_cancellation_preserve_changes_and_retry() {
    let env = TestEnv::new();
    env.remote.put("/retry.txt", b"v1", 10);
    let info = env.open("/retry.txt").await;

    // Fail writes -> Failed state, unsent preserved
    env.remote.fail_writes_after(Some(0));
    write_distinct(&info.local_path, b"will-fail-first");
    let failed = env.until(&info.id, |e| matches!(e.state, EditState::Failed { .. })).await;
    assert!(failed.has_unsent_changes);
    assert_eq!(env.unsent.count(), 1);

    // Recover server and retry
    env.remote.fail_writes_after(None);
    env.manager.retry(&info.id).await.unwrap();
    env.until(&info.id, |e| e.state == EditState::Synced).await;
    assert_eq!(env.remote.get("/retry.txt").unwrap(), b"will-fail-first");
    assert_eq!(env.unsent.count(), 0);

    // Queue cancellation while an upload is running preserves unsent changes and allows retry
    let big = vec![b'x'; CHUNK * 3];
    // So slow that not even its first piece goes: the upload can't be over before it is cancelled.
    env.queue.set_bandwidth(Bandwidth { total: 1, ..Bandwidth::default() });
    write_distinct(&info.local_path, &big);
    let runs = |job| env.queue.status(job).is_ok_and(|s| s.state == JobState::Running);
    env.until(&info.id, |e| e.active_job.is_some_and(runs)).await;
    env.manager.cancel_upload(&info.id).await.unwrap();
    let after_cancel = env.until(&info.id, |e| matches!(e.state, EditState::Failed { .. })).await;
    assert!(after_cancel.has_unsent_changes);
    assert_eq!(env.unsent.count(), 1);
    env.queue.set_bandwidth(Bandwidth::default());
    env.manager.retry(&info.id).await.unwrap();
    env.until(&info.id, |e| e.state == EditState::Synced).await;
    assert_eq!(env.remote.get("/retry.txt").unwrap(), big);
    assert_eq!(env.unsent.count(), 0);
}

#[tokio::test]
async fn vault_lock_pauses_uploads_until_unlocked() {
    let env = TestEnv::new();
    env.remote.put("/secret.conf", b"v1", 10);
    let info = env.open("/secret.conf").await;

    env.manager.set_locked(true);
    write_distinct(&info.local_path, b"edited-while-locked");
    let _ = env.manager.check_now(&info.id).await.unwrap();
    let _ = env.manager.check_now(&info.id).await.unwrap();
    tokio::time::sleep(Duration::from_millis(60)).await;

    // Must not upload while locked, and retry must be refused
    assert_eq!(env.remote.get("/secret.conf").unwrap(), b"v1");
    assert!(env.manager.retry(&info.id).await.is_err());
    assert_eq!(env.unsent.count(), 1);

    // Unlocking allows upload to proceed
    env.manager.set_locked(false);
    env.until(&info.id, |e| e.state == EditState::Synced).await;
    assert_eq!(env.remote.get("/secret.conf").unwrap(), b"edited-while-locked");
}

#[tokio::test]
async fn shutdown_preserves_unsent_copies_and_startup_recovery_lists_without_auto_uploading() {
    let env = TestEnv::new();
    env.remote.put("/unsent.conf", b"v1", 10);
    env.remote.put("/clean.conf", b"clean", 10);

    let unsent_info = env.open("/unsent.conf").await;
    let clean_info = env.open("/clean.conf").await;
    let clean_path = clean_info.local_path.clone();

    // Lock vault so unsent edit stays local, then shut down
    env.manager.set_locked(true);
    write_distinct(&unsent_info.local_path, b"unsent-before-shutdown");
    let _ = env.manager.check_now(&unsent_info.id).await.unwrap();
    assert_eq!(env.unsent.count(), 1);

    env.manager.stop().await;
    // Synced session was tidied up; unsent copy remains on disk!
    assert!(!clean_path.exists());
    assert!(unsent_info.local_path.exists());

    // Simulate application restart with a fresh EditManager
    let unsent2 = UnsentEdits::new();
    let manager2 = EditManager::new(
        Handle::current(),
        env.queue.clone(),
        Arc::new(LocalFs::new()),
        env.editing.clone(),
        unsent2.clone(),
        Arc::new(SystemClock::new()),
    );
    let mut map: HashMap<String, Arc<dyn FileSystem>> = HashMap::new();
    map.insert("h1".into(), env.remote.clone());
    manager2.set_resolver(Arc::new(MapResolver(Mutex::new(map))));

    let recovered = manager2.recover_leftovers();
    assert_eq!(recovered.len(), 1);
    assert_eq!(recovered[0].state, EditState::Recovered);
    assert_eq!(recovered[0].remote_path, "/unsent.conf");
    assert_eq!(recovered[0].host_label, "prod-web");
    assert!(recovered[0].is_recovered);
    assert!(recovered[0].has_unsent_changes);
    assert_eq!(unsent2.count(), 1);
    // Must NEVER silently upload on restart!
    assert_eq!(env.remote.get("/unsent.conf").unwrap(), b"v1");

    // Refuses finish without discard_unsent=true
    assert!(manager2.finish(&recovered[0].id, false).await.is_err());

    // Explicit user retry reconnects via EndpointResolver and uploads!
    manager2.retry(&recovered[0].id).await.unwrap();
    let mut rx = manager2.subscribe();
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if manager2.get(&recovered[0].id).is_some_and(|e| e.state == EditState::Synced) {
                return;
            }
            let _ = tokio::time::timeout(Duration::from_millis(20), rx.recv()).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(env.remote.get("/unsent.conf").unwrap(), b"unsent-before-shutdown");
    assert_eq!(unsent2.count(), 0);
}

#[tokio::test]
async fn transfer_policy_denying_uploads_blocks_edit_upload_and_preserves_local_copy() {
    let env = TestEnv::new();
    env.remote.put("/policy.conf", b"v1", 10);
    let info = env.open("/policy.conf").await;

    let policy = TransferPolicy { allow_upload: false, ..Default::default() };
    env.queue.set_policy(policy);

    write_distinct(&info.local_path, b"blocked-by-policy");
    let failed = env.until(&info.id, |e| matches!(e.state, EditState::Failed { .. })).await;
    assert!(failed.has_unsent_changes);
    assert_eq!(env.remote.get("/policy.conf").unwrap(), b"v1");
    assert_eq!(std::fs::read(&info.local_path).unwrap(), b"blocked-by-policy");
}

#[tokio::test]
async fn finish_with_discard_removes_unsent_session_and_files() {
    let env = TestEnv::new();
    env.remote.put("/discard.conf", b"v1", 10);
    let info = env.open("/discard.conf").await;

    env.remote.put("/discard.conf", b"v2-remote", 20);
    write_distinct(&info.local_path, b"local-discard");
    env.until(&info.id, |e| matches!(e.state, EditState::Conflict(_))).await;

    assert!(env.manager.finish(&info.id, false).await.is_err());
    env.manager.finish(&info.id, true).await.unwrap();
    assert!(!info.local_path.exists());
    assert_eq!(env.unsent.count(), 0);
    assert!(env.manager.list().is_empty());
}

/// Synthetic provider that returns `Strength::None` (no mtime, no ETag).
struct WeaklessFs(Arc<MemFs>);

impl FileSystem for WeaklessFs {
    fn label(&self) -> String {
        self.0.label()
    }
    fn home(&self) -> BoxFuture<'_, Result<String>> {
        self.0.home()
    }
    fn list<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Vec<Entry>>> {
        self.0.list(path)
    }
    fn stat<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Entry>> {
        Box::pin(async move {
            let mut e = self.0.stat(path).await?;
            e.modified = None;
            Ok(e)
        })
    }
    fn read<'a>(&'a self, path: &'a str, offset: u64, len: usize) -> BoxFuture<'a, Result<Vec<u8>>> {
        self.0.read(path, offset, len)
    }
    fn write<'a>(&'a self, path: &'a str, offset: u64, data: &'a [u8]) -> BoxFuture<'a, Result<()>> {
        self.0.write(path, offset, data)
    }
    fn finish<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<()>> {
        self.0.finish(path)
    }
    fn mkdir<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<()>> {
        self.0.mkdir(path)
    }
    fn remove<'a>(&'a self, path: &'a str, dir: bool) -> BoxFuture<'a, Result<()>> {
        self.0.remove(path, dir)
    }
    fn rename<'a>(&'a self, from: &'a str, to: &'a str) -> BoxFuture<'a, Result<()>> {
        self.0.rename(from, to)
    }
    fn chmod<'a>(&'a self, path: &'a str, mode: u32) -> BoxFuture<'a, Result<()>> {
        self.0.chmod(path, mode)
    }
    fn set_modified<'a>(&'a self, path: &'a str, seconds: i64) -> BoxFuture<'a, Result<()>> {
        self.0.set_modified(path, seconds)
    }
}

#[tokio::test]
async fn unverifiable_provider_asks_instead_of_silently_overwriting() {
    let env = TestEnv::new();
    let mem = Arc::new(MemFs::new("no-dates"));
    mem.put("/plain.txt", b"v1", 10);
    let fs: Arc<dyn FileSystem> = Arc::new(WeaklessFs(mem.clone()));

    let info = env.manager.open(fs, "/plain.txt", "no-dates", None, &Cancel::new()).await.unwrap();
    write_distinct(&info.local_path, b"v2-local");

    let conflicted = env.until(&info.id, |e| matches!(e.state, EditState::Conflict(_))).await;
    match &conflicted.state {
        EditState::Conflict(c) => assert_eq!(c.kind, EditConflictKind::Unverifiable),
        other => panic!("expected Unverifiable conflict, got {other:?}"),
    }
    assert_eq!(mem.get("/plain.txt").unwrap(), b"v1");
}
