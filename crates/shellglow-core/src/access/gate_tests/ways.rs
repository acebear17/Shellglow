// SPDX-License-Identifier: GPL-3.0-only
//! Through the gate: how far a program goes on its own (ADR 0021 R12), the limits on that (R13), where its
//! commands work (R14) and who a terminal listens to (R15).

use super::*;

/// One rule for everything in this mode, under this profile.
fn under(profile: Option<Autonomy>, mode: Mode) -> World {
    let w = world(vec![grant(Scope::All, mode)]);
    w.gate.update(|p| p.autonomy = profile);
    w
}
fn limited(limits: Limits) -> World {
    let w = under(Some(Autonomy::Full), Mode::Allow);
    w.gate.update(|p| p.limits = limits);
    w
}
fn uptime() -> Value {
    json!({"host": "web", "command": "uptime"})
}
fn run_on(host: &str, command: &str) -> Value {
    json!({"host": host, "command": command})
}
fn typing(session: &str) -> Value {
    json!({"session": session, "text": "uptime\n"})
}
fn person() -> Control {
    Control::Person { barred: false, blocker: None }
}
fn taken_back() -> Control {
    Control::Person { barred: true, blocker: None }
}
/// A terminal the person opened and shared with this program.
fn held_by(program: &str) -> Control {
    Control::Program { id: Some(program.into()), own: false }
}
/// A terminal this program opened for itself.
fn own_of(program: &str) -> Control {
    Control::Program { id: Some(program.into()), own: true }
}
/// Every tool once, with a folder of this computer shared so the transfers have somewhere to go.
fn everything(w: &World) -> Vec<(&'static str, Value)> {
    let folder = shared_folder();
    w.gate.update(|p| p.local_folders = vec![folder.clone()]);
    every_call_in(&folder)
}
fn why(r: &Result<Value>) -> String {
    match r {
        Err(Error::Denied(why)) => why.clone(),
        other => panic!("not refused: {other:?}"),
    }
}

impl World {
    /// A call of the program `claude`, waited for: it ends without anyone being asked, or it fails.
    async fn claude(&self, tool: &str, args: Value) -> Result<Value> {
        self.gate.call_from("tester", Some("claude"), tool, args).await
    }
    fn by(
        &self,
        program: &'static str,
        tool: &'static str,
        args: Value,
    ) -> tokio::task::JoinHandle<Result<Value>> {
        let gate = self.gate.clone();
        tokio::spawn(async move { gate.call_from("tester", Some(program), tool, args).await })
    }
    /// The one question that waits for the person.
    async fn question(&self) -> ApprovalRequest {
        self.until(|w| w.gate.pending().len() == 1).await;
        self.gate.pending().remove(0)
    }
    /// A call of `claude` that a person is asked about, and their yes.
    async fn asked_and_yes(&self, tool: &'static str, args: Value) -> (ApprovalRequest, Result<Value>) {
        let call = self.by("claude", tool, args);
        let q = self.question().await;
        assert!(self.queue.answer(q.id, true));
        (q, call.await.unwrap())
    }
    /// What is on record of this kind, as `client: reason`.
    fn said(&self, event: Event) -> Vec<String> {
        let all = self.gate.audit().query(&AuditFilter::default()).unwrap();
        all.iter()
            .filter(|e| e.event == event)
            .map(|e| format!("{}: {}", e.client, e.reason.clone().unwrap_or_default()))
            .collect()
    }
    fn has(&self, event: Event, said: &str) -> bool {
        self.said(event).iter().any(|s| s == said)
    }
    fn runs(&self) -> usize {
        self.fake.count("run ")
    }
}

// ---------------------------------------------------------------------------------------------------------
// Profiles

#[tokio::test]
async fn assisted_asks_about_every_change_and_takes_no_earlier_yes() {
    let w = under(Some(Autonomy::Assisted), Mode::Allow);
    // Looking is not a change.
    assert!(w.claude("list_hosts", json!({})).await.is_ok());
    assert!(w.claude("read_terminal", json!({"session": "s-web"})).await.is_ok());
    for _ in 0..3 {
        let (q, r) = w.asked_and_yes("run_command", uptime()).await;
        assert!(r.is_ok());
        assert_eq!(q.profile, Some(Autonomy::Assisted));
        assert_eq!(q.why, "under Assisted, every change is asked about");
        assert_eq!(q.standing, None, "\"always allow\" would change nothing here, so it isn't offered");
    }
    assert_eq!(w.runs(), 3);
    // A command allowed for good before the profile was chosen answers nothing either.
    let mut r = Request::new(
        Tool::RunCommand,
        Some(HostScope { id: "web".into(), address: "web.example.org".into(), groups: vec!["prod".into()] }),
        NOW,
    );
    r.command = Some("uptime".into());
    r.program = Some("claude".into());
    r.shell = Shell::Posix;
    let standing = Standing::for_request(&r, "s1".into()).unwrap();
    w.gate.update(|p| p.standing.push(standing));
    let (_, r) = w.asked_and_yes("run_command", uptime()).await;
    assert!(r.is_ok());
    // A no is a no, and nothing ran for it.
    let call = w.by("claude", "run_command", uptime());
    let q = w.question().await;
    w.queue.answer(q.id, false);
    assert_eq!(why(&call.await.unwrap()), "the person said no");
    assert_eq!(w.runs(), 4);
    // On record: asked and approved each time, under the profile's name.
    assert_eq!(w.said(Event::Asked).len(), 5);
    assert_eq!(w.said(Event::Approved), ["tester: assisted"; 4]);
}

#[tokio::test]
async fn semi_autonomous_goes_ahead_only_with_what_a_person_already_said_yes_to() {
    let w = under(Some(Autonomy::Semi), Mode::Allow);
    let (q, r) = w.asked_and_yes("run_command", uptime()).await;
    assert!(r.is_ok());
    assert_eq!(q.profile, Some(Autonomy::Semi));
    assert_eq!(q.why, "under Semi-autonomous, a change is asked about once in each session");
    assert!(q.standing.is_some(), "\"always allow\" is enough here, so it is offered");
    // That tool on that host for that program now goes ahead, whatever the command.
    assert!(w.claude("run_command", uptime()).await.is_ok());
    assert!(w.claude("run_command", run_on("web", "df -h")).await.is_ok());
    // Not another tool, not another host, not another program.
    for (program, tool, args) in [
        ("claude", "write_file", json!({"host": "web", "path": "/srv/app/x", "content": "hello"})),
        ("claude", "run_command", run_on("db", "uptime")),
        ("codex", "run_command", uptime()),
    ] {
        let call = w.by(program, tool, args);
        let q = w.question().await;
        w.queue.answer(q.id, false);
        assert!(denied(&call.await.unwrap()));
    }
    // Until that host's session closes.
    w.gate.session_closed("web");
    let (_, r) = w.asked_and_yes("run_command", uptime()).await;
    assert!(r.is_ok());
    // A command allowed for good goes ahead after that too; another command is asked about again.
    let call = w.by("claude", "run_command", run_on("db", "uptime"));
    let q = w.question().await;
    w.gate.allow_always(q.id).unwrap();
    assert!(w.queue.answer(q.id, true));
    assert!(call.await.unwrap().is_ok());
    w.gate.session_closed("db");
    assert!(w.claude("run_command", run_on("db", "uptime")).await.is_ok());
    let call = w.by("claude", "run_command", run_on("db", "df -h"));
    let q = w.question().await;
    w.queue.answer(q.id, false);
    assert!(denied(&call.await.unwrap()));
    // What goes ahead on an earlier yes is on record as allowed, under the profile's name.
    assert!(w.has(Event::Allowed, "tester: semi"));
}

#[tokio::test]
async fn fully_autonomous_is_the_rules_as_written_and_no_more() {
    let w = under(Some(Autonomy::Full), Mode::Allow);
    for (tool, args) in everything(&w) {
        let r = w.claude(tool, args.clone()).await;
        assert!(r.is_ok(), "{tool}: {r:?}");
    }
    assert!(w.gate.pending().is_empty());
    assert!(w.said(Event::Asked).is_empty());
    // A rule that asks still asks, one that only lets it look still refuses, and a refusal stays one.
    let w = under(Some(Autonomy::Full), Mode::Ask);
    let (q, r) = w.asked_and_yes("run_command", uptime()).await;
    assert!(r.is_ok());
    assert_eq!((q.profile, q.why.as_str()), (Some(Autonomy::Full), "every change is asked about"));
    let w = under(Some(Autonomy::Full), Mode::Read);
    assert!(denied(&w.claude("run_command", uptime()).await));
    assert!(w.claude("read_terminal", json!({"session": "s-web"})).await.is_ok());
    assert!(w.gate.pending().is_empty());
    let w = under(Some(Autonomy::Full), Mode::Allow);
    assert!(denied(&w.claude("run_command", run_on("web", "cat /etc/shadow")).await));
    assert!(denied(&w.claude("read_file", json!({"host": "web", "path": "~/.ssh/id_ed25519"})).await));
    assert_eq!(w.runs(), 0);
}

#[tokio::test]
async fn without_a_chosen_profile_everything_is_as_it_was() {
    let w = under(None, Mode::Allow);
    for (tool, args) in everything(&w) {
        let r = w.claude(tool, args.clone()).await;
        assert!(r.is_ok(), "{tool}: {r:?}");
    }
    // Nothing new on record: no profile named, nothing shown, no limit met.
    let all = w.gate.audit().query(&AuditFilter::default()).unwrap();
    assert!(all.iter().filter(|e| e.event == Event::Allowed).all(|e| e.reason.is_none()), "{all:?}");
    assert!(all.iter().all(|e| e.event != Event::Control), "{all:?}");
    assert_eq!(w.gate.reading(Some("claude")), Reading::default());
    assert_eq!(w.fake.count("show "), 0);
    let e = w.gate.effective(None, Some("claude"));
    assert_eq!((e.level, e.source), (None, Source::AsBefore));
    // A question carries no profile then.
    let w = under(None, Mode::Ask);
    let (q, _) = w.asked_and_yes("run_command", uptime()).await;
    assert_eq!(q.profile, None);
    assert_eq!(w.said(Event::Approved), ["tester: "]);
}

#[tokio::test]
async fn no_profile_opens_anything_while_ai_access_is_off_stopped_or_locked() {
    for profile in [None, Some(Autonomy::Assisted), Some(Autonomy::Semi), Some(Autonomy::Full)] {
        // Off.
        let w = under(profile, Mode::Allow);
        w.gate.update(PermissionSet::disable);
        for (tool, args) in every_call() {
            assert!(denied(&w.claude(tool, args).await), "{tool} under {profile:?}");
        }
        assert!(w.gate.raise(Some("claude"), "web", None, Autonomy::Full, 5).is_err());
        assert!(w.gate.resume(Some("claude")).is_err());
        // Stopped with the kill switch.
        let w = under(profile, Mode::Allow);
        w.gate.kill();
        for (tool, args) in every_call() {
            assert!(denied(&w.claude(tool, args).await), "{tool} under {profile:?}");
        }
        assert!(w.gate.raise(Some("claude"), "web", None, Autonomy::Full, 5).is_err());
        // Locked: nothing is reached and nobody is asked.
        let w = under(profile, Mode::Allow);
        w.fake.is_locked.store(true, Ordering::SeqCst);
        for (tool, args) in every_call() {
            assert!(denied(&w.claude(tool, args).await), "{tool} under {profile:?}");
        }
        assert_eq!(why(&w.claude("run_command", uptime()).await), "Shellglow is locked");
        assert!(w.gate.pending().is_empty());
        assert_eq!(w.runs() + w.fake.count("send ") + w.fake.count("open "), 0, "{:?}", w.fake.did());
        // A rule whose time is over allows nothing under any profile.
        let w = world(vec![Grant { expires_at: Some(NOW - 1), ..grant(Scope::All, Mode::Allow) }]);
        w.gate.update(|p| p.autonomy = profile);
        assert!(denied(&w.claude("run_command", uptime()).await));
        assert!(denied(&w.claude("list_files", json!({"host": "web", "path": "/srv"})).await));
    }
}

