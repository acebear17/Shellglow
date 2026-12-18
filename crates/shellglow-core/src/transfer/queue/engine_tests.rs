// SPDX-License-Identifier: GPL-3.0-only
//! What the engine promises beyond copying: nothing lost, nothing that isn't its own touched, limits kept, and
//! jobs that outlive a restart. The places stage their writes, as every real one does.

use super::*;
use crate::access::clock::ManualClock;
use crate::fs::{BoxFuture, Capability, EntryKind};
use crate::transfer::local::{LocalFs, partial_path};
use crate::transfer::testing::{MemFs, TempDir};
use crate::transfer::verify::Algorithm;

struct Fixture {
    a: Arc<MemFs>,
    b: Arc<MemFs>,
    queue: TransferQueue,
}

fn fixture() -> Fixture {
    let (a, b) = (Arc::new(MemFs::new("a")), Arc::new(MemFs::new("b")));
    a.stage_writes();
    b.stage_writes();
    Fixture { a, b, queue: TransferQueue::new(4, Handle::current()) }
}

fn bytes(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i % 251) as u8).collect()
}

impl Fixture {
    fn request(&self, path: &str, policy: ConflictPolicy) -> TransferRequest {
        TransferRequest {
            from: self.a.clone(),
            from_path: path.into(),
            to: self.b.clone(),
            to_path: path.into(),
            policy,
            preserve_dates: true,
        }
    }
    fn add(&self, path: &str, policy: ConflictPolicy, options: JobOptions) -> JobId {
        self.queue.add_with(self.request(path, policy), options)
    }
    fn kept(&self) -> JobOptions {
        let ends = (EndpointRef::new("mem", "a", &*self.a), EndpointRef::new("mem", "b", &*self.b));
        JobOptions { endpoints: Some(ends), ..JobOptions::default() }
    }
}

async fn until(queue: &TransferQueue, id: JobId, done: impl Fn(&JobStatus) -> bool) -> JobStatus {
    let mut events = queue.subscribe();
    let mut last = None;
    for _ in 0..4_000 {
        let status = queue.status(id).unwrap();
        if done(&status) {
            return status;
        }
        last = Some(status);
        let _ = tokio::time::timeout(Duration::from_millis(10), events.recv()).await;
    }
    panic!("never came about: {last:?}");
}

async fn over(queue: &TransferQueue, id: JobId) -> JobStatus {
    until(queue, id, |s| s.state.is_over()).await
}

async fn in_state(queue: &TransferQueue, id: JobId, state: JobState) -> JobStatus {
    until(queue, id, |s| s.state == state).await
}

fn checked(verify: VerifyPolicy) -> JobOptions {
    JobOptions { verify, ..JobOptions::default() }
}

// ---- nothing lost ----

#[tokio::test]
async fn a_failed_transfer_leaves_what_was_there_before() {
    let f = fixture();
    f.a.put("/f", &bytes(900_000), 2);
    f.b.put("/f", b"the old and valid one", 1);
    f.b.fail_writes_after(Some(300_000));
    let s = over(&f.queue, f.add("/f", ConflictPolicy::Overwrite, JobOptions::default())).await;
    assert_eq!(s.state, JobState::Failed);
    assert_eq!(f.b.get("/f").unwrap(), b"the old and valid one");
    // What could be continued stays until it is tidied away; then only that goes.
    assert!(f.b.has_partial("/f"));
    f.queue.remove_partial(s.id).await.unwrap();
    assert!(!f.b.has_partial("/f"));
    assert_eq!(f.b.get("/f").unwrap(), b"the old and valid one");
}

#[tokio::test]
async fn cancelling_never_removes_a_file_of_someone_else() {
    let f = fixture();
    f.a.put("/f", &bytes(2_000_000), 2);
    f.a.set_delay(Duration::from_millis(30));
    let id = f.add("/f", ConflictPolicy::Ask, JobOptions::default());
    until(&f.queue, id, |s| s.bytes > 0).await;
    // Somebody else puts a file there while the new one is still being written beside it.
    f.b.put("/f", b"not ours", 9);
    f.queue.cancel(id).unwrap();
    assert_eq!(over(&f.queue, id).await.state, JobState::Cancelled);
    assert_eq!(f.b.get("/f").unwrap(), b"not ours");
    assert!(!f.b.has_partial("/f"));
    f.queue.clear_finished();
    assert_eq!(f.b.get("/f").unwrap(), b"not ours");
}

#[tokio::test]
async fn cancelling_in_every_phase_ends_cleanly() {
    // Waiting for its turn.
    let f = fixture();
    f.a.put("/f", &bytes(2_000_000), 2);
    f.queue.pause_all();
    let id = f.add("/f", ConflictPolicy::Ask, JobOptions::default());
    f.queue.cancel(id).unwrap();
    assert_eq!(over(&f.queue, id).await.state, JobState::Cancelled);
    f.queue.resume_all();
    // Asking about a conflict.
    f.b.put("/f", b"old", 1);
    let id = f.add("/f", ConflictPolicy::Ask, JobOptions::default());
    in_state(&f.queue, id, JobState::AwaitingConflictResolution).await;
    f.queue.cancel(id).unwrap();
    assert_eq!(over(&f.queue, id).await.state, JobState::Cancelled);
    assert!(f.queue.conflicts().is_empty());
    // Checking the copy.
    f.b.set_delay(Duration::from_millis(40));
    let id = f.add("/f", ConflictPolicy::Overwrite, checked(VerifyPolicy::Always));
    in_state(&f.queue, id, JobState::Verifying).await;
    f.queue.cancel(id).unwrap();
    assert_eq!(over(&f.queue, id).await.state, JobState::Cancelled);
    assert_eq!(f.b.get("/f").unwrap(), b"old", "it was not in place yet");
    assert!(f.b.open_readers().is_empty(), "and nothing is left open");
    assert!(!f.b.has_partial("/f"));
    // Waiting to try again.
    f.a.put("/g", b"x", 1);
    f.a.fail_reads_after(Some(0));
    let retry = RetryPolicy { attempts: 5, base: Duration::from_secs(600), ..RetryPolicy::default() };
    let id = f.add("/g", ConflictPolicy::Ask, JobOptions { retry: Some(retry), ..JobOptions::default() });
    until(&f.queue, id, |s| s.next_try.is_some()).await;
    f.queue.cancel(id).unwrap();
    assert_eq!(over(&f.queue, id).await.state, JobState::Cancelled);
    assert_eq!(f.b.get("/g"), None);
}

#[tokio::test]
async fn a_destination_that_changes_meanwhile_is_not_replaced() {
    let f = fixture();
    f.a.put("/f", &bytes(1_500_000), 2);
    f.b.put("/f", b"agreed to replace", 1);
    f.a.set_delay(Duration::from_millis(30));
    let id = f.add("/f", ConflictPolicy::Overwrite, JobOptions::default());
    until(&f.queue, id, |s| s.bytes > 0).await;
    f.b.put("/f", b"saved by someone meanwhile", 5);
    let s = over(&f.queue, id).await;
    assert_eq!(s.state, JobState::Failed);
    assert!(s.error.unwrap().contains("changed while"));
    assert_eq!(f.b.get("/f").unwrap(), b"saved by someone meanwhile");
    assert!(!f.b.has_partial("/f"));
}

#[tokio::test]
async fn a_source_that_changes_meanwhile_is_not_put_in_place() {
    let f = fixture();
    f.a.put("/f", &bytes(1_500_000), 2);
    f.b.put("/f", b"old", 1);
    f.a.set_delay(Duration::from_millis(30));
    let id = f.add("/f", ConflictPolicy::Overwrite, JobOptions::default());
    until(&f.queue, id, |s| s.bytes > 0).await;
    f.a.put("/f", &vec![7; 1_500_000], 3);
    let s = over(&f.queue, id).await;
    assert_eq!(s.state, JobState::Failed, "half of one and half of the other");
    assert_eq!(f.b.get("/f").unwrap(), b"old");
}

#[tokio::test]
async fn only_the_version_that_was_looked_at_may_be_replaced() {
    let f = fixture();
    f.a.put("/f", b"new", 5);
    f.b.put("/f", b"old", 1);
    let seen = f.b.version("/f").await.unwrap();
    let options = || JobOptions { expected_destination: Some(seen.clone()), ..JobOptions::default() };
    f.b.put("/f", b"edited", 2);
    let s = over(&f.queue, f.add("/f", ConflictPolicy::Overwrite, options())).await;
    assert_eq!(s.state, JobState::Failed);
    assert_eq!(f.b.get("/f").unwrap(), b"edited");
    f.b.put("/f", b"old", 1);
    let s = over(&f.queue, f.add("/f", ConflictPolicy::Overwrite, options())).await;
    assert_eq!(s.state, JobState::Completed);
    assert_eq!(f.b.get("/f").unwrap(), b"new");
}

#[tokio::test]
async fn cancelling_while_a_file_is_put_in_place_lets_it_end() {
    let f = fixture();
    f.a.put("/f", b"new", 5);
    f.b.put("/f", b"old", 1);
    let (started, release) = f.b.hold_finish();
    let id = f.add("/f", ConflictPolicy::Overwrite, JobOptions::default());
    started.notified().await;
    assert_eq!(f.queue.status(id).unwrap().state, JobState::Finalising);
    f.queue.cancel(id).unwrap();
    tokio::time::sleep(Duration::from_millis(20)).await;
    release.notify_one();
    over(&f.queue, id).await;
    assert_eq!(f.b.get("/f").unwrap(), b"new", "whole, never half of each");
}

