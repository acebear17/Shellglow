// SPDX-License-Identifier: GPL-3.0-only
//! The queue, folder comparison and edit sessions, over in-memory file systems.

use super::*;
use crate::fs::EntryKind;
use crate::tools::Cancel;
use crate::transfer::local::LocalFs;
use crate::transfer::testing::{MemFs, TempDir};
use ConflictPolicy::*;

struct Fixture {
    a: Arc<MemFs>,
    b: Arc<MemFs>,
    queue: TransferQueue,
}

fn fixture(parallel: usize) -> Fixture {
    let (a, b) = (Arc::new(MemFs::new("a")), Arc::new(MemFs::new("b")));
    Fixture { a, b, queue: TransferQueue::new(parallel, Handle::current()) }
}

impl Fixture {
    fn request(&self, from: &str, to: &str, policy: ConflictPolicy) -> TransferRequest {
        TransferRequest {
            from: self.a.clone(),
            from_path: from.into(),
            to: self.b.clone(),
            to_path: to.into(),
            policy,
            preserve_dates: true,
        }
    }
    fn add(&self, from: &str, to: &str, policy: ConflictPolicy) -> JobId {
        self.queue.add(self.request(from, to, policy))
    }
    async fn copy(&self, from: &str, to: &str, policy: ConflictPolicy) -> JobStatus {
        let id = self.add(from, to, policy);
        self.over(id).await
    }
    async fn over(&self, id: JobId) -> JobStatus {
        self.until(id, |s| s.state.is_over()).await
    }
    async fn until(&self, id: JobId, done: impl Fn(&JobStatus) -> bool) -> JobStatus {
        let mut events = self.queue.subscribe();
        tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                let status = self.queue.status(id).unwrap();
                if done(&status) {
                    return status;
                }
                let _ = tokio::time::timeout(Duration::from_millis(20), events.recv()).await;
            }
        })
        .await
        .unwrap()
    }
}

#[tokio::test]
async fn a_folder_is_copied_with_its_dates() {
    let f = fixture(3);
    let big: Vec<u8> = (0..600_000u32).map(|i| i as u8).collect();
    f.a.put("/src/big", &big, 111);
    f.a.put("/src/deep/er/small", b"x", 222);
    f.a.put("/src/empty", b"", 333);
    let status = f.copy("/src", "/dst", Ask).await;
    assert_eq!((status.state, status.files_done, status.files_total), (JobState::Completed, 3, 3));
    assert_eq!((status.bytes, status.total_bytes), (600_001, 600_001));
    assert_eq!(f.b.get("/dst/big").unwrap(), big);
    assert_eq!(f.b.get("/dst/empty").unwrap(), b"");
    assert_eq!(f.b.modified("/dst/deep/er/small"), Some(222));
    assert_eq!(f.b.finished().len(), 3);
    assert!(f.queue.results(status.id).unwrap().iter().all(|r| r.outcome == Outcome::Copied));
    f.queue.clear_finished();
    assert!(f.queue.jobs().is_empty());
}

#[tokio::test]
async fn every_conflict_policy_does_what_it_says() {
    let f = fixture(2);
    f.a.put("/n.txt", b"new content", 100);
    let reset = |data: &[u8], modified| f.b.put("/n.txt", data, modified);
    reset(b"old", 50);
    assert_eq!(f.copy("/n.txt", "/n.txt", Skip).await.state, JobState::Skipped);
    assert_eq!(f.b.get("/n.txt").unwrap(), b"old");
    assert_eq!(f.copy("/n.txt", "/n.txt", Rename).await.state, JobState::Completed);
    assert_eq!(f.copy("/n.txt", "/n.txt", Rename).await.state, JobState::Completed);
    assert_eq!(f.b.get("/n (2).txt").unwrap(), b"new content");
    assert_eq!(f.b.get("/n.txt").unwrap(), b"old");
    assert_eq!(f.copy("/n.txt", "/n.txt", OnlyNewer).await.state, JobState::Completed);
    assert_eq!(f.b.get("/n.txt").unwrap(), b"new content");
    reset(b"later", 500);
    assert_eq!(f.copy("/n.txt", "/n.txt", OnlyNewer).await.state, JobState::Skipped);
    reset(b"new co", 10);
    assert_eq!(f.copy("/n.txt", "/n.txt", Resume).await.state, JobState::Completed);
    assert_eq!(f.b.get("/n.txt").unwrap(), b"new content");
    reset(b"much longer than the source", 10);
    f.copy("/n.txt", "/n.txt", Resume).await;
    assert_eq!(f.b.get("/n.txt").unwrap(), b"new content", "longer than the source: start over");
    reset(b"old", 500);
    f.copy("/n.txt", "/n.txt", Overwrite).await;
    assert_eq!(f.b.get("/n.txt").unwrap(), b"new content");
    f.b.put("/folder/x", b"", 0);
    assert_eq!(f.copy("/n.txt", "/folder", Overwrite).await.state, JobState::Failed);
}

#[tokio::test]
async fn one_answer_can_settle_all_conflicts() {
    let f = fixture(4);
    for name in ["/s/1", "/s/2", "/s/3"] {
        f.a.put(name, b"new", 9);
        f.b.put(name, b"old", 5);
    }
    let mut events = f.queue.subscribe();
    let id = f.add("/s", "/s", Ask);
    let conflict = loop {
        if let TransferEvent::Conflict(c) = events.recv().await.unwrap() {
            break c;
        }
    };
    assert_eq!((conflict.new.modified, conflict.existing.modified), (Some(9), Some(5)));
    assert_eq!(f.queue.status(id).unwrap().state, JobState::AwaitingConflictResolution);
    f.queue.answer(id, ConflictAnswer { policy: Overwrite, for_all: true }).unwrap();
    assert_eq!(f.over(id).await.state, JobState::Completed);
    assert!(["/s/1", "/s/2", "/s/3"].iter().all(|n| f.b.get(n).unwrap() == b"new"));
    let mut asked = 0;
    while let Ok(event) = events.try_recv() {
        asked += usize::from(matches!(event, TransferEvent::Conflict(_)));
    }
    assert_eq!(asked, 0, "only one question");
}