#[tokio::test]
async fn a_profile_raised_for_a_while_ends_by_itself_and_can_be_taken_back() {
    let w = under(Some(Autonomy::Assisted), Mode::Allow);
    let e = w.gate.raise(Some("claude"), "web", Some("web-label"), Autonomy::Full, 15).unwrap();
    assert_eq!((e.made_at, e.until), (NOW, NOW + 900));
    assert_eq!(w.gate.elevations(), std::slice::from_ref(&e));
    let scope = HostScope { id: "web".into(), address: String::new(), groups: Vec::new() };
    assert_eq!(w.gate.effective(Some(&scope), Some("claude")).source, Source::Raised(e.id.clone()));
    // Only that program on that host goes ahead.
    assert!(w.claude("run_command", uptime()).await.is_ok());
    for (program, host) in [("claude", "db"), ("codex", "web")] {
        let call = w.by(program, "run_command", run_on(host, "uptime"));
        let q = w.question().await;
        assert_eq!(q.profile, Some(Autonomy::Assisted));
        w.queue.answer(q.id, false);
        assert!(denied(&call.await.unwrap()));
    }
    // Its time is over: the choice counts again, and that is put on record once.
    w.clock.advance(899);
    assert!(w.claude("run_command", uptime()).await.is_ok());
    w.clock.advance(1);
    let call = w.by("claude", "run_command", uptime());
    let q = w.question().await;
    assert_eq!(q.profile, Some(Autonomy::Assisted));
    w.queue.answer(q.id, false);
    assert!(denied(&call.await.unwrap()));
    assert!(w.gate.elevations().is_empty());
    let controls = w.said(Event::Control);
    assert_eq!(
        controls.iter().filter(|c| c.contains("raised")).collect::<Vec<_>>(),
        [
            "person: raised the profile to full for 15 minutes",
            "shellglow: the raised profile ended: its time is over"
        ],
    );

    // Taken back early: a call that only it allowed is stopped, one a person approved goes on.
    let w = under(Some(Autonomy::Assisted), Mode::Allow);
    w.fake.hang.store(true, Ordering::SeqCst);
    let approved = w.by("claude", "run_command", run_on("db", "uptime"));
    let q = w.question().await;
    w.queue.answer(q.id, true);
    w.until(|w| w.runs() == 1).await;
    let e = w.gate.raise(Some("claude"), "web", None, Autonomy::Full, 5).unwrap();
    let alone = w.by("claude", "run_command", uptime());
    w.until(|w| w.runs() == 2).await;
    assert!(w.gate.lower(&e.id));
    assert!(!w.gate.lower(&e.id), "there is nothing to take back twice");
    assert!(matches!(alone.await.unwrap(), Err(Error::Cancelled)));
    assert!(!approved.is_finished());
    assert!(w.has(Event::Control, "person: took back the raised profile"));
    // Longer than allowed, or to a profile the organisation doesn't allow: refused, and nothing is raised.
    assert!(w.gate.raise(Some("claude"), "web", None, Autonomy::Full, 61).is_err());
    w.gate.update(|p| {
        p.tighten(&AccessPolicy { max_autonomy: Some(Autonomy::Semi), ..AccessPolicy::default() });
    });
    assert!(w.gate.raise(Some("claude"), "web", None, Autonomy::Full, 5).is_err());
    assert!(w.gate.elevations().is_empty());
    // Locking and the kill switch end what is raised.
    w.gate.raise(Some("claude"), "web", None, Autonomy::Semi, 5).unwrap();
    assert_eq!(w.gate.end_elevations("Shellglow was locked"), 1);
    assert!(w.has(Event::Control, "shellglow: the raised profile ended: Shellglow was locked"));
    w.gate.raise(Some("claude"), "web", None, Autonomy::Semi, 5).unwrap();
    w.gate.kill();
    assert!(w.gate.elevations().is_empty());
    w.gate.release();
    assert!(w.gate.elevations().is_empty(), "letting go of the kill switch brings nothing back");
    assert!(approved.await.unwrap().is_err());
}

#[tokio::test]
async fn choosing_a_stricter_profile_stops_what_went_ahead_under_the_looser_one() {
    let w = under(Some(Autonomy::Full), Mode::Allow);
    w.fake.hang.store(true, Ordering::SeqCst);
    let call = w.by("claude", "run_command", uptime());
    w.until(|w| w.runs() == 1).await;
    w.gate.update(|p| p.autonomy = Some(Autonomy::Assisted));
    assert!(matches!(call.await.unwrap(), Err(Error::Cancelled)));
    assert!(w.fake.dropped.load(Ordering::SeqCst));
    assert!(w.has(Event::Control, "person: the profile is now assisted"));
}

// ---------------------------------------------------------------------------------------------------------
// Limits

#[tokio::test]
async fn a_program_is_paused_at_the_first_change_past_what_a_window_allows() {
    let w = limited(Limits { per_window: Some(3), ..Limits::NONE });
    for n in 1..=3 {
        assert!(w.claude("run_command", uptime()).await.is_ok(), "change {n}");
    }
    assert_eq!(w.gate.reading(Some("claude")).used, 3);
    assert_eq!(w.gate.paused(Some("claude")), None, "exactly as many as allowed is allowed");
    let r = w.claude("run_command", uptime()).await;
    assert_eq!(
        why(&r),
        "this program made as many changes as it may on its own; a person can let it go on in Shellglow"
    );
    assert_eq!(w.runs(), 3);
    let pause = w.gate.paused(Some("claude")).unwrap();
    assert_eq!((pause.why, pause.at), (Why::Requests, NOW));
    // Saved, so it outlasts a restart, and on record once.
    assert_eq!(*w.fake.saved.lock().unwrap(), [(Some("claude".to_string()), pause)]);
    let paused = "tester: paused: this program made as many changes as it may on its own";
    assert_eq!(w.said(Event::Control).iter().filter(|c| *c == paused).count(), 1);
    // Paused: nothing of it changes anything, wherever; nobody is asked; it can still look.
    for (tool, args) in everything(&w) {
        let r = w.claude(tool, args).await;
        let reads = Tool::from_id(tool).unwrap().only_reads();
        assert_eq!(r.is_ok(), reads, "{tool}: {r:?}");
    }
    assert!(w.gate.pending().is_empty());
    assert_eq!(w.said(Event::Control).iter().filter(|c| *c == paused).count(), 1);
    // Another program has a meter of its own.
    assert!(w.gate.call_from("tester", Some("codex"), "run_command", uptime()).await.is_ok());
    assert!(w.gate.call("run_command", uptime()).await.is_ok());
    // A person lets it go on: a new window, counted from nothing.
    assert!(w.gate.resume(Some("claude")).unwrap());
    assert!(!w.gate.resume(Some("claude")).unwrap());
    assert!(w.fake.saved.lock().unwrap().is_empty());
    assert_eq!(w.gate.reading(Some("claude")).used, 0);
    for _ in 0..3 {
        assert!(w.claude("run_command", uptime()).await.is_ok());
    }
    assert!(denied(&w.claude("run_command", uptime()).await));
    assert!(w.has(Event::Control, "person: let the program go on"));
}

#[tokio::test]
async fn only_changes_nobody_was_asked_about_are_counted() {
    // Every change is asked about and approved: a person was there each time, so none is counted.
    let w = under(Some(Autonomy::Full), Mode::Ask);
    w.gate.update(|p| p.limits = Limits { per_window: Some(1), per_minute: Some(1), ..Limits::NONE });
    for _ in 0..4 {
        let (_, r) = w.asked_and_yes("run_command", uptime()).await;
        assert!(r.is_ok());
    }
    let reading = w.gate.reading(Some("claude"));
    assert_eq!((reading.used, reading.open, reading.paused), (0, false, None));
    // Looking is never counted, however much of it.
    let w = limited(Limits { per_window: Some(1), per_minute: Some(1), ..Limits::NONE });
    for _ in 0..30 {
        assert!(w.claude("list_hosts", json!({})).await.is_ok());
        assert!(w.claude("read_terminal", json!({"session": "s-web"})).await.is_ok());
        assert!(w.claude("list_files", json!({"host": "web", "path": "/srv/app"})).await.is_ok());
    }
    assert_eq!(w.gate.reading(Some("claude")), Reading::default());
    // What goes ahead on a yes given earlier is counted: nobody looked at that very call.
    let w = under(Some(Autonomy::Semi), Mode::AskOnce);
    w.gate.update(|p| p.limits = Limits { per_window: Some(2), ..Limits::NONE });
    let (_, r) = w.asked_and_yes("run_command", uptime()).await;
    assert!(r.is_ok());
    assert_eq!(w.gate.reading(Some("claude")).used, 0);
    assert!(w.claude("run_command", uptime()).await.is_ok());
    assert!(w.claude("run_command", uptime()).await.is_ok());
    assert_eq!(w.gate.reading(Some("claude")).used, 2);
    assert!(denied(&w.claude("run_command", uptime()).await));
    assert_eq!(w.gate.paused(Some("claude")).map(|p| p.why), Some(Why::Requests));
    // A refused call is not a change.
    let w = limited(Limits { per_window: Some(1), ..Limits::NONE });
    for _ in 0..5 {
        assert!(denied(&w.claude("run_command", run_on("web", "cat /etc/shadow")).await));
    }
    assert_eq!(w.gate.reading(Some("claude")).used, 0);
}

#[tokio::test]
async fn too_many_changes_in_a_minute_are_refused_for_that_minute_only() {
    let w = limited(Limits { per_minute: Some(2), ..Limits::NONE });
    assert!(w.claude("run_command", uptime()).await.is_ok());
    w.clock.advance(30);
    assert!(w.claude("run_command", uptime()).await.is_ok());
    let r = w.claude("run_command", uptime()).await;
    assert_eq!(why(&r), "this program may make 2 changes a minute on its own; try again shortly");
    assert_eq!(w.gate.paused(Some("claude")), None, "too fast is not a reason to pause");
    // The first one is a minute old: there is room for one more, not two.
    w.clock.advance(31);
    assert!(w.claude("run_command", uptime()).await.is_ok());
    assert!(denied(&w.claude("run_command", uptime()).await));
    w.clock.advance(60);
    assert!(w.claude("run_command", uptime()).await.is_ok());
    assert_eq!(w.runs(), 4);
}

#[tokio::test]
async fn changes_that_go_wrong_in_a_row_pause_the_program() {
    let w = limited(Limits { failures: Some(3), ..Limits::NONE });
    let fail = || run_on("web", "fail");
    assert!(w.claude("run_command", fail()).await.is_err());
    assert!(w.claude("run_command", fail()).await.is_err());
    // One that works starts the count again.
    assert!(w.claude("run_command", uptime()).await.is_ok());
    assert_eq!(w.gate.reading(Some("claude")).failures, 0);
    assert!(w.claude("run_command", fail()).await.is_err());
    assert!(w.claude("run_command", fail()).await.is_err());
    assert_eq!(w.gate.paused(Some("claude")), None);
    // The third in a row still ran and failed as itself; the pause is what the next one meets.
    let third = w.claude("run_command", fail()).await;
    assert!(matches!(&third, Err(Error::Protocol(m)) if m.contains("could not connect")), "{third:?}");
    assert_eq!(w.gate.paused(Some("claude")).map(|p| p.why), Some(Why::Failures));
    let r = w.claude("run_command", uptime()).await;
    assert_eq!(
        why(&r),
        "too many of this program's changes went wrong in a row; a person can let it go on in Shellglow"
    );
    assert_eq!(w.fake.count("run web fail"), 5);
    assert!(w.has(Event::Control, "tester: paused: too many of this program's changes went wrong in a row"));
    // Let go on, it starts from nothing.
    w.gate.resume(Some("claude")).unwrap();
    assert_eq!(w.gate.reading(Some("claude")).failures, 0);
    assert!(w.claude("run_command", fail()).await.is_err());
    assert_eq!(w.gate.paused(Some("claude")), None);
    // A change stopped before it ended counts neither way.
    let w = limited(Limits { failures: Some(1), ..Limits::NONE });
    w.fake.hang.store(true, Ordering::SeqCst);
    let call = w.by("claude", "run_command", uptime());
    w.until(|w| w.gate.active().len() == 1 && w.runs() == 1).await;
    assert!(w.gate.cancel(w.gate.active()[0].id));
    assert!(matches!(call.await.unwrap(), Err(Error::Cancelled)));
    let reading = w.gate.reading(Some("claude"));
    assert_eq!((reading.failures, reading.paused, reading.busy), (0, None, 0));
}

#[tokio::test]
async fn a_window_ends_after_its_time_and_a_person_opens_the_next() {
    let w = limited(Limits { window: Some(Duration::from_secs(15 * 60)), ..Limits::NONE });
    // No window until the first change nobody was asked about.
    assert!(w.claude("list_hosts", json!({})).await.is_ok());
    w.clock.advance(3600);
    assert!(!w.gate.reading(Some("claude")).open);
    assert!(w.claude("run_command", uptime()).await.is_ok());
    let reading = w.gate.reading(Some("claude"));
    assert_eq!((reading.open, reading.left, reading.used), (true, Some(900), 1));
    w.clock.advance(899);
    assert!(w.claude("run_command", uptime()).await.is_ok());
    assert_eq!(w.gate.reading(Some("claude")).left, Some(1));
    w.clock.advance(1);
    let r = w.claude("run_command", uptime()).await;
    assert_eq!(
        why(&r),
        "the time this program may work on its own is over; a person can let it go on in Shellglow"
    );
    assert_eq!(w.gate.paused(Some("claude")).map(|p| (p.why, p.at)), Some((Why::Window, NOW + 3600 + 900)));
    assert_eq!(w.runs(), 2);
    // Waiting longer opens nothing; a person does.
    w.clock.advance(24 * 3600);
    assert!(denied(&w.claude("run_command", uptime()).await));
    w.gate.resume(Some("claude")).unwrap();
    assert!(!w.gate.reading(Some("claude")).open);
    assert!(w.claude("run_command", uptime()).await.is_ok());
    assert_eq!(w.gate.reading(Some("claude")).left, Some(900));
    // Setting the wall clock back doesn't stretch a window: it is kept by the steady clock.
    w.clock.advance(600);
    w.clock.set_unix(NOW);
    assert_eq!(w.gate.reading(Some("claude")).left, Some(300));
}