#[tokio::test]
async fn two_jobs_never_write_one_file_at_once() {
    let f = fixture();
    f.a.put("/f", &bytes(1_000_000), 1);
    f.a.set_delay(Duration::from_millis(30));
    let (started, release) = f.b.hold_finish();
    let first = f.add("/f", ConflictPolicy::Overwrite, JobOptions::default());
    // Whole, and about to be put in place: it stays there until it is let go on.
    started.notified().await;
    let second = over(&f.queue, f.add("/f", ConflictPolicy::Overwrite, JobOptions::default())).await;
    assert_eq!(second.state, JobState::Failed);
    assert_eq!(f.queue.status(first).unwrap().state, JobState::Finalising);
    f.queue.clear_finished();
    assert!(f.b.has_partial("/f"), "the second one's end took nothing from the first");
    release.notify_one();
    assert_eq!(over(&f.queue, first).await.state, JobState::Completed);
    assert_eq!(f.b.get("/f").unwrap(), bytes(1_000_000));
}

// ---- checking ----

#[tokio::test]
async fn copies_are_read_back_and_hashed_when_asked() {
    let f = fixture();
    f.a.put("/d/one", &bytes(700_000), 1);
    f.a.put("/d/empty", b"", 1);
    let s = over(&f.queue, f.add("/d", ConflictPolicy::Ask, checked(VerifyPolicy::Always))).await;
    assert_eq!(s.state, JobState::Completed, "{:?}", s.error);
    assert_eq!(s.verification, VerificationCounts { verified: 2, ..VerificationCounts::default() });
    for r in &f.queue.results(s.id).unwrap() {
        let hashed = matches!(
            r.verification,
            Some(Verification::Verified { algorithm: Algorithm::Sha256, independent: true, .. })
        );
        assert!(hashed, "{r:?}");
    }
    assert!(f.a.open_readers().is_empty() && f.b.open_readers().is_empty());
}

#[tokio::test]
async fn policy_raises_the_checking_and_a_bad_copy_fails_and_is_made_again() {
    let f = fixture();
    f.a.put("/f", &bytes(600_000), 1);
    let strict = TransferPolicy { minimum_verification: VerifyPolicy::Always, ..TransferPolicy::default() };
    f.queue.set_policy(strict);
    f.b.put("/f", b"the old and valid one", 1);
    f.b.set_delay(Duration::from_millis(40));
    let id = f.add("/f", ConflictPolicy::Overwrite, JobOptions::default());
    in_state(&f.queue, id, JobState::Verifying).await;
    // The disk spoils it: the same length, other bytes.
    f.b.put(&partial_path("/f"), &vec![1; 600_000], 1);
    let s = over(&f.queue, id).await;
    assert_eq!((s.state, s.verification.failed), (JobState::Failed, 1));
    assert!(s.error.unwrap().contains("was not put in place"));
    assert_eq!(f.b.get("/f").unwrap(), b"the old and valid one", "found out before it was replaced");
    assert!(!f.b.has_partial("/f"));
    f.b.set_delay(Duration::ZERO);
    f.queue.retry(id).unwrap();
    let s = over(&f.queue, id).await;
    assert_eq!(s.state, JobState::Completed, "{:?}", s.error);
    assert_eq!(f.b.get("/f").unwrap(), bytes(600_000));
}

#[tokio::test]
async fn a_resumed_copy_is_hashed_from_its_start() {
    let f = fixture();
    f.a.put("/f", &bytes(1_200_000), 1);
    f.b.fail_writes_after(Some(800_000));
    let id = f.add("/f", ConflictPolicy::Ask, checked(VerifyPolicy::Always));
    assert_eq!(over(&f.queue, id).await.state, JobState::Failed);
    f.b.fail_writes_after(None);
    f.queue.retry(id).unwrap();
    let s = over(&f.queue, id).await;
    assert_eq!((s.state, s.verification.verified, s.bytes), (JobState::Completed, 1, 1_200_000));
    assert_eq!(f.b.get("/f").unwrap(), bytes(1_200_000));
}

// ---- moving ----

#[tokio::test]
async fn a_move_removes_the_source_only_after_the_copy_passed() {
    let f = fixture();
    let moving = |verify| JobOptions { move_source: true, verify, ..JobOptions::default() };
    f.a.put("/ok", &bytes(10), 1);
    let s = over(&f.queue, f.add("/ok", ConflictPolicy::Ask, moving(VerifyPolicy::Always))).await;
    assert_eq!(s.state, JobState::Completed, "{:?}", s.error);
    assert_eq!((f.a.get("/ok"), f.b.get("/ok").unwrap()), (None, bytes(10)));

    f.a.put("/bad", &bytes(300_000), 1);
    f.b.set_delay(Duration::from_millis(40));
    let id = f.add("/bad", ConflictPolicy::Ask, moving(VerifyPolicy::Always));
    in_state(&f.queue, id, JobState::Verifying).await;
    f.b.put(&partial_path("/bad"), &vec![1; 300_000], 1);
    assert_eq!(over(&f.queue, id).await.state, JobState::Failed);
    assert_eq!(f.a.get("/bad").unwrap(), bytes(300_000), "the only good copy");
    f.b.set_delay(Duration::ZERO);

    // Not allowed to remove anything on servers: held before it starts.
    f.a.put("/held", b"x", 1);
    f.queue.set_policy(TransferPolicy { allow_remote_delete: false, ..TransferPolicy::default() });
    let id = f.add("/held", ConflictPolicy::Ask, moving(VerifyPolicy::Never));
    in_state(&f.queue, id, JobState::AwaitingPolicyApproval).await;
    assert_eq!((f.a.get("/held").unwrap(), f.b.get("/held")), (b"x".to_vec(), None));
}

/// Another file takes the checked copy's place right before it is put there: it isn't the copy that passed.
#[tokio::test]
async fn a_move_keeps_its_source_when_another_file_took_the_checked_copy_s_place() {
    let f = fixture();
    f.a.put("/f", &bytes(300_000), 1);
    f.b.put("/f", b"old", 1);
    let (reached, go) = f.b.hold_finish();
    let options = JobOptions { move_source: true, verify: VerifyPolicy::Always, ..JobOptions::default() };
    let id = f.add("/f", ConflictPolicy::Overwrite, options);
    reached.notified().await;
    f.b.put(&partial_path("/f"), &vec![1; 300_000], 99);
    go.notify_one();
    f.b.release_finish();
    over(&f.queue, id).await;
    assert_eq!(f.a.get("/f"), Some(bytes(300_000)), "the only good copy");
}

// ---- going on ----

/// A job for `path` that stopped half-way, whose source is another file by now, and which asks what to do.
async fn half_done(f: &Fixture, path: &str) -> JobId {
    let options = JobOptions { ask_before_restart: 100_000, ..JobOptions::default() };
    f.a.put(path, &bytes(1_000_000), 1);
    f.b.fail_writes_after(Some(600_000));
    let id = f.add(path, ConflictPolicy::Ask, options);
    assert_eq!(over(&f.queue, id).await.state, JobState::Failed);
    f.b.fail_writes_after(None);
    f.a.put(path, &vec![9; 1_000_000], 2);
    f.queue.retry(id).unwrap();
    in_state(&f.queue, id, JobState::AwaitingConflictResolution).await;
    let q = f.queue.resume_questions().pop().unwrap();
    assert_eq!((q.job, &q.problem, q.kept > 0), (id, &ResumeProblem::SourceChanged, true));
    id
}

#[tokio::test]
async fn starting_a_big_file_over_is_asked_about() {
    let f = fixture();
    let id = half_done(&f, "/restart").await;
    f.queue.answer_resume(id, ResumeChoice::Restart).unwrap();
    assert_eq!(over(&f.queue, id).await.state, JobState::Completed);
    assert_eq!(f.b.get("/restart").unwrap(), vec![9; 1_000_000]);

    let id = half_done(&f, "/rename.txt").await;
    f.queue.answer_resume(id, ResumeChoice::Rename).unwrap();
    assert_eq!(over(&f.queue, id).await.state, JobState::Completed);
    assert_eq!(f.b.get("/rename (1).txt").unwrap(), vec![9; 1_000_000]);

    let id = half_done(&f, "/skip").await;
    f.queue.answer_resume(id, ResumeChoice::Skip).unwrap();
    assert_eq!(over(&f.queue, id).await.state, JobState::Skipped);

    let id = half_done(&f, "/cancel").await;
    f.queue.answer_resume(id, ResumeChoice::Cancel).unwrap();
    assert_eq!(over(&f.queue, id).await.state, JobState::Cancelled);
    assert_eq!(f.b.get("/cancel"), None);
}

#[tokio::test(start_paused = true)]
async fn lost_connections_are_tried_again_and_refusals_are_not() {
    let f = fixture();
    f.a.put("/f", &bytes(1_000_000), 1);
    f.a.fail_reads_after(Some(600_000));
    let retry = RetryPolicy { attempts: 3, base: Duration::from_secs(10), ..RetryPolicy::default() };
    f.queue.set_retry(retry);
    let id = f.add("/f", ConflictPolicy::Ask, JobOptions::default());
    let waiting = until(&f.queue, id, |s| s.next_try.is_some()).await;
    assert_eq!((waiting.state, waiting.attempts), (JobState::Queued, 1));
    f.a.fail_reads_after(None);
    let s = over(&f.queue, id).await;
    assert_eq!((s.state, s.attempts), (JobState::Completed, 2));
    assert_eq!(f.b.get("/f").unwrap(), bytes(1_000_000));

    f.a.put("/g", b"never", 1);
    f.a.fail_reads_after(Some(0));
    let s = over(&f.queue, f.add("/g", ConflictPolicy::Ask, JobOptions::default())).await;
    assert_eq!((s.state, s.attempts), (JobState::Failed, 3), "no more tries than asked for");
    let s = over(&f.queue, f.add("/not there", ConflictPolicy::Ask, JobOptions::default())).await;
    assert_eq!((s.state, s.attempts), (JobState::Failed, 1), "another try can't help");
    assert_eq!(retry.delay(2), Duration::from_secs(10));
    assert_eq!(retry.delay(4), Duration::from_secs(40));
    assert_eq!(retry.delay(99), retry.longest);
}