#[tokio::test]
async fn a_failed_copy_continues_where_it_stopped() {
    let f = fixture(1);
    let big = vec![7; CHUNK * 3 + 5];
    f.a.put("/ok", b"fine", 1);
    f.a.put("/s/big", &big, 1);
    f.a.put("/s/zz", b"after", 1);
    f.b.fail_writes_after(Some(CHUNK * 2 + 10));
    let status = f.copy("/s", "/s", Ask).await;
    assert_eq!((status.state, status.files_failed, status.files_done), (JobState::Failed, 1, 1));
    assert_eq!(status.error.as_deref(), Some("big: The disk is full"));
    assert_eq!(f.b.get("/s/big").unwrap().len(), CHUNK * 2);
    // Enough room for the rest, not for starting over.
    f.b.fail_writes_after(Some(CHUNK + 5));
    f.queue.retry(status.id).unwrap();
    let status = f.over(status.id).await;
    assert_eq!((status.state, status.files_done), (JobState::Completed, 2));
    assert_eq!(status.bytes, status.total_bytes);
    assert_eq!(f.b.get("/s/big").unwrap(), big);
    // Looking at what was there left nothing open, at either end.
    assert_eq!((f.a.open_readers(), f.b.open_readers()), (vec![], vec![]));
}

#[tokio::test]
async fn a_retry_does_not_continue_a_file_someone_else_wrote_since() {
    let f = fixture(1);
    let big: Vec<u8> = (0..CHUNK * 3 + 5).map(|i| (i % 251) as u8).collect();
    f.a.put("/big", &big, 1);
    f.b.fail_writes_after(Some(CHUNK * 2 + 10));
    let status = f.copy("/big", "/big", Ask).await;
    assert_eq!(status.state, JobState::Failed);
    assert_eq!(f.b.get("/big").unwrap().len(), CHUNK * 2);
    // The failed job let the file go; another writer put as many bytes of its own there.
    f.b.put("/big", &vec![9; CHUNK * 2], 2);
    f.b.fail_writes_after(None);
    f.queue.retry(status.id).unwrap();
    let status = f.over(status.id).await;
    assert_eq!(status.state, JobState::Completed);
    // Written afresh: none of the other writer's bytes are under this file's end.
    assert_eq!(f.b.get("/big").unwrap(), big);
    assert_eq!(status.bytes, status.total_bytes);
    assert_eq!((f.a.open_readers(), f.b.open_readers()), (vec![], vec![]));
}

#[tokio::test]
async fn retrying_never_mixes_old_and_new_contents() {
    let f = fixture(1);
    f.a.put("/f", b"new contents", 1);
    f.b.put("/f", b"old", 1);
    f.b.fail_writes_after(Some(0));
    let status = f.copy("/f", "/f", Overwrite).await;
    assert_eq!(status.state, JobState::Failed);
    assert_eq!(f.b.get("/f").unwrap(), b"old");
    f.b.fail_writes_after(None);
    f.queue.retry(status.id).unwrap();
    assert_eq!(f.over(status.id).await.state, JobState::Completed);
    assert_eq!(f.b.get("/f").unwrap(), b"new contents");
}

#[tokio::test]
async fn pausing_keeps_the_place_and_cancelling_cleans_up() {
    let f = fixture(1);
    f.a.put("/big", &vec![1; CHUNK * 20], 1);
    f.a.put("/other", b"quick", 1);
    f.a.set_delay(Duration::from_millis(5));
    let id = f.add("/big", "/big", Ask);
    f.until(id, |s| s.bytes > 0).await;
    f.queue.pause(id).unwrap();
    assert_eq!(f.queue.status(id).unwrap().state, JobState::Paused);
    // A paused job gives its place to the next one.
    assert_eq!(f.copy("/other", "/other", Ask).await.state, JobState::Completed);
    let kept = f.b.get("/big").unwrap().len();
    assert!(kept > 0 && kept < CHUNK * 20);
    f.queue.resume(id).unwrap();
    assert_eq!(f.over(id).await.state, JobState::Completed);
    assert_eq!(f.b.get("/big").unwrap().len(), CHUNK * 20);

    let id = f.add("/big", "/copy", Ask);
    f.until(id, |s| s.bytes > 0).await;
    f.queue.cancel(id).unwrap();
    let status = f.over(id).await;
    assert_eq!((status.state, status.bytes), (JobState::Cancelled, 0));
    assert_eq!(f.b.get("/copy"), None);
    f.queue.retry(id).unwrap();
    assert_eq!(f.over(id).await.state, JobState::Completed);
}

#[tokio::test]
async fn cancelling_while_a_file_is_put_in_place_waits_for_it() {
    let f = fixture(1);
    f.a.put("/f", b"new", 1);
    f.b.put("/f", b"old", 1);
    let (started, release) = f.b.hold_finish();
    let id = f.add("/f", "/f", Overwrite);
    started.notified().await;
    f.queue.cancel(id).unwrap();
    // Time for the cancel to be seen while the file is still being put in place.
    tokio::time::sleep(Duration::from_millis(50)).await;
    release.notify_one();
    f.over(id).await;
    assert_eq!(f.b.finished(), ["/f"]);
    assert_eq!(f.b.get("/f").unwrap(), b"new");
}

#[tokio::test]
async fn a_destination_kept_from_outside_the_queue_is_not_written_by_it() {
    let f = fixture(1);
    f.a.put("/f", b"new", 1);
    // As an AI program's upload keeps it, until its file is in place.
    // Under the host's name, while the queue reaches the same server under a terminal's title.
    let held = f.queue.keep(&f.b.same_files_as("web-01"), "/f").unwrap();
    assert!(f.queue.keep(&*f.b, "/f").is_err());
    assert_ne!(f.copy("/f", "/f", Overwrite).await.state, JobState::Completed);
    assert_eq!(f.b.get("/f"), None);
    drop(held);
    assert_eq!(f.copy("/f", "/f", Overwrite).await.state, JobState::Completed);
}

#[tokio::test]
async fn a_destination_kept_by_another_process_is_not_written() {
    let dir = TempDir::new();
    let claims = std::path::PathBuf::from(dir.path()).join("claims");
    // Two queues sharing a folder of claims, as two Shellglow processes do.
    let (first, second) = (fixture(1), fixture(1));
    first.queue.claim_across(claims.clone());
    second.queue.claim_across(claims.clone());
    second.a.put("/f", b"new", 1);
    let held = first.queue.keep(&*second.b, "/f").unwrap();
    assert!(second.queue.keep(&*second.b, "/f").is_err());
    assert_ne!(second.copy("/f", "/f", Overwrite).await.state, JobState::Completed);
    assert_eq!(second.b.get("/f"), None);
    // Other files, and the same path somewhere else, are free.
    drop(second.queue.keep(&*second.b, "/g").unwrap());
    drop(second.queue.keep(&*second.a, "/f").unwrap());
    drop(held);
    assert_eq!(second.copy("/f", "/f", Overwrite).await.state, JobState::Completed);
    assert_eq!(std::fs::read_dir(&claims).unwrap().count(), 0, "nothing is left behind");
}

