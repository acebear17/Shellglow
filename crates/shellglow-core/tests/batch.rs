// SPDX-License-Identifier: GPL-3.0-only
//! A snippet run on several hosts, against an SSH server made here whose behaviour goes by the user name.
// Test helpers may panic: a failure here is a failed test.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use russh::keys::ssh_key::private::Ed25519Keypair;
use russh::server::{Auth, Msg, Session};
use russh::{Channel, ChannelId, Sig};
use shellglow_core::access::SystemClock;
use shellglow_core::engine::batch::{AT_ONCE, Batch, Cancelled, Skip, Stage};
use shellglow_core::engine::{Core, Parts};
use shellglow_core::live::State;
use shellglow_core::model::{Host, Id, Options};
use shellglow_core::secret::{Secret, SecretRef};
use shellglow_core::secrets::{MemoryKeychain, NoRunner, VaultPlace};
use shellglow_core::session::net::Tcp;
use shellglow_core::session::{Answer, Question};
use shellglow_core::store::Store;
use shellglow_core::targets::Chosen;
use shellglow_core::terminal::paste::Care;
use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const PASSWORD: &str = "fixture-password";

/// What the server was asked, by user name.
#[derive(Default)]
struct Seen {
    ran: Mutex<Vec<String>>,
}

struct Conn {
    seen: Arc<Seen>,
    user: String,
    shells: HashSet<ChannelId>,
}

/// Keeps a channel open, reading what nobody else reads.
fn drain(mut channel: Channel<Msg>) {
    tokio::spawn(async move { while channel.wait().await.is_some() {} });
}

fn end(session: &mut Session, id: ChannelId) -> Result<(), russh::Error> {
    session.eof(id)?;
    session.close(id)
}

impl russh::server::Handler for Conn {
    type Error = russh::Error;
    async fn auth_password(&mut self, user: &str, password: &str) -> Result<Auth, Self::Error> {
        self.user = user.into();
        Ok(if password == PASSWORD { Auth::Accept } else { Auth::reject() })
    }
    async fn channel_open_session(
        &mut self,
        channel: Channel<Msg>,
        reply: russh::server::ChannelOpenHandle,
        _: &mut Session,
    ) -> Result<(), Self::Error> {
        reply.accept().await;
        drain(channel);
        Ok(())
    }
    async fn pty_request(
        &mut self,
        id: ChannelId,
        _: &str,
        _: u32,
        _: u32,
        _: u32,
        _: u32,
        _: &[(russh::Pty, u32)],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        session.channel_success(id)
    }
    async fn shell_request(&mut self, id: ChannelId, session: &mut Session) -> Result<(), Self::Error> {
        session.channel_success(id)?;
        self.shells.insert(id);
        session.data(id, &b"$ "[..])
    }
    /// A shell that says back what is typed.
    async fn data(&mut self, id: ChannelId, data: &[u8], session: &mut Session) -> Result<(), Self::Error> {
        if self.shells.contains(&id) {
            session.data(id, data.to_vec())?;
        }
        Ok(())
    }
    /// `ok…` ends well, `fail…` doesn't, `mute…` goes without a status, `loud…` says too much, and `hang…` and
    /// `deaf…` never end by themselves.
    async fn exec_request(
        &mut self,
        id: ChannelId,
        _: &[u8],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        session.channel_success(id)?;
        let user = self.user.clone();
        self.seen.ran.lock().unwrap().push(user.clone());
        if user.starts_with("ok") {
            session.data(id, format!("hello from {user}\r\n").into_bytes())?;
            session.exit_status_request(id, 0)?;
            end(session, id)?;
        } else if user.starts_with("fail") {
            session.extended_data(id, 1, &b"no such unit\r\n"[..])?;
            session.exit_status_request(id, 3)?;
            end(session, id)?;
        } else if user.starts_with("mute") {
            session.data(id, &b"half way\r\n"[..])?;
            end(session, id)?;
        } else if user.starts_with("loud") {
            session.data(id, vec![b'x'; (1 << 20) + 4096])?;
            session.exit_status_request(id, 0)?;
            end(session, id)?;
        } else {
            session.data(id, &b"started\r\n"[..])?;
        }
        Ok(())
    }
    /// `hang…` ends when told to; `deaf…` takes no notice.
    async fn signal(&mut self, id: ChannelId, _: Sig, session: &mut Session) -> Result<(), Self::Error> {
        if self.user.starts_with("hang") {
            session.exit_signal_request(id, Sig::TERM, false, "", "")?;
            end(session, id)?;
        }
        Ok(())
    }
}