// ---- order and limits ----

#[tokio::test]
async fn jobs_are_reordered_filtered_and_counted() {
    let f = fixture();
    f.queue.pause_all();
    let mut ids = Vec::new();
    for path in ["/one", "/two", "/three"] {
        f.a.put(path, b"xyz", 1);
        ids.push(f.add(path, ConflictPolicy::Ask, JobOptions::default()));
    }
    assert!(f.queue.jobs().iter().all(|s| s.state == JobState::Paused));
    f.queue.move_to(ids[2], 0).unwrap();
    f.queue.set_priority(ids[1], 5).unwrap();
    let all = f.queue.jobs_matching(&JobFilter::default());
    assert_eq!(all.iter().map(|s| s.id).collect::<Vec<_>>(), [ids[2], ids[0], ids[1]]);
    let filter = JobFilter { text: "TW".into(), ..JobFilter::default() };
    assert_eq!(f.queue.jobs_matching(&filter).len(), 1);
    f.queue.resume_all();
    for id in &ids {
        over(&f.queue, *id).await;
    }
    let stats = f.queue.statistics();
    assert_eq!((stats.jobs["completed"], stats.bytes, stats.files_done), (3, 9, 3));
    assert_eq!((stats.files_remaining, stats.eta), (0, None));
}

#[tokio::test]
async fn one_server_is_never_asked_for_more_than_its_share() {
    let f = fixture();
    for n in 0..12 {
        f.a.put(&format!("/d/{n}"), &bytes(1_000), 1);
    }
    f.a.set_delay(Duration::from_millis(3));
    f.queue.set_parallel(8);
    f.queue.set_concurrency(2, HashMap::new());
    let s = over(&f.queue, f.add("/d", ConflictPolicy::Ask, JobOptions::default())).await;
    assert_eq!((s.state, s.files_done), (JobState::Completed, 12));
    assert!(f.a.most_active_reads() <= 2, "{}", f.a.most_active_reads());
    // Policy has the last word, also over what the person set.
    f.queue.set_policy(TransferPolicy { max_parallel: 1, ..TransferPolicy::default() });
    assert_eq!(f.queue.concurrency().total, 1);
}

#[tokio::test(start_paused = true)]
async fn a_job_goes_no_faster_than_it_may() {
    let f = fixture();
    f.a.put("/f", &bytes(2_000_000), 1);
    f.queue.set_bandwidth(Bandwidth { total: 400_000, ..Bandwidth::default() });
    let start = Instant::now();
    over(&f.queue, f.add("/f", ConflictPolicy::Ask, JobOptions::default())).await;
    let took = start.elapsed().as_secs_f64();
    assert!((4.0..6.0).contains(&took), "{took}");
    let policy = Bandwidth { total: 100_000, ..Bandwidth::default() };
    f.queue.set_policy(TransferPolicy { bandwidth: policy, ..TransferPolicy::default() });
    assert_eq!(f.queue.bandwidth().total, 100_000, "the tighter of the two");
}

// ---- policy ----

#[tokio::test]
async fn policy_holds_running_jobs_and_lets_them_go_on() {
    let f = fixture();
    f.a.put("/f", &bytes(3_000_000), 1);
    f.a.set_delay(Duration::from_millis(20));
    let id = f.add("/f", ConflictPolicy::Ask, JobOptions::default());
    until(&f.queue, id, |s| s.bytes > 0).await;
    f.queue.set_policy(TransferPolicy { allow_remote_to_remote: false, ..TransferPolicy::default() });
    let held = in_state(&f.queue, id, JobState::AwaitingPolicyApproval).await;
    assert!(held.error.unwrap().contains("policy"));
    tokio::time::sleep(Duration::from_millis(60)).await;
    let there = f.queue.status(id).unwrap().bytes;
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert_eq!(f.queue.status(id).unwrap().bytes, there, "nothing moves while it is held");
    f.queue.set_policy(TransferPolicy::default());
    assert_eq!(over(&f.queue, id).await.state, JobState::Completed);
    assert_eq!(f.b.get("/f").unwrap(), bytes(3_000_000));
}

// ---- time ----

#[tokio::test]
async fn jobs_start_at_their_time_and_after_others() {
    let f = fixture();
    f.queue.with_clock(Arc::new(ManualClock::new(1_000)));
    for path in ["/first", "/then", "/last", "/later"] {
        f.a.put(path, b"x", 1);
    }
    let start = |start| JobOptions { start, ..JobOptions::default() };
    f.queue.pause_all();
    let first = f.add("/first", ConflictPolicy::Ask, JobOptions::default());
    let then = f.add("/then", ConflictPolicy::Ask, start(Start::After(first)));
    let last = f.add("/last", ConflictPolicy::Ask, start(Start::AfterQueue));
    let later = f.add("/later", ConflictPolicy::Ask, start(Start::At(50_000)));
    for id in [then, last, later] {
        f.queue.resume(id).unwrap();
    }
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(f.b.get("/then"), None);
    assert_eq!(f.queue.status(then).unwrap().state, JobState::Queued);
    assert_eq!(f.queue.status(later).unwrap().starts_at, Some(50_000));
    f.queue.resume(first).unwrap();
    for id in [first, then, last] {
        assert_eq!(over(&f.queue, id).await.state, JobState::Completed);
    }
    f.queue.cancel(later).unwrap();
    assert_eq!(over(&f.queue, later).await.state, JobState::Cancelled);
    assert_eq!(f.b.get("/later"), None);
}

// ---- restarts ----

/// Opens places again, or says someone has to sign in first.
struct Places(Vec<Arc<MemFs>>, bool);

impl EndpointResolver for Places {
    fn resolve<'a>(&'a self, place: &'a EndpointRef) -> BoxFuture<'a, Result<Arc<dyn FileSystem>>> {
        Box::pin(async move {
            if !self.1 {
                return Err(Error::Auth("sign in first".into()));
            }
            let found = self.0.iter().find(|p| p.label() == place.key);
            found.map(|p| p.clone() as Arc<dyn FileSystem>).ok_or_else(|| Error::NotFound(place.key.clone()))
        })
    }
}

fn places(f: &Fixture) -> Arc<Places> {
    Arc::new(Places(vec![f.a.clone(), f.b.clone()], true))
}

/// Runs a transfer and keeps the queue's file and the half-written copy as a crash would leave them.
async fn interrupted(f: &Fixture, dir: &TempDir, options: JobOptions) -> JobId {
    let store = QueueStore::open(&dir.0.join("live").join("transfers.db")).unwrap();
    f.queue.restore(store, places(f), true).unwrap();
    f.a.put("/f", &bytes(3_000_000), 1);
    f.a.set_delay(Duration::from_millis(30));
    let id = f.add("/f", ConflictPolicy::Ask, options);
    until(&f.queue, id, |s| s.bytes > 600_000).await;
    f.queue.inner.store.get().unwrap().flush().unwrap();
    std::fs::create_dir_all(dir.0.join("crash")).unwrap();
    for name in ["transfers.db", "transfers.db-wal"] {
        let live = dir.0.join("live").join(name);
        if live.exists() {
            std::fs::copy(live, dir.0.join("crash").join(name)).unwrap();
        }
    }
    let sent = f.b.get(&partial_path("/f")).unwrap();
    f.queue.cancel(id).unwrap();
    over(&f.queue, id).await;
    f.b.put(&partial_path("/f"), &sent, 0);
    f.a.set_delay(Duration::ZERO);
    id
}

fn after_crash(dir: &TempDir) -> QueueStore {
    QueueStore::open(&dir.0.join("crash").join("transfers.db")).unwrap()
}

#[tokio::test]
async fn a_transfer_goes_on_after_a_crash_where_it_was() {
    let f = fixture();
    let dir = TempDir::new();
    let options = JobOptions { verify: VerifyPolicy::Always, ..f.kept() };
    let id = interrupted(&f, &dir, options).await;
    let queue = TransferQueue::new(2, Handle::current());
    let report = queue.restore(after_crash(&dir), places(&f), false).unwrap();
    assert_eq!((report.jobs, report.problems), (vec![id], vec![]));
    let s = queue.status(id).unwrap();
    assert_eq!((s.state, s.from.as_str(), s.total_bytes), (JobState::Interrupted, "/f", 3_000_000));
    // It continues rather than starts over: less than the whole file can be written now.
    f.b.fail_writes_after(Some(2_500_000));
    queue.resume(id).unwrap();
    let s = over(&queue, id).await;
    assert_eq!(
        (s.state, s.bytes, s.verification.verified),
        (JobState::Completed, 3_000_000, 1),
        "{:?}",
        s.error
    );
    assert_eq!(f.b.get("/f").unwrap(), bytes(3_000_000));
    assert!(queue.add(f.request("/f", ConflictPolicy::Skip)) > id, "numbers are never used twice");
    assert_eq!(queue.history("/f", 10).unwrap().first().unwrap().state, "completed");
}