#[tokio::test]
async fn a_program_changes_things_on_as_many_hosts_at_once_as_it_may() {
    let w = limited(Limits { hosts: Some(1), ..Limits::NONE });
    w.fake.hang.store(true, Ordering::SeqCst);
    let first = w.by("claude", "run_command", uptime());
    w.until(|w| w.runs() == 1).await;
    assert_eq!(w.gate.reading(Some("claude")).busy, 1);
    let r = w.claude("run_command", run_on("db", "uptime")).await;
    assert_eq!(why(&r), "this program is busy on another host, and may work on one at a time");
    assert_eq!(w.gate.paused(Some("claude")), None);
    // More on the same host is not another host; looking elsewhere is not a change; others are not it.
    let second = w.by("claude", "run_command", run_on("web", "df -h"));
    w.until(|w| w.runs() == 2).await;
    assert!(w.claude("list_files", json!({"host": "db", "path": "/srv/app"})).await.is_ok());
    let other = w.by("codex", "run_command", run_on("db", "uptime"));
    w.until(|w| w.runs() == 3).await;
    // Once it is done there, it may go elsewhere.
    for id in w.gate.active().iter().map(|a| a.id) {
        w.gate.cancel(id);
    }
    for call in [first, second, other] {
        assert!(call.await.unwrap().is_err());
    }
    assert_eq!(w.gate.reading(Some("claude")).busy, 0);
    w.fake.hang.store(false, Ordering::SeqCst);
    assert!(w.claude("run_command", run_on("db", "uptime")).await.is_ok());

    // It holds for changes a person said yes to as well: the yes was for the change, not for a second host.
    let w = under(Some(Autonomy::Assisted), Mode::Allow);
    w.gate.update(|p| p.limits = Limits { hosts: Some(1), ..Limits::NONE });
    w.fake.hang.store(true, Ordering::SeqCst);
    let first = w.by("claude", "run_command", uptime());
    let q = w.question().await;
    w.queue.answer(q.id, true);
    w.until(|w| w.runs() == 1).await;
    // Told so before anyone is asked.
    assert!(why(&w.claude("run_command", run_on("db", "uptime")).await).contains("busy on another host"));
    assert!(w.gate.pending().is_empty());
    w.gate.kill();
    assert!(first.await.unwrap().is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn changes_that_come_together_cannot_pass_a_limit_together() {
    let w = limited(Limits { per_window: Some(5), ..Limits::NONE });
    let calls: Vec<_> =
        (0..8).map(|n| w.by("claude", "run_command", run_on("web", &format!("echo {n}")))).collect();
    let mut ok = 0;
    for c in calls {
        ok += usize::from(c.await.unwrap().is_ok());
    }
    assert_eq!(ok, 5);
    assert_eq!(w.runs(), 5);
    assert_eq!(w.gate.paused(Some("claude")).map(|p| p.why), Some(Why::Requests));
    assert_eq!(w.said(Event::Control).iter().filter(|c| c.contains("paused:")).count(), 1);

    // The same with the limit a minute has, in rounds, since one program has only so many calls at once.
    let w = limited(Limits { per_minute: Some(7), ..Limits::NONE });
    let mut ok = 0;
    for round in 0..3 {
        let calls: Vec<_> = (0..8)
            .map(|n| w.by("claude", "run_command", run_on("web", &format!("echo {round} {n}"))))
            .collect();
        for c in calls {
            ok += usize::from(c.await.unwrap().is_ok());
        }
    }
    assert_eq!((ok, w.runs()), (7, 7));
}

#[tokio::test]
async fn a_person_pauses_and_resumes_a_program() {
    let w = under(Some(Autonomy::Full), Mode::Allow);
    assert!(w.gate.pause(Some("claude")));
    assert!(!w.gate.pause(Some("claude")), "it was paused already");
    assert_eq!(w.gate.paused(Some("claude")).map(|p| p.why), Some(Why::Person));
    assert_eq!(w.gate.pauses().len(), 1);
    let r = w.claude("run_command", uptime()).await;
    assert_eq!(why(&r), "a person paused this program in Shellglow; a person can let it go on in Shellglow");
    assert!(w.claude("read_terminal", json!({"session": "s-web"})).await.is_ok());
    assert!(w.gate.call_from("tester", Some("codex"), "run_command", uptime()).await.is_ok());
    // Paused while a question about it waits: a yes to that question starts nothing.
    let w2 = under(Some(Autonomy::Assisted), Mode::Allow);
    let call = w2.by("claude", "run_command", uptime());
    let q = w2.question().await;
    assert!(w2.gate.pause(Some("claude")));
    w2.queue.answer(q.id, true);
    assert!(why(&call.await.unwrap()).starts_with("a person paused this program"));
    assert_eq!(w2.runs(), 0);
    // What it already started goes on: pausing stops nothing that runs.
    let w3 = under(Some(Autonomy::Full), Mode::Allow);
    w3.fake.hang.store(true, Ordering::SeqCst);
    let running = w3.by("claude", "run_command", uptime());
    w3.until(|w| w.runs() == 1).await;
    assert!(w3.gate.pause(Some("claude")));
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert!(!running.is_finished());
    w3.gate.kill();
    assert!(running.await.unwrap().is_err());
    // Resuming is a person's doing, and not possible while nothing is allowed at all.
    w.gate.update(PermissionSet::disable);
    assert!(matches!(w.gate.resume(Some("claude")), Err(Error::Denied(_))));
    w.gate.update(|p| p.enable(NOW));
    w.gate.kill();
    assert!(matches!(w.gate.resume(Some("claude")), Err(Error::Denied(_))));
    w.gate.release();
    assert_eq!(
        w.gate.paused(Some("claude")).map(|p| p.why),
        Some(Why::Person),
        "the kill switch lifts no pause"
    );
    assert!(w.gate.resume(Some("claude")).unwrap());
    assert!(w.claude("run_command", uptime()).await.is_ok());
    assert!(w.has(Event::Control, "person: paused the program"));
    assert!(w.has(Event::Control, "person: let the program go on"));
    // A pause read back after a restart counts from the first call.
    let again = under(Some(Autonomy::Full), Mode::Allow);
    again.gate.restore_pauses(vec![(Some("claude".into()), Pause { why: Why::Window, at: NOW - 50 })]);
    assert!(why(&again.claude("run_command", uptime()).await).starts_with("the time this program may work"));
    assert!(again.gate.call_from("tester", Some("codex"), "run_command", uptime()).await.is_ok());
}

#[tokio::test]
async fn stopping_a_program_on_a_host_cancels_its_calls_there_and_pauses_it() {
    let w = under(Some(Autonomy::Full), Mode::Allow);
    w.fake.set_control("s-web", held_by("claude"));
    w.fake.set_control("s-db", held_by("claude"));
    w.fake.hang.store(true, Ordering::SeqCst);
    let here = w.by("claude", "run_command", uptime());
    let elsewhere = w.by("claude", "run_command", run_on("db", "uptime"));
    let other = w.by("codex", "run_command", uptime());
    w.until(|w| w.runs() == 3).await;
    assert_eq!(w.gate.busy(Some("claude"), Some("web"), None), (true, false));
    assert_eq!(w.gate.stop_on(Some("claude"), Some("web"), Some("web-label")), 1);
    assert!(matches!(here.await.unwrap(), Err(Error::Cancelled)));
    assert!(!elsewhere.is_finished() && !other.is_finished());
    // Its terminals there go back to the person; those elsewhere stay.
    assert_eq!(w.fake.control("s-web"), taken_back());
    assert_eq!(w.fake.control("s-db"), held_by("claude"));
    // Paused everywhere, so nothing new starts until a person says so.
    assert_eq!(w.gate.paused(Some("claude")).map(|p| p.why), Some(Why::Person));
    assert_eq!(w.gate.paused(Some("codex")), None);
    assert!(
        w.has(Event::Control, "person: stopped the program here: 1 calls cancelled, 1 terminals taken back")
    );
    assert_eq!(w.gate.busy(Some("claude"), Some("web"), None), (false, false));
    w.gate.kill();
    assert!(elsewhere.await.unwrap().is_err() && other.await.unwrap().is_err());
}

#[tokio::test]
async fn the_kill_switch_ends_everything_a_program_was_given() {
    let w = under(Some(Autonomy::Assisted), Mode::Allow);
    w.gate.update(|p| p.sharing = true);
    w.fake.set_control("s-web", held_by("claude"));
    w.fake.set_control("s-db", held_by("codex"));
    w.gate.raise(Some("claude"), "web", None, Autonomy::Full, 60).unwrap();
    w.fake.hang.store(true, Ordering::SeqCst);
    let running = w.by("claude", "run_command", uptime());
    w.until(|w| w.runs() == 1).await;
    let asked = w.by("codex", "run_command", uptime());
    let q = w.question().await;
    w.gate.kill();
    assert!(running.await.unwrap().is_err() && asked.await.unwrap().is_err());
    assert!(w.gate.pending().is_empty());
    assert!(!w.queue.answer(q.id, true), "a question that is gone can't be answered");
    assert!(w.gate.elevations().is_empty());
    assert_eq!(w.fake.control("s-web"), taken_back());
    assert_eq!(w.fake.control("s-db"), taken_back());
    // Released, nothing comes back: no raised profile, no terminal.
    w.gate.release();
    w.fake.hang.store(false, Ordering::SeqCst);
    let call = w.by("claude", "run_command", uptime());
    let q = w.question().await;
    assert_eq!(q.profile, Some(Autonomy::Assisted));
    w.queue.answer(q.id, false);
    assert!(denied(&call.await.unwrap()));
    let r = w.claude("send_input", typing("s-web")).await;
    assert!(why(&r).contains("is the person's again"), "{r:?}");
    assert!(w.gate.pending().is_empty());
}

// ---------------------------------------------------------------------------------------------------------
// Where a command works

#[tokio::test]
async fn a_command_runs_once_wherever_it_is_shown_and_answers_the_same() {
    let background = under(Some(Autonomy::Full), Mode::Allow);
    let a = background.claude("run_command", uptime()).await.unwrap();
    let about = |w: &World| w.fake.did().into_iter().filter(|d| d.contains("uptime")).collect::<Vec<_>>();
    assert_eq!(about(&background), ["run web uptime"]);
    assert_eq!(background.said(Event::Allowed), ["tester: full"]);

    let shown = under(Some(Autonomy::Full), Mode::Allow);
    shown.gate.update(|p| p.handling = Handling::Dedicated);
    let b = shown.claude("run_command", uptime()).await.unwrap();
    assert_eq!(
        about(&shown),
        ["show web uptime for Some(\"claude\")", "run web uptime"],
        "shown, and run exactly once"
    );
    assert_eq!(a, b, "the program gets the same answer either way");
    assert_eq!(shown.said(Event::Allowed), ["tester: full; shown in the program's own tab"]);
    // A snippet is a command like any other.
    assert!(shown.claude("run_snippet", json!({"host": "web", "snippet": "ok"})).await.is_ok());
    assert_eq!(shown.fake.count("show web "), 2);
    assert_eq!(shown.runs(), 2);
    // Nothing else opens or shows anything: looking, files, forwards.
    for (tool, args) in everything(&shown) {
        if !matches!(tool, "run_command" | "run_snippet") {
            assert!(shown.claude(tool, args).await.is_ok(), "{tool}");
        }
    }
    assert_eq!(shown.fake.count("show "), 2);
    // Where nothing can show it, it isn't run out of sight instead.
    shown.fake.no_views.store(true, Ordering::SeqCst);
    assert!(matches!(shown.claude("run_command", uptime()).await, Err(Error::Unsupported(_))));
    assert_eq!(shown.runs(), 2);
    // What a command printed is never on record, shown or not.
    assert!(!shown.record().contains("ok token") && !shown.record().contains("abc123"));
}

#[tokio::test]
async fn a_person_who_wants_to_be_asked_says_where_each_command_works() {
    let w = under(Some(Autonomy::Full), Mode::Allow);
    w.gate.update(|p| p.handling = Handling::Ask);
    // Asked where, though the rules allow it: the question says so and offers both ways.
    let call = w.by("claude", "run_command", uptime());
    let q = w.question().await;
    assert_eq!(q.why, "the person chooses where it works");
    assert_eq!(
        q.place,
        Some(PlaceQuestion {
            choices: vec![Handling::Dedicated, Handling::Background],
            terminals: Vec::new(),
            can_remember: true
        })
    );
    assert_eq!((q.standing.clone(), q.share.clone()), (None, None));
    assert!(w.queue.answer_at(q.id, Placed { place: Place::Dedicated, remember: false }));
    assert!(call.await.unwrap().is_ok());
    assert_eq!((w.fake.count("show web uptime"), w.runs()), (1, 1));
    assert_eq!(w.said(Event::Approved), ["tester: full; shown in the program's own tab"]);
    // Not remembered: asked again. A plain yes says nothing about where, so nothing runs.
    let call = w.by("claude", "run_command", uptime());
    let q = w.question().await;
    assert!(w.queue.answer(q.id, true));
    assert_eq!(why(&call.await.unwrap()), "the person didn't say where it should work");
    // Nor does a place that wasn't offered.
    let call = w.by("claude", "run_command", uptime());
    let q = w.question().await;
    assert!(w.queue.answer_at(q.id, Placed { place: Place::Shared("s-web".into()), remember: true }));
    assert_eq!(why(&call.await.unwrap()), "the person didn't say where it should work");
    // A no is a no.
    let call = w.by("claude", "run_command", uptime());
    let q = w.question().await;
    assert!(w.queue.answer(q.id, false));
    assert_eq!(why(&call.await.unwrap()), "the person said no");
    assert_eq!(w.runs(), 1);
    assert!(w.gate.permissions().places.is_empty());

    // Remembered for this program on this host: no question there from now on.
    let call = w.by("claude", "run_command", uptime());
    let q = w.question().await;
    assert!(w.queue.answer_at(q.id, Placed { place: Place::Background, remember: true }));
    assert!(call.await.unwrap().is_ok());
    assert_eq!(
        w.gate.permissions().places,
        [Remembered { program: Some("claude".into()), host: "web".into(), place: Handling::Background }]
    );
    assert_eq!(*w.fake.kept.lock().unwrap(), w.gate.permissions().places, "handed over to be saved");
    assert!(w.claude("run_command", run_on("web", "df -h")).await.is_ok());
    assert_eq!((w.fake.count("show "), w.runs()), (1, 3));
    // Another host, another program: asked.
    for (program, host) in [("claude", "db"), ("codex", "web")] {
        let call = w.by(program, "run_command", run_on(host, "uptime"));
        let q = w.question().await;
        assert!(q.place.is_some(), "{program} on {host}");
        w.queue.answer(q.id, false);
        assert!(denied(&call.await.unwrap()));
    }
    // What was remembered counts only while the organisation still allows it. With one way left there is
    // nothing to choose, so nobody is asked where.
    w.gate.update(|p| {
        p.tighten(&AccessPolicy {
            allowed_places: Some([Handling::Dedicated, Handling::Ask].into_iter().collect()),
            ..AccessPolicy::default()
        });
    });
    assert!(w.claude("run_command", uptime()).await.is_ok());
    assert_eq!(w.fake.count("show web uptime"), 2);
}

#[tokio::test]
async fn one_question_asks_whether_and_where_and_only_a_yes_to_whether_is_a_persons_approval() {
    // The rules ask and the person wants to say where: one question, not two.
    let w = under(Some(Autonomy::Assisted), Mode::Allow);
    w.gate.update(|p| {
        p.handling = Handling::Ask;
        p.limits = Limits { per_window: Some(1), ..Limits::NONE };
    });
    for _ in 0..3 {
        let call = w.by("claude", "run_command", uptime());
        let q = w.question().await;
        assert_eq!(q.why, "under Assisted, every change is asked about");
        assert!(q.place.is_some());
        w.queue.answer_at(q.id, Placed { place: Place::Background, remember: false });
        assert!(call.await.unwrap().is_ok());
    }
    assert_eq!(w.gate.reading(Some("claude")).used, 0, "the person approved each of them");

    // Asked only where: that is not a yes to the change, so it counts against the limits.
    let w = limited(Limits { per_window: Some(1), ..Limits::NONE });
    w.gate.update(|p| p.handling = Handling::Ask);
    let call = w.by("claude", "run_command", uptime());
    let q = w.question().await;
    w.queue.answer_at(q.id, Placed { place: Place::Background, remember: false });
    assert!(call.await.unwrap().is_ok());
    assert_eq!(w.gate.reading(Some("claude")).used, 1);
    // Past the limit it is paused when the next one would start, whatever is answered about where.
    let call = w.by("claude", "run_command", uptime());
    let q = w.question().await;
    w.queue.answer_at(q.id, Placed { place: Place::Background, remember: false });
    assert!(denied(&call.await.unwrap()));
    assert_eq!(w.gate.paused(Some("claude")).map(|p| p.why), Some(Why::Requests));
    assert_eq!(w.runs(), 1);
    // And once paused, nobody is asked anything.
    assert!(denied(&w.claude("run_command", uptime()).await));
    assert!(w.gate.pending().is_empty());
}

#[tokio::test]
async fn an_organisation_decides_which_ways_there_are() {
    let only = |places: &[Handling]| AccessPolicy {
        allowed_places: Some(places.iter().copied().collect()),
        ..AccessPolicy::default()
    };
    let none = "your organisation allows no way for this to be run";
    // Background chosen, but only a tab of its own is allowed: shown.
    let w = under(Some(Autonomy::Full), Mode::Allow);
    w.gate.update(|p| {
        p.tighten(&only(&[Handling::Dedicated]));
    });
    assert!(w.claude("run_command", uptime()).await.is_ok());
    assert_eq!(w.fake.count("show "), 1);
    // A tab chosen, but only out of sight is allowed: no tab.
    let w = under(Some(Autonomy::Full), Mode::Allow);
    w.gate.update(|p| {
        p.handling = Handling::Dedicated;
        p.tighten(&only(&[Handling::Background]));
    });
    assert!(w.claude("run_command", uptime()).await.is_ok());
    assert_eq!((w.fake.count("show "), w.runs()), (0, 1));
    // Only asking allowed, and neither way to answer: nothing that needs a place runs, and looking still works.
    let w = under(Some(Autonomy::Full), Mode::Allow);
    w.gate.update(|p| {
        p.tighten(&only(&[Handling::Ask]));
    });
    assert_eq!(why(&w.claude("run_command", uptime()).await), none);
    assert!(w.claude("list_hosts", json!({})).await.is_ok());
    assert!(w.gate.pending().is_empty());
    assert_eq!(w.runs(), 0);
    // No way at all.
    let w = under(Some(Autonomy::Full), Mode::Allow);
    w.gate.update(|p| {
        p.tighten(&only(&[]));
    });
    assert_eq!(why(&w.claude("run_command", uptime()).await), none);
    assert_eq!(w.runs(), 0);
}

// ---------------------------------------------------------------------------------------------------------
// Terminals

#[tokio::test]
async fn a_terminal_a_program_opens_is_its_own() {
    let w = under(Some(Autonomy::Full), Mode::Allow);
    w.fake.track();
    let opened = w.claude("open_session", json!({"host": "web"})).await.unwrap();
    let id = opened["session"].as_str().unwrap().to_string();
    assert_eq!(w.fake.control(&id), own_of("claude"));
    // It types there without anyone being asked to share anything.
    assert!(w.claude("send_input", typing(&id)).await.is_ok());
    assert_eq!(w.fake.count(&format!("send {id}")), 1);
    // Asked for again, it gets the one it has; another program gets its own, on another host too.
    assert_eq!(w.claude("open_session", json!({"host": "web"})).await.unwrap()["session"], id.as_str());
    let codex =
        w.gate.call_from("tester", Some("codex"), "open_session", json!({"host": "web"})).await.unwrap();
    let on_db = w.claude("open_session", json!({"host": "db"})).await.unwrap();
    assert_ne!(codex["session"], id.as_str());
    assert_ne!(on_db["session"], id.as_str());
    assert_eq!(w.fake.control(on_db["session"].as_str().unwrap()), own_of("claude"));
    // One program can't type into, or close, another's.
    let theirs = codex["session"].as_str().unwrap();
    assert_eq!(
        why(&w.claude("send_input", typing(theirs)).await),
        "another AI program is using that terminal"
    );
    assert_eq!(
        why(&w.claude("close_session", json!({"session": theirs})).await),
        "another AI program is using that terminal"
    );
    assert_eq!(w.fake.count(&format!("send {theirs}")), 0);
    // Its own it may close, by the rules alone.
    assert!(w.claude("close_session", json!({"session": id})).await.is_ok());
    assert!(w.gate.pending().is_empty());
    assert_eq!(w.fake.count("open "), 4);
}

#[tokio::test]
async fn typing_into_a_persons_terminal_needs_them_to_share_it_whatever_the_rules_allow() {
    for profile in [None, Some(Autonomy::Assisted), Some(Autonomy::Semi), Some(Autonomy::Full)] {
        let w = under(profile, Mode::Allow);
        w.fake.track();
        w.gate.update(|p| p.sharing = true);
        let call = w.by("claude", "send_input", typing("s-web"));
        let q = w.question().await;
        assert_eq!(q.share.as_deref(), Some("s-web"));
        // The rules' own reason comes first where they ask too; the question says what a yes gives either way.
        let by_rules = match profile {
            Some(Autonomy::Assisted) => "under Assisted, every change is asked about",
            Some(Autonomy::Semi) => "under Semi-autonomous, a change is asked about once in each session",
            _ => "it is a terminal the person opened",
        };
        assert_eq!(q.why, by_rules);
        assert!(q.what.starts_with("share this terminal with the program, and type: uptime"), "{}", q.what);
        assert_eq!(q.standing, None, "sharing is never allowed for good");
        assert_eq!(w.fake.control("s-web"), person(), "nothing is handed over before the yes");
        assert_eq!(w.fake.count("send "), 0);
        assert!(w.queue.answer(q.id, true));
        assert!(call.await.unwrap().is_ok(), "{profile:?}");
        assert_eq!(w.fake.control("s-web"), held_by("claude"));
        let did = w.fake.did();
        let hand = did.iter().position(|d| d.starts_with("hand s-web to Some(\"claude\")")).unwrap();
        let send = did.iter().position(|d| d.starts_with("send s-web")).unwrap();
        assert!(hand < send, "handed over, then typed: {did:?}");
        assert!(w.has(Event::Control, "tester: the person shared this terminal with the program"));
    }
}

#[tokio::test]
async fn a_shared_terminal_is_typed_into_by_the_rules_until_it_is_taken_back() {
    let w = under(Some(Autonomy::Full), Mode::Allow);
    w.fake.track();
    w.gate.update(|p| {
        p.sharing = true;
        p.limits = Limits { per_window: Some(2), ..Limits::NONE };
    });
    let (q, r) = w.asked_and_yes("send_input", typing("s-web")).await;
    assert!(r.is_ok() && q.share.is_some());
    assert_eq!(w.gate.reading(Some("claude")).used, 0, "the person said yes to that one");
    // From here on it is the program's: typed into as the rules say, and counted like any change.
    assert!(w.claude("send_input", typing("s-web")).await.is_ok());
    assert!(w.claude("send_input", typing("s-web")).await.is_ok());
    assert_eq!(w.gate.reading(Some("claude")).used, 2);
    assert_eq!(w.fake.count("send s-web"), 3);
    // Sharing gives the terminal, not a way around the rules: what is refused stays refused there.
    let secret = json!({"session": "s-web", "text": "cat /etc/shadow\n"});
    assert!(denied(&w.claude("send_input", secret).await));
    // Under Assisted every line typed there is still asked about, without sharing being asked again.
    w.gate.update(|p| p.autonomy = Some(Autonomy::Assisted));
    let (q, r) = w.asked_and_yes("send_input", typing("s-web")).await;
    assert!(r.is_ok());
    assert_eq!((q.share, q.why.as_str()), (None, "under Assisted, every change is asked about"));

    // The person takes it back while a question about it waits: the question goes, the call ends, and the old
    // question can't be answered any more.
    let call = w.by("claude", "send_input", typing("s-web"));
    let q = w.question().await;
    assert_eq!(w.gate.busy(Some("claude"), None, Some("s-web")), (false, true));
    w.fake.set_control("s-web", taken_back());
    assert_eq!(w.gate.taken_over("s-web", Some("claude"), Some("web-label")), 1);
    assert!(matches!(call.await.unwrap(), Err(Error::Cancelled)));
    assert!(w.gate.pending().is_empty());
    assert!(!w.queue.answer(q.id, true));
    assert_eq!(w.fake.count("send s-web"), 4);
    assert!(w.has(Event::Control, "person: took the terminal back from the program"));
    // It doesn't get it again by asking: only the person can share it anew.
    let r = w.claude("send_input", typing("s-web")).await;
    assert!(why(&r).contains("is the person's again"), "{r:?}");
    assert!(w.gate.pending().is_empty());
    assert_eq!(w.fake.count("send s-web"), 4);
    // Shared anew from the tab: on record as the person's doing, and it types again.
    w.fake.set_control("s-web", held_by("claude"));
    w.gate.shared("s-web", Some("claude"), Some("web-label")).unwrap();
    assert!(w.has(Event::Control, "person: shared a terminal with the program"));
    let (_, r) = w.asked_and_yes("send_input", typing("s-web")).await;
    assert!(r.is_ok());
}

#[tokio::test]
async fn a_terminal_that_cannot_be_shared_is_refused_without_a_question() {
    let w = under(Some(Autonomy::Full), Mode::Allow);
    w.fake.track();
    // The person doesn't share terminals at all (the setting is off).
    let r = w.claude("send_input", typing("s-web")).await;
    assert!(why(&r).contains("open_session"), "{r:?}");
    // The organisation forbids it, whatever the person chose.
    w.gate.update(|p| {
        p.sharing = true;
        p.tighten(&AccessPolicy { sharing_allowed: Some(false), ..AccessPolicy::default() });
    });
    assert!(denied(&w.claude("send_input", typing("s-web")).await));
    // It is asking for a password, runs a full-screen program, has a half-typed line: whatever blocks it.
    let w = under(Some(Autonomy::Full), Mode::Allow);
    w.gate.update(|p| p.sharing = true);
    let blocked = Control::Person { barred: false, blocker: Some("something is typed there and not sent") };
    w.fake.set_control("s-web", blocked);
    let r = w.claude("send_input", typing("s-web")).await;
    assert!(why(&r).contains("something is typed there and not sent"), "{r:?}");
    // The person said no: nothing is handed over and nothing typed.
    w.fake.set_control("s-web", person());
    let call = w.by("claude", "send_input", typing("s-web"));
    let q = w.question().await;
    w.queue.answer(q.id, false);
    assert_eq!(why(&call.await.unwrap()), "the person said no");
    // Nobody answers: the same.
    let quick = world_with(
        vec![grant(Scope::All, Mode::Allow)],
        GateOptions { approval_timeout: Duration::from_millis(40), ..options() },
    );
    quick.fake.track();
    quick.gate.update(|p| p.sharing = true);
    assert_eq!(why(&quick.claude("send_input", typing("s-web")).await), "nobody answered in time");
    for world in [&w, &quick] {
        assert_eq!(world.fake.control("s-web"), person());
        assert_eq!(world.fake.count("send "), 0);
        assert_eq!(world.fake.count("hand "), 0);
    }
    assert!(w.gate.pending().is_empty());
    // A rule that doesn't share the host shares no terminal on it either, and asks nobody.
    let narrow = world(vec![grant(Scope::Host("db".into()), Mode::Allow)]);
    narrow.fake.track();
    narrow.gate.update(|p| p.sharing = true);
    assert!(narrow.claude("send_input", typing("s-web")).await.is_err());
    assert!(narrow.gate.pending().is_empty());
    // Locked: nothing is shared, nobody is asked.
    w.fake.is_locked.store(true, Ordering::SeqCst);
    assert_eq!(why(&w.claude("send_input", typing("s-web")).await), "Shellglow is locked");
    assert!(w.gate.pending().is_empty());
}

#[tokio::test]
async fn two_programs_asking_for_the_same_terminal_cannot_both_get_it() {
    let w = under(Some(Autonomy::Full), Mode::Allow);
    w.fake.track();
    w.gate.update(|p| p.sharing = true);
    let a = w.by("claude", "send_input", typing("s-web"));
    let q = w.question().await;
    assert_eq!(q.program.as_deref(), Some("claude"));
    // The second waits its turn at that terminal: one thing at a time is typed there, and asked about.
    let b = w.by("codex", "send_input", typing("s-web"));
    tokio::time::sleep(Duration::from_millis(40)).await;
    assert_eq!(w.gate.pending().len(), 1);
    assert!(w.queue.answer(q.id, true));
    assert!(a.await.unwrap().is_ok());
    // By then it is the first one's: the second is told so, and the person is not asked to give it twice.
    assert_eq!(why(&b.await.unwrap()), "another AI program is using that terminal");
    assert!(w.gate.pending().is_empty());
    assert_eq!(w.fake.count("send s-web"), 1, "only the one who got it typed");
    assert_eq!(w.fake.count("hand s-web"), 1);
    assert_eq!(w.fake.control("s-web"), held_by("claude"));
}

#[tokio::test]
async fn closing_a_persons_terminal_is_always_asked_about() {
    let w = under(Some(Autonomy::Full), Mode::Allow);
    w.fake.track();
    let call = w.by("claude", "close_session", json!({"session": "s-web"}));
    let q = w.question().await;
    assert_eq!(q.why, "it is a terminal the person opened");
    assert_eq!((q.share.clone(), q.standing.clone()), (None, None));
    w.queue.answer(q.id, false);
    assert!(denied(&call.await.unwrap()));
    assert_eq!(w.fake.count("close "), 0);
    let (_, r) = w.asked_and_yes("close_session", json!({"session": "s-web"})).await;
    assert!(r.is_ok());
    assert_eq!(w.fake.count("close s-web"), 1);
}

#[tokio::test]
async fn a_person_who_is_asked_may_give_one_of_their_terminals_instead_of_a_new_one() {
    let w = under(Some(Autonomy::Full), Mode::Allow);
    w.fake.track();
    w.gate.update(|p| {
        p.sharing = true;
        p.handling = Handling::Ask;
    });
    // None of theirs is open on that host: the program just gets its own.
    assert!(w.claude("open_session", json!({"host": "db"})).await.is_ok());
    assert!(w.gate.pending().is_empty());
    // One is: they are offered it beside a new one.
    let theirs = Candidate { session: "s-web".into(), title: "web".into() };
    w.fake.offered.lock().unwrap().push(("web".into(), theirs.clone()));
    let call = w.by("claude", "open_session", json!({"host": "web"}));
    let q = w.question().await;
    let place = q.place.clone().unwrap();
    assert_eq!((place.choices, place.terminals), (vec![Handling::Dedicated], vec![theirs]));
    assert!(w.queue.answer_at(q.id, Placed { place: Place::Shared("s-web".into()), remember: true }));
    assert_eq!(call.await.unwrap().unwrap()["session"], "s-web");
    assert_eq!(w.fake.control("s-web"), held_by("claude"));
    assert_eq!(w.fake.count("open web"), 0, "no new terminal was opened");
    assert!(w.gate.permissions().places.is_empty(), "a picked terminal is never remembered");
    assert!(w.has(Event::Approved, "tester: full; in a terminal the person shared"));
    assert!(w.has(Event::Control, "person: shared a terminal with the program"));
    // One that isn't on offer can't be picked: not one on another host, not one a program has by now.
    let other = Candidate { session: "s-web-2".into(), title: "web (2)".into() };
    w.fake.offered.lock().unwrap().push(("web".into(), other.clone()));
    let call = w.by("codex", "open_session", json!({"host": "web"}));
    let q = w.question().await;
    assert_eq!(q.place.clone().unwrap().terminals, vec![other]);
    assert!(w.queue.answer_at(q.id, Placed { place: Place::Shared("s-db".into()), remember: false }));
    assert_eq!(why(&call.await.unwrap()), "the person didn't say where it should work");
    let call = w.by("codex", "open_session", json!({"host": "web"}));
    let q = w.question().await;
    assert!(w.queue.answer_at(q.id, Placed { place: Place::Shared("s-web".into()), remember: false }));
    assert_eq!(why(&call.await.unwrap()), "the person didn't say where it should work");
    assert_eq!(w.fake.control("s-web"), held_by("claude"));
    // And one that changed hands while the question waited isn't handed over.
    let call = w.by("codex", "open_session", json!({"host": "web"}));
    let q = w.question().await;
    w.fake.set_control("s-web-2", held_by("claude"));
    assert!(w.queue.answer_at(q.id, Placed { place: Place::Shared("s-web-2".into()), remember: false }));
    assert_eq!(why(&call.await.unwrap()), "that terminal can't be shared any more; call open_session again");
    assert_eq!(w.fake.control("s-web-2"), held_by("claude"));
    w.fake.set_control("s-web-2", person());
    // A new one of its own, remembered: no question next time.
    let call = w.by("codex", "open_session", json!({"host": "web"}));
    let q = w.question().await;
    assert!(w.queue.answer_at(q.id, Placed { place: Place::Dedicated, remember: true }));
    assert!(call.await.unwrap().is_ok());
    let again = w.gate.call_from("tester", Some("codex"), "open_session", json!({"host": "web"})).await;
    assert!(again.is_ok());
    // Sharing turned off while the question waits: a terminal picked then is not handed over.
    w.fake
        .offered
        .lock()
        .unwrap()
        .push(("db".into(), Candidate { session: "s-db".into(), title: "db".into() }));
    let call = w.by("cursor", "open_session", json!({"host": "db"}));
    let q = w.question().await;
    w.gate.update(|p| p.sharing = false);
    assert!(w.queue.answer_at(q.id, Placed { place: Place::Shared("s-db".into()), remember: false }));
    assert!(denied(&call.await.unwrap()));
    assert_eq!(w.fake.control("s-db"), person());
    // Sharing turned off: their terminals are not offered at all.
    let other = w.gate.call_from("tester", Some("cursor"), "open_session", json!({"host": "web"})).await;
    assert!(other.is_ok());
    assert!(w.gate.pending().is_empty());
    // Nor is one offered to a program the rules don't let type on that host: it could do nothing with it.
    let opens = Grant { tools: [Tool::OpenSession].into_iter().collect(), ..grant(Scope::All, Mode::Allow) };
    let w = world(vec![opens]);
    w.fake.track();
    w.gate.update(|p| {
        p.autonomy = Some(Autonomy::Full);
        p.sharing = true;
        p.handling = Handling::Ask;
    });
    w.fake
        .offered
        .lock()
        .unwrap()
        .push(("web".into(), Candidate { session: "s-web".into(), title: "web".into() }));
    assert!(w.claude("open_session", json!({"host": "web"})).await.is_ok());
    assert!(w.gate.pending().is_empty());
    assert_eq!(w.fake.control("s-web"), person());
}

#[tokio::test]
async fn a_program_that_is_no_longer_connected_keeps_no_terminal() {
    let w = under(Some(Autonomy::Full), Mode::Allow);
    let (claude, _) = Program::connect("claude", "Claude Code", NOW).unwrap();
    let (codex, _) = Program::connect("codex", "Codex", NOW).unwrap();
    w.gate.set_programs(vec![claude.clone(), codex.clone()]);
    w.fake.track();
    w.fake.set_control("s-db", held_by("codex"));
    w.gate.update(|p| p.sharing = true);
    let opened =
        w.gate.call_by("tester", Some(&claude), "open_session", json!({"host": "web"})).await.unwrap();
    assert!(w.fake.did().contains(&"open web for Some(\"claude\")".to_string()));
    // The terminal knows the program by the name the person gave it.
    let (gate, known) = (w.gate.clone(), claude.clone());
    let call =
        tokio::spawn(
            async move { gate.call_by("tester", Some(&known), "send_input", typing("s-web")).await },
        );
    let q = w.question().await;
    w.queue.answer(q.id, true);
    assert!(call.await.unwrap().is_ok());
    let did = w.fake.did();
    assert!(did.contains(&"hand s-web to Some(\"claude\") (Claude Code)".to_string()), "{did:?}");
    // Disconnected, or given a new key: what it held goes back, the other program's stays.
    let (again, _) = Program::connect("claude", "Claude Code", NOW).unwrap();
    w.gate.set_programs(vec![again, codex]);
    assert_eq!(w.fake.control("s-web"), taken_back());
    assert_eq!(w.fake.control(opened["session"].as_str().unwrap()), taken_back());
    assert_eq!(w.fake.control("s-db"), held_by("codex"));
    // On record as the person's doing, with the program it was about.
    let all = w.gate.audit().query(&AuditFilter::default()).unwrap();
    let cut: Vec<_> = all
        .iter()
        .filter(|e| e.reason.as_deref() == Some("the program was disconnected: 2 terminals taken back"))
        .map(|e| (e.client.as_str(), e.program.as_deref()))
        .collect();
    assert_eq!(cut, [("person", Some("claude"))]);
}

#[tokio::test]
async fn the_record_of_all_this_holds_together_and_keeps_nothing_it_should_not() {
    let w = under(Some(Autonomy::Semi), Mode::Allow);
    w.fake.track();
    w.gate.update(|p| {
        p.sharing = true;
        p.handling = Handling::Dedicated;
        p.limits = Limits::careful();
    });
    let (_, r) = w.asked_and_yes("run_command", uptime()).await;
    assert!(r.is_ok());
    assert!(w.claude("run_command", uptime()).await.is_ok());
    let secret = json!({"session": "s-web", "text": "export TOKEN=abc123\n"});
    let (_, r) = w.asked_and_yes("send_input", secret).await;
    assert!(r.is_ok());
    w.gate.pause(Some("claude"));
    w.gate.resume(Some("claude")).unwrap();
    w.gate.raise(Some("claude"), "web", Some("web-label"), Autonomy::Full, 5).unwrap();
    w.gate.stop_on(Some("claude"), Some("web"), Some("web-label"));
    w.gate.taken_over("s-web", Some("claude"), Some("web-label"));
    w.gate.kill();
    // The chain is whole, and every step a person took is in it: under their name, or, where it answered a
    // call, in that call's own lines.
    let n = w.gate.audit().verify().unwrap();
    assert!(n >= 20, "{n}");
    let controls = w.said(Event::Control);
    for said in [
        "person: paused the program",
        "person: let the program go on",
        "person: raised the profile to full for 5 minutes",
        "person: took the terminal back from the program",
        "person: stopped with the kill switch",
        "tester: the person shared this terminal with the program",
    ] {
        assert!(controls.contains(&said.to_string()), "{said} is missing from {controls:?}");
    }
    // Nothing a terminal showed or a command printed, and nothing that was typed, is in it.
    let record = w.record();
    for secret in ["abc123", "ok token", "hunter2", "secretbody", "TOKEN="] {
        assert!(!record.contains(secret), "{secret} is on record");
    }
    // Every line of a person's is theirs alone: no program's name stands in for them.
    let all = w.gate.audit().query(&AuditFilter::default()).unwrap();
    let persons: Vec<_> = all.iter().filter(|e| e.client == "person").collect();
    assert!(persons.len() >= 8, "{persons:?}");
    assert!(persons.iter().all(|e| e.event == Event::Control && e.tool == "ai_access"));
}

/// A gate that waits only a moment before a program that went away loses its terminals.
fn impatient() -> World {
    let options = GateOptions { handback_after: Duration::from_millis(60), ..options() };
    let w = world_with(vec![grant(Scope::All, Mode::Allow)], options);
    w.gate.update(|p| {
        p.autonomy = Some(Autonomy::Full);
        p.sharing = true;
    });
    w
}
const GONE_FOR_GOOD: &str = "shellglow: the program is not connected any more: 1 terminals taken back";

#[tokio::test]
async fn a_program_that_went_away_keeps_no_terminal_once_it_has_been_gone_a_while() {
    let w = impatient();
    let (claude, _key) = Program::connect("claude", "Claude", NOW).unwrap();
    w.fake.set_control("s-web", held_by("claude"));
    w.fake.set_control("s-db", held_by("codex"));
    // Two connections: it is here until the last one closes.
    let (first, second) = (w.gate.connected(Some(&claude)), w.gate.connected(Some(&claude)));
    assert!(w.gate.is_here(Some("claude")) && !w.gate.is_here(Some("codex")) && !w.gate.is_here(None));
    drop(first);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(w.fake.control("s-web"), held_by("claude"));
    // Gone, and back before the time is up (a program that only started its connection again): it keeps it.
    drop(second);
    assert!(!w.gate.is_here(Some("claude")));
    let back = w.gate.connected(Some(&claude));
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(w.fake.control("s-web"), held_by("claude"));
    assert_eq!(w.fake.count("let go"), 0);
    assert!(!w.has(Event::Control, GONE_FOR_GOOD));
    // Gone for good: what it held is the person's again, nothing of another program's is touched, and it is
    // on record as something Shellglow did, not the person.
    drop(back);
    w.until(|w| w.fake.control("s-web") == taken_back()).await;
    assert_eq!(w.fake.control("s-db"), held_by("codex"));
    w.until(|w| w.has(Event::Control, GONE_FOR_GOOD)).await;
    assert_eq!(w.fake.count("let go"), 1);
    // Coming in again doesn't give it back: only the person shares it anew.
    let _again = w.gate.connected(Some(&claude));
    let r = w.claude("send_input", typing("s-web")).await;
    assert!(why(&r).contains("is the person's again"), "{r:?}");
    assert_eq!(w.fake.count("send "), 0);
}

#[tokio::test]
async fn a_terminal_shared_with_a_program_that_never_comes_in_goes_back() {
    let w = impatient();
    let (claude, _key) = Program::connect("claude", "Claude", NOW).unwrap();
    // Shared from the tab with a program that isn't connected right now, and doesn't come.
    w.fake.set_control("s-web", held_by("claude"));
    w.gate.shared("s-web", Some("claude"), Some("web-label")).unwrap();
    w.until(|w| w.fake.control("s-web") == taken_back()).await;
    w.until(|w| w.has(Event::Control, GONE_FOR_GOOD)).await;
    // One that comes in for it in time keeps it, for as long as it stays.
    w.fake.set_control("s-web", held_by("claude"));
    w.gate.shared("s-web", Some("claude"), Some("web-label")).unwrap();
    let here = w.gate.connected(Some(&claude));
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(w.fake.control("s-web"), held_by("claude"));
    // Shared with one that is here, nothing waits to take it back.
    w.gate.shared("s-web", Some("claude"), Some("web-label")).unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(w.fake.control("s-web"), held_by("claude"));
    assert_eq!(w.fake.count("let go"), 1);
    drop(here);
    w.until(|w| w.fake.control("s-web") == taken_back()).await;
    // A program that held nothing leaves nothing on record by going.
    let before = w.said(Event::Control).len();
    drop(w.gate.connected(None));
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(w.said(Event::Control).len(), before);
}

#[tokio::test(start_paused = true)]
async fn a_terminal_shared_while_its_program_is_away_has_the_whole_time_to_be_come_in_for() {
    let options = GateOptions { handback_after: Duration::from_millis(1200), ..options() };
    let w = world_with(vec![grant(Scope::All, Mode::Allow)], options);
    let (claude, _key) = Program::connect("claude", "Claude", NOW).unwrap();
    // It goes away holding one terminal, and most of its time passes.
    w.fake.set_control("s-db", held_by("claude"));
    drop(w.gate.connected(Some(&claude)));
    tokio::time::sleep(Duration::from_millis(900)).await;
    // The person shares another with it now: that one has the whole time, not what was left of the first.
    w.fake.set_control("s-web", held_by("claude"));
    w.gate.shared("s-web", Some("claude"), Some("web-label")).unwrap();
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(w.fake.control("s-web"), held_by("claude"));
    w.until(|w| w.fake.control("s-web") == taken_back()).await;
    assert_eq!(w.fake.control("s-db"), taken_back());
}

#[tokio::test]
async fn a_terminal_is_handed_over_only_for_a_call_that_runs() {
    // Paused while the question about sharing waits: the yes starts nothing, and the terminal stays the
    // person's.
    let w = under(Some(Autonomy::Full), Mode::Allow);
    w.fake.track();
    w.gate.update(|p| p.sharing = true);
    let call = w.by("claude", "send_input", typing("s-web"));
    let q = w.question().await;
    assert!(w.gate.pause(Some("claude")));
    assert!(w.queue.answer(q.id, true));
    assert!(why(&call.await.unwrap()).starts_with("a person paused this program"));
    assert_eq!(w.fake.control("s-web"), person());
    assert_eq!((w.fake.count("hand "), w.fake.count("send ")), (0, 0));
    assert!(!w.has(Event::Control, "tester: the person shared this terminal with the program"));
}

#[tokio::test]
async fn a_terminal_taken_back_while_its_program_closes_it_stays_open() {
    // Under Assisted, closing its own terminal is asked about like any change. The person takes the terminal
    // back while the question waits and then says yes to what was asked: it is theirs by then, and stays.
    let w = under(Some(Autonomy::Assisted), Mode::Allow);
    w.fake.track();
    w.fake.set_control("s-web", own_of("claude"));
    let call = w.by("claude", "close_session", json!({"session": "s-web"}));
    let q = w.question().await;
    assert_eq!(q.why, "under Assisted, every change is asked about");
    w.fake.set_control("s-web", taken_back());
    assert!(w.queue.answer(q.id, true));
    assert!(denied(&call.await.unwrap()));
    assert_eq!(w.fake.count("close "), 0);
    // While it is the program's, it closes it as the rules say, and another program's not at all.
    let w = under(Some(Autonomy::Full), Mode::Allow);
    w.fake.track();
    w.fake.set_control("s-web", own_of("claude"));
    w.fake.set_control("s-db", own_of("codex"));
    assert!(w.claude("close_session", json!({"session": "s-web"})).await.is_ok());
    assert!(denied(&w.claude("close_session", json!({"session": "s-db"})).await));
    assert_eq!((w.fake.count("close s-web"), w.fake.count("close s-db")), (1, 0));
    assert!(w.gate.pending().is_empty());
    // One the person opened and shared with it is still theirs to close: asked about, whatever the rules allow.
    w.fake.set_control("s-web", held_by("claude"));
    let call = w.by("claude", "close_session", json!({"session": "s-web"}));
    let q = w.question().await;
    assert_eq!(q.why, "it is a terminal the person opened");
    assert!(w.queue.answer(q.id, false));
    assert!(denied(&call.await.unwrap()));
    assert_eq!(w.fake.count("close s-web"), 1);
}

#[tokio::test]
async fn a_raised_profile_goes_with_the_program_it_was_given_to() {
    let w = under(Some(Autonomy::Assisted), Mode::Allow);
    let (claude, _) = Program::connect("claude", "Claude", NOW).unwrap();
    let (codex, _) = Program::connect("codex", "Codex", NOW).unwrap();
    w.gate.set_programs(vec![claude, codex.clone()]);
    w.gate.raise(Some("claude"), "web", None, Autonomy::Full, 15).unwrap();
    let kept = w.gate.raise(Some("codex"), "web", None, Autonomy::Full, 15).unwrap();
    // A new key for it: whoever comes in under that name next is asked as the chosen profile says.
    let (again, _) = Program::connect("claude", "Claude", NOW).unwrap();
    w.gate.set_programs(vec![again.clone(), codex]);
    assert_eq!(w.gate.elevations(), [kept]);
    assert!(w.has(Event::Control, "person: the raised profile ended: the program was disconnected"));
    let gate = w.gate.clone();
    let call =
        tokio::spawn(async move { gate.call_by("tester", Some(&again), "run_command", uptime()).await });
    let q = w.question().await;
    assert_eq!(q.profile, Some(Autonomy::Assisted));
    w.queue.answer(q.id, false);
    assert!(denied(&call.await.unwrap()));
}

#[tokio::test]
async fn where_no_profile_was_chosen_there_is_none_to_raise() {
    let w = under(None, Mode::Ask);
    assert!(w.gate.raise(Some("claude"), "web", None, Autonomy::Full, 15).is_err());
    assert!(w.gate.elevations().is_empty());
    assert!(w.said(Event::Control).iter().all(|c| !c.contains("raised")));
}

#[tokio::test]
async fn a_connection_from_before_a_new_key_does_not_keep_the_program_here() {
    let w = impatient();
    let (claude, _) = Program::connect("claude", "Claude", NOW).unwrap();
    w.gate.set_programs(vec![claude.clone()]);
    let old = w.gate.connected(Some(&claude));
    // A new key: the conversation still open under the old one is not the program any more.
    let (again, _) = Program::connect("claude", "Claude", NOW).unwrap();
    w.gate.set_programs(vec![again.clone()]);
    assert!(!w.gate.is_here(Some("claude")));
    let new = w.gate.connected(Some(&again));
    w.fake.set_control("s-web", own_of("claude"));
    drop(new);
    w.until(|w| w.fake.control("s-web") == taken_back()).await;
    // And when the old one closes at last, it takes nothing from the one that is here now.
    let here = w.gate.connected(Some(&again));
    w.fake.set_control("s-db", own_of("claude"));
    drop(old);
    tokio::time::sleep(Duration::from_millis(250)).await;
    assert!(w.gate.is_here(Some("claude")));
    assert_eq!(w.fake.control("s-db"), own_of("claude"));
    drop(here);
    w.until(|w| w.fake.control("s-db") == taken_back()).await;
}

#[tokio::test(start_paused = true)]
async fn coming_and_going_adds_nothing_to_the_time_a_program_may_be_away() {
    let wait = Duration::from_millis(1200);
    let w =
        world_with(vec![grant(Scope::All, Mode::Allow)], GateOptions { handback_after: wait, ..options() });
    let (claude, _) = Program::connect("claude", "Claude", NOW).unwrap();
    w.fake.set_control("s-web", own_of("claude"));
    drop(w.gate.connected(Some(&claude)));
    tokio::time::sleep(Duration::from_millis(300)).await;
    let back = w.gate.connected(Some(&claude));
    tokio::time::sleep(Duration::from_millis(300)).await;
    drop(back);
    // Counted from when it last left: not a whole time more after the first wait saw that it had been back.
    // On a clock that only moves when everything waits, so a busy machine changes nothing about it.
    let left = tokio::time::Instant::now();
    w.until(|w| w.fake.control("s-web") == taken_back()).await;
    let took = left.elapsed();
    assert!(took >= wait && took < wait + Duration::from_millis(100), "{took:?}");
}

#[tokio::test]
async fn what_a_program_typed_before_the_person_had_the_terminal_back_is_no_part_of_its_next_line() {
    let w = under(Some(Autonomy::Assisted), Mode::Allow);
    w.gate.update(|p| p.sharing = true);
    w.fake.set_control("s-web", held_by("claude"));
    let half = json!({"session": "s-web", "text": "echo "});
    // It leaves a line unfinished, and the next piece is judged together with it.
    let (_, r) = w.asked_and_yes("send_input", half.clone()).await;
    assert!(r.is_ok());
    let call = w.by("claude", "send_input", typing("s-web"));
    let q = w.question().await;
    assert!(q.what.contains("the line is: echo uptime"), "{}", q.what);
    assert!(w.queue.answer(q.id, false));
    assert!(call.await.unwrap().is_err());
    // The person takes it back and shares it again from its tab. That is only possible with nothing unsent
    // on the line, so the line starts anew: what is typed next is judged for what it is.
    w.fake.set_control("s-web", taken_back());
    w.gate.taken_over("s-web", Some("claude"), None);
    w.gate.sharing("s-web", Some("claude"));
    w.fake.set_control("s-web", held_by("claude"));
    w.gate.shared("s-web", Some("claude"), Some("web-label")).unwrap();
    let call = w.by("claude", "send_input", typing("s-web"));
    let q = w.question().await;
    assert!(!q.what.contains("already typed") && !q.what.contains("echo"), "{}", q.what);
    assert!(w.queue.answer(q.id, true));
    assert!(call.await.unwrap().is_ok());
    // Asked for by the program instead: the question that shares it starts the line anew as well.
    let (_, r) = w.asked_and_yes("send_input", half).await;
    assert!(r.is_ok());
    w.fake.set_control("s-web", person());
    let call = w.by("claude", "send_input", typing("s-web"));
    let q = w.question().await;
    assert_eq!(q.share.as_deref(), Some("s-web"));
    assert!(!q.what.contains("already typed") && !q.what.contains("echo"), "{}", q.what);
    assert!(w.queue.answer(q.id, false));
    assert!(call.await.unwrap().is_err());
}

#[tokio::test]
async fn a_terminal_shared_again_starts_its_line_anew_while_a_stopped_call_is_still_at_the_old_one() {
    let w = under(Some(Autonomy::Assisted), Mode::Allow);
    w.gate.update(|p| p.sharing = true);
    w.fake.set_control("s-web", held_by("claude"));
    let (_, r) = w.asked_and_yes("send_input", json!({"session": "s-web", "text": "echo "})).await;
    assert!(r.is_ok());
    // A call of the program's is at that line, waiting for an answer.
    let waiting = w.by("claude", "send_input", typing("s-web"));
    let q = w.question().await;
    assert!(q.what.contains("the line is: echo uptime"), "{}", q.what);
    // The person takes the terminal back and shares it again at once, before the stopped call has let go.
    w.fake.set_control("s-web", taken_back());
    w.gate.taken_over("s-web", Some("claude"), None);
    w.gate.sharing("s-web", Some("claude"));
    w.fake.set_control("s-web", held_by("claude"));
    w.gate.shared("s-web", Some("claude"), Some("web-label")).unwrap();
    assert!(waiting.await.unwrap().is_err());
    // What is typed next is judged for what it is, with nothing of the old line before it.
    let call = w.by("claude", "send_input", typing("s-web"));
    let q = w.question().await;
    assert!(!q.what.contains("already typed") && !q.what.contains("echo"), "{}", q.what);
    assert!(w.queue.answer(q.id, false));
    assert!(call.await.unwrap().is_err());
}

#[tokio::test]
async fn a_program_told_to_come_again_typed_nothing_and_did_nothing_wrong() {
    let w = limited(Limits { per_window: Some(5), failures: Some(2), ..Limits::NONE });
    w.fake.set_control("s-web", held_by("claude"));
    // Its terminal isn't ready for it yet. As often as it tries, nothing is used up and nothing went wrong.
    w.fake.not_yet.store(true, Ordering::SeqCst);
    for _ in 0..4 {
        let r = w.claude("send_input", typing("s-web")).await;
        assert!(matches!(&r, Err(Error::Busy(why)) if why.contains("try again")), "{r:?}");
    }
    let r = w.gate.reading(Some("claude"));
    assert_eq!((r.used, r.failures, r.paused), (0, 0, None));
    assert_eq!(w.fake.count("send "), 0);
    // A change that really goes wrong still counts.
    w.fake.not_yet.store(false, Ordering::SeqCst);
    assert!(w.claude("send_input", typing("s-web")).await.is_ok());
    assert_eq!(w.gate.reading(Some("claude")).used, 1);

    // Nothing of a piece that was refused is on the line: it is not judged with the next one.
    let w = under(Some(Autonomy::Assisted), Mode::Allow);
    w.fake.set_control("s-web", held_by("claude"));
    w.fake.not_yet.store(true, Ordering::SeqCst);
    let (_, r) = w.asked_and_yes("send_input", json!({"session": "s-web", "text": "echo "})).await;
    assert!(matches!(r, Err(Error::Busy(_))), "{r:?}");
    w.fake.not_yet.store(false, Ordering::SeqCst);
    let call = w.by("claude", "send_input", typing("s-web"));
    let q = w.question().await;
    assert!(!q.what.contains("already typed") && !q.what.contains("echo"), "{}", q.what);
    assert!(w.queue.answer(q.id, true));
    assert!(call.await.unwrap().is_ok());
}

#[tokio::test]
async fn an_answer_a_person_kept_counts_only_while_they_want_to_be_asked() {
    let w = under(Some(Autonomy::Full), Mode::Allow);
    w.gate.update(|p| p.handling = Handling::Ask);
    let call = w.by("claude", "run_command", uptime());
    let q = w.question().await;
    assert!(w.queue.answer_at(q.id, Placed { place: Place::Background, remember: true }));
    assert!(call.await.unwrap().is_ok());
    // Keeping it is on record.
    let kept = "tester: the person keeps this answer for the program on this host: background";
    assert!(w.has(Event::Control, kept), "{:?}", w.said(Event::Control));
    assert_eq!(w.fake.kept.lock().unwrap().len(), 1);
    // Kept: not asked again, and out of sight.
    assert!(w.claude("run_command", uptime()).await.is_ok());
    assert_eq!((w.fake.count("show web"), w.runs()), (0, 2));
    // One way for everything is chosen: that is what counts, whatever was kept before.
    w.gate.update(|p| p.handling = Handling::Dedicated);
    assert!(w.claude("run_command", uptime()).await.is_ok());
    assert_eq!((w.fake.count("show web"), w.runs()), (1, 3));
    // Asked again, the kept answer counts again, until the person wants the question back.
    w.gate.update(|p| p.handling = Handling::Ask);
    assert!(w.claude("run_command", uptime()).await.is_ok());
    assert_eq!((w.fake.count("show web"), w.runs()), (1, 4));
    assert!(w.gate.forget_place(Some("claude"), "web", Some("web-label")));
    assert!(!w.gate.forget_place(Some("claude"), "web", Some("web-label")), "nothing is kept twice");
    assert!(w.has(Event::Control, "person: wants to be asked again where the program works"));
    assert!(w.fake.kept.lock().unwrap().is_empty());
    let call = w.by("claude", "run_command", uptime());
    let q = w.question().await;
    assert!(q.place.is_some());
    assert!(w.queue.answer(q.id, false));
    assert!(call.await.unwrap().is_err());
    assert_eq!(w.runs(), 4);
}

#[tokio::test]
async fn how_a_raised_profile_ended_is_on_record_under_its_hosts_name_and_by_who_ended_it() {
    let w = under(Some(Autonomy::Assisted), Mode::Allow);
    let e = w.gate.raise(Some("claude"), "web", Some("web-label"), Autonomy::Full, 5).unwrap();
    assert!(w.gate.lower(&e.id));
    w.gate.raise(Some("claude"), "web", Some("web-label"), Autonomy::Full, 5).unwrap();
    w.clock.advance(300);
    // Noticed by the clock, without waiting for the program's next call.
    assert!(!w.gate.tick());
    let all = w.gate.audit().query(&AuditFilter::default()).unwrap();
    let raised: Vec<_> = all
        .iter()
        .filter(|e| e.reason.as_deref().is_some_and(|r| r.contains("rais")))
        .map(|e| (e.client.as_str(), e.host.as_deref(), e.reason.as_deref().unwrap_or_default()))
        .collect();
    assert_eq!(
        raised,
        [
            ("person", Some("web-label"), "raised the profile to full for 5 minutes"),
            ("person", Some("web-label"), "took back the raised profile"),
            ("person", Some("web-label"), "raised the profile to full for 5 minutes"),
            ("shellglow", Some("web-label"), "the raised profile ended: its time is over"),
        ]
    );
    // AI access that has been on for as long as it may: the gate says so, for terminals to go back.
    let now = NOW + 300;
    w.gate.update(|p| {
        p.tighten(&AccessPolicy { max_session_minutes: Some(1), ..AccessPolicy::default() });
        p.enabled_at = Some(now);
    });
    assert!(!w.gate.tick());
    w.clock.advance(60);
    assert!(w.gate.tick());
    w.gate.took_back(2, "AI access has been on for as long as it may");
    let said = "shellglow: AI access has been on for as long as it may: 2 terminals taken back";
    assert!(w.has(Event::Control, said));
    // Off, there is nothing to take back for.
    w.gate.update(PermissionSet::disable);
    assert!(!w.gate.tick());
}

#[tokio::test]
async fn a_call_an_earlier_yes_let_through_stops_when_the_profile_takes_no_earlier_yes_any_more() {
    // Raised to Semi-autonomous: the first is asked about, the second goes ahead on that yes.
    let w = under(Some(Autonomy::Assisted), Mode::Allow);
    w.fake.hang.store(true, Ordering::SeqCst);
    let e = w.gate.raise(Some("claude"), "web", None, Autonomy::Semi, 5).unwrap();
    let asked = w.by("claude", "run_command", uptime());
    let q = w.question().await;
    assert!(w.queue.answer(q.id, true));
    w.until(|w| w.runs() == 1).await;
    let on_that_yes = w.by("claude", "run_command", uptime());
    w.until(|w| w.runs() == 2).await;
    assert!(w.gate.pending().is_empty());
    // Taken back: under Assisted an earlier yes counts for nothing, so only the raise allowed the second.
    // The one the person was asked about goes on.
    assert!(w.gate.lower(&e.id));
    assert!(matches!(on_that_yes.await.unwrap(), Err(Error::Cancelled)));
    assert!(!asked.is_finished());

    // The same when the person chooses Assisted while it runs.
    let w = under(Some(Autonomy::Semi), Mode::Allow);
    w.fake.hang.store(true, Ordering::SeqCst);
    let asked = w.by("claude", "run_command", uptime());
    let q = w.question().await;
    assert!(w.queue.answer(q.id, true));
    w.until(|w| w.runs() == 1).await;
    let on_that_yes = w.by("claude", "run_command", uptime());
    w.until(|w| w.runs() == 2).await;
    w.gate.update(|p| p.autonomy = Some(Autonomy::Assisted));
    assert!(matches!(on_that_yes.await.unwrap(), Err(Error::Cancelled)));
    assert!(!asked.is_finished());

    // Under a profile that takes an earlier yes, forgetting that yes stops nothing that already runs.
    let w = under(Some(Autonomy::Semi), Mode::Allow);
    w.fake.hang.store(true, Ordering::SeqCst);
    let asked = w.by("claude", "run_command", uptime());
    let q = w.question().await;
    assert!(w.queue.answer(q.id, true));
    w.until(|w| w.runs() == 1).await;
    let on_that_yes = w.by("claude", "run_command", uptime());
    w.until(|w| w.runs() == 2).await;
    w.gate.session_closed("web");
    w.gate.recheck();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(!on_that_yes.is_finished() && !asked.is_finished());
}

#[tokio::test]
async fn an_answer_about_where_is_kept_only_for_a_call_that_runs() {
    let w = limited(Limits { per_minute: Some(1), per_window: Some(10), ..Limits::NONE });
    w.gate.update(|p| p.handling = Handling::Ask);
    let call = w.by("claude", "run_command", uptime());
    let q = w.question().await;
    assert!(w.queue.answer_at(q.id, Placed { place: Place::Background, remember: false }));
    assert!(call.await.unwrap().is_ok());
    // The minute is full: the next one is refused after its question, and its answer is not kept.
    let call = w.by("claude", "run_command", uptime());
    let q = w.question().await;
    assert!(w.queue.answer_at(q.id, Placed { place: Place::Dedicated, remember: true }));
    assert!(call.await.unwrap().is_err());
    assert_eq!(w.runs(), 1);
    assert!(w.fake.kept.lock().unwrap().is_empty());
    assert!(!w.said(Event::Control).iter().any(|c| c.contains("keeps this answer")));
    assert!(w.gate.permissions().places.is_empty());
}

#[tokio::test]
async fn what_shellglow_stops_by_itself_is_on_record_under_its_own_name() {
    let options = GateOptions { max_guesses: 1, ..options() };
    let w = world_with(vec![grant(Scope::All, Mode::Allow)], options);
    w.gate.update(|p| p.autonomy = Some(Autonomy::Assisted));
    w.gate.raise(Some("claude"), "web", Some("web-label"), Autonomy::Full, 5).unwrap();
    // A program names a saved secret: everything is stopped, and nobody pressed anything.
    let r = w.claude("run_command", run_on("web", "echo vault-value-1")).await;
    assert!(r.is_err());
    assert!(w.gate.permissions().kill_switch);
    assert!(w.has(Event::Control, "shellglow: the raised profile on web-label ended early"));
    assert!(w.has(Event::Control, "shellglow: stopped with the kill switch"));
    assert!(!w.has(Event::Control, "person: stopped with the kill switch"));
    // The person's own stop is the person's.
    w.gate.release();
    w.gate.raise(Some("claude"), "web", Some("web-label"), Autonomy::Full, 5).unwrap();
    w.gate.kill();
    assert!(w.has(Event::Control, "person: the raised profile on web-label ended early"));
    assert!(w.has(Event::Control, "person: stopped with the kill switch"));
    // Each raise that ended this way is on record with the program it was for.
    let all = w.gate.audit().query(&AuditFilter::default()).unwrap();
    let early: Vec<_> =
        all.iter().filter(|e| e.reason.as_deref().is_some_and(|r| r.ends_with("ended early"))).collect();
    assert!(early.len() == 2 && early.iter().all(|e| e.program.as_deref() == Some("claude")), "{early:?}");
}

#[tokio::test]
async fn sharing_a_terminal_from_its_tab_ends_what_the_program_still_asked_about_it() {
    let w = under(Some(Autonomy::Full), Mode::Allow);
    w.fake.track();
    w.gate.update(|p| p.sharing = true);
    w.fake.set_control("s-web", person());
    // The program wants to type into a terminal of the person's: they are asked whether to share it.
    let waiting = w.by("claude", "send_input", typing("s-web"));
    let q = w.question().await;
    assert_eq!(q.share.as_deref(), Some("s-web"));
    // They share it from its tab instead. The question is gone with the call that asked it, and what waited
    // there is not typed afterwards: the program asks again, now that the terminal is its to type into.
    w.fake.set_control("s-web", held_by("claude"));
    w.gate.shared("s-web", Some("claude"), Some("web-label")).unwrap();
    assert!(waiting.await.unwrap().is_err());
    assert!(w.gate.pending().is_empty());
    assert!(!w.queue.answer(q.id, true), "there is nothing left to say yes to");
    assert_eq!(w.fake.count("send "), 0);
    // Another program's question about the same terminal is its own, and stays.
    w.fake.set_control("s-db", person());
    let other = w.by("codex", "send_input", typing("s-db"));
    let q = w.question().await;
    w.fake.set_control("s-web", held_by("claude"));
    w.gate.shared("s-web", Some("claude"), Some("web-label")).unwrap();
    assert_eq!(w.gate.pending().len(), 1);
    assert!(w.queue.answer(q.id, false));
    assert!(other.await.unwrap().is_err());
    assert_eq!(w.fake.count("send "), 0);
}

#[tokio::test]
async fn what_waited_its_turn_at_a_terminal_is_not_typed_once_the_person_shared_it_themselves() {
    let w = under(Some(Autonomy::Full), Mode::Allow);
    w.fake.track();
    w.gate.update(|p| p.sharing = true);
    w.fake.set_control("s-web", person());
    // The first thing to type asks whether to share the terminal. The second waits its turn behind it.
    let first = w.by("claude", "send_input", typing("s-web"));
    let q = w.question().await;
    let second = w.by("claude", "send_input", json!({"session": "s-web", "text": "reboot\n"}));
    w.until(|w| w.gate.active().len() == 2).await;
    // The person shares it from its tab: the gate hears of it before it is handed over, and after.
    w.gate.sharing("s-web", Some("claude"));
    w.fake.set_control("s-web", held_by("claude"));
    w.gate.shared("s-web", Some("claude"), Some("web-label")).unwrap();
    assert!(first.await.unwrap().is_err());
    match second.await.unwrap() {
        Err(Error::Busy(why)) => assert!(why.contains("changed hands"), "{why}"),
        other => panic!("not told to come again: {other:?}"),
    }
    assert!(!w.queue.answer(q.id, true));
    assert_eq!(w.fake.count("send "), 0, "nothing that waited was typed");
    // Sent again, it is typed.
    assert!(w.claude("send_input", typing("s-web")).await.is_ok());
    assert_eq!(w.fake.count("send s-web"), 1);
}

#[tokio::test]
async fn what_a_program_types_while_a_terminal_is_handed_to_it_stays_on_its_line() {
    let w = under(Some(Autonomy::Assisted), Mode::Allow);
    w.gate.update(|p| p.sharing = true);
    w.fake.set_control("s-web", person());
    // Shared from its tab. Between the hand-over and the line on record, the program leaves a line unfinished.
    w.gate.sharing("s-web", Some("claude"));
    w.fake.set_control("s-web", held_by("claude"));
    let half = w.by("claude", "send_input", json!({"session": "s-web", "text": "echo "}));
    let q = w.question().await;
    assert!(w.queue.answer(q.id, true));
    assert!(half.await.unwrap().is_ok());
    w.gate.shared("s-web", Some("claude"), Some("web-label")).unwrap();
    // The next piece is judged together with it: the line was not started anew a second time.
    let call = w.by("claude", "send_input", typing("s-web"));
    let q = w.question().await;
    assert!(q.what.contains("the line is: echo uptime"), "{}", q.what);
    assert!(w.queue.answer(q.id, false));
    assert!(call.await.unwrap().is_err());
}

#[tokio::test]
async fn a_shell_on_this_computer_takes_no_place_among_the_hosts_a_program_is_busy_on() {
    let w = limited(Limits { hosts: Some(1), ..Limits::NONE });
    w.fake.set_control("s-local", held_by("claude"));
    w.fake.hang.store(true, Ordering::SeqCst);
    let busy = w.by("claude", "run_command", uptime());
    w.until(|w| w.runs() == 1).await;
    // Typing into a shell on this computer is not work on a second host, and takes no host's place either.
    assert!(w.claude("send_input", typing("s-local")).await.is_ok());
    assert_eq!(w.fake.count("send s-local"), 1);
    assert_eq!(w.gate.paused(Some("claude")), None);
    // A second host is still one too many.
    assert!(why(&w.claude("run_command", run_on("db", "uptime")).await).contains("busy on another host"));
    w.gate.kill();
    assert!(busy.await.unwrap().is_err());
}

#[tokio::test]
async fn a_profile_is_raised_only_on_record() {
    let w = under(Some(Autonomy::Assisted), Mode::Allow);
    w.sink.fail(true);
    let r = w.gate.raise(Some("claude"), "web", None, Autonomy::Full, 5);
    assert!(matches!(&r, Err(Error::Denied(why)) if why.contains("wasn't raised")), "{r:?}");
    assert!(w.gate.elevations().is_empty());
    w.sink.fail(false);
    // Nothing goes ahead on the strength of it, and the record doesn't say it was raised.
    let call = w.by("claude", "run_command", uptime());
    let q = w.question().await;
    assert_eq!(q.profile, Some(Autonomy::Assisted));
    w.queue.answer(q.id, false);
    assert!(denied(&call.await.unwrap()));
    assert!(!w.record().contains("raised the profile"));
    // Once the record takes lines again, it can be raised as usual.
    assert!(w.gate.raise(Some("claude"), "web", None, Autonomy::Full, 5).is_ok());
    assert_eq!(w.gate.elevations().len(), 1);
}

#[tokio::test]
async fn a_terminal_handed_over_without_a_line_on_record_goes_straight_back() {
    let w = under(Some(Autonomy::Full), Mode::Allow);
    w.fake.track();
    w.gate.update(|p| {
        p.sharing = true;
        p.handling = Handling::Ask;
    });
    // The record fills up between the yes and the line that says the terminal was shared.
    *w.fake.full_after_hand.lock().unwrap() = Some(w.sink.clone());
    // By a yes to the question that typing into it turns into.
    w.fake.set_control("s-web", person());
    let call = w.by("claude", "send_input", typing("s-web"));
    let q = w.question().await;
    assert!(w.queue.answer(q.id, true));
    assert!(call.await.unwrap().is_err());
    assert_eq!(w.fake.control("s-web"), taken_back());
    assert_eq!(w.fake.count("send "), 0, "and nothing was typed");
    // By picking it when asked where the program should work.
    w.sink.fail(false);
    w.fake.set_control("s-web", person());
    let theirs = Candidate { session: "s-web".into(), title: "web".into() };
    w.fake.offered.lock().unwrap().push(("web".into(), theirs));
    let call = w.by("claude", "open_session", json!({"host": "web"}));
    let q = w.question().await;
    assert!(w.queue.answer_at(q.id, Placed { place: Place::Shared("s-web".into()), remember: false }));
    assert!(denied(&call.await.unwrap()));
    assert_eq!(w.fake.control("s-web"), taken_back());
    // From its tab: the gate says so, and whoever handed the terminal over takes it back.
    assert!(w.gate.shared("s-web", Some("claude"), Some("web-label")).is_err());
    w.sink.fail(false);
    let said = w.said(Event::Control);
    let shared = |c: &String| c.contains("shared a terminal") || c.contains("shared this terminal");
    assert!(!said.iter().any(shared), "nothing says a terminal was shared: {said:?}");
}

/// A world where a person is asked where a session should open, with one terminal of theirs on offer, and the
/// two calls of a program that wait: half a line to type into that terminal, and a session to open.
async fn half_a_line_and_a_session(
    w: &World,
) -> (ApprovalRequest, ApprovalRequest, [tokio::task::JoinHandle<Result<Value>>; 2]) {
    w.fake.track();
    w.gate.update(|p| {
        p.sharing = true;
        p.handling = Handling::Ask;
    });
    let theirs = Candidate { session: "s-web".into(), title: "web".into() };
    w.fake.offered.lock().unwrap().push(("web".into(), theirs));
    let half = w.by("claude", "send_input", json!({"session": "s-web", "text": "echo "}));
    let share = w.question().await;
    let open = w.by("claude", "open_session", json!({"host": "web"}));
    w.until(|w| w.gate.pending().len() == 2).await;
    let place = w.gate.pending().into_iter().find(|q| q.id != share.id).unwrap();
    assert_eq!(place.place.as_ref().map(|p| p.terminals.len()), Some(1));
    (share, place, [half, open])
}

#[tokio::test]
async fn a_terminal_the_program_has_by_the_time_it_is_picked_keeps_the_line_typed_there() {
    let w = under(Some(Autonomy::Assisted), Mode::Allow);
    let (share, place, [half, open]) = half_a_line_and_a_session(&w).await;
    // Yes to the typing: the terminal is the program's, with half a line on it.
    assert!(w.queue.answer(share.id, true));
    assert!(half.await.unwrap().is_ok());
    assert_eq!(w.fake.control("s-web"), held_by("claude"));
    // Then the same terminal is picked for the session. It isn't the person's to share any more, and nothing
    // of what the program typed there is forgotten: the rest of the line is judged together with its start.
    assert!(w.queue.answer_at(place.id, Placed { place: Place::Shared("s-web".into()), remember: false }));
    assert_eq!(why(&open.await.unwrap()), "that terminal can't be shared any more; call open_session again");
    assert!(!w.has(Event::Control, "person: shared a terminal with the program"));
    let call = w.by("claude", "send_input", typing("s-web"));
    let q = w.question().await;
    assert!(q.what.contains("the line is: echo uptime"), "{}", q.what);
    assert!(w.queue.answer(q.id, false));
    assert!(call.await.unwrap().is_err());
}

#[tokio::test]
async fn a_yes_to_typing_that_comes_after_its_terminal_was_picked_is_on_the_line_all_the_same() {
    let w = under(Some(Autonomy::Assisted), Mode::Allow);
    let (share, place, [half, open]) = half_a_line_and_a_session(&w).await;
    // The terminal is picked first: it is the program's from there on.
    assert!(w.queue.answer_at(place.id, Placed { place: Place::Shared("s-web".into()), remember: false }));
    assert_eq!(open.await.unwrap().unwrap()["session"], "s-web");
    assert!(w.has(Event::Control, "person: shared a terminal with the program"));
    // The yes to the typing comes after. What is typed then is what the next piece is judged with.
    assert!(w.queue.answer(share.id, true));
    assert!(half.await.unwrap().is_ok());
    let call = w.by("claude", "send_input", typing("s-web"));
    let q = w.question().await;
    assert!(q.what.contains("the line is: echo uptime"), "{}", q.what);
    assert!(w.queue.answer(q.id, false));
    assert!(call.await.unwrap().is_err());
}

#[tokio::test]
async fn what_was_asked_about_in_one_turn_at_a_terminal_is_not_typed_in_another() {
    let w = under(Some(Autonomy::Assisted), Mode::Allow);
    w.gate.update(|p| p.sharing = true);
    w.fake.set_control("s-web", held_by("claude"));
    let call = w.by("claude", "send_input", typing("s-web"));
    let q = w.question().await;
    // While the question waits the terminal goes back to the person and to the program again, and the gate
    // hears of neither. The yes was to typing in the turn before: nothing is typed in this one.
    w.fake.set_control("s-web", taken_back());
    w.fake.set_control("s-web", held_by("claude"));
    assert!(w.queue.answer(q.id, true));
    match call.await.unwrap() {
        Err(Error::Busy(why)) => assert!(why.contains("changed hands"), "{why}"),
        other => panic!("typed in a turn it wasn't judged for: {other:?}"),
    }
    assert_eq!(w.fake.count("send "), 0);
    // Sent again, it is judged in the turn it is typed in, on a line that starts there.
    let (q, r) = w.asked_and_yes("send_input", typing("s-web")).await;
    assert!(!q.what.contains("the line is"), "{}", q.what);
    assert!(r.is_ok());
}