#[tokio::test]
async fn a_server_with_a_replaced_key_is_still_the_same_place() {
    let f = fixture(1);
    let (old, new) = (f.b.rekeyed("key-1", "way"), f.b.rekeyed("key-2", "way"));
    let held = f.queue.keep(&old, "/f").unwrap();
    assert!(f.queue.keep(&new, "/f").is_err());
    drop(held);
    drop(f.queue.keep(&new, "/f").unwrap());
}

#[tokio::test]
async fn two_logins_on_one_way_to_a_server_do_not_write_one_file_at_once() {
    let f = fixture(1);
    // As SFTP names a place: by the server's key with the login, and by the way to it without.
    let (ana, bo) = (f.b.rekeyed("key ana", "way"), f.b.rekeyed("key bo", "way"));
    let held = f.queue.keep(&ana, "/shared/f").unwrap();
    assert!(f.queue.keep(&bo, "/shared/f").is_err());
    // The same key reached another way may show another login files of its own.
    drop(f.queue.keep(&f.b.rekeyed("key bo", "another way"), "/shared/f").unwrap());
    drop(held);
    drop(f.queue.keep(&bo, "/shared/f").unwrap());
}

#[tokio::test]
async fn a_claim_folder_that_cannot_be_used_does_not_stop_transfers() {
    let dir = TempDir::new();
    let file = std::path::PathBuf::from(dir.path()).join("not-a-folder");
    std::fs::write(&file, b"x").unwrap();
    let f = fixture(1);
    f.queue.claim_across(file);
    f.a.put("/f", b"new", 1);
    assert_eq!(f.copy("/f", "/f", Overwrite).await.state, JobState::Completed);
}

#[tokio::test]
async fn no_more_files_at_once_than_allowed() {
    let f = fixture(2);
    for i in 0..8 {
        f.a.put(&format!("/s/{i}"), b"data", 1);
    }
    f.a.set_delay(Duration::from_millis(3));
    let one = f.add("/s", "/one", Ask);
    let two = f.add("/s", "/two", Ask);
    f.over(one).await;
    f.over(two).await;
    assert_eq!(f.a.most_active_reads(), 2);
}

#[tokio::test]
async fn progress_is_told_at_most_ten_times_a_second() {
    let f = fixture(1);
    f.a.put("/big", &vec![1; CHUNK * 60], 1);
    f.a.set_delay(Duration::from_millis(5));
    let mut events = f.queue.subscribe();
    let begin = std::time::Instant::now();
    let id = f.add("/big", "/big", Ask);
    f.over(id).await;
    let beats = begin.elapsed().as_millis() as usize / 100;
    let mut told = 0;
    let mut speed = 0;
    while let Ok(event) = events.try_recv() {
        if let TransferEvent::Changed(s) = event {
            told += 1;
            speed = speed.max(s.speed);
        }
    }
    assert!(told <= beats + 5, "{told} events in {beats} beats");
    assert!(told >= 3 && speed > 0);
}

#[tokio::test]
async fn dangerous_requests_are_refused() {
    let f = fixture(1);
    f.a.put("/s/..", b"evil", 1);
    f.a.put("/s/good", b"good", 1);
    let status = f.copy("/s", "/out", Ask).await;
    assert_eq!((status.state, status.files_done, status.files_failed), (JobState::Failed, 1, 1));
    assert!(f.b.paths().iter().all(|p| p.starts_with("/out")));
    let same = TransferRequest { to: f.a.clone(), ..f.request("/s", "/s/inside", Ask) };
    let id = f.queue.add(same);
    assert!(f.over(id).await.error.unwrap().contains("into itself"));
    let same = TransferRequest { to: f.a.clone(), ..f.request("/s/good", "/s/good", Overwrite) };
    let id = f.queue.add(same);
    assert!(f.over(id).await.error.unwrap().contains("onto itself"));
    assert_eq!(f.a.get("/s/good").unwrap(), b"good");
}

#[tokio::test]
async fn two_jobs_never_write_one_file_at_once() {
    let f = fixture(4);
    f.a.put("/one", &vec![1; CHUNK * 6], 1);
    f.a.put("/two", &vec![2; CHUNK * 6], 1);
    f.a.set_delay(Duration::from_millis(5));
    let first = f.add("/one", "/t", Overwrite);
    let second = f.add("/two", "/t", Overwrite);
    let (first, second) = (f.over(first).await, f.over(second).await);
    let states = [first.state, second.state];
    assert!(states.contains(&JobState::Completed) && states.contains(&JobState::Failed), "{states:?}");
    let failed = if first.state == JobState::Failed { first } else { second };
    assert!(failed.error.unwrap().contains("nother transfer is writing"));
    let t = f.b.get("/t").unwrap();
    assert!(t == vec![1; CHUNK * 6] || t == vec![2; CHUNK * 6], "the file is one or the other, whole");
    // Keeping both picks two different names.
    f.b.put("/k", b"old", 1);
    let (one, two) = (f.add("/one", "/k", Rename), f.add("/two", "/k", Rename));
    assert_eq!(
        (f.over(one).await.state, f.over(two).await.state),
        (JobState::Completed, JobState::Completed)
    );
    assert_eq!(f.b.get("/k (1)").unwrap().len() + f.b.get("/k (2)").unwrap().len(), CHUNK * 12);
    // Once a job is over, the file may be written again.
    assert_eq!(f.copy("/one", "/t", Overwrite).await.state, JobState::Completed);
}

#[tokio::test]
async fn a_folder_copied_into_itself_through_another_connection_stays_finite() {
    let f = fixture(2);
    f.a.put("/s/a", b"1", 1);
    f.a.put("/s/sub/b", b"2", 1);
    // The same server reached a second time looks like another place.
    let again = Arc::new(f.a.same_files_as("again"));
    let id = f.queue.add(TransferRequest { to: again, ..f.request("/s", "/s/inside", Ask) });
    assert_eq!(f.over(id).await.state, JobState::Completed);
    let mut paths = f.a.paths();
    paths.sort();
    assert_eq!(
        paths,
        ["/s", "/s/a", "/s/inside", "/s/inside/a", "/s/inside/sub", "/s/inside/sub/b", "/s/sub", "/s/sub/b"]
    );
    // This computer is one place, however many times it is opened.
    let dir = TempDir::new();
    let (one, two) = (Arc::new(LocalFs::new()), Arc::new(LocalFs::new()));
    let s = format!("{}/s", dir.path());
    one.mkdir(&s).await.unwrap();
    let id = f.queue.add(TransferRequest {
        from: one,
        from_path: s.clone(),
        to: two,
        to_path: format!("{s}/inside"),
        policy: Ask,
        preserve_dates: false,
    });
    assert!(f.over(id).await.error.unwrap().contains("into itself"));
}