#[tokio::test]
async fn what_was_put_in_place_just_before_a_crash_is_not_asked_about() {
    let f = fixture();
    let dir = TempDir::new();
    let id = interrupted(&f, &dir, f.kept()).await;
    f.b.remove(&partial_path("/f"), false).await.unwrap();
    f.b.put("/f", &bytes(3_000_000), 1);
    let queue = TransferQueue::new(2, Handle::current());
    queue.restore(after_crash(&dir), places(&f), true).unwrap();
    assert_eq!(over(&queue, id).await.state, JobState::Completed);
    assert!(queue.conflicts().is_empty());
}

#[tokio::test]
async fn a_file_put_there_while_the_app_was_closed_is_asked_about() {
    let f = fixture();
    let dir = TempDir::new();
    let id = interrupted(&f, &dir, f.kept()).await;
    f.b.put("/f", b"someone else's", 7);
    let queue = TransferQueue::new(2, Handle::current());
    queue.restore(after_crash(&dir), places(&f), true).unwrap();
    in_state(&queue, id, JobState::AwaitingConflictResolution).await;
    queue.cancel(id).unwrap();
    over(&queue, id).await;
    assert_eq!(f.b.get("/f").unwrap(), b"someone else's");
}

#[tokio::test]
async fn another_server_under_the_same_name_gets_nothing_until_a_person_agrees() {
    let f = fixture();
    let dir = TempDir::new();
    let id = interrupted(&f, &dir, f.kept()).await;
    let other = Arc::new(f.b.rekeyed("another key", "b"));
    let queue = TransferQueue::new(2, Handle::current());
    queue.restore(after_crash(&dir), Arc::new(Places(vec![f.a.clone(), other], true)), true).unwrap();
    let s = until(&queue, id, |s| s.error.is_some()).await;
    assert_eq!(s.state, JobState::Interrupted);
    assert!(s.error.unwrap().contains("not the same server"));
    assert_eq!(f.b.get("/f"), None);
    queue.resume_anyway(id).unwrap();
    assert_eq!(over(&queue, id).await.state, JobState::Completed);
}

#[tokio::test]
async fn signing_in_is_waited_for_and_an_interrupted_job_can_be_dropped() {
    let f = fixture();
    let dir = TempDir::new();
    let id = interrupted(&f, &dir, f.kept()).await;
    let queue = TransferQueue::new(2, Handle::current());
    queue.restore(after_crash(&dir), Arc::new(Places(vec![], false)), true).unwrap();
    in_state(&queue, id, JobState::AwaitingAuthentication).await;
    queue.cancel(id).unwrap();
    assert!(queue.status(id).is_err());
    assert!(f.b.has_partial("/f"), "left, as its place is not open");
    let store = queue.inner.store.get().unwrap();
    assert!(store.unfinished().unwrap().0.is_empty(), "and it does not come back");
}

#[tokio::test]
async fn leftovers_of_a_restored_job_are_removed_on_request() {
    let f = fixture();
    let dir = TempDir::new();
    let id = interrupted(&f, &dir, f.kept()).await;
    f.b.put("/f", b"whole, and someone else's", 4);
    let queue = TransferQueue::new(2, Handle::current());
    queue.restore(after_crash(&dir), places(&f), false).unwrap();
    assert_eq!(queue.remove_restored_partials(id).await.unwrap(), 1);
    assert!(!f.b.has_partial("/f"));
    assert_eq!(f.b.get("/f").unwrap(), b"whole, and someone else's");
}

#[tokio::test]
async fn policy_applies_to_restored_jobs_and_can_forbid_keeping_them() {
    let f = fixture();
    let dir = TempDir::new();
    let id = interrupted(&f, &dir, f.kept()).await;
    let queue = TransferQueue::new(2, Handle::current());
    let no_downloads = TransferPolicy { allow_download: false, ..TransferPolicy::default() };
    queue.set_policy(no_downloads.clone());
    queue.restore(after_crash(&dir), places(&f), true).unwrap();
    in_state(&queue, id, JobState::AwaitingPolicyApproval).await;
    assert_eq!(f.b.get("/f"), None);
    // No longer allowed on disk: gone from there at once.
    queue.set_policy(TransferPolicy { allow_persistence: false, ..no_downloads });
    assert!(queue.inner.store.get().unwrap().unfinished().unwrap().0.is_empty());
    queue.cancel(id).unwrap();
    over(&queue, id).await;
}

// ---- many, long and odd ----

#[tokio::test]
async fn thousands_of_small_files_all_arrive() {
    let f = fixture();
    for n in 0..5_000 {
        f.a.put(&format!("/d/{}/ünï ☃ {n}", n % 50), n.to_string().as_bytes(), 1);
    }
    let s = over(&f.queue, f.add("/d", ConflictPolicy::Ask, JobOptions::default())).await;
    assert_eq!((s.state, s.files_done), (JobState::Completed, 5_000));
    assert_eq!(f.b.get("/d/49/ünï ☃ 4999").unwrap(), b"4999");
    assert!(!f.b.paths().iter().any(|p| p.contains("shellglow-part")));
}

/// Files that exist only as numbers, so a size no test machine could hold is still copied byte by byte.
struct Vast {
    size: u64,
    written: AtomicU64,
    wrong: AtomicBool,
}

impl Vast {
    fn new(size: u64) -> Arc<Self> {
        Arc::new(Self { size, written: AtomicU64::new(0), wrong: AtomicBool::new(false) })
    }
    /// What the bytes from `offset` are: their piece's number, so a piece in the wrong place shows.
    fn at(offset: u64) -> u8 {
        (offset / CHUNK as u64 % 251) as u8
    }
}

impl FileSystem for Vast {
    fn label(&self) -> String {
        "vast".into()
    }
    fn home(&self) -> BoxFuture<'_, Result<String>> {
        Box::pin(async { Ok("/".into()) })
    }
    fn list<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<Vec<Entry>>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn stat<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Entry>> {
        Box::pin(async move {
            let size = if self.size > 0 { self.size } else { self.written.load(Ordering::SeqCst) };
            if size == 0 || path.contains("part") {
                return Err(Error::NotFound(path.into()));
            }
            let name = path.trim_start_matches('/').into();
            Ok(Entry { name, kind: EntryKind::File, size, modified: Some(1), mode: None, owner: None })
        })
    }
    fn read<'a>(&'a self, _: &'a str, offset: u64, len: usize) -> BoxFuture<'a, Result<Vec<u8>>> {
        Box::pin(async move {
            let left = self.size.saturating_sub(offset).min(len as u64);
            Ok(vec![Self::at(offset); usize::try_from(left).unwrap()])
        })
    }
    fn write<'a>(&'a self, _: &'a str, offset: u64, data: &'a [u8]) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let next = self.written.swap(offset + data.len() as u64, Ordering::SeqCst);
            if next != offset || data.first().is_some_and(|b| *b != Self::at(offset)) {
                self.wrong.store(true, Ordering::SeqCst);
            }
            Ok(())
        })
    }
    fn writes_in_place<'a>(&'a self, _: &'a str) -> BoxFuture<'a, bool> {
        Box::pin(async { true })
    }
    fn finish<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }
    fn mkdir<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }
    fn rename<'a>(&'a self, _: &'a str, _: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }
    fn remove<'a>(&'a self, _: &'a str, _: bool) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }
    fn chmod<'a>(&'a self, _: &'a str, _: u32) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }
    fn set_modified<'a>(&'a self, _: &'a str, _: i64) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }
}

#[tokio::test]
async fn a_file_over_four_gigabytes_is_counted_right() {
    let size = (4u64 << 30) + 300_001;
    let (from, to) = (Vast::new(size), Vast::new(0));
    let queue = TransferQueue::new(1, Handle::current());
    let id = queue.add(TransferRequest {
        from,
        from_path: "/big".into(),
        to: to.clone(),
        to_path: "/copy".into(),
        policy: ConflictPolicy::Ask,
        preserve_dates: false,
    });
    let s = over(&queue, id).await;
    assert_eq!((s.state, s.bytes, s.total_bytes), (JobState::Completed, size, size), "{:?}", s.error);
    assert_eq!(to.written.load(Ordering::SeqCst), size);
    assert!(!to.wrong.load(Ordering::SeqCst), "every piece in its place");
}

#[tokio::test]
async fn real_files_with_long_paths_are_moved_and_checked() {
    let dir = TempDir::new();
    let fs: Arc<dyn FileSystem> = Arc::new(LocalFs::default());
    let deep = (0..4).fold(format!("{}/from", dir.path()), |p, n| format!("{p}/{}{n}", "ü".repeat(20)));
    std::fs::create_dir_all(&deep).unwrap();
    std::fs::write(format!("{deep}/a ☃.bin"), bytes(700_000)).unwrap();
    let queue = TransferQueue::new(2, Handle::current());
    let request = TransferRequest {
        from: fs.clone(),
        from_path: format!("{}/from", dir.path()),
        to: fs,
        to_path: format!("{}/to", dir.path()),
        policy: ConflictPolicy::Ask,
        preserve_dates: true,
    };
    let options = JobOptions { move_source: true, verify: VerifyPolicy::Always, ..JobOptions::default() };
    let s = over(&queue, queue.add_with(request, options)).await;
    assert_eq!(s.state, JobState::Completed, "{:?}", s.error);
    let there = deep.replacen("/from", "/to", 1);
    assert_eq!(std::fs::read(format!("{there}/a ☃.bin")).unwrap(), bytes(700_000));
    assert!(!std::path::Path::new(&format!("{deep}/a ☃.bin")).exists());
}