async fn server() -> (u16, Arc<Seen>) {
    let mut config = russh::server::Config::default();
    config.methods = russh::MethodSet::from([russh::MethodKind::Password].as_slice());
    config.keys = vec![russh::keys::PrivateKey::from(Ed25519Keypair::from_seed(&[7; 32]))];
    config.auth_rejection_time = Duration::from_millis(10);
    let config = Arc::new(config);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::<Seen>::default();
    let s = seen.clone();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let config = config.clone();
            let handler = Conn { seen: s.clone(), user: String::new(), shells: HashSet::new() };
            tokio::spawn(async move {
                if let Ok(session) = russh::server::run_stream(config, stream, handler).await {
                    let _ = session.await;
                }
            });
        }
    });
    (port, seen)
}

struct World {
    core: Arc<Core>,
    seen: Arc<Seen>,
    port: u16,
    password: SecretRef,
    root: PathBuf,
}
impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl World {
    async fn new() -> Self {
        let (port, seen) = server().await;
        let root = std::env::temp_dir().join(format!("sy-batch-{}", shellglow_core::model::new_id()));
        std::fs::create_dir_all(&root).unwrap();
        let core = Core::new(Parts {
            store: Store::memory().unwrap(),
            policy: Default::default(),
            keychain: Arc::new(MemoryKeychain::new()),
            vault: VaultPlace::pretend(root.join("vault")),
            runner: Arc::new(NoRunner),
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
        core.create_vault(&Secret::new("correct horse battery")).unwrap();
        let password = core.keep_secret("fixture", Secret::new(PASSWORD)).await.unwrap();
        // The server's key is trusted as a person would the first time.
        let c = core.clone();
        tokio::spawn(async move {
            loop {
                for q in c.questions() {
                    if matches!(q.question, Question::HostKey { .. }) {
                        c.answer(q.id, Answer::Trust);
                    }
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        });
        Self { core, seen, port, password, root }
    }

    fn host_at(&self, user: &str, port: u16) -> Host {
        Host {
            label: user.into(),
            address: "127.0.0.1".into(),
            options: Options {
                port: Some(port),
                username: Some(user.into()),
                password: Some(self.password.clone()),
                agent_auth: Some(false),
                ..Options::default()
            },
            ..Host::default()
        }
    }

    /// A host on the server whose name, and user, decide what happens there.
    fn host(&self, user: &str) -> Id {
        self.core.save_host(self.host_at(user, self.port)).unwrap()
    }

    fn hosts(&self, users: &[&str]) -> Chosen {
        users.iter().map(|u| self.host(u)).collect()
    }

    fn batch(&self, chosen: &Chosen) -> Arc<Batch> {
        Batch::new(self.core.plan_run("Restart", "restart it", &BTreeMap::new(), chosen).unwrap())
    }

    fn start(&self, batch: &Arc<Batch>) -> tokio::task::JoinHandle<()> {
        let (core, batch) = (self.core.clone(), batch.clone());
        tokio::spawn(async move { core.run_batch(batch, Arc::new(|| {})).await })
    }

    fn ran(&self) -> Vec<String> {
        let mut all = self.seen.ran.lock().unwrap().clone();
        all.sort();
        all
    }
}

fn stage(batch: &Batch, label: &str) -> Stage {
    batch.rows().into_iter().find(|r| r.label == label).unwrap().stage
}

/// Wait until something is true, or fail.
async fn until(what: &str, mut f: impl FnMut() -> bool) {
    for _ in 0..800 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("never happened: {what}");
}

async fn finished(run: tokio::task::JoinHandle<()>) {
    tokio::time::timeout(Duration::from_secs(30), run).await.expect("the run didn't end").unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_reports_every_host_and_keeps_what_each_printed() {
    let w = World::new().await;
    let batch = w.batch(&w.hosts(&["ok-1", "ok-2", "fail-1", "mute-1"]));
    assert_eq!((batch.counts().total, batch.counts().queued), (4, 4));
    assert!(!batch.is_over());

    let told = Arc::new(Mutex::new(0));
    let t = told.clone();
    w.core.run_batch(batch.clone(), Arc::new(move || *t.lock().unwrap() += 1)).await;

    assert!(batch.is_over() && *told.lock().unwrap() >= 4);
    let c = batch.counts();
    assert_eq!((c.completed, c.failed, c.queued, c.active, c.done()), (2, 2, 0, 0, 4));
    let rows = batch.rows();
    let row = |label: &str| rows.iter().find(|r| r.label == label).unwrap().clone();
    let ok = row("ok-1");
    assert_eq!((ok.stage, ok.code, ok.preview.as_str()), (Stage::Completed, Some(0), "hello from ok-1"));
    assert!(ok.sent && !ok.truncated && ok.problem.is_none());
    let fail = row("fail-1");
    assert_eq!((fail.stage, fail.code, &*fail.output), (Stage::Failed, Some(3), "no such unit"));
    // The server never said how it went: not a success, and not a failure it reported.
    assert_eq!((row("mute-1").stage, &*row("mute-1").output), (Stage::Unknown, "half way"));
    let took = batch.elapsed();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(batch.elapsed(), took, "the clock stops with the run");

    // Only what failed goes again, and it says it may run twice.
    let again = w.core.plan_again(&batch, None).unwrap();
    let mut names: Vec<_> = again.hosts.iter().map(|h| h.label.as_str()).collect();
    names.sort_unstable();
    assert_eq!((names, again.again, again.script.as_str()), (vec!["fail-1", "mute-1"], 2, "restart it"));
    let one = rows.iter().position(|r| r.label == "fail-1").unwrap();
    assert_eq!(w.core.plan_again(&batch, Some(one)).unwrap().hosts.len(), 1);
    let done = rows.iter().position(|r| r.label == "ok-1").unwrap();
    assert!(w.core.plan_again(&batch, Some(done)).unwrap().hosts.is_empty(), "what succeeded stays done");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stop_ends_what_it_can_and_says_what_it_cannot() {
    let w = World::new().await;
    let batch = w.batch(&w.hosts(&["ok-1", "hang-1", "deaf-1"]));
    let run = w.start(&batch);
    until("two still running", || {
        stage(&batch, "ok-1") == Stage::Completed
            && stage(&batch, "hang-1") == Stage::Running
            && stage(&batch, "deaf-1") == Stage::Running
            && w.ran().len() == 3
    })
    .await;
    batch.stop();
    batch.stop();
    finished(run).await;
    batch.stop();

    assert_eq!(stage(&batch, "ok-1"), Stage::Completed, "what finished stays finished");
    assert_eq!(stage(&batch, "hang-1"), Stage::Cancelled(Cancelled::Ended));
    assert_eq!(stage(&batch, "deaf-1"), Stage::Cancelled(Cancelled::MaybeRunning));
    let rows = batch.rows();
    assert!(rows.iter().any(|r| r.label == "deaf-1" && &*r.output == "started"), "output is kept");
    let c = batch.counts();
    assert_eq!((c.completed, c.cancelled, c.active), (1, 2, 0));
}

#[tokio::test(flavor = "multi_thread")]
async fn stopping_leaves_the_waiting_hosts_unstarted() {
    let w = World::new().await;
    let names: Vec<String> = (0..AT_ONCE + 2).map(|i| format!("hang-{i:02}")).collect();
    let chosen = w.hosts(&names.iter().map(String::as_str).collect::<Vec<_>>());
    let batch = w.batch(&chosen);
    let run = w.start(&batch);
    until("as many as go at once", || w.ran().len() == AT_ONCE).await;
    let c = batch.counts();
    assert_eq!((c.active, c.queued), (AT_ONCE, 2));
    batch.stop();
    finished(run).await;

    assert_eq!(batch.counts().cancelled, AT_ONCE + 2);
    let waiting: Vec<_> =
        batch.rows().into_iter().filter(|r| r.stage == Stage::Cancelled(Cancelled::NotStarted)).collect();
    assert_eq!(waiting.len(), 2);
    assert!(waiting.iter().all(|r| !r.sent));
    assert_eq!(w.ran().len(), AT_ONCE, "nothing started after the stop");
}

#[tokio::test(flavor = "multi_thread")]
async fn one_host_can_be_stopped_alone_and_a_run_stopped_first_reaches_nothing() {
    let w = World::new().await;
    let chosen = w.hosts(&["hang-1", "hang-2"]);
    let batch = w.batch(&chosen);
    let run = w.start(&batch);
    until("both running", || w.ran().len() == 2).await;
    batch.stop_host(0);
    until("the first one stopped", || batch.row(0).unwrap().stage == Stage::Cancelled(Cancelled::Ended))
        .await;
    assert_eq!(batch.row(1).unwrap().stage, Stage::Running, "the other carries on");
    assert!(!batch.is_over());
    batch.stop_host(1);
    finished(run).await;

    let never = w.batch(&chosen);
    never.stop();
    assert!(never.is_over());
    w.core.run_batch(never.clone(), Arc::new(|| {})).await;
    assert_eq!(never.counts().cancelled, 2);
    assert_eq!(w.ran().len(), 2, "only the first run reached the server");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stop_while_connecting_gives_the_connection_up() {
    let w = World::new().await;
    // Takes the connection and never says a word.
    let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = silent.local_addr().unwrap().port();
    let held = tokio::spawn(async move {
        let mut all = Vec::new();
        while let Ok((s, _)) = silent.accept().await {
            all.push(s);
        }
    });
    let id = w.core.save_host(w.host_at("ok-silent", port)).unwrap();
    let batch = w.batch(&std::iter::once(id).collect());
    let run = w.start(&batch);
    until("connecting", || batch.row(0).unwrap().stage == Stage::Connecting).await;
    batch.stop();
    finished(run).await;
    assert_eq!(batch.row(0).unwrap().stage, Stage::Cancelled(Cancelled::NotStarted));
    assert!(w.ran().is_empty());
    held.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_terminal_on_the_same_host_is_left_alone_by_a_stop() {
    let w = World::new().await;
    let id = w.host("hang-shared");
    let session = w.core.open_host(&id, (80, 24)).unwrap();
    until("the terminal", || session.state() == State::Ready).await;
    let batch = w.batch(&std::iter::once(id).collect());
    let run = w.start(&batch);
    until("running", || w.ran().len() == 1).await;
    batch.stop();
    finished(run).await;
    assert_eq!(session.state(), State::Ready);
    assert!(session.send(b"still here".to_vec()));
    until("the echo", || session.with(|t| t.all_text()).contains("still here")).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn hosts_that_went_or_changed_since_the_review_are_left_out() {
    let w = World::new().await;
    // Nothing listens here.
    let closed = {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        l.local_addr().unwrap().port()
    };
    let (gone, moved, stays) = (w.host("ok-gone"), w.host("ok-moved"), w.host("ok-stays"));
    let unreachable = w.core.save_host(w.host_at("ok-unreachable", closed)).unwrap();
    let chosen: Chosen = [gone.clone(), moved.clone(), stays, unreachable].into_iter().collect();
    let batch = w.batch(&chosen);

    w.core.remove_hosts(&[gone]).unwrap();
    let mut changed = w.core.host(&moved).unwrap();
    changed.options.username = Some("fail-moved".into());
    w.core.save_host(changed).unwrap();
    w.core.run_batch(batch.clone(), Arc::new(|| {})).await;

    assert_eq!(stage(&batch, "ok-gone"), Stage::Skipped(Skip::Removed));
    assert_eq!(stage(&batch, "ok-moved"), Stage::Skipped(Skip::Changed));
    assert_eq!(stage(&batch, "ok-stays"), Stage::Completed);
    assert_eq!(stage(&batch, "ok-unreachable"), Stage::Failed);
    let rows = batch.rows();
    assert!(rows.iter().find(|r| r.label == "ok-unreachable").unwrap().problem.is_some());
    assert_eq!(w.ran(), ["ok-stays"], "nobody else was reached");
    assert_eq!(batch.counts().skipped, 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_plan_says_what_is_missing_refused_or_dangerous() {
    let w = World::new().await;
    let linux = w.host("ok-linux");
    let mut h = w.host_at("ok-windows", w.port);
    h.os = "Windows Server".into();
    let windows = w.core.save_host(h).unwrap();
    let chosen: Chosen = [linux, windows, "not-there".to_string()].into_iter().collect();
    let plan = |script: &str, values: &[(&str, &str)]| {
        let values = values.iter().map(|(k, v)| ((*k).to_string(), (*v).to_string())).collect();
        w.core.plan_run("s", script, &values, &chosen).unwrap()
    };

    let p = plan("uptime", &[]);
    assert_eq!((p.hosts.len(), p.gone, p.refused.len(), p.care), (2, 1, 0, None));
    let p = plan("echo {{hostname}}", &[]);
    assert_eq!((p.hosts.len(), p.refused.len()), (1, 1), "a built-in needs a POSIX shell");
    assert_eq!(p.refused[0].0, "ok-windows");
    assert_eq!(plan("rm -rf {{dir}}", &[("dir", "/")]).care, Some(Care::Destructive));
    assert!(w.ran().is_empty(), "planning reaches nothing");
}

#[tokio::test(flavor = "multi_thread")]
async fn output_beyond_the_limit_is_cut_and_said_to_be() {
    let w = World::new().await;
    let batch = w.batch(&w.hosts(&["loud-1"]));
    finished(w.start(&batch)).await;
    let row = batch.row(0).unwrap();
    assert_eq!(row.stage, Stage::Completed);
    assert!(row.truncated && row.output.len() <= 1 << 20, "{}", row.output.len());
}