#[tokio::test]
async fn a_question_nobody_heard_can_still_be_found() {
    let f = fixture(1);
    f.a.put("/q", b"new", 9);
    f.b.put("/q", b"old", 5);
    // Nobody listens while the question is asked.
    let id = f.add("/q", "/q", Ask);
    f.until(id, |s| s.state == JobState::AwaitingConflictResolution).await;
    let open = f.queue.conflicts();
    assert_eq!(open.len(), 1);
    assert_eq!((open[0].job, open[0].to.as_str()), (id, "/q"));
    f.queue.answer(id, ConflictAnswer { policy: Overwrite, for_all: false }).unwrap();
    assert_eq!(f.over(id).await.state, JobState::Completed);
    assert!(f.queue.conflicts().is_empty());
}

#[tokio::test]
async fn clearing_a_failed_job_removes_what_it_left_half_written() {
    let f = fixture(1);
    let dir = TempDir::new();
    let local = Arc::new(LocalFs::new());
    f.a.put("/f", &vec![3; CHUNK * 30], 1);
    f.a.set_delay(Duration::from_millis(10));
    // Reading fails half-way when the source goes away.
    let path = format!("{}/f", dir.path());
    let id =
        f.queue.add(TransferRequest { to: local.clone(), to_path: path.clone(), ..f.request("/f", "", Ask) });
    f.until(id, |s| s.bytes > 0).await;
    f.a.remove("/f", false).await.unwrap();
    assert_eq!(f.over(id).await.state, JobState::Failed);
    let left = || std::fs::read_dir(&dir.0).unwrap().count();
    assert_eq!(left(), 1, "kept for a retry");
    f.queue.clear_finished();
    tokio::time::timeout(Duration::from_secs(5), async {
        while left() > 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
}

/// A job that failed half-way through writing to a folder on this computer.
async fn left_half_written(f: &Fixture, dir: &TempDir) -> (JobId, String, Arc<LocalFs>) {
    let local = Arc::new(LocalFs::new());
    f.a.put("/f", &vec![3; CHUNK * 30], 1);
    f.a.set_delay(Duration::from_millis(10));
    let path = format!("{}/f", dir.path());
    let id =
        f.queue.add(TransferRequest { to: local.clone(), to_path: path.clone(), ..f.request("/f", "", Ask) });
    f.until(id, |s| s.bytes > 0).await;
    f.a.remove("/f", false).await.unwrap();
    assert_eq!(f.over(id).await.state, JobState::Failed);
    (id, path, local)
}

#[tokio::test]
async fn clearing_a_failed_job_leaves_what_another_writer_holds() {
    let f = fixture(1);
    let dir = TempDir::new();
    let (_, path, local) = left_half_written(&f, &dir).await;
    let left = || std::fs::read_dir(&dir.0).unwrap().count();
    assert_eq!(left(), 1);
    // Someone else has the file by now.
    let held = f.queue.keep(&*local, &path).unwrap();
    f.queue.clear_finished();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(left(), 1, "not removed from under its holder");
    // And what the job kept to clean up with is gone, so nothing is removed later either.
    drop(held);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(left(), 1);
}

#[tokio::test]
async fn a_retry_the_lock_refuses_leaves_nothing_to_clean_up_after() {
    let f = fixture(1);
    let dir = TempDir::new();
    let (id, path, local) = left_half_written(&f, &dir).await;
    let left = || std::fs::read_dir(&dir.0).unwrap().count();
    f.a.put("/f", &vec![3; CHUNK], 1);
    let held = f.queue.keep(&*local, &path).unwrap();
    f.queue.retry(id).unwrap();
    assert_eq!(f.over(id).await.state, JobState::Failed);
    // The other writer finishes its file, and the stale job is cleared.
    drop(held);
    f.queue.clear_finished();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(left(), 1, "what is there is not this job's to remove");
}

#[tokio::test]
async fn downloads_to_this_computer_resume_from_their_unfinished_file() {
    let f = fixture(2);
    let dir = TempDir::new();
    let local = Arc::new(LocalFs::new());
    let path = format!("{}/f.txt", dir.path());
    f.a.put("/f.txt", b"hello world", 1_000_000_000);
    local.write(&path, 0, b"hello").await.unwrap();
    // It goes on from there: the beginning is not written again.
    f.a.fail_reads_after(Some(11));
    let id = f.queue.add(TransferRequest {
        to: local.clone(),
        to_path: path.clone(),
        ..f.request("/f.txt", "", Resume)
    });
    assert_eq!(f.over(id).await.state, JobState::Completed);
    assert_eq!(local.read(&path, 0, 99).await.unwrap(), b"hello world");
    assert_eq!(local.stat(&path).await.unwrap().modified, Some(1_000_000_000));
    assert_eq!(local.list(&dir.path()).await.unwrap().len(), 1);
}

#[tokio::test]
async fn saves_are_uploaded_unless_the_server_has_changes() {
    let f = fixture(1);
    let dir = TempDir::new();
    f.a.put("/etc/app.conf", b"one", 1);
    let mut edit = EditSession::open(f.a.clone(), "/etc/app.conf", &dir.0, &Cancel::new()).await.unwrap();
    let file = edit.local_path().to_path_buf();
    assert_eq!(std::fs::read(&file).unwrap(), b"one");
    assert_eq!(edit.check().await, None);
    std::fs::write(&file, b"two!").unwrap();
    assert_eq!(edit.check().await, None, "the first look waits for the save to settle");
    assert_eq!(edit.check().await, Some(EditEvent::Uploaded));
    assert_eq!(f.a.get("/etc/app.conf").unwrap(), b"two!");
    assert_eq!(edit.check().await, None);
    // Somebody else changes it on the server.
    f.a.put("/etc/app.conf", b"theirs", 77);
    std::fs::write(&file, b"three").unwrap();
    edit.check().await;
    assert_eq!(edit.check().await, Some(EditEvent::ChangedOnServer));
    assert_eq!(edit.check().await, None, "said once");
    assert_eq!(f.a.get("/etc/app.conf").unwrap(), b"theirs");
    assert!(edit.has_unsent_changes());
    edit.upload().await.unwrap();
    assert_eq!(f.a.get("/etc/app.conf").unwrap(), b"three");
    // Watching sends saves by itself, and ends when the file is gone.
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let watching = tokio::spawn(edit.watch(move |e| drop(tx.send(e))));
    std::fs::write(&file, b"four..").unwrap();
    assert_eq!(rx.recv().await.unwrap(), EditEvent::Uploaded);
    std::fs::remove_file(&file).unwrap();
    watching.await.unwrap();
    assert!(!file.exists(), "the private copy is removed");
    assert_eq!(f.a.stat("/etc/app.conf").await.unwrap().kind, EntryKind::File);
}

#[tokio::test]
async fn an_edited_file_never_gets_a_device_name() {
    let f = fixture(1);
    let dir = TempDir::new();
    for (remote, local) in
        [("/d/COM1", "_COM1"), ("/d/nul", "_nul"), ("/d/con.txt", "_con.txt"), ("/d/ok", "ok")]
    {
        f.a.put(remote, b"x", 1);
        let edit = EditSession::open(f.a.clone(), remote, &dir.0, &Cancel::new()).await.unwrap();
        let name = edit.local_path().file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(name, local, "{remote}");
        assert_eq!(std::fs::read(edit.local_path()).unwrap(), b"x");
    }
}

#[tokio::test]
async fn an_edit_download_stops_when_the_server_never_does() {
    let f = fixture(1);
    let dir = TempDir::new();
    f.a.put("/big", b"small", 1);
    f.a.set_endless(true);
    let opened = EditSession::open(f.a.clone(), "/big", &dir.0, &Cancel::new()).await;
    assert!(matches!(opened, Err(Error::Invalid(_))), "{:?}", opened.err());
    assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 0, "nothing is left behind");
    // Cancelled, it stops too, and tidies up.
    f.a.set_endless(false);
    let cancel = Cancel::new();
    cancel.cancel();
    let opened = EditSession::open(f.a.clone(), "/big", &dir.0, &cancel).await;
    assert!(matches!(opened, Err(Error::Cancelled)), "{:?}", opened.err());
    assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 0);
}