#[tokio::test]
async fn a_full_disk_is_said_before_hours_of_copying() {
    let f = fixture();
    f.a.put("/f", &bytes(17 * 1024 * 1024), 1);
    f.b.put("/f", b"old", 1);
    f.b.set_space(Some(1_000_000));
    let s = over(&f.queue, f.add("/f", ConflictPolicy::Overwrite, JobOptions::default())).await;
    assert_eq!((s.state, s.bytes), (JobState::Failed, 0));
    assert!(s.error.unwrap().contains("not enough room"));
    assert_eq!(f.b.get("/f").unwrap(), b"old");
}

#[tokio::test]
async fn a_server_copies_by_itself_when_it_can() {
    let f = fixture();
    let caps = f.a.capabilities().with([Capability::ServerSideCopy]);
    f.a.set_capabilities(Some(caps));
    f.a.put("/f", &bytes(900_000), 4);
    // Were it read and written here, this would stop it.
    f.a.fail_writes_after(Some(0));
    let mut request = f.request("/f", ConflictPolicy::Ask);
    request.to = f.a.clone();
    request.to_path = "/copy".into();
    let s = over(&f.queue, f.queue.add_with(request, checked(VerifyPolicy::WhenSupported))).await;
    assert_eq!((s.state, s.bytes, s.verification.verified), (JobState::Completed, 900_000, 1));
    assert_eq!(f.a.get("/copy").unwrap(), bytes(900_000));
    assert_eq!(f.a.modified("/copy"), Some(4));
}

// ---- the audit ----

#[derive(Default)]
struct Book(Mutex<Vec<AuditRecord>>);

impl TransferAudit for Book {
    fn record(&self, record: AuditRecord) {
        lock(&self.0).push(record);
    }
}

#[tokio::test]
async fn every_job_is_written_down_without_what_it_holds() {
    let f = fixture();
    let book = Arc::new(Book::default());
    f.queue.audit_to(book.clone());
    f.a.put("/f", b"a very private thing", 1);
    let options = JobOptions { move_source: true, ..JobOptions::default() };
    let id = f.add("/f", ConflictPolicy::Ask, options);
    over(&f.queue, id).await;
    let all = lock(&book.0).clone();
    let actions: Vec<AuditAction> = all.iter().map(|r| r.action).collect();
    use AuditAction as A;
    assert_eq!(actions, [A::Queued, A::Started, A::SourceRemoved, A::Completed]);
    assert!(all.iter().all(|r| r.job == id && r.direction == Direction::Between));
    assert!(!format!("{all:?}").contains("private"));
}

#[tokio::test]
async fn a_file_read_or_written_outside_the_queue_is_written_down_too() {
    let f = fixture();
    let book = Arc::new(Book::default());
    // Nothing is said while no record is kept.
    f.queue.record_outside(Direction::Download, f.a.as_ref(), "/etc/app.conf", "editor", 12, None);
    f.queue.audit_to(book.clone());
    f.queue.record_outside(Direction::Download, f.a.as_ref(), "/etc/app.conf", "editor", 12, None);
    f.queue.record_outside(
        Direction::Upload,
        f.a.as_ref(),
        "/etc/app.conf",
        "editor",
        15,
        Some("refused".into()),
    );
    // Nothing is transferred to or from this computer by its own files.
    f.queue.record_outside(Direction::Upload, &LocalFs::new(), "/home/me/notes.txt", "editor", 3, None);
    let all = lock(&book.0).clone();
    let [read, written] = all.as_slice() else { panic!("two records, not {}", all.len()) };
    let server = f.a.label();
    assert_eq!(
        (read.action, read.direction, read.bytes, read.files, read.failed, read.error.as_deref()),
        (AuditAction::Completed, Direction::Download, 12, 1, 0, None)
    );
    assert_eq!(
        (read.from_label.as_str(), read.from.as_str(), read.to_label.as_str(), read.to.as_str()),
        (server.as_str(), "/etc/app.conf", "Shellglow", "editor")
    );
    assert_eq!(
        (
            written.action,
            written.direction,
            written.bytes,
            written.files,
            written.failed,
            written.error.as_deref()
        ),
        (AuditAction::Failed, Direction::Upload, 15, 0, 1, Some("refused"))
    );
    assert_eq!(
        (written.from_label.as_str(), written.from.as_str(), written.to_label.as_str(), written.to.as_str()),
        ("Shellglow", "editor", server.as_str(), "/etc/app.conf")
    );
    // Each has a number of its own, as a job has.
    assert_ne!(read.job, written.job);
}

// ---- names, links and rights ----

#[tokio::test]
async fn names_that_differ_only_in_capitals_never_overwrite_each_other() {
    let f = fixture();
    f.a.put("/d/Read", b"one", 1);
    f.a.put("/d/read", b"two", 1);
    f.b.ignore_case();
    let s = over(&f.queue, f.add("/d", ConflictPolicy::Overwrite, JobOptions::default())).await;
    assert_eq!((s.state, s.files_done, s.files_failed), (JobState::Failed, 1, 1));
    assert!(s.error.unwrap().contains("capital letters"));
    assert_eq!(f.b.get("/d/Read").unwrap(), b"one");
}

#[cfg(windows)]
#[tokio::test]
async fn names_windows_cannot_hold_fail_alone() {
    let f = fixture();
    let dir = TempDir::new();
    for name in ["con", "ends.", "a:b", "good ü 文件"] {
        f.a.put(&format!("/d/{name}"), b"x", 1);
    }
    let to = format!("{}/d", dir.path().replace('\\', "/"));
    let request = TransferRequest {
        to: Arc::new(LocalFs::new()),
        to_path: to.clone(),
        ..f.request("/d", ConflictPolicy::Ask)
    };
    let s = over(&f.queue, f.queue.add(request)).await;
    assert_eq!((s.state, s.files_done, s.files_failed), (JobState::Failed, 1, 3));
    let there: Vec<_> = std::fs::read_dir(to).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(there, ["good ü 文件"]);
}

/// A link on this computer; `false` where the account may not make one (Windows without developer mode).
fn link(target: &str, at: &str, folder: bool) -> bool {
    #[cfg(unix)]
    let made = {
        let _ = folder;
        std::os::unix::fs::symlink(target, at)
    };
    #[cfg(windows)]
    let made = if folder {
        std::os::windows::fs::symlink_dir(target, at)
    } else {
        std::os::windows::fs::symlink_file(target, at)
    };
    made.is_ok()
}

#[tokio::test]
async fn links_to_files_are_copied_and_links_to_folders_are_not_followed() {
    let f = fixture();
    let dir = TempDir::new();
    let root = dir.path().replace('\\', "/");
    std::fs::create_dir_all(format!("{root}/d/sub")).unwrap();
    std::fs::write(format!("{root}/outside"), b"linked to").unwrap();
    std::fs::write(format!("{root}/d/sub/f"), b"f").unwrap();
    if !link(&format!("{root}/outside"), &format!("{root}/d/file"), false) {
        println!("skipped: this account may not make links");
        return;
    }
    // Back up to itself: following it would never end.
    assert!(link(&format!("{root}/d"), &format!("{root}/d/sub/up"), true));
    let options = JobOptions { move_source: true, ..JobOptions::default() };
    let request = TransferRequest {
        from: Arc::new(LocalFs::new()),
        from_path: format!("{root}/d"),
        ..f.request("/d", ConflictPolicy::Ask)
    };
    let s = over(&f.queue, f.queue.add_with(request, options)).await;
    assert_eq!(s.files_done, 2, "{s:?}");
    assert_eq!(f.b.get("/d/file").unwrap(), b"linked to");
    assert_eq!(f.b.get("/d/sub/f").unwrap(), b"f");
    // A move takes the link, never what it leads to.
    assert_eq!(std::fs::read(format!("{root}/outside")).unwrap(), b"linked to");
}

#[cfg(unix)]
#[tokio::test]
async fn what_may_not_be_read_or_written_fails_alone() {
    use std::os::unix::fs::PermissionsExt;
    let f = fixture();
    let dir = TempDir::new();
    let root = dir.path();
    std::fs::create_dir_all(format!("{root}/d")).unwrap();
    std::fs::write(format!("{root}/d/open"), b"open").unwrap();
    std::fs::write(format!("{root}/d/shut"), b"shut").unwrap();
    let mode =
        |path: &str, mode| std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    mode(&format!("{root}/d/shut"), 0o000);
    if std::fs::read(format!("{root}/d/shut")).is_ok() {
        println!("skipped: this account may read everything");
        return;
    }
    let local: Arc<dyn FileSystem> = Arc::new(LocalFs::new());
    let out = TransferRequest {
        from: local.clone(),
        from_path: format!("{root}/d"),
        ..f.request("/d", ConflictPolicy::Ask)
    };
    let s = over(&f.queue, f.queue.add(out)).await;
    assert_eq!((s.files_done, s.files_failed), (1, 1));
    // Into a folder that may not be written: what is there stays.
    f.a.put("/new", b"new", 1);
    std::fs::create_dir(format!("{root}/kept")).unwrap();
    std::fs::write(format!("{root}/kept/new"), b"old").unwrap();
    mode(&format!("{root}/kept"), 0o500);
    let into = TransferRequest {
        to: local,
        to_path: format!("{root}/kept/new"),
        ..f.request("/new", ConflictPolicy::Overwrite)
    };
    let s = over(&f.queue, f.queue.add(into)).await;
    mode(&format!("{root}/kept"), 0o700);
    assert_eq!(s.state, JobState::Failed);
    assert_eq!(std::fs::read(format!("{root}/kept/new")).unwrap(), b"old");
}

// ---- what is there before, and whose it is ----

