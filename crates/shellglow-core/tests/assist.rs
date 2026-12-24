// SPDX-License-Identifier: GPL-3.0-only
//! Assist through the engine's interface (ADR 0032 §9): a fake AI app, a terminal fed by the test, and the bytes
//! the terminal sends checked one by one. No real AI app is ever run.
// Test helpers may panic: a failure here is a failed test.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use shellglow_core::access::{AuditFilter, Event as Audited, SystemClock};
use shellglow_core::assist::provider::{CLAUDE_CODE, Fake, Kind, Models, OLLAMA, Providers, Reply, Status};
use shellglow_core::assist::{KeyOutcome, Level, Missing, Pressed, Toggle, TurnOn, Why};
use shellglow_core::engine::{Core, Parts};
use shellglow_core::live::{Live, State};
use shellglow_core::secret::Secret;
use shellglow_core::secrets::MemoryKeychain;
use shellglow_core::session::net::Tcp;
use shellglow_core::session::{LinkEnd, ToRemote, link};
use shellglow_core::store::Store;
use shellglow_core::terminal::input::{Key, Mods};
use shellglow_policy::{Layer, Policy, RawValue, Source, Value};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Managed(Vec<(&'static str, RawValue)>);
impl Source for Managed {
    fn read(&self, layer: Layer) -> BTreeMap<String, RawValue> {
        match layer {
            Layer::MachineManaged => self.0.iter().map(|(k, v)| ((*k).to_string(), v.clone())).collect(),
            _ => BTreeMap::new(),
        }
    }
}

struct World {
    core: Arc<Core>,
    live: Arc<Live>,
    end: LinkEnd,
    fake: Arc<Fake>,
    /// Every byte the terminal sent to the program.
    sent: Vec<u8>,
    /// Whether the test's "shell" shows what is typed.
    echo: bool,
}

const PROMPT: &str = "\x1b]133;A\x07ana@web:~$ \x1b]133;B\x07";

async fn world_with(policy: Policy) -> World {
    world_full(policy, false).await
}

/// `broken_record`: the record of AI use can't be written (its file is a folder).
async fn world_full(policy: Policy, broken_record: bool) -> World {
    let root = std::env::temp_dir().join(format!("sy-assist-{}", shellglow_core::model::new_id()));
    if broken_record {
        std::fs::create_dir_all(root.join("profile").join("audit.jsonl")).unwrap();
    }
    let core = Core::new(Parts {
        store: Store::memory().unwrap(),
        policy,
        keychain: Arc::new(MemoryKeychain::new()),
        vault: shellglow_core::secrets::VaultPlace::pretend(root.join("vault")),
        runner: Arc::new(shellglow_core::secrets::NoRunner),
        dialer: Arc::new(Tcp::default()),
        clock: Arc::new(SystemClock::new()),
        profile: root.join("profile"),
        claims: None,
        tell: Arc::new(|_| {}),
        runtime: tokio::runtime::Handle::current(),
        web: None,
        passbolt: None,
        keepassxc: None,
        knock: None,
    })
    .unwrap();
    let fake = Fake::new(CLAUDE_CODE);
    fake.answer(|a| {
        Ok(Reply::Text(match a.kind {
            Kind::Complete if a.text.contains("Typed: git sta\n") => "tus".into(),
            Kind::Complete => String::new(),
            Kind::Remark if a.text.contains("Typed: grpe") => {
                "ERROR: grpe is not a command; did you mean grep?".into()
            }
            Kind::Remark if a.text.contains("Exit code: 1") => "WARNING: the last command failed".into(),
            Kind::Remark => "OK".into(),
            Kind::Both => "NO_SUGGESTION\nOK".into(),
        }))
    });
    core.set_assist_providers(Providers::default().with(fake.clone()));
    let _ = core.change_setting("ai_assist.provider", Value::Str(CLAUDE_CODE.into()));
    let _ = core.set_assist_host("local", true);
    let _ = core.assist_turn_on(true);
    let (l, end) = link();
    let live = core.open_link("t", l, (40, 6));
    let w = World { core, live, end, fake, sent: Vec::new(), echo: true };
    until(|| w.live.state() == State::Ready).await;
    w
}

async fn world() -> World {
    world_with(Policy::default()).await
}

async fn until(f: impl Fn() -> bool) {
    let began = Instant::now();
    while !f() {
        // Only a limit for a test that fails: a busy shared runner can take several seconds where a desktop
        // takes one.
        assert!(began.elapsed() < Duration::from_secs(30), "waited too long");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

impl World {
    /// Output from the program, shown before going on.
    async fn show(&mut self, s: &str) {
        // The fake shell acknowledges output synchronously. Millisecond timestamps cannot
        // distinguish this character from the preceding one on a fast runner.
        self.live.feed(s.as_bytes());
        self.drain();
    }
    /// Take what the terminal sent to the program.
    fn drain(&mut self) -> Vec<u8> {
        let mut got = Vec::new();
        while let Ok(m) = self.end.rx.try_recv() {
            if let ToRemote::Data(d) = m {
                got.extend_from_slice(&d);
            }
        }
        self.sent.extend_from_slice(&got);
        got
    }
    /// A key, as the window gives it: Assist first, then the terminal.
    fn key(&self, key: Key, mods: Mods) -> KeyOutcome {
        let o = self.core.assist_key(&self.live.id, &key, mods);
        if o == KeyOutcome::Pass {
            let bytes = match &key {
                Key::Text(t) => t.as_bytes().to_vec(),
                Key::Enter => b"\r".to_vec(),
                Key::Tab => b"\t".to_vec(),
                Key::Right => b"\x1b[C".to_vec(),
                Key::Escape => b"\x1b".to_vec(),
                _ => Vec::new(),
            };
            self.live.send(bytes);
        }
        o
    }
    /// Type text, the "shell" showing each character as it comes.
    async fn type_text(&mut self, text: &str) {
        for c in text.chars() {
            assert_eq!(self.key(Key::Text(c.to_string()), Mods::default()), KeyOutcome::Pass);
            until(|| !self.end.rx.is_empty()).await;
            let got = self.drain();
            if self.echo {
                self.show(&String::from_utf8_lossy(&got)).await;
            }
        }
    }
    fn ghost(&self) -> Option<String> {
        self.core.assist_view(&self.live.id).ghost.map(|g| g.text)
    }
    async fn wait_ghost(&self) -> String {
        until(|| self.ghost().is_some()).await;
        self.ghost().unwrap_or_default()
    }
    /// Long enough for every pause and request to have happened.
    async fn settle(&self) {
        tokio::time::sleep(Duration::from_millis(1100)).await;
    }
    fn screen(&self) -> String {
        self.live.with(|t| t.all_text())
    }
    fn rows(&self) -> usize {
        self.live.with(|t| t.size().rows)
    }
    /// The rows the program is told it has next.
    async fn told(&mut self) -> usize {
        until(|| !self.end.rx.is_empty()).await;
        match self.end.rx.try_recv().unwrap() {
            ToRemote::Resize { cols: 40, rows } => rows.into(),
            other => panic!("not a size: {other:?}"),
        }
    }
}

const PLAIN: Mods = Mods { shift: false, alt: false, ctrl: false };

#[tokio::test(flavor = "multi_thread")]
async fn a_suggestion_shows_and_is_typed_only_when_taken_without_enter() {
    let mut w = world().await;
    w.show(PROMPT).await;
    w.type_text("git sta").await;
    assert_eq!(w.wait_ghost().await, "tus");
    // Shown, but never in the terminal's text, its scrollback, what copy gives, or what was sent.
    assert!(!w.screen().contains("tus"));
    w.live.with(|t| t.select_all());
    assert!(!w.live.with(|t| t.selected_text()).unwrap_or_default().contains("tus"));
    w.live.with(|t| t.select_clear());
    assert_eq!(w.sent, b"git sta");
    let asked = w.fake.asked();
    assert!(asked.iter().any(|a| a.kind == Kind::Complete && a.text.contains("Typed: git sta")));
    // Taken with Right Arrow: exactly the suggestion, no Enter, no control character.
    assert_eq!(w.key(Key::Right, PLAIN), KeyOutcome::Taken);
    until(|| !w.end.rx.is_empty()).await;
    assert_eq!(w.drain(), b"tus");
    assert!(w.ghost().is_none());
    // The record has the request and its end, with no content.
    let lines = w.core.gate().unwrap().audit().query(&AuditFilter::default()).unwrap();
    let mine: Vec<_> = lines.iter().filter(|l| l.tool == "assist.complete").collect();
    assert!(mine.iter().any(|l| l.event == Audited::Allowed
        && l.client == CLAUDE_CODE
        && l.host.as_deref() == Some("local")));
    assert!(mine.iter().any(|l| l.event == Audited::Finished && l.bytes == Some(3)));
    assert!(mine.iter().all(|l| !l.detail.as_deref().unwrap_or_default().contains("git sta")));
}

#[tokio::test(flavor = "multi_thread")]
async fn with_bracketed_paste_on_it_is_taken_as_a_paste_and_one_word_at_a_time() {
    let mut w = world().await;
    w.fake.answer(|a| {
        Ok(Reply::Text(if a.kind == Kind::Complete { "tus --short\r\nrm -rf ~".into() } else { "OK".into() }))
    });
    w.show("\x1b[?2004h").await;
    w.show(PROMPT).await;
    w.type_text("git sta").await;
    assert_eq!(w.wait_ghost().await, "tus --short");
    assert_eq!(w.key(Key::Right, Mods { ctrl: true, ..PLAIN }), KeyOutcome::Taken);
    until(|| !w.end.rx.is_empty()).await;
    assert_eq!(w.drain(), b"\x1b[200~tus\x1b[201~");
    // The rest shows once the screen has the word.
    w.show("tus").await;
    assert_eq!(w.ghost().as_deref(), Some(" --short"));
    assert_eq!(w.key(Key::Right, PLAIN), KeyOutcome::Taken);
    until(|| !w.end.rx.is_empty()).await;
    assert_eq!(w.drain(), b"\x1b[200~ --short\x1b[201~");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_dropped_key_leaves_the_suggestion_and_a_typed_one_ends_it() {
    let mut w = world().await;
    w.fake.answer(|a| Ok(Reply::Text(if a.kind == Kind::Complete { "tus".into() } else { "OK".into() })));
    w.show(PROMPT).await;
    w.type_text("git sta").await;
    assert_eq!(w.wait_ghost().await, "tus");
    // A key that is not Assist's and that the window drops (Command-L on a Mac): the suggestion stays.
    let l = Key::Text("l".into());
    assert_eq!(w.core.assist_shortcut(&w.live.id, &l, Mods { ctrl: true, ..PLAIN }), KeyOutcome::Pass);
    assert_eq!(w.ghost().as_deref(), Some("tus"));
    // A key that goes to the terminal without being Assist's (Control-Right on a Mac) ends it, though plain Right
    // would have taken it.
    w.core.assist_typed(&w.live.id, &Key::Right, Mods { ctrl: true, ..PLAIN });
    assert_eq!(w.ghost(), None);
    assert!(w.drain().is_empty(), "nothing of Assist's was sent");
}

#[tokio::test(flavor = "multi_thread")]
async fn every_key_passes_untouched_while_nothing_shows() {
    let mut w = world().await;
    w.show(PROMPT).await;
    for k in [Key::Right, Key::Tab, Key::Escape, Key::Text("x".into())] {
        assert_eq!(w.key(k.clone(), PLAIN), KeyOutcome::Pass, "{k:?}");
        assert_eq!(w.key(k.clone(), Mods { ctrl: true, ..PLAIN }), KeyOutcome::Pass, "{k:?}");
    }
    until(|| !w.end.rx.is_empty()).await;
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert_eq!(w.drain(), b"\x1b[C\x1b[C\t\t\x1b\x1bxx");
}

#[tokio::test(flavor = "multi_thread")]
async fn any_other_key_closes_the_suggestion_and_goes_to_the_terminal() {
    let mut w = world().await;
    w.show(PROMPT).await;
    w.type_text("git sta").await;
    w.wait_ghost().await;
    assert_eq!(w.key(Key::Tab, PLAIN), KeyOutcome::Pass);
    assert!(w.ghost().is_none());
    until(|| !w.end.rx.is_empty()).await;
    assert_eq!(w.drain(), b"\t");
}

#[tokio::test(flavor = "multi_thread")]
async fn keeps_quiet_on_full_screens_the_shells_own_suggestions_menus_and_away_from_prompts() {
    // A full-screen program.
    let mut w = world().await;
    w.show(PROMPT).await;
    w.show("\x1b[?1049h").await;
    w.type_text("git sta").await;
    w.settle().await;
    assert!(w.fake.asked().is_empty());
    // The shell's own suggestion after the cursor.
    let mut w = world().await;
    w.show(PROMPT).await;
    w.type_text("git sta").await;
    w.show("\x1b[stus\x1b[u").await;
    w.settle().await;
    assert!(w.ghost().is_none());
    // A completion list under the line.
    let mut w = world().await;
    w.show(PROMPT).await;
    w.type_text("git sta").await;
    w.show("\x1b[s\r\n\r\nstash status\x1b[u").await;
    w.settle().await;
    assert!(w.fake.asked().iter().all(|a| !a.text.contains("Typed: git sta")));
    assert!(w.ghost().is_none());
    // A command running (133;C): not at a prompt, though the line looks like one.
    let mut w = world().await;
    w.show("\x1b]133;C\x07Continue? $ ").await;
    w.type_text("git sta").await;
    w.settle().await;
    assert!(w.fake.asked().is_empty());
    // Text selected (or the view scrolled back): the person is reading, not typing.
    let mut w = world().await;
    w.show(PROMPT).await;
    w.type_text("git sta").await;
    w.live.with(|t| t.select_all());
    w.settle().await;
    assert!(w.fake.asked().iter().all(|a| !a.text.contains("Typed: git sta")));
    assert!(w.ghost().is_none());
    // Output that isn't a prompt, with no marks.
    let mut w = world().await;
    w.show("Building crate ").await;
    w.type_text("git sta").await;
    w.settle().await;
    assert!(w.fake.asked().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn without_marks_a_quiet_known_prompt_counts() {
    let mut w = world().await;
    w.show("ana@web:~$ ").await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    w.type_text("git sta").await;
    assert_eq!(w.wait_ghost().await, "tus");
}

/// The next prompt may show the folder, as after a `cd` of the person's own.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_prompt_is_learned_anew_once_its_shell_was_taken_to_a_folder() {
    use shellglow_core::assist::screen::QUIET;
    use shellglow_core::session::{
        cd::{How, Outcome},
        local,
    };
    let mut w = world().await;
    // Without remarks no row is kept for them: a shell shows its line again whenever that comes or goes.
    w.core.change_setting("ai_assist.remarks", Value::Bool(false)).unwrap();
    let bash = local::shells(&local::program_found).into_iter().find(|p| p.label == "Bash");
    let mut bash = bash.expect("this computer has Bash");
    bash.args = ["--norc", "--noprofile"].map(Into::into).into();
    bash.env = [("PS1", r"\w> "), ("HISTFILE", "")].map(|(k, v)| (k.into(), v.into())).into();
    bash.folder = Some("/usr".into());
    w.live = w.core.open_program(bash, (60, 10)).unwrap();
    // What is sent before the shell waits again may be lost.
    let rests = async |line: &str| {
        until(|| w.live.quiet_for() > QUIET && w.live.with(|t| t.cursor_text()) == line).await;
    };
    rests("/usr>").await;
    // It is learned with the first key.
    w.key(Key::Text("x".into()), PLAIN);
    rests("/usr> x").await;
    assert!(w.live.send(vec![3]));
    rests("/usr>").await;
    // Off until the shell is there, so nothing looks at the line before that.
    w.core.set_assist_host("local", false).unwrap();
    let went = w.core.change_folder(&w.live.id, w.core.local_files(), "/usr/bin", How::Run).await;
    assert_eq!(went.unwrap(), Outcome::Done);
    rests("/usr/bin>").await;
    w.core.set_assist_host("local", true).unwrap();
    let mut line = String::from("/usr/bin> ");
    for c in "git sta".chars() {
        w.key(Key::Text(c.into()), PLAIN);
        line.push(c);
        until(|| w.live.with(|t| t.cursor_text()) == line.trim_end()).await;
    }
    assert_eq!(w.wait_ghost().await, "tus");
    w.core.close_session(&w.live.id);
}

#[tokio::test(flavor = "multi_thread")]
async fn input_the_shell_doesnt_show_never_reaches_the_app() {
    // A password question: nothing is asked while it is answered.
    let mut w = world().await;
    w.show("\x1b]133;A\x07[sudo] password for ana: \x1b]133;B\x07").await;
    w.echo = false;
    w.type_text("hunter2-typed").await;
    w.settle().await;
    assert!(w.fake.asked().iter().all(|a| !a.text.contains("hunter2")));
    assert!(w.ghost().is_none());
    // A question that doesn't look like one, with echo off: the screen showed nothing for a key.
    let mut w = world().await;
    w.show(PROMPT).await;
    w.type_text("git s").await;
    w.settle().await;
    let before = w.fake.asked().len();
    w.echo = false;
    w.type_text("cd-secret").await;
    // A key that isn't a character doesn't bring the line back: it stays quiet until Enter.
    assert_eq!(w.key(Key::Backspace, PLAIN), KeyOutcome::Pass);
    w.settle().await;
    assert!(w.fake.asked().iter().all(|a| !a.text.contains("secret")));
    assert_eq!(w.fake.asked().len(), before, "nothing more is asked for a line typed with echo off");
}

#[tokio::test(flavor = "multi_thread")]
async fn secrets_on_screen_are_taken_out_before_anything_is_sent() {
    let mut w = world().await;
    w.core.create_vault(&Secret::new("correct horse battery")).unwrap();
    let r = w.core.keep_secret("db", Secret::new("Zq9-vault-value-77")).await.unwrap();
    let _ = w.core.secret(&r).await.unwrap();
    w.show("export API_TOKEN=abcdef0123456789xyz\r\necho Zq9-vault-value-77\r\n").await;
    w.show(PROMPT).await;
    w.type_text("git sta").await;
    w.wait_ghost().await;
    let asked = w.fake.asked();
    assert!(!asked.is_empty());
    for a in &asked {
        assert!(!a.text.contains("abcdef0123456789xyz"), "{}", a.text);
        assert!(!a.text.contains("Zq9-vault-value-77"), "{}", a.text);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answer_for_a_screen_that_changed_is_dropped() {
    let mut w = world().await;
    w.fake.set_delay(Duration::from_millis(600));
    w.show(PROMPT).await;
    w.type_text("git sta").await;
    until(|| !w.fake.asked().is_empty()).await;
    // The program changes the line while the app thinks; no key was pressed.
    w.show("\r\x1b[Kana@web:~$ git log").await;
    tokio::time::sleep(Duration::from_millis(900)).await;
    assert!(w.ghost().is_none());
    let lines = w.core.gate().unwrap().audit().query(&AuditFilter::default()).unwrap();
    assert!(
        lines
            .iter()
            .any(|l| l.tool == "assist.complete" && l.event == Audited::Cancelled && l.bytes == Some(3)),
        "{lines:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn policy_the_kill_switch_and_hosts_not_chosen_mean_no_request() {
    // Policy off.
    let policy = Policy::load(&Managed(vec![("ai_assist.enabled", RawValue::Bool(false))]));
    let mut w = world_with(policy).await;
    assert_eq!(w.core.assist_toggle(Some(&w.live.id)), Toggle::Unavailable(Why::Policy));
    w.show(PROMPT).await;
    w.type_text("git sta").await;
    w.settle().await;
    assert!(w.fake.asked().is_empty());
    // An app policy doesn't allow.
    let policy =
        Policy::load(&Managed(vec![("ai_assist.allowed_providers", RawValue::List(vec!["ollama".into()]))]));
    let mut w = world_with(policy).await;
    assert_eq!(w.core.assist_turn_on(true).unwrap(), TurnOn::Off);
    w.show(PROMPT).await;
    w.type_text("git sta").await;
    w.settle().await;
    assert!(w.fake.asked().is_empty());
    // A host not chosen.
    let mut w = world().await;
    w.core.set_assist_host("local", false).unwrap();
    // Off there, and a press would choose it.
    assert_eq!(w.core.assist_toggle(Some(&w.live.id)), Toggle::Off);
    w.show(PROMPT).await;
    w.type_text("git sta").await;
    w.settle().await;
    assert!(w.fake.asked().is_empty());
    // The kill switch, with a suggestion showing: it goes, the app is stopped, and Assist stays off.
    let mut w = world().await;
    w.show(PROMPT).await;
    w.type_text("git sta").await;
    w.wait_ghost().await;
    let before = w.fake.asked().len();
    w.core.stop_ai().unwrap();
    assert!(w.ghost().is_none());
    assert!(w.fake.stops() > 0);
    assert_eq!(w.core.assist_toggle(Some(&w.live.id)), Toggle::Unavailable(Why::Stopped));
    assert_eq!(w.key(Key::Right, PLAIN), KeyOutcome::Pass);
    w.type_text("t").await;
    w.settle().await;
    assert_eq!(w.fake.asked().len(), before);
    // Turning Assist itself back on changes nothing while the kill switch holds: the robot refuses, and even
    // the setting turned on by hand asks nothing.
    assert_eq!(w.core.assist_press(Some(&w.live.id)).await.unwrap(), Pressed::Refused(Why::Stopped));
    assert!(!w.core.settings.bool("ai_assist.enabled"));
    w.core.change_setting("ai_assist.enabled", Value::Bool(true)).unwrap();
    assert_eq!(w.core.assist_toggle(Some(&w.live.id)), Toggle::Unavailable(Why::Stopped));
    w.type_text("x").await;
    w.settle().await;
    assert_eq!(w.fake.asked().len(), before);
    // AI access turned on again takes the kill switch back, and Assist works again.
    w.core.set_ai(true).unwrap();
    assert_eq!(w.core.assist_toggle(Some(&w.live.id)), Toggle::On);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_host_turned_off_loses_what_it_shows_at_once() {
    let mut w = world().await;
    w.show(PROMPT).await;
    w.type_text("git sta").await;
    w.wait_ghost().await;
    w.core.set_assist_host("local", false).unwrap();
    assert!(w.ghost().is_none());
    assert_eq!(w.key(Key::Right, PLAIN), KeyOutcome::Pass);
    assert!(!String::from_utf8_lossy(&w.drain()).contains("tus"));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_robot_puts_its_tabs_host_on_the_list_and_takes_it_off_again() {
    let w = world().await;
    w.core.set_assist_host("local", false).unwrap();
    w.core.change_setting("ai_assist.enabled", Value::Bool(false)).unwrap();
    let tab = Some(w.live.id.as_str());
    assert_eq!(w.core.assist_toggle(tab), Toggle::Off);
    // On: the tab's host is chosen, and Assist turned on with it. That press is the person's choice of the host.
    assert_eq!(w.core.assist_press(tab).await.unwrap(), Pressed::On);
    assert_eq!(w.core.assist_hosts(), ["local"]);
    assert!(w.core.settings.bool("ai_assist.enabled"));
    assert_eq!(w.core.assist_toggle(tab), Toggle::On);
    // Off: only this host leaves the list; the others it is on for keep it.
    w.core.set_assist_host("web-1", true).unwrap();
    assert_eq!(w.core.assist_press(tab).await.unwrap(), Pressed::Off);
    assert_eq!(w.core.assist_hosts(), ["web-1"]);
    assert!(w.core.settings.bool("ai_assist.enabled"));
    assert_eq!(w.core.assist_toggle(tab), Toggle::Off);
    // On again while Assist is on: only the host is added.
    assert_eq!(w.core.assist_press(tab).await.unwrap(), Pressed::On);
    assert_eq!(w.core.assist_hosts(), ["web-1", "local"]);
    // Without a list (hosts not chosen one by one), off turns Assist off.
    w.core.change_setting("ai_assist.per_host_opt_in", Value::Bool(false)).unwrap();
    assert_eq!(w.core.assist_press(tab).await.unwrap(), Pressed::Off);
    assert!(!w.core.settings.bool("ai_assist.enabled"));
    assert_eq!(w.core.assist_hosts(), ["web-1", "local"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_robot_changes_nothing_that_policy_decides() {
    // Turned off by policy.
    let policy = Policy::load(&Managed(vec![("ai_assist.enabled", RawValue::Bool(false))]));
    let w = world_with(policy).await;
    w.core.set_assist_host("local", false).unwrap();
    let tab = Some(w.live.id.as_str());
    assert_eq!(w.core.assist_press(tab).await.unwrap(), Pressed::Refused(Why::Policy));
    assert!(w.core.assist_hosts().is_empty());
    assert!(!w.core.settings.bool("ai_assist.enabled"));
    // The app chosen isn't one policy allows.
    let policy =
        Policy::load(&Managed(vec![("ai_assist.allowed_providers", RawValue::List(vec!["ollama".into()]))]));
    let w = world_with(policy).await;
    w.core.set_assist_host("local", false).unwrap();
    let tab = Some(w.live.id.as_str());
    assert_eq!(w.core.assist_press(tab).await.unwrap(), Pressed::Refused(Why::AppNotAllowed));
    assert!(w.core.assist_hosts().is_empty());
    assert!(!w.core.settings.bool("ai_assist.enabled"));
    // Hosts required one by one: the press is that choice, for this host only.
    let policy = Policy::load(&Managed(vec![("ai_assist.per_host_opt_in", RawValue::Bool(true))]));
    let w = world_with(policy).await;
    w.core.set_assist_host("local", false).unwrap();
    let tab = Some(w.live.id.as_str());
    assert_eq!(w.core.assist_press(tab).await.unwrap(), Pressed::On);
    assert_eq!(w.core.assist_hosts(), ["local"]);
    assert_eq!(w.core.assist_press(tab).await.unwrap(), Pressed::Off);
    assert!(w.core.assist_hosts().is_empty());
    assert!(w.core.settings.bool("ai_assist.enabled"), "the list is what policy requires, not Assist off");
}

#[tokio::test(flavor = "multi_thread")]
async fn no_app_chosen_asks_for_setup() {
    let w = world().await;
    w.core.change_setting("ai_assist.enabled", Value::Bool(false)).unwrap();
    w.core.change_setting("ai_assist.provider", Value::Str("none".into())).unwrap();
    assert_eq!(w.core.assist_turn_on(true).unwrap(), TurnOn::NeedsSetup);
    assert_eq!(w.core.assist_toggle(None), Toggle::Off);
    // The robot too: nothing is changed, and the window says what is missing.
    w.core.set_assist_host("local", false).unwrap();
    assert_eq!(w.core.assist_press(Some(&w.live.id)).await.unwrap(), Pressed::NeedsSetup(Missing::NoApp));
    assert!(w.core.assist_hosts().is_empty());
    assert!(!w.core.settings.bool("ai_assist.enabled"));
}

#[tokio::test(flavor = "multi_thread")]
async fn no_app_is_chosen_until_the_person_chooses_one() {
    let w = world().await;
    let fresh = shellglow_policy::Schema::embedded().setting("ai_assist.provider").unwrap();
    assert_eq!(fresh.default, Value::Str("none".into()));
    // Apps that are there and ready are never taken by themselves.
    w.core.settings.reset("ai_assist.provider").unwrap();
    w.core.set_assist_host("local", false).unwrap();
    assert_eq!(w.core.settings.text("ai_assist.provider"), "none");
    let r = w.core.assist_press(Some(&w.live.id)).await.unwrap();
    assert_eq!(r, Pressed::NeedsSetup(Missing::NoApp));
    assert_eq!(w.core.settings.text("ai_assist.provider"), "none");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_robot_stays_off_while_the_app_chosen_cant_answer() {
    let w = world().await;
    w.core.set_assist_host("local", false).unwrap();
    w.core.change_setting("ai_assist.enabled", Value::Bool(false)).unwrap();
    let tab = Some(w.live.id.as_str());
    let there = |signed_in| Status { installed: true, version: "1".into(), signed_in };
    for (status, missing) in
        [(Status::default(), Missing::NotFound), (there(Some(false)), Missing::SignedOut)]
    {
        w.fake.set_status(status);
        assert_eq!(w.core.assist_press(tab).await.unwrap(), Pressed::NeedsSetup(missing));
        assert!(w.core.assist_hosts().is_empty());
        assert!(!w.core.settings.bool("ai_assist.enabled"));
        assert_eq!(w.core.assist_toggle(tab), Toggle::Off);
    }
    assert!(w.fake.asked().is_empty(), "looking at the app sends it nothing");
    // An app that can't say whether it is signed in gets the benefit of the doubt.
    w.fake.set_status(there(None));
    assert_eq!(w.core.assist_press(tab).await.unwrap(), Pressed::On);
    // Off is never held up by an app that went away meanwhile.
    w.fake.set_status(Status::default());
    assert_eq!(w.core.assist_press(tab).await.unwrap(), Pressed::Off);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_app_without_a_model_of_its_own_needs_one_it_has() {
    let w = world().await;
    let ollama = Fake::new(OLLAMA);
    ollama.set_models(Models::Listed(vec!["qwen:latest".into(), "llama3:8b".into()]), Vec::new());
    w.core.set_assist_providers(Providers::default().with(ollama.clone()));
    w.core.set_assist_host("local", false).unwrap();
    w.core.change_setting("ai_assist.provider", Value::Str(OLLAMA.into())).unwrap();
    let tab = Some(w.live.id.as_str());
    for (model, want) in [
        ("", Pressed::NeedsSetup(Missing::NoModel)),
        ("gone:1b", Pressed::NeedsSetup(Missing::NoModel)),
        ("llama3:8b", Pressed::On),
        // As Ollama itself reads a name without a tag.
        ("qwen", Pressed::On),
    ] {
        w.core.change_setting("ai_assist.model", Value::Str(model.into())).unwrap();
        assert_eq!(w.core.assist_press(tab).await.unwrap(), want, "{model}");
        w.core.set_assist_host("local", false).unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_slow_app_never_holds_up_typing_and_old_answers_are_dropped() {
    let mut w = world().await;
    w.fake.set_delay(Duration::from_millis(900));
    w.fake.answer(|a| Ok(Reply::Text(if a.kind == Kind::Complete { "X".into() } else { "OK".into() })));
    w.show(PROMPT).await;
    w.type_text("git sta").await;
    // The request is out; typing goes on at once.
    until(|| !w.fake.asked().is_empty()).await;
    let began = Instant::now();
    w.type_text("t").await;
    assert!(began.elapsed() < Duration::from_millis(500));
    // The answer for "git sta" came for a screen that moved on: it never shows.
    tokio::time::sleep(Duration::from_millis(400)).await;
    let lines = w.core.gate().unwrap().audit().query(&AuditFilter::default()).unwrap();
    assert!(lines.iter().any(|l| l.tool == "assist.complete" && l.event == Audited::Cancelled));
    let shown = w.wait_ghost().await;
    assert_eq!(shown, "X");
    let v = w.core.assist_view(&w.live.id);
    assert_eq!(v.ghost.map(|g| g.col), Some(19));
}

/// ADR 0008 #4 with Assist on and a slow app: what a key costs before it goes to the terminal stays far inside a
/// frame (8.33 ms at 120 Hz; debug builds get forty times the room).
#[tokio::test(flavor = "multi_thread")]
async fn a_key_with_assist_on_stays_inside_the_frame_budget() {
    let mut w = world().await;
    w.fake.set_delay(Duration::from_secs(3));
    w.show(PROMPT).await;
    let mut worst = Duration::ZERO;
    let mut all = Vec::new();
    for i in 0..300u32 {
        let c = char::from(b'a' + (i % 26) as u8).to_string();
        let s = Instant::now();
        let o = w.core.assist_key(&w.live.id, &Key::Text(c.clone()), PLAIN);
        let d = s.elapsed();
        assert_eq!(o, KeyOutcome::Pass);
        w.live.send(c.into_bytes());
        worst = worst.max(d);
        all.push(d);
        if i % 50 == 0 {
            // Some requests go out meanwhile, and are given up.
            tokio::time::sleep(Duration::from_millis(350)).await;
        }
    }
    all.sort();
    let p99 = all[all.len() * 99 / 100];
    let budget = Duration::from_secs_f64(8.33 / 1000.0 * if cfg!(debug_assertions) { 40.0 } else { 1.0 });
    println!("BUDGET assist key p99: {p99:?} (worst {worst:?}, budget 8.33 ms)");
    assert!(p99 < budget, "p99 {p99:?}");
    w.drain();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_app_that_tries_a_tool_gets_nothing_shown() {
    let mut w = world().await;
    w.fake.answer(|_| Ok(Reply::UsedTool));
    w.show(PROMPT).await;
    w.type_text("git sta").await;
    w.settle().await;
    assert!(w.ghost().is_none());
    let lines = w.core.gate().unwrap().audit().query(&AuditFilter::default()).unwrap();
    assert!(lines.iter().any(|l| l.tool == "assist.complete" && l.event == Audited::Failed));
}

#[tokio::test(flavor = "multi_thread")]
async fn remarks_show_under_the_line_and_go_when_it_changes() {
    let mut w = world().await;
    w.show(PROMPT).await;
    w.type_text("grpe foo").await;
    until(|| w.core.assist_view(&w.live.id).remark.is_some()).await;
    let v = w.core.assist_view(&w.live.id);
    let r = v.remark.clone().unwrap();
    assert_eq!(r.remark.level, Level::Error);
    assert_eq!(r.row, 1);
    assert!(v.description().contains("//ERROR: grpe is not a command"));
    assert!(!w.screen().contains("grpe is not"));
    // The line changes: it goes.
    w.type_text("x").await;
    assert!(w.core.assist_view(&w.live.id).remark.is_none());
    // Esc closes one and still reaches the terminal (vi needs it); Enter is never taken.
    until(|| w.core.assist_view(&w.live.id).remark.is_some()).await;
    w.drain();
    assert_eq!(w.key(Key::Escape, PLAIN), KeyOutcome::Pass);
    assert!(w.core.assist_view(&w.live.id).remark.is_none());
    until(|| !w.end.rx.is_empty()).await;
    assert_eq!(w.drain(), b"\x1b");
    assert_eq!(w.key(Key::Enter, PLAIN), KeyOutcome::Pass);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_explanation_instead_of_a_completion_shows_nothing() {
    let mut w = world().await;
    w.fake.answer(|a| {
        Ok(Reply::Text(if a.kind == Kind::Complete {
            "ask: complete asks for characters that follow the typed text, but the typed text has a typo"
                .into()
        } else {
            "OK".into()
        }))
    });
    w.show(PROMPT).await;
    w.type_text("docker px").await;
    w.settle().await;
    assert!(w.fake.asked().iter().any(|a| a.kind == Kind::Complete));
    assert!(w.ghost().is_none());
    assert_eq!(w.key(Key::Right, PLAIN), KeyOutcome::Pass);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_suggestion_that_would_run_past_the_rows_end_shows_nothing() {
    // 40 columns; the cursor is at column 18 after the prompt and "git sta": 22 cells are left.
    for (answer, shows) in [("a".repeat(22), true), ("a".repeat(23), false), ("名".repeat(12), false)] {
        let mut w = world().await;
        let reply = answer.clone();
        w.fake.answer(move |a| {
            Ok(Reply::Text(if a.kind == Kind::Complete { reply.clone() } else { "OK".into() }))
        });
        w.show(PROMPT).await;
        w.type_text("git sta").await;
        w.settle().await;
        assert_eq!(w.ghost(), shows.then_some(answer.clone()), "{answer}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_line_the_remark_calls_a_mistake_loses_its_suggestion() {
    let mut w = world().await;
    w.fake.answer(|a| {
        Ok(Reply::Text(if a.kind == Kind::Complete {
            " -a".into()
        } else {
            "ERROR: px is not a docker command; did you mean ps?".into()
        }))
    });
    w.show(PROMPT).await;
    w.type_text("docker px").await;
    assert_eq!(w.wait_ghost().await, " -a");
    until(|| w.core.assist_view(&w.live.id).remark.is_some()).await;
    // The suggestion that showed before the remark came is gone; the remark stays.
    let v = w.core.assist_view(&w.live.id);
    assert!(v.ghost.is_none());
    assert_eq!(v.remark.map(|r| r.remark.level), Some(Level::Error));
    // A key that leaves the line as it is asks again: while the remark stands, the new suggestion stays hidden.
    let completes = || {
        let lines = w.core.gate().unwrap().audit().query(&AuditFilter::default()).unwrap();
        lines.iter().filter(|l| l.tool == "assist.complete" && l.event == Audited::Finished).count()
    };
    let before = completes();
    assert_eq!(w.key(Key::Right, PLAIN), KeyOutcome::Pass);
    until(|| completes() > before).await;
    // Its answer is recorded just before it would show; the remark's request is still a while off.
    tokio::time::sleep(Duration::from_millis(60)).await;
    let v = w.core.assist_view(&w.live.id);
    assert!(v.ghost.is_none(), "{v:?}");
    assert!(v.remark.is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_asked_when_the_record_cant_be_written() {
    let mut w = world_full(Policy::default(), true).await;
    w.show(PROMPT).await;
    w.type_text("git sta").await;
    w.settle().await;
    assert!(w.fake.asked().is_empty());
    assert!(w.ghost().is_none());
    assert!(w.core.assist_try().await.is_err());
    assert!(w.fake.asked().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_test_request_is_refused_under_policy_off_and_the_kill_switch() {
    let policy = Policy::load(&Managed(vec![("ai_assist.enabled", RawValue::Bool(false))]));
    let w = world_with(policy).await;
    assert!(w.core.assist_try().await.is_err());
    assert!(w.fake.asked().is_empty());
    let w = world().await;
    w.core.stop_ai().unwrap();
    assert!(w.core.assist_try().await.is_err());
    assert!(w.fake.asked().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_line_typed_with_echo_off_gets_no_remark_when_it_fails() {
    let mut w = world().await;
    w.fake.answer(|_| Ok(Reply::Text(String::new())));
    w.show(PROMPT).await;
    w.type_text("git s").await;
    w.settle().await;
    w.echo = false;
    w.type_text("ecret").await;
    w.settle().await;
    assert_eq!(w.key(Key::Enter, PLAIN), KeyOutcome::Pass);
    w.show("\r\n\x1b]133;C\x07\x1b]133;D;1\x07").await;
    w.show(PROMPT).await;
    w.settle().await;
    assert!(w.fake.asked().iter().all(|a| !a.text.contains("Exit code")), "{:?}", w.fake.asked());
}

#[tokio::test(flavor = "multi_thread")]
async fn assist_keeps_quiet_while_typing_goes_to_several_panes() {
    let mut w = world().await;
    w.show(PROMPT).await;
    w.type_text("git sta").await;
    w.wait_ghost().await;
    // Broadcasting: what shows goes, and its keys go to the terminal.
    w.core.assist_broadcasting(true);
    assert!(w.ghost().is_none());
    assert_eq!(w.key(Key::Right, PLAIN), KeyOutcome::Pass);
    let before = w.fake.asked().len();
    w.type_text("t").await;
    w.settle().await;
    assert_eq!(w.fake.asked().len(), before);
    assert!(w.ghost().is_none());
    // Back to one pane: Assist works again.
    w.core.assist_broadcasting(false);
    w.type_text(" ").await;
    until(|| w.fake.asked().len() > before).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn answers_kept_in_the_record_are_cleaned_first() {
    let mut w = world().await;
    w.core.change_setting("ai_assist.log_content", Value::Bool(true)).unwrap();
    w.fake.answer(|a| {
        Ok(Reply::Text(if a.kind == Kind::Complete {
            "tus; export API_TOKEN=abcdef0123456789xyz".into()
        } else {
            "OK".into()
        }))
    });
    w.show(PROMPT).await;
    w.type_text("git sta").await;
    // Too long for the 40 columns to show: its answer is still recorded.
    let finished = || {
        let lines = w.core.gate().unwrap().audit().query(&AuditFilter::default()).unwrap();
        lines
            .into_iter()
            .filter(|l| l.event == Audited::Finished && l.tool == "assist.complete")
            .collect::<Vec<_>>()
    };
    until(|| !finished().is_empty()).await;
    let done = finished();
    assert!(!done.is_empty());
    for l in done {
        assert!(!l.detail.as_deref().unwrap_or_default().contains("abcdef0123456789xyz"), "{l:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_command_gets_a_remark_at_the_next_prompt() {
    let mut w = world().await;
    w.fake.answer(|a| {
        Ok(Reply::Text(if a.kind == Kind::Remark && a.text.contains("Exit code: 1") {
            "WARNING: the last command failed".into()
        } else {
            String::new()
        }))
    });
    w.show(PROMPT).await;
    w.type_text("false").await;
    assert_eq!(w.key(Key::Enter, PLAIN), KeyOutcome::Pass);
    w.show("\r\n\x1b]133;C\x07\x1b]133;D;1\x07").await;
    w.show(PROMPT).await;
    until(|| w.core.assist_view(&w.live.id).remark.is_some()).await;
    let asked = w.fake.asked();
    let texts: Vec<&str> = asked.iter().map(|a| a.text.as_str()).collect();
    let a = asked.iter().find(|a| a.text.contains("Exit code: 1")).unwrap_or_else(|| panic!("{texts:#?}"));
    assert!(a.text.contains("Last command: false"), "{texts:#?}");
}

/// A remark goes under the line typed at, which never moves: under the terminal's last row, one is kept free for it.
/// Nothing the shell shows is covered.
#[tokio::test(flavor = "multi_thread")]
async fn a_remark_never_moves_the_line_typed_at_and_never_covers_text() {
    let mut w = world().await;
    w.show(PROMPT).await;
    // 11 cells of prompt and 35 of text: two of the rows of 40.
    let typed = format!("grpe {}", "x".repeat(30));
    w.type_text(&typed).await;
    let remark = |w: &World| w.core.assist_view(&w.live.id).remark.map(|r| r.row);
    until(|| remark(&w).is_some()).await;
    // The shell draws the same line again, from this row on: the last time on the last two of the screen.
    assert_eq!(w.rows(), 5);
    let from = |row: usize| format!("\x1b[2J\x1b[{}Hana@web:~$ {typed}", row + 1);
    for (row, under) in [(0, 2), (2, 4), (3, 5)] {
        w.show(&from(row)).await;
        assert_eq!(remark(&w), Some(under), "drawn from row {row}");
    }
    // Scrolled back, it is still under its line.
    w.show(&from(0)).await;
    w.live.with(|t| t.scroll(1));
    assert_eq!((w.live.with(|t| t.offset()), remark(&w)), (1, Some(3)));
    w.live.with(|t| t.scroll(-1));
    // The cursor back in a longer line that starts with the same text, then a list under the line.
    for more in [format!("{}\x1b[A", "x".repeat(40)), "\x1b[s\r\nx.txt\x1b[u".into()] {
        w.show(&(from(0) + &more)).await;
        assert_eq!(remark(&w), None, "{more:?}");
    }
    // Room for no more than the line and its remark, for less than the line, and for one row, which the line keeps.
    w.show(&from(3)).await;
    for (room, under) in [(3, Some(2)), (2, Some(1)), (1, None)] {
        w.live.resize(40, room);
        assert_eq!((remark(&w), w.rows()), (under, (room - 1).max(1)), "room for {room}");
    }
}

/// A terminal with remarks on for its host is a row shorter than the room it has. It has all of it at once when they
/// go off, whichever way, and its program is told each time (ADR 0032 §5).
#[tokio::test(flavor = "multi_thread")]
async fn a_terminal_keeps_a_row_free_only_while_remarks_are_on_there() {
    /// What is done, how, and the rows after it.
    type Step = (&'static str, fn(&Core), usize);
    fn set(c: &Core, key: &str, value: Value) {
        c.change_setting(key, value).unwrap();
    }
    let mut w = world().await;
    assert_eq!((w.rows(), w.told().await), (5, 5), "opened with room for 6");
    let steps: [Step; 9] = [
        ("suggestions alone", |c| set(c, "ai_assist.remarks", Value::Bool(false)), 6),
        ("remarks again", |c| set(c, "ai_assist.remarks", Value::Bool(true)), 5),
        ("off for its host", |c| c.set_assist_host("local", false).unwrap(), 6),
        ("on for its host", |c| c.set_assist_host("local", true).unwrap(), 5),
        ("no app", |c| set(c, "ai_assist.provider", Value::Str("none".into())), 6),
        ("the app again", |c| set(c, "ai_assist.provider", Value::Str(CLAUDE_CODE.into())), 5),
        ("off", |c| set(c, "ai_assist.enabled", Value::Bool(false)), 6),
        ("on", |c| set(c, "ai_assist.enabled", Value::Bool(true)), 5),
        ("the kill switch", |c| c.stop_ai().unwrap(), 6),
    ];
    for (what, change, rows) in steps {
        change(&w.core);
        assert_eq!((w.rows(), w.told().await), (rows, rows), "{what}");
    }
    // Typing in several panes hides what Assist shows, and is no reason to change a terminal's size.
    let mut w = world().await;
    assert_eq!(w.told().await, 5);
    w.core.assist_broadcasting(true);
    assert_eq!(w.rows(), 5);
    // A bigger pane, while they are on and once they are off.
    w.live.resize(40, 9);
    assert_eq!((w.rows(), w.told().await), (8, 8));
    w.core.set_assist_host("local", false).unwrap();
    assert_eq!((w.rows(), w.told().await), (9, 9));
}

/// An app that takes both in one request: one request a line, and both parts of its answer show.
#[tokio::test(flavor = "multi_thread")]
async fn an_app_that_takes_both_is_asked_once_and_both_show() {
    let mut w = world().await;
    w.fake.set_together();
    w.fake.answer(|_| Ok(Reply::Text("tus\nWARNING: slow on a big tree".into())));
    w.show(PROMPT).await;
    w.type_text("git sta").await;
    assert_eq!(w.wait_ghost().await, "tus");
    let v = w.core.assist_view(&w.live.id);
    assert_eq!(v.remark.map(|r| r.remark.level), Some(Level::Warning));
    w.settle().await;
    let last = w.fake.asked().into_iter().filter(|a| a.text.contains("Typed: git sta\n")).collect::<Vec<_>>();
    assert_eq!(last.iter().map(|a| (a.kind, a.quick)).collect::<Vec<_>>(), [(Kind::Both, false)]);
    let lines = w.core.gate().unwrap().audit().query(&AuditFilter::default()).unwrap();
    assert!(lines.iter().any(|l| l.tool == "assist.both" && l.event == Audited::Finished));
    // A mistake: the remark alone.
    w.fake.answer(|_| Ok(Reply::Text("tus\nERROR: no such command".into())));
    w.type_text("x").await;
    until(|| w.core.assist_view(&w.live.id).remark.is_some()).await;
    assert!(w.ghost().is_none());
}

/// Only one of the two wanted: only that one is asked for.
#[tokio::test(flavor = "multi_thread")]
async fn an_app_that_takes_both_is_asked_only_for_what_is_on() {
    for (off, kind) in [("ai_assist.remarks", Kind::Complete), ("ai_assist.autocomplete", Kind::Remark)] {
        let mut w = world().await;
        w.fake.set_together();
        w.core.change_setting(off, Value::Bool(false)).unwrap();
        w.core.change_setting("ai_assist.answer_quickly", Value::Bool(true)).unwrap();
        w.show(PROMPT).await;
        w.type_text("git sta").await;
        w.settle().await;
        let asked = w.fake.asked();
        assert!(!asked.is_empty() && asked.iter().all(|a| a.kind == kind && a.quick), "{asked:?}");
    }
}

/// The app gets ready while the person types, but never for a host Assist is off for.
#[tokio::test(flavor = "multi_thread")]
async fn the_app_gets_ready_at_the_first_key_where_assist_is_on() {
    let mut w = world().await;
    w.show(PROMPT).await;
    assert_eq!(w.fake.warmed(), 0);
    w.core.set_assist_host("local", false).unwrap();
    w.type_text("g").await;
    w.settle().await;
    assert_eq!(w.fake.warmed(), 0);
    w.core.set_assist_host("local", true).unwrap();
    w.type_text("i").await;
    until(|| w.fake.warmed() > 0).await;
}

/// The short pause isn't taken for echo turned off when the host shows keys late.
#[tokio::test(flavor = "multi_thread")]
async fn a_host_that_echoes_late_still_gets_suggestions() {
    let mut w = world().await;
    w.fake.set_together();
    w.fake.answer(|_| Ok(Reply::Text("tus\nOK".into())));
    w.show(PROMPT).await;
    w.type_text("git st").await;
    w.settle().await;
    w.key(Key::Text("a".into()), PLAIN);
    tokio::time::sleep(Duration::from_millis(220)).await;
    w.show("a").await;
    assert_eq!(w.wait_ghost().await, "tus");
}