/// The Mark of the Web Windows keeps beside a file from elsewhere, if any.
#[cfg(windows)]
fn zone(path: &std::path::Path) -> Option<String> {
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    std::fs::read_to_string(stream).ok()
}

#[cfg(windows)]
#[tokio::test]
async fn files_from_elsewhere_are_marked_as_such_on_windows() {
    let f = fixture(1);
    let dir = TempDir::new();
    let local = Arc::new(LocalFs::new());
    f.a.put("/doc.docx", b"remote", 1);
    let path = format!("{}/doc.docx", dir.path());
    let id = f.queue.add(TransferRequest {
        to: local.clone(),
        to_path: path.clone(),
        ..f.request("/doc.docx", "", Ask)
    });
    assert_eq!(f.over(id).await.state, JobState::Completed);
    let downloaded = dir.0.join("doc.docx");
    assert_eq!(zone(&downloaded).as_deref(), Some("[ZoneTransfer]\r\nZoneId=3\r\n"));
    assert_eq!(local.stat(&path).await.unwrap().modified, Some(1), "the date is still the source's");
    // A copy within this computer stays as it was.
    let copy = format!("{}/copy.docx", dir.path());
    std::fs::write(dir.0.join("plain.docx"), b"mine").unwrap();
    let id = f.queue.add(TransferRequest {
        from: local.clone(),
        from_path: format!("{}/plain.docx", dir.path()),
        to: local.clone(),
        to_path: copy,
        policy: Ask,
        preserve_dates: true,
    });
    assert_eq!(f.over(id).await.state, JobState::Completed);
    assert_eq!(zone(&dir.0.join("copy.docx")), None);
    // A file opened for editing is marked too, without looking like an unsent save.
    let mut edit = EditSession::open(f.a.clone(), "/doc.docx", &dir.0, &Cancel::new()).await.unwrap();
    assert_eq!(zone(edit.local_path()).as_deref(), Some("[ZoneTransfer]\r\nZoneId=3\r\n"));
    assert!(!edit.has_unsent_changes());
    assert_eq!(edit.check().await, None);
    assert_eq!(edit.check().await, None);
}

#[tokio::test]
async fn sizes_a_server_makes_up_do_not_overflow() {
    let f = fixture(2);
    for name in ["a", "b", "c"] {
        f.a.put(&format!("/huge/{name}"), b"tiny", 1);
    }
    f.a.set_listed_size(Some(u64::MAX / 2 + 1));
    let status = f.copy("/huge", "/out", Ask).await;
    assert_eq!(status.state, JobState::Completed, "{:?}", status.error);
    assert_eq!(f.b.get("/out/c").unwrap(), b"tiny");
}

#[tokio::test]
async fn names_shaped_like_unfinished_files_are_not_copied() {
    let f = fixture(1);
    f.a.put("/s/real", b"1", 1);
    f.a.put("/s/.real.shellglow-part", b"half", 1);
    let status = f.copy("/s", "/t", Ask).await;
    assert_eq!(f.b.get("/t/real").unwrap(), b"1");
    assert!(f.b.get("/t/.real.shellglow-part").is_none());
    let results = f.queue.results(status.id).unwrap();
    let said = |o: &Outcome| matches!(o, Outcome::Failed(why) if why.contains("unfinished"));
    assert!(results.iter().any(|r| said(&r.outcome)), "{results:?}");
    assert_eq!(results.iter().filter(|r| r.outcome == Outcome::Copied).count(), 1);
}

/// As a crash leaves them: the note is there, nothing holds it, and nothing was tidied.
fn left_behind(edit: EditSession, dir: &TempDir) -> std::path::PathBuf {
    let copy = dir.0.join("as-left");
    let (folder, note) = {
        let folder = edit.local_path().parent().unwrap().to_path_buf();
        let mut note = folder.clone().into_os_string();
        note.push(".state");
        (folder, std::path::PathBuf::from(note))
    };
    let file = edit.local_path().to_path_buf();
    let modified = std::fs::metadata(&file).unwrap().modified().unwrap();
    std::fs::create_dir_all(&copy).unwrap();
    std::fs::rename(&file, copy.join("file")).unwrap();
    // The lock keeps others from reading the note on Windows, so it is moved out of the way first.
    let kept = dir.0.join("note");
    std::fs::rename(&note, &kept).unwrap();
    drop(edit);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::rename(copy.join("file"), &file).unwrap();
    assert_eq!(std::fs::metadata(&file).unwrap().modified().unwrap(), modified);
    std::fs::rename(&kept, &note).unwrap();
    std::fs::remove_dir(&copy).unwrap();
    file
}