#[tokio::test]
async fn a_place_that_writes_in_place_says_that_the_old_file_is_gone() {
    let (a, b) = (Arc::new(MemFs::new("a")), Arc::new(MemFs::new("b")));
    let f = Fixture { a, b, queue: TransferQueue::new(4, Handle::current()) };
    f.a.put("/f", &bytes(600_000), 1);
    f.b.put("/f", b"old", 1);
    f.b.set_delay(Duration::from_millis(40));
    let id = f.add("/f", ConflictPolicy::Overwrite, checked(VerifyPolicy::Always));
    in_state(&f.queue, id, JobState::Verifying).await;
    f.b.put("/f", &vec![1; 600_000], 1);
    let s = over(&f.queue, id).await;
    assert_eq!(s.state, JobState::Failed);
    assert!(s.error.as_ref().unwrap().contains("already replaced"), "{:?}", s.error);
}

#[tokio::test]
async fn a_connection_lost_while_checking_is_tried_again() {
    let f = fixture();
    f.a.put("/f", &bytes(900_000), 1);
    f.b.put("/f", b"old", 1);
    f.b.fail_reads_after(Some(0));
    let retry = RetryPolicy { attempts: 3, base: Duration::from_millis(50), ..RetryPolicy::default() };
    let options = JobOptions { retry: Some(retry), ..checked(VerifyPolicy::Always) };
    let id = f.add("/f", ConflictPolicy::Overwrite, options);
    until(&f.queue, id, |s| s.next_try.is_some()).await;
    assert_eq!(f.b.get("/f").unwrap(), b"old");
    f.b.fail_reads_after(None);
    // It arrived, so it isn't sent again.
    f.b.fail_writes_after(Some(0));
    let s = over(&f.queue, id).await;
    assert_eq!((s.state, s.verification.verified), (JobState::Completed, 1), "{:?}", s.error);
    assert_eq!(f.b.get("/f").unwrap(), bytes(900_000));
}

#[tokio::test]
async fn a_file_is_continued_only_when_all_of_its_beginning_is_the_same() {
    let f = fixture();
    let whole = bytes(1_000_000);
    f.a.put("/f", &whole, 1);
    // Its last piece is right; the first byte is not.
    let mut half = whole[..700_000].to_vec();
    half[0] ^= 1;
    f.b.put(&partial_path("/f"), &half, 1);
    let s = over(&f.queue, f.add("/f", ConflictPolicy::Resume, JobOptions::default())).await;
    assert_eq!(s.state, JobState::Completed, "{:?}", s.error);
    assert!(f.b.get("/f").unwrap() == whole, "written afresh");
    // The same beginning is continued.
    f.a.put("/g", &whole, 1);
    f.b.put(&partial_path("/g"), &whole[..700_000], 1);
    f.b.fail_writes_after(Some(300_000));
    let s = over(&f.queue, f.add("/g", ConflictPolicy::Resume, JobOptions::default())).await;
    assert_eq!(s.state, JobState::Completed, "{:?}", s.error);
    assert!(f.b.get("/g").unwrap() == whole);
}

#[tokio::test]
async fn a_file_as_long_as_the_whole_one_is_not_taken_for_it() {
    let f = fixture();
    let dir = TempDir::new();
    let id = interrupted(&f, &dir, f.kept()).await;
    f.b.remove(&partial_path("/f"), false).await.unwrap();
    // As long, and the same at its end, but somebody else's.
    let mut other = bytes(3_000_000);
    other[5] ^= 1;
    f.b.put("/f", &other, 1);
    let queue = TransferQueue::new(2, Handle::current());
    queue.restore(after_crash(&dir), places(&f), true).unwrap();
    in_state(&queue, id, JobState::AwaitingConflictResolution).await;
    queue.cancel(id).unwrap();
    over(&queue, id).await;
    assert!(f.b.get("/f").unwrap() == other);
}

#[tokio::test]
async fn a_move_keeps_its_source_when_the_copy_is_not_the_one_that_was_checked() {
    let (a, b) = (Arc::new(MemFs::new("a")), Arc::new(MemFs::new("b")));
    let f = Fixture { a, b, queue: TransferQueue::new(4, Handle::current()) };
    f.a.put("/f", &bytes(600_000), 1);
    f.b.set_delay(Duration::from_millis(40));
    let options = JobOptions { move_source: true, ..checked(VerifyPolicy::Always) };
    let id = f.add("/f", ConflictPolicy::Ask, options);
    in_state(&f.queue, id, JobState::Verifying).await;
    // Written again by someone else: the same bytes now, but for how long?
    f.b.put("/f", &bytes(600_000), 99);
    let s = over(&f.queue, id).await;
    assert_eq!(s.state, JobState::Failed);
    assert!(s.error.unwrap().contains("the original was kept"));
    assert!(f.a.get("/f").is_some());
}

/// A job for `/f` that failed half-way and waits a long time to try again.
async fn waiting_to_try_again(f: &Fixture) -> JobId {
    f.a.put("/f", &bytes(2_000_000), 1);
    f.b.fail_writes_after(Some(1_000_000));
    let retry = RetryPolicy {
        attempts: 5,
        base: Duration::from_secs(600),
        longest: Duration::from_secs(600),
        window: None,
    };
    let options = JobOptions { retry: Some(retry), ..JobOptions::default() };
    let id = f.add("/f", ConflictPolicy::Ask, options);
    until(&f.queue, id, |s| s.next_try.is_some()).await;
    assert!(f.b.has_partial("/f"));
    id
}

#[tokio::test]
async fn cancelling_between_two_tries_removes_what_is_its_own_and_nothing_else() {
    let f = fixture();
    let id = waiting_to_try_again(&f).await;
    f.queue.cancel(id).unwrap();
    assert_eq!(over(&f.queue, id).await.state, JobState::Cancelled);
    assert!(!f.b.has_partial("/f"));
    // Nobody held it between two tries, so another Shellglow may have begun a file of its own there.
    let id = waiting_to_try_again(&f).await;
    f.b.put(&partial_path("/f"), b"not from here", 77);
    f.queue.cancel(id).unwrap();
    assert_eq!(over(&f.queue, id).await.state, JobState::Cancelled);
    assert_eq!(f.b.get(&partial_path("/f")).unwrap(), b"not from here");
}

#[tokio::test]
async fn what_stays_behind_is_said_and_can_be_removed_later() {
    let f = fixture();
    f.a.put("/f", &bytes(900_000), 1);
    f.b.fail_writes_after(Some(500_000));
    let id = f.add("/f", ConflictPolicy::Ask, JobOptions::default());
    assert_eq!(over(&f.queue, id).await.state, JobState::Failed);
    let own = f.b.get(&partial_path("/f")).unwrap();
    let held = f.queue.keep(&*f.b, "/f").unwrap();
    assert!(f.queue.remove_partial(id).await.is_err(), "somebody is writing it");
    drop(held);
    f.b.put(&partial_path("/f"), b"somebody else's", 5);
    assert!(f.queue.remove_partial(id).await.is_err());
    assert!(f.b.has_partial("/f"));
    // Still known, and its bytes show whose it is.
    f.b.put(&partial_path("/f"), &own, 5);
    f.queue.remove_partial(id).await.unwrap();
    assert!(!f.b.has_partial("/f"));
    f.queue.remove_partial(id).await.unwrap();
}

#[tokio::test]
async fn leftovers_that_are_not_shown_to_be_the_job_s_stay() {
    let f = fixture();
    let dir = TempDir::new();
    let id = interrupted(&f, &dir, f.kept()).await;
    f.b.put(&partial_path("/f"), b"begun by someone else", 4);
    let queue = TransferQueue::new(2, Handle::current());
    queue.restore(after_crash(&dir), places(&f), false).unwrap();
    assert_eq!(queue.remove_restored_partials(id).await.unwrap(), 0);
    assert!(f.b.has_partial("/f"));
}

// ---- tries and time ----

#[tokio::test(start_paused = true)]
async fn the_time_for_tries_runs_from_the_first_one_and_a_pause_can_use_it_up() {
    let f = fixture();
    f.a.put("/f", b"x", 1);
    f.a.fail_reads_after(Some(0));
    let retry = RetryPolicy {
        attempts: 10,
        base: Duration::from_secs(5),
        longest: Duration::from_secs(5),
        window: Some(Duration::from_secs(60)),
    };
    f.queue.pause_all();
    let id = f.add("/f", ConflictPolicy::Ask, JobOptions { retry: Some(retry), ..JobOptions::default() });
    tokio::time::sleep(Duration::from_secs(3600)).await;
    assert_eq!(f.queue.status(id).unwrap().attempts, 0, "waiting for its turn is no try");
    f.queue.resume_all();
    let s = until(&f.queue, id, |s| s.next_try.is_some()).await;
    assert_eq!(s.attempts, 1);
    f.queue.pause(id).unwrap();
    tokio::time::sleep(Duration::from_secs(3600)).await;
    f.a.fail_reads_after(None);
    f.queue.resume(id).unwrap();
    let s = over(&f.queue, id).await;
    assert_eq!((s.state, s.attempts), (JobState::Failed, 1), "the time is over");
    assert!(s.error.unwrap().contains("he connection was lost"), "what went wrong is still said");
}

#[tokio::test(start_paused = true)]
async fn the_longest_wait_there_is_is_no_trouble() {
    let f = fixture();
    f.a.put("/f", b"x", 1);
    f.a.fail_reads_after(Some(0));
    let retry = RetryPolicy { attempts: 3, base: Duration::MAX, longest: Duration::MAX, window: None };
    let id = f.add("/f", ConflictPolicy::Ask, JobOptions { retry: Some(retry), ..JobOptions::default() });
    until(&f.queue, id, |s| s.next_try.is_some()).await;
    f.queue.cancel(id).unwrap();
    assert_eq!(over(&f.queue, id).await.state, JobState::Cancelled);
}