#[tokio::test]
async fn copies_a_crash_left_are_cleared_but_never_unsent_work() {
    let f = fixture(1);
    f.a.put("/app.conf", b"one", 1);
    let open = async |dir: &TempDir| {
        EditSession::open(f.a.clone(), "/app.conf", &dir.0, &Cancel::new()).await.unwrap()
    };
    let count = |dir: &TempDir| std::fs::read_dir(&dir.0).unwrap().count();

    // Nothing was changed: the copy goes, and its note with it.
    let dir = TempDir::new();
    let file = left_behind(open(&dir).await, &dir);
    assert!(file.exists());
    clear_left_edits(&dir.0);
    assert_eq!(count(&dir), 0);

    // A save the server never got stays, at this start and every later one.
    let file = left_behind(open(&dir).await, &dir);
    std::fs::write(&file, b"my own words").unwrap();
    clear_left_edits(&dir.0);
    clear_left_edits(&dir.0);
    assert_eq!(std::fs::read(&file).unwrap(), b"my own words");

    // So does what an editor kept beside the file.
    let dir = TempDir::new();
    let file = left_behind(open(&dir).await, &dir);
    std::fs::write(file.with_file_name(".app.conf.swp"), b"not saved yet").unwrap();
    clear_left_edits(&dir.0);
    assert!(file.exists());

    // One being edited now, by this Shellglow or another, isn't touched.
    let dir = TempDir::new();
    let edit = open(&dir).await;
    clear_left_edits(&dir.0);
    assert!(edit.local_path().exists());
    drop(edit);
    assert_eq!(count(&dir), 0, "closing it tidies up as before");

    // Half a download was never opened by anybody. A folder without a note, or with a damaged one, can't be judged.
    let left = |name: &str, note: Option<&str>| {
        let folder = dir.0.join(name);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("x"), b"part").unwrap();
        if let Some(note) = note {
            std::fs::write(dir.0.join(format!("{name}.state")), note).unwrap();
        }
        folder
    };
    let half = left("shellglow-edit-1", Some("fetching"));
    let bare = left("shellglow-edit-2", None);
    let damaged = left("shellglow-edit-3", Some(""));
    let other = left("somebody-else", Some("fetching"));
    clear_left_edits(&dir.0);
    assert!(!half.exists());
    assert!(bare.exists() && damaged.exists() && other.exists());
}

/// The question a job waits with.
async fn asked(f: &Fixture, id: JobId) -> Conflict {
    match f.until(id, |s| s.asks.is_some() || s.state.is_over()).await.asks.map(|a| *a) {
        Some(Asked::Conflict(c)) => c,
        other => panic!("no conflict was asked about: {other:?}"),
    }
}

fn answer(f: &Fixture, id: JobId, policy: ConflictPolicy) {
    f.queue.answer(id, ConflictAnswer { policy, for_all: false }).unwrap();
}

#[tokio::test]
async fn a_folder_where_a_file_is_asks_and_replaces_only_when_told() {
    let f = fixture(1);
    f.a.put("/s/README.md/in/x", b"x", 1);
    f.b.put("/d/README.md", b"mine", 5);
    let id = f.add("/s/README.md", "/d/README.md", Ask);
    let c = asked(&f, id).await;
    assert_eq!((c.new.kind, c.existing.kind), (EntryKind::Folder, EntryKind::File));
    assert_eq!(f.b.get("/d/README.md").unwrap(), b"mine", "nothing happens before the answer");
    // Whoever thinks about it holds nobody up, though only one file may be copied at a time.
    f.a.put("/s/other", b"o", 1);
    assert_eq!(f.copy("/s/other", "/d/other", Ask).await.state, JobState::Completed);
    answer(&f, id, Overwrite);
    let s = f.over(id).await;
    assert_eq!((s.state, s.files_done), (JobState::Completed, 1), "{:?}", s.error);
    assert_eq!(f.b.get("/d/README.md/in/x").unwrap(), b"x");
    assert!(!f.b.paths().iter().any(|p| p.contains("-old")), "nothing is left aside: {:?}", f.b.paths());
}

#[tokio::test]
async fn a_folder_where_a_file_is_can_be_kept_beside_it_or_left_out() {
    let f = fixture(1);
    f.a.put("/s/README.md/x", b"x", 1);
    f.b.put("/d/README.md", b"mine", 5);
    let id = f.add("/s/README.md", "/d/README.md", Ask);
    asked(&f, id).await;
    answer(&f, id, Rename);
    assert_eq!(f.over(id).await.state, JobState::Completed);
    assert_eq!(f.b.get("/d/README (1).md/x").unwrap(), b"x");
    let id = f.add("/s/README.md", "/d/README.md", Ask);
    asked(&f, id).await;
    answer(&f, id, Skip);
    assert_eq!(f.over(id).await.state, JobState::Skipped);
    assert_eq!(f.b.get("/d/README.md").unwrap(), b"mine");
}

#[tokio::test]
async fn an_empty_folder_where_a_file_is_is_settled_too() {
    let f = fixture(1);
    f.a.mkdir("/README.md").await.unwrap();
    f.b.put("/README.md", b"mine", 5);
    let id = f.add("/README.md", "/README.md", Ask);
    asked(&f, id).await;
    answer(&f, id, Skip);
    assert_eq!(f.over(id).await.state, JobState::Skipped);
    let id = f.add("/README.md", "/README.md", Ask);
    asked(&f, id).await;
    answer(&f, id, Overwrite);
    assert_eq!(f.over(id).await.state, JobState::Completed);
    assert_eq!(f.b.stat("/README.md").await.unwrap().kind, EntryKind::Folder);
}

#[tokio::test]
async fn a_file_in_the_way_deep_inside_is_asked_about_and_the_rest_is_copied() {
    let f = fixture(2);
    f.a.put("/s/a/b/one", b"1", 1);
    f.a.put("/s/a/b/c/two", b"2", 1);
    f.a.put("/s/a/three", b"3", 1);
    f.b.put("/s/a/b", b"mine", 5);
    let id = f.add("/s", "/s", Ask);
    assert_eq!(asked(&f, id).await.to, "/s/a/b");
    answer(&f, id, Rename);
    let s = f.over(id).await;
    assert_eq!((s.state, s.files_done), (JobState::Completed, 3), "{:?}", s.error);
    assert_eq!(f.b.get("/s/a/b").unwrap(), b"mine");
    assert_eq!(f.b.get("/s/a/b (1)/one").unwrap(), b"1");
    assert_eq!(f.b.get("/s/a/b (1)/c/two").unwrap(), b"2");
    assert_eq!(f.b.get("/s/a/three").unwrap(), b"3");
}

#[tokio::test]
async fn looking_again_goes_on_in_the_folder_that_was_kept_beside_the_file() {
    let f = fixture(1);
    f.a.put("/s/one", b"1", 1);
    f.a.put("/s/shut/two", b"2", 1);
    f.a.refuse_list("/s/shut");
    f.b.put("/s", b"mine", 5);
    let id = f.add("/s", "/s", Ask);
    asked(&f, id).await;
    answer(&f, id, Rename);
    assert_eq!(f.over(id).await.state, JobState::Failed);
    f.a.allow_list("/s/shut");
    f.queue.retry(id).unwrap();
    let s = f.until(id, |s| s.asks.is_some() || s.state.is_over()).await;
    assert_eq!((s.state, s.files_done), (JobState::Completed, 2), "not asked again: {:?}", s.asks);
    assert_eq!(f.b.get("/s (1)/shut/two").unwrap(), b"2");
    assert!(f.b.get("/s (2)/shut/two").is_none());
}

#[tokio::test]
async fn a_file_that_can_t_make_room_for_a_folder_comes_back() {
    let f = fixture(1);
    f.a.put("/s/x", b"x", 1);
    f.b.put("/s", b"mine", 5);
    f.b.refuse_mkdir(true);
    let s = f.copy("/s", "/s", Overwrite).await;
    assert_eq!(s.state, JobState::Failed);
    assert_eq!(f.b.get("/s").unwrap(), b"mine");
    assert_eq!(f.b.paths(), ["/s"]);
}

#[tokio::test]
async fn a_file_changed_while_the_question_was_open_is_not_replaced() {
    let f = fixture(1);
    f.a.put("/s/x", b"x", 1);
    f.b.put("/s", b"mine", 5);
    let id = f.add("/s", "/s", Ask);
    asked(&f, id).await;
    f.b.put("/s", b"mine, and more", 6);
    answer(&f, id, Overwrite);
    assert_eq!(f.over(id).await.state, JobState::Failed);
    assert_eq!(f.b.get("/s").unwrap(), b"mine, and more");
}

#[tokio::test]
async fn a_folder_is_never_replaced_by_a_file() {
    let f = fixture(1);
    f.a.put("/s/n", b"new", 1);
    f.a.put("/s/m", b"new", 1);
    f.b.put("/s/m", b"old", 5);
    f.b.put("/s/n/keep", b"mine", 5);
    let id = f.add("/s", "/s", Ask);
    // "Replace all" was said about a file: it says nothing about a whole folder.
    assert_eq!(asked(&f, id).await.existing.kind, EntryKind::File);
    f.queue.answer(id, ConflictAnswer { policy: Overwrite, for_all: true }).unwrap();
    let s = f.until(id, |s| {
        s.state.is_over()
            || matches!(s.asks.as_deref(), Some(Asked::Conflict(c)) if c.existing.kind == EntryKind::Folder)
    });
    assert!(!s.await.state.is_over());
    answer(&f, id, Rename);
    assert_eq!(f.over(id).await.state, JobState::Completed);
    assert_eq!(f.b.get("/s/n/keep").unwrap(), b"mine");
    assert_eq!(f.b.get("/s/n (1)").unwrap(), b"new");
    assert_eq!(f.b.get("/s/m").unwrap(), b"new");
    // With nobody to ask, it is refused in words that say what to do.
    let s = f.copy("/s/n", "/s/n", Overwrite).await;
    assert_eq!(s.state, JobState::Failed);
    assert_eq!(s.error.unwrap(), "There's a folder with this name there. Rename or move it, then try again.");
}

#[tokio::test]
async fn what_went_wrong_is_said_once_and_without_jargon() {
    let f = fixture(1);
    // The row already names the file.
    assert_eq!(f.copy("/gone", "/x", Ask).await.error.unwrap(), "Not found: /gone");
    f.a.put("/s/one", b"1", 1);
    f.a.put("/s/sub/two", b"2", 1);
    f.a.refuse_list("/s/sub");
    let said = f.copy("/s", "/s", Ask).await.error.unwrap();
    assert_eq!(said, "sub: No access to /s/sub");
}

#[tokio::test]
async fn a_folder_downloads_over_a_file_on_this_computer() {
    let f = fixture(2);
    let dir = TempDir::new();
    let to = format!("{}/README.md", dir.path());
    let start = |policy| {
        let local: Arc<dyn FileSystem> = Arc::new(LocalFs::new());
        f.queue.add(TransferRequest { to: local, ..f.request("/README.md", &to, policy) })
    };
    f.a.mkdir("/README.md").await.unwrap();
    std::fs::write(&to, "mine").unwrap();
    let id = start(Ask);
    asked(&f, id).await;
    answer(&f, id, Rename);
    assert_eq!(f.over(id).await.state, JobState::Completed);
    assert_eq!(std::fs::read_to_string(&to).unwrap(), "mine");
    assert!(dir.0.join("README (1).md").is_dir());
    let id = start(Overwrite);
    let s = f.over(id).await;
    assert_eq!(s.state, JobState::Completed, "{:?}", s.error);
    assert!(dir.0.join("README.md").is_dir());
    assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 2, "nothing is left aside");
}

#[tokio::test]
async fn a_question_about_a_folder_can_be_cancelled_and_touches_nothing() {
    let f = fixture(1);
    f.a.put("/s/x", b"x", 1);
    f.b.put("/s", b"mine", 5);
    let id = f.add("/s", "/s", Ask);
    asked(&f, id).await;
    f.queue.cancel(id).unwrap();
    assert_eq!(f.over(id).await.state, JobState::Cancelled);
    assert_eq!(f.b.paths(), ["/s"]);
    assert_eq!(f.b.get("/s").unwrap(), b"mine");
}