#[tokio::test]
async fn a_quiet_time_that_begins_while_a_job_waits_for_its_turn_holds_it() {
    let f = fixture();
    // 2024-01-01 12:00 UTC; quiet from 13:00 on.
    let noon = 1_704_067_200 + 12 * 3600;
    let clock = Arc::new(ManualClock::new(noon));
    f.queue.with_clock(clock.clone());
    f.queue.set_parallel(1);
    f.a.put("/one", b"1", 1);
    f.a.put("/two", b"2", 1);
    let (started, release) = f.b.hold_finish();
    f.a.set_delay(Duration::from_millis(100));
    let one = f.add("/one", ConflictPolicy::Ask, JobOptions::default());
    until(&f.queue, one, |s| s.state == JobState::Running).await;
    let quiet = vec![QuietPeriod { from: 13 * 60, to: 18 * 60, days: [true; 7], offset_minutes: 0 }];
    let two = f.add("/two", ConflictPolicy::Ask, JobOptions { quiet, ..JobOptions::default() });
    clock.advance(2 * 3600);
    started.notified().await;
    f.b.release_finish();
    release.notify_one();
    assert_eq!(over(&f.queue, one).await.state, JobState::Completed);
    let s = until(&f.queue, two, |s| s.starts_at.is_some()).await;
    assert_eq!((s.state, s.starts_at), (JobState::Queued, Some(noon + 6 * 3600)));
    assert_eq!(f.b.get("/two"), None);
    f.queue.cancel(two).unwrap();
}

/// A kept job for `/f` that never began before the app ended, with everything else as `prepare` leaves it.
async fn never_begun(f: &Fixture, dir: &TempDir, options: JobOptions) -> JobId {
    let store = QueueStore::open(&dir.0.join("crash").join("transfers.db")).unwrap();
    f.queue.restore(store, places(f), true).unwrap();
    f.queue.with_clock(Arc::new(ManualClock::new(1_000)));
    f.a.put("/f", b"new", 1);
    f.b.put("/f", b"old", 1);
    let id = f.add("/f", ConflictPolicy::Overwrite, options);
    f.queue.stop().await;
    f.queue.close();
    id
}

#[tokio::test]
async fn a_missed_start_that_was_to_be_left_out_is_skipped_and_nothing_touched() {
    let f = fixture();
    let dir = TempDir::new();
    let options = JobOptions { start: Start::At(5_000), missed: Missed::Skip, ..f.kept() };
    let id = never_begun(&f, &dir, options).await;
    let queue = TransferQueue::new(2, Handle::current());
    queue.with_clock(Arc::new(ManualClock::new(50_000)));
    queue.restore(after_crash(&dir), places(&f), true).unwrap();
    let s = until(&queue, id, |s| s.state.is_over()).await;
    assert_eq!((s.state, s.attempts), (JobState::Skipped, 0), "{:?}", s.error);
    assert!(s.error.unwrap().contains("start time passed"));
    assert_eq!(f.b.get("/f").unwrap(), b"old");
}

// ---- what is kept ----

#[tokio::test]
async fn stopping_leaves_every_job_where_it_can_go_on() {
    let f = fixture();
    let dir = TempDir::new();
    let store = QueueStore::open(&dir.0.join("crash").join("transfers.db")).unwrap();
    f.queue.restore(store, places(&f), true).unwrap();
    f.a.put("/f", &bytes(3_000_000), 1);
    f.a.put("/g", b"new", 1);
    f.b.put("/g", b"old", 1);
    f.a.set_delay(Duration::from_millis(30));
    let id = f.add("/f", ConflictPolicy::Ask, f.kept());
    until(&f.queue, id, |s| s.bytes > 600_000).await;
    let (started, release) = f.b.hold_finish();
    let placing = f.add("/g", ConflictPolicy::Overwrite, f.kept());
    started.notified().await;
    let stopping = tokio::spawn({
        let queue = f.queue.clone();
        async move { queue.stop().await }
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(!stopping.is_finished(), "what is being put in place is waited for");
    release.notify_one();
    stopping.await.unwrap();
    let there = f.b.get(&partial_path("/f")).unwrap().len();
    assert_eq!(f.b.get("/g").unwrap(), b"new");
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert_eq!(f.b.get(&partial_path("/f")).unwrap().len(), there, "nothing goes on after");
    f.queue.close();
    f.b.release_finish();
    let queue = TransferQueue::new(2, Handle::current());
    let report = queue.restore(after_crash(&dir), places(&f), true).unwrap();
    assert!(report.jobs.contains(&id));
    f.b.fail_writes_after(Some(3_000_000 - there));
    assert_eq!(over(&queue, id).await.state, JobState::Completed);
    assert!(f.b.get("/f").unwrap() == bytes(3_000_000));
    if report.jobs.contains(&placing) {
        assert_eq!(over(&queue, placing).await.state, JobState::Completed);
    }
}

#[tokio::test]
async fn jobs_are_kept_again_once_that_is_allowed_again() {
    let f = fixture();
    let dir = TempDir::new();
    let store = QueueStore::open(&dir.0.join("queue.db")).unwrap();
    f.queue.restore(store, places(&f), true).unwrap();
    f.a.put("/f", b"x", 1);
    f.queue.pause_all();
    let id = f.add("/f", ConflictPolicy::Ask, f.kept());
    let store = f.queue.inner.store.get().unwrap();
    let kept = || store.unfinished().unwrap().0;
    f.queue.set_job_bandwidth(id, 12_345).unwrap();
    let saved = kept();
    assert_eq!((saved[0].id, saved[0].spec.bandwidth, saved[0].state.as_str()), (id, 12_345, "paused"));
    f.queue.set_policy(TransferPolicy { allow_persistence: false, ..TransferPolicy::default() });
    let late = f.add("/f", ConflictPolicy::Ask, f.kept());
    assert!(kept().is_empty());
    f.queue.set_policy(TransferPolicy::default());
    assert_eq!(kept().iter().map(|j| j.id).collect::<Vec<_>>(), [id, late]);
}

#[tokio::test]
async fn what_a_restored_job_waits_for_and_what_it_was_to_try_again_come_back() {
    let f = fixture();
    let dir = TempDir::new();
    let store = QueueStore::open(&dir.0.join("crash").join("transfers.db")).unwrap();
    f.queue.restore(store, places(&f), true).unwrap();
    f.a.put("/d/good", b"good", 1);
    f.a.put("/d/lost", &bytes(500_000), 1);
    f.a.put("/f", b"x", 1);
    f.a.fail_reads_after(Some(10));
    let retry = RetryPolicy { attempts: 5, base: Duration::from_secs(600), ..RetryPolicy::default() };
    let first = f.add("/d", ConflictPolicy::Ask, JobOptions { retry: Some(retry), ..f.kept() });
    until(&f.queue, first, |s| s.next_try.is_some()).await;
    let options = JobOptions { start: Start::AfterQueue, ..f.kept() };
    let then = f.add("/f", ConflictPolicy::Ask, options);
    // Added after it, so it is none of those it waits for.
    let other = f.add("/f", ConflictPolicy::Overwrite, JobOptions { start: Start::After(then), ..f.kept() });
    f.queue.stop().await;
    f.queue.close();
    f.a.fail_reads_after(None);
    let queue = TransferQueue::new(2, Handle::current());
    queue.restore(after_crash(&dir), places(&f), false).unwrap();
    assert_eq!(queue.status(first).unwrap().files_failed, 0, "it was to be tried again");
    queue.resume(then).unwrap();
    until(&queue, then, |s| s.state == JobState::Queued).await;
    assert_eq!(queue.job(then).unwrap().after, [first]);
    queue.resume(other).unwrap();
    queue.resume(first).unwrap();
    for id in [first, then] {
        let s = over(&queue, id).await;
        assert_eq!((s.state, s.files_failed), (JobState::Completed, 0), "{:?}", s.error);
    }
    assert!(f.b.get("/d/lost").unwrap() == bytes(500_000));
    over(&queue, other).await;
}

/// Opens places only when told to.
struct Slow(Arc<Places>, tokio::sync::Semaphore, AtomicU64);

impl EndpointResolver for Slow {
    fn resolve<'a>(&'a self, place: &'a EndpointRef) -> BoxFuture<'a, Result<Arc<dyn FileSystem>>> {
        Box::pin(async move {
            self.2.fetch_add(1, Ordering::SeqCst);
            self.1.acquire().await.unwrap().forget();
            self.0.resolve(place).await
        })
    }
}

#[tokio::test]
async fn what_was_asked_last_counts_while_places_are_being_opened() {
    let f = fixture();
    let dir = TempDir::new();
    let id = interrupted(&f, &dir, f.kept()).await;
    let slow = Arc::new(Slow(places(&f), tokio::sync::Semaphore::new(0), AtomicU64::new(0)));
    let queue = TransferQueue::new(2, Handle::current());
    queue.restore(after_crash(&dir), slow.clone(), false).unwrap();
    queue.resume(id).unwrap();
    queue.pause(id).unwrap();
    queue.resume(id).unwrap();
    queue.pause(id).unwrap();
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert_eq!(slow.2.load(Ordering::SeqCst), 1, "opened once, whatever is asked meanwhile");
    assert_eq!(queue.status(id).unwrap().state, JobState::Paused);
    slow.1.add_permits(2);
    until(&queue, id, |_| queue.job(id).is_ok()).await;
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert_eq!(queue.status(id).unwrap().state, JobState::Paused, "it was paused last");
    queue.resume(id).unwrap();
    assert_eq!(over(&queue, id).await.state, JobState::Completed);
}

#[tokio::test]
async fn a_job_cancelled_while_its_places_are_opened_stays_cancelled() {
    let f = fixture();
    let dir = TempDir::new();
    let id = interrupted(&f, &dir, f.kept()).await;
    let slow =
        Arc::new(Slow(Arc::new(Places(vec![], true)), tokio::sync::Semaphore::new(0), AtomicU64::new(0)));
    let queue = TransferQueue::new(2, Handle::current());
    queue.restore(after_crash(&dir), slow.clone(), true).unwrap();
    queue.cancel(id).unwrap();
    slow.1.add_permits(2);
    tokio::time::sleep(Duration::from_millis(20)).await;
    let store = queue.inner.store.get().unwrap();
    assert!(store.unfinished().unwrap().0.is_empty());
    assert_eq!(queue.history("", 5).unwrap()[0].state, "cancelled");
}

// ---- questions and numbers ----

#[tokio::test]
async fn an_answer_is_for_the_question_that_was_seen() {
    let f = fixture();
    for path in ["/d/one", "/d/two"] {
        f.a.put(path, b"new", 5);
        f.b.put(path, b"old", 1);
    }
    f.queue.set_parallel(1);
    let id = f.add("/d", ConflictPolicy::Ask, JobOptions::default());
    let seen = until(&f.queue, id, |s| s.question.is_some()).await.question.unwrap();
    let replace = ConflictAnswer { policy: ConflictPolicy::Overwrite, for_all: false };
    assert!(f.queue.reply(id, seen, replace).unwrap());
    let next = until(&f.queue, id, |s| s.question.is_some_and(|q| q != seen)).await.question.unwrap();
    assert!(!f.queue.reply(id, seen, replace).unwrap(), "a second press is not for the next one");
    let skip = ConflictAnswer { policy: ConflictPolicy::Skip, for_all: false };
    assert!(f.queue.reply(id, next, skip).unwrap());
    let s = over(&f.queue, id).await;
    assert_eq!((s.files_done, s.files_skipped, s.question), (1, 1, None));

    // The other kind of question, with the same buttons.
    let id = half_done(&f, "/half").await;
    let seen = f.queue.status(id).unwrap().question.unwrap();
    assert!(f.queue.reply(id, seen, replace).unwrap());
    assert_eq!(over(&f.queue, id).await.state, JobState::Completed);
    assert_eq!(f.b.get("/half").unwrap(), vec![9; 1_000_000]);
}

#[test]
fn a_folder_that_fails_is_not_a_file_that_is_left() {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    runtime.block_on(async {
        let f = fixture();
        f.a.put("/d/one", b"1", 1);
        f.queue.pause_all();
        let id = f.add("/d", ConflictPolicy::Ask, JobOptions::default());
        let mut s = f.queue.status(id).unwrap();
        (s.files_total, s.files_done, s.files_failed, s.problems) = (5, 1, 3, 2);
        assert_eq!(s.files_remaining(), 3);
    });
}

#[tokio::test]
async fn files_of_this_computer_have_a_limit_of_their_own() {
    let dir = TempDir::new();
    let local: Arc<dyn FileSystem> = Arc::new(LocalFs::new());
    let queue = TransferQueue::new(4, Handle::current());
    queue.pause_all();
    let id = queue.add(TransferRequest {
        from: local.clone(),
        from_path: format!("{}/a", dir.path()),
        to: local,
        to_path: format!("{}/b", dir.path()),
        policy: ConflictPolicy::Ask,
        preserve_dates: false,
    });
    let ticket = queue.job(id).unwrap().ticket();
    assert_eq!(ticket.protocols, ["local"]);
    assert!(ticket.hosts.is_empty(), "it is no server");
    queue.cancel(id).unwrap();
}

#[tokio::test]
async fn restored_partial_waits_for_current_policy_before_resuming() {
    let f = fixture();
    let dir = TempDir::new();
    let id = interrupted(&f, &dir, f.kept()).await;
    let partial = f.b.get(&partial_path("/f")).unwrap();
    let queue = TransferQueue::new(2, Handle::current());
    queue.set_policy(TransferPolicy { allow_remote_to_remote: false, ..Default::default() });
    let report = queue.restore(after_crash(&dir), places(&f), true).unwrap();
    assert_eq!(report.jobs, [id]);
    assert!(report.problems.is_empty());
    in_state(&queue, id, JobState::AwaitingPolicyApproval).await;
    assert_eq!(f.b.get(&partial_path("/f")), Some(partial));
    assert!(f.b.get("/f").is_none());
    queue.set_policy(TransferPolicy::default());
    let done = over(&queue, id).await;
    assert_eq!((done.state, done.bytes, done.total_bytes), (JobState::Completed, 3_000_000, 3_000_000));
    assert_eq!(f.b.get("/f").unwrap(), bytes(3_000_000));
    assert!(!f.b.has_partial("/f"));
    assert!(f.a.open_readers().is_empty() && f.b.open_readers().is_empty());
}

#[tokio::test]
async fn a_transfer_taken_off_the_list_stays_in_the_history() {
    let f = fixture();
    let dir = TempDir::new();
    let store = QueueStore::open(&dir.0.join("queue.db")).unwrap();
    f.queue.restore(store, places(&f), true).unwrap();
    f.a.put("/f", b"x", 1);
    f.a.put("/g", b"y", 1);
    let one = f.add("/f", ConflictPolicy::Overwrite, f.kept());
    let two = f.add("/g", ConflictPolicy::Overwrite, f.kept());
    assert_eq!(over(&f.queue, one).await.state, JobState::Completed);
    assert_eq!(over(&f.queue, two).await.state, JobState::Completed);
    f.queue.remove(one).unwrap();
    assert_eq!(f.queue.jobs().iter().map(|j| j.id).collect::<Vec<_>>(), [two]);
    // The list is what is shown now; what happened is still on record, for both.
    let mut kept: Vec<JobId> = f.queue.history("", 10).unwrap().iter().map(|h| h.id).collect();
    kept.sort_unstable();
    assert_eq!(kept, [one, two]);
}

#[tokio::test]
async fn clearing_the_history_forgets_what_finished_and_keeps_what_goes_on() {
    let f = fixture();
    let dir = TempDir::new();
    let store = QueueStore::open(&dir.0.join("queue.db")).unwrap();
    f.queue.restore(store, places(&f), true).unwrap();
    f.a.put("/done", b"x", 1);
    let done = f.add("/done", ConflictPolicy::Overwrite, f.kept());
    assert_eq!(over(&f.queue, done).await.state, JobState::Completed);
    f.a.put("/later", &bytes(3_000_000), 1);
    f.a.set_delay(Duration::from_millis(30));
    let going = f.add("/later", ConflictPolicy::Overwrite, f.kept());
    until(&f.queue, going, |s| s.bytes > 0).await;
    f.queue.pause(going).unwrap();
    in_state(&f.queue, going, JobState::Paused).await;
    assert!(f.queue.is_kept(going), "a kept job is said to be kept");
    assert_eq!(f.queue.history("", 10).unwrap().len(), 1);
    f.queue.clear_history().unwrap();
    assert!(f.queue.history("", 10).unwrap().is_empty());
    // The paused one is still on record, and comes back after a restart.
    let store = f.queue.inner.store.get().unwrap();
    assert_eq!(store.unfinished().unwrap().0.len(), 1);
    f.a.set_delay(Duration::ZERO);
    f.queue.resume(going).unwrap();
    assert_eq!(over(&f.queue, going).await.state, JobState::Completed);
}

#[tokio::test]
async fn a_job_not_kept_is_said_so_and_clearing_without_a_file_does_nothing() {
    let f = fixture();
    f.a.put("/f", b"x", 1);
    let id = f.add("/f", ConflictPolicy::Overwrite, JobOptions::default());
    assert!(!f.queue.is_kept(id));
    assert!(!f.queue.has_store());
    f.queue.clear_history().unwrap();
    over(&f.queue, id).await;
}

#[tokio::test]
async fn a_restored_job_whose_place_changed_says_so_until_a_person_agrees() {
    let f = fixture();
    let dir = TempDir::new();
    let id = interrupted(&f, &dir, f.kept()).await;
    let other = Arc::new(f.b.rekeyed("another key", "b"));
    let queue = TransferQueue::new(2, Handle::current());
    queue.restore(after_crash(&dir), Arc::new(Places(vec![f.a.clone(), other], true)), true).unwrap();
    until(&queue, id, |s| s.error.is_some()).await;
    assert!(queue.is_restored(id) && queue.is_kept(id));
    assert!(queue.place_changed(id), "the row offers to go on anyway");
    queue.resume_anyway(id).unwrap();
    assert!(!queue.place_changed(id));
    over(&queue, id).await;
}

#[tokio::test]
async fn a_restored_job_that_only_waits_for_sign_in_has_no_changed_place() {
    let f = fixture();
    let dir = TempDir::new();
    let id = interrupted(&f, &dir, f.kept()).await;
    let queue = TransferQueue::new(2, Handle::current());
    queue.restore(after_crash(&dir), Arc::new(Places(vec![], false)), true).unwrap();
    in_state(&queue, id, JobState::AwaitingAuthentication).await;
    assert!(queue.is_restored(id));
    assert!(!queue.place_changed(id));
}