#[tokio::test]
async fn policy_that_forbids_removing_keeps_the_file_a_folder_would_replace() {
    let f = fixture(1);
    f.queue.set_policy(TransferPolicy { allow_remote_delete: false, ..TransferPolicy::default() });
    f.a.put("/s/x", b"x", 1);
    f.b.put("/s", b"mine", 5);
    let s = f.copy("/s", "/s", Overwrite).await;
    assert_eq!(s.state, JobState::Failed);
    assert!(s.error.unwrap().contains("policy does not allow"));
    assert_eq!(f.b.get("/s").unwrap(), b"mine");
}

#[tokio::test]
async fn cancelling_while_a_file_is_aside_still_puts_it_back() {
    let f = fixture(1);
    f.a.put("/s/x", b"x", 1);
    f.b.put("/s", b"mine", 5);
    let (started, release) = f.b.hold_mkdir();
    let id = f.add("/s", "/s", Overwrite);
    started.notified().await;
    assert!(f.b.get("/s").is_none(), "it is aside now");
    f.queue.cancel(id).unwrap();
    assert_eq!(f.over(id).await.state, JobState::Cancelled);
    f.b.refuse_mkdir(true);
    release.notify_one();
    for _ in 0..200 {
        if f.b.get("/s").is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(f.b.get("/s").unwrap(), b"mine");
    assert_eq!(f.b.paths(), ["/s"]);
}

/// Three finished copies, oldest first.
async fn three_finished(f: &Fixture) -> [JobId; 3] {
    for n in ["/1", "/2", "/3"] {
        f.a.put(n, b"x", 1);
    }
    let mut ids = [0; 3];
    for (id, n) in ids.iter_mut().zip(["/1", "/2", "/3"]) {
        let s = f.copy(n, &format!("{n}.copy"), Overwrite).await;
        assert_eq!(s.state, JobState::Completed);
        *id = s.id;
    }
    ids
}

fn listed(f: &Fixture) -> Vec<JobId> {
    f.queue.jobs().iter().map(|j| j.id).collect()
}

#[tokio::test]
async fn removing_one_finished_transfer_leaves_every_other_one() {
    // The first, the middle and the last row each.
    for gone in 0..3 {
        let f = fixture(2);
        let ids = three_finished(&f).await;
        let mut events = f.queue.subscribe();
        f.queue.remove(ids[gone]).unwrap();
        let mut left = ids.to_vec();
        left.remove(gone);
        assert_eq!(listed(&f), left);
        assert!(matches!(events.try_recv(), Ok(TransferEvent::Removed(id)) if id == ids[gone]));
        // What was copied stays where it was copied to, and where it came from.
        assert_eq!(f.b.paths(), ["/1.copy", "/2.copy", "/3.copy"]);
        assert_eq!(f.a.paths(), ["/1", "/2", "/3"]);
    }
}

#[tokio::test]
async fn removing_a_transfer_that_is_gone_or_still_going_changes_nothing() {
    let f = fixture(1);
    let ids = three_finished(&f).await;
    f.queue.remove(ids[1]).unwrap();
    // A second click on the same row, and one nobody ever had.
    assert!(matches!(f.queue.remove(ids[1]), Err(Error::NotFound(_))));
    assert!(matches!(f.queue.remove(999_999), Err(Error::NotFound(_))));
    assert_eq!(listed(&f), [ids[0], ids[2]]);
    // One that is going on is stopped with Cancel, never taken off the list.
    f.a.put("/slow", &vec![1; CHUNK * 40], 1);
    f.a.set_delay(Duration::from_millis(5));
    let going = f.add("/slow", "/slow.copy", Overwrite);
    f.until(going, |s| s.bytes > 0).await;
    assert!(matches!(f.queue.remove(going), Err(Error::Invalid(_))));
    assert!(listed(&f).contains(&going));
    assert!(!f.queue.status(going).unwrap().state.is_over());
    // Changes meanwhile don't move what the others are: removal goes by the job, never by its place in the list.
    f.queue.remove(ids[0]).unwrap();
    assert_eq!(listed(&f), [ids[2], going]);
    f.queue.cancel(going).unwrap();
    assert_eq!(f.over(going).await.state, JobState::Cancelled);
}

#[tokio::test]
async fn clearing_completed_transfers_keeps_failed_ones_with_what_they_left() {
    let f = fixture(1);
    let dir = TempDir::new();
    let (failed, _, _) = left_half_written(&f, &dir).await;
    let left = || std::fs::read_dir(&dir.0).unwrap().count();
    f.a.put("/ok", b"x", 1);
    let done = f.copy("/ok", "/ok.copy", Overwrite).await.id;
    f.queue.clear_done();
    // Only the one that finished well went: the failed one can still be tried again, from what it wrote.
    assert_eq!(listed(&f), [failed]);
    assert_eq!(left(), 1);
    assert!(matches!(f.queue.remove(done), Err(Error::NotFound(_))));
    // Its own row taken away: what it left goes with it.
    f.queue.remove(failed).unwrap();
    assert!(listed(&f).is_empty());
    tokio::time::timeout(Duration::from_secs(5), async {
        while left() > 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn an_edit_counts_as_unsent_only_while_a_save_is_not_on_the_server() {
    let f = fixture(1);
    let dir = TempDir::new();
    let all = UnsentEdits::new();
    f.a.put("/one", b"1", 1);
    f.a.put("/two", b"2", 1);
    let mut one = EditSession::open(f.a.clone(), "/one", &dir.0, &Cancel::new()).await.unwrap().counted(&all);
    let mut two = EditSession::open(f.a.clone(), "/two", &dir.0, &Cancel::new()).await.unwrap().counted(&all);
    assert_eq!(all.count(), 0, "opened, nothing changed yet");
    // A save that is sent goes off the count once it is on the server.
    std::fs::write(one.local_path(), b"1!").unwrap();
    assert_eq!(one.check().await, None);
    assert_eq!(all.count(), 1, "saved, not sent yet");
    assert_eq!(one.check().await, Some(EditEvent::Uploaded));
    assert_eq!(all.count(), 0);
    // One the server changed meanwhile isn't sent, and stays on the count until it is.
    f.a.put("/two", b"theirs", 77);
    std::fs::write(two.local_path(), b"2!").unwrap();
    two.check().await;
    assert_eq!(two.check().await, Some(EditEvent::ChangedOnServer));
    std::fs::write(one.local_path(), b"1!!").unwrap();
    one.check().await;
    assert_eq!(all.count(), 2);
    two.upload().await.unwrap();
    assert_eq!(all.count(), 1);
    // A session that ends takes its part with it.
    drop(one);
    assert_eq!(all.count(), 0);
    drop(two);
    assert_eq!(all.count(), 0);
}
