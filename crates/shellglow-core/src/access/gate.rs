// SPDX-License-Identifier: GPL-3.0-only
//! The one door an assistant's calls go through: check, record, ask the person, do it, hide secrets, record.

use super::audit::{Audit, Event, NewEntry};
use super::autonomy::{Autonomy, Effective, Elevation, Outlook};
use super::clock::Clock;
use super::command::{self, Shell};
use super::guard::{Guard, Limits, Outcome, Pause, Reading, Stop};
use super::paths;
use super::permissions::{Decision, HostScope, PermissionSet, Preview, Request, Standing, Tool};
use super::place::{Control, Handling, Holder, Place, PlaceQuestion, Placed};
use super::programs::{self, Program};
use super::redact::{Scrub, map_strings, plain, plain_name, redact};
use super::workspace::{HostInfo, Workspace};
use crate::fs::BoxFuture;
use crate::model::Id;
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tokio::sync::{OwnedMutexGuard, oneshot, watch};
use zeroize::{Zeroize, Zeroizing};

/// A question for the person.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ApprovalRequest {
    /// The call it is about.
    pub id: u64,
    /// Who asks, as the record names it: the name of the program Shellglow knows it to be, with the name it gave
    /// itself when that differs ([`client_name`]); or only the name it gave itself.
    pub client: String,
    /// Only the name the assistant gave itself, as it said it (made plain): shown beside the program's name.
    pub told: String,
    /// The program Shellglow knows it to be, by its key.
    pub program: Option<String>,
    pub tool: Tool,
    /// The saved host it acts on, by its id: the window shows that host's name as it is now.
    pub host: Option<Id>,
    /// Exactly what will happen, with control characters made visible. Show it, don't store it.
    pub what: String,
    pub why: String,
    /// Seconds since 1970.
    pub asked_at: i64,
    /// What "always allow" would add, when it can be offered: only where that alone would allow the call.
    pub standing: Option<Standing>,
    /// The profile the call is judged under (ADR 0021 R12). None: the person never chose one.
    pub profile: Option<Autonomy>,
    /// Where it should work, when the person is asked that with it (ADR 0021 R14). A yes then says where.
    pub place: Option<PlaceQuestion>,
    /// The terminal of the person's own that a yes hands to the program, by its id (ADR 0021 R15).
    pub share: Option<Id>,
}

/// Asks the person. No answer in time means no.
pub trait Approver: Send + Sync {
    fn ask(&self, request: ApprovalRequest) -> BoxFuture<'_, bool>;
    /// Where the person said a call should work, when they were asked that with it. Taken once, after a yes.
    fn placed(&self, _id: u64) -> Option<Placed> {
        None
    }
}

/// An approver that keeps questions until someone answers them, for a user interface to show.
#[derive(Default)]
pub struct ApprovalQueue {
    waiting: Mutex<BTreeMap<u64, (ApprovalRequest, oneshot::Sender<bool>)>>,
    placed: Mutex<HashMap<u64, Placed>>,
}

impl ApprovalQueue {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn pending(&self) -> Vec<ApprovalRequest> {
        lock(&self.waiting).values().map(|(r, _)| r.clone()).collect()
    }
    /// Answer a question. False when it isn't waiting any more.
    pub fn answer(&self, id: u64, yes: bool) -> bool {
        lock(&self.waiting).remove(&id).is_some_and(|(_, tx)| tx.send(yes).is_ok())
    }
    /// Say yes to a question that also asks where the call should work, and say where. False when it isn't
    /// waiting any more.
    pub fn answer_at(&self, id: u64, placed: Placed) -> bool {
        let Some((_, tx)) = lock(&self.waiting).remove(&id) else { return false };
        lock(&self.placed).insert(id, placed);
        let told = tx.send(true).is_ok();
        if !told {
            lock(&self.placed).remove(&id);
        }
        told
    }
}

struct Waiting<'a>(&'a ApprovalQueue, u64);
impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        lock(&self.0.waiting).remove(&self.1);
    }
}

impl Approver for ApprovalQueue {
    fn ask(&self, request: ApprovalRequest) -> BoxFuture<'_, bool> {
        Box::pin(async move {
            let (tx, rx) = oneshot::channel();
            let id = request.id;
            let _waiting = Waiting(self, id);
            lock(&self.waiting).insert(id, (request, tx));
            rx.await.unwrap_or(false)
        })
    }
    fn placed(&self, id: u64) -> Option<Placed> {
        lock(&self.placed).remove(&id)
    }
}

/// Where a call should work, as the person answered, is taken away with the call when it ends before reading
/// it: stopped at that very moment, for one.
struct Unread<'a>(&'a dyn Approver, u64);
impl Drop for Unread<'_> {
    fn drop(&mut self) {
        let _ = self.0.placed(self.1);
    }
}

/// A call that is being worked on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ActiveCall {
    pub id: u64,
    pub client: String,
    pub tool: String,
    pub host: Option<String>,
    pub started_at: i64,
    pub waiting_for_person: bool,
    /// The program it came from, by its id (None: one without a key).
    pub program: Option<String>,
    /// The host it is about, by its id, once that is known.
    pub host_id: Option<Id>,
    /// The terminal it is about, if it is about one.
    pub session: Option<Id>,
}

#[derive(Clone, Copy, Debug)]
pub struct GateOptions {
    /// How long a person has to answer.
    pub approval_timeout: Duration,
    pub command_timeout: Duration,
    /// The longest an assistant may ask for.
    pub max_command_timeout: Duration,
    /// The most text one answer may hold, in bytes.
    pub max_answer: usize,
    pub max_calls: usize,
    /// The most a person is asked to read at once. What is longer can't be asked about.
    pub max_question: usize,
    pub max_question_lines: usize,
    /// Calls that name a secret the app keeps, before everything is stopped.
    pub max_guesses: u32,
    /// Calls one program may have at once, so it can't take every place.
    pub max_calls_per_program: usize,
    /// Questions one program may have waiting for the person at once.
    pub max_questions_per_program: usize,
    /// The most text the arguments of one call may hold, in bytes. Longer calls are refused before anything
    /// of them is looked at or kept.
    pub max_arguments: usize,
    /// How often a running call is looked at again, so it stops once time runs out for it: its grant expires,
    /// or AI access has been on for as long as policy allows.
    pub recheck_every: Duration,
    /// How long after a program's last connection closed the terminals it holds go back to the person (ADR
    /// 0021 R15). Long enough for a program that only starts its connection again.
    pub handback_after: Duration,
}

impl Default for GateOptions {
    fn default() -> Self {
        Self {
            approval_timeout: Duration::from_secs(120),
            command_timeout: Duration::from_secs(60),
            max_command_timeout: Duration::from_secs(600),
            max_answer: 256 * 1024,
            max_calls: 16,
            max_question: 16 * 1024,
            max_question_lines: 400,
            max_guesses: 3,
            max_calls_per_program: 8,
            max_questions_per_program: 3,
            max_arguments: 2 << 20,
            recheck_every: Duration::from_secs(5),
            handback_after: Duration::from_secs(60),
        }
    }
}

/// One open connection of an AI program ([`Gate::connected`]). When a program's last one has been closed for
/// [`GateOptions::handback_after`], the terminals it holds go back to the person: a program that is gone
/// doesn't keep a terminal.
pub struct Connection {
    gate: Arc<Gate>,
    program: Option<String>,
    /// Which run of the program's connections it belongs to ([`Here::era`]).
    era: u64,
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.gate.left(self.program.take(), self.era);
    }
}

/// The connections a program has open, and a number that moves whenever one comes or goes.
#[derive(Clone, Copy, Default)]
struct Here {
    open: usize,
    turn: u64,
    /// Told apart from what was known of the program before it was disconnected or given a new key: a
    /// connection from then counts for nothing now.
    era: u64,
    /// When its last connection closed, or a terminal was shared with it while it was away.
    left_at: Option<tokio::time::Instant>,
    /// Whether something already waits to give its terminals back: one for each program, however often it
    /// comes and goes.
    waiting: bool,
}

/// What a gate is made of.
pub struct GateParts {
    pub workspace: Arc<dyn Workspace>,
    pub permissions: PermissionSet,
    pub audit: Audit,
    pub approver: Arc<dyn Approver>,
    pub clock: Arc<dyn Clock>,
    pub scrub: Arc<dyn Scrub>,
    pub options: GateOptions,
}

struct Active {
    call: ActiveCall,
    /// The program it came from, by id (None: it had no key).
    program: Option<String>,
    /// The program as it was known by its key when the call came in. The call stops when that changes.
    known: Option<Program>,
    requests: Vec<Request>,
    /// None while planning or asking; false for automatic execution, true after person approval.
    approved: Option<bool>,
    /// Nobody was asked about this very call: a yes given earlier in the session let it through.
    earlier_yes: bool,
    /// The host it is about, by its id, and the terminal, once that is known: what a person stops by.
    host: Option<Id>,
    session: Option<Id>,
    stop: watch::Sender<bool>,
}

/// What was typed into a session since the last Enter.
#[derive(Clone, Default)]
struct Line {
    text: String,
    /// What came before was too long to keep, so the shell may be anywhere: inside a quote, or waiting for
    /// the rest of a command. Only Ctrl-C makes it known again.
    unknown: bool,
    /// The last key was Ctrl-V: the next one goes into the line as it is, even Ctrl-C or Enter.
    quoting: bool,
    /// The turn at the terminal ([`Workspace::turn`]) this was typed in. In any other it counts for nothing: a
    /// terminal changes hands only with nothing unsent on its line. None: nothing typed yet, or the terminal is
    /// about to be handed over for the call that is at it.
    turn: Option<u64>,
}
type Typed = Arc<tokio::sync::Mutex<Line>>;

/// Refusals of one kind, written once and then counted, so a caller that keeps trying can't fill the record.
struct Quiet {
    client: String,
    tool: String,
    since: i64,
    more: u64,
}
type QuietKey = (Option<String>, &'static str);

pub struct Gate {
    workspace: Arc<dyn Workspace>,
    permissions: Mutex<PermissionSet>,
    audit: Audit,
    approver: Arc<dyn Approver>,
    clock: Arc<dyn Clock>,
    scrub: Arc<dyn Scrub>,
    options: GateOptions,
    changes: watch::Sender<u64>,
    /// Moves whenever something the AI access page shows may have: the rules or the kill switch, the programs
    /// set up, one coming in for the first time with its key, a call put on record. Apart from `changes`, which
    /// tells the programs themselves that their tools changed.
    status: watch::Sender<u64>,
    next: AtomicU64,
    active: Mutex<BTreeMap<u64, Active>>,
    pending: Mutex<BTreeMap<u64, ApprovalRequest>>,
    typed: Mutex<HashMap<Id, Typed>>,
    /// How often a person shared each terminal from its tab ([`Gate::sharing`]): a call that waited its turn
    /// at one meanwhile is told to come again.
    shares: Mutex<HashMap<Id, u64>>,
    /// Held while the paused programs or the kept answers are read and saved, so the newest is saved last.
    saving: Mutex<()>,
    guesses: AtomicU32,
    programs: Mutex<Vec<Program>>,
    /// The programs that came in with their key since Shellglow started: id, and the fingerprint of the key it
    /// came with. Memory only.
    seen: Mutex<HashMap<String, String>>,
    quiet: Mutex<HashMap<QuietKey, Quiet>>,
    /// The wall clock and the steady clock when the gate was made or a person last turned AI access on. Time
    /// goes on from there by the steady clock however the wall clock is set (see `now`).
    since: Mutex<(i64, Duration)>,
    /// What each program did on its own, against its limits (ADR 0021 R13).
    guard: Guard,
    /// The connections each program has open right now (None: programs without a key). Memory only.
    here: Mutex<HashMap<Option<String>, Here>>,
    /// Numbers for [`Here::era`].
    eras: AtomicU64,
}

/// Read beyond what was asked for, to recognise secrets at the end.
const MARGIN: usize = 16 * 1024;
const LOCKED: &str = "Shellglow is locked";
const UNSHARED: &str = "that isn't shared with AI access";
const HIDDEN_BACK: &str =
    "the text contains [redacted], so writing it would overwrite values that were hidden";
const GONE: &str =
    "this program isn't connected to Shellglow any more; connect it again on the AI access page";
const UNRECORDED: &str = "the call couldn't be recorded, so it wasn't allowed";
const OTHERS: &str = "another AI program is using that terminal";
const TAKEN_BACK: &str =
    "that terminal is the person's again; only they can share it again, from its tab in Shellglow";
const UNSHARED_RECORD: &str = "that couldn't be put on record, so the terminal wasn't shared";
const UNRAISED_RECORD: &str = "that couldn't be put on record, so the profile wasn't raised";
/// A terminal picked when asked where a session should open, which isn't the person's to share any more.
const NOT_THEIRS_NOW: &str = "that terminal can't be shared any more; call open_session again";
/// A call's turn at a terminal came after the terminal changed hands: what waited is not typed after that.
pub(crate) const LINE_ANEW: &str =
    "that terminal changed hands while this waited; send it again if it is still wanted";
/// How a question starts when a yes to it also hands the person's own terminal over: what is asked follows.
pub const SHARES_AND: &str = "share this terminal with the program, and ";
const NO_SHARING: &str =
    "terminals a person opened aren't shared with AI programs here; open one of your own with open_session";
const NO_PLACE: &str = "your organisation allows no way for this to be run";
const NOT_PLACED: &str = "the person didn't say where it should work";
const WHERE: &str = "the person chooses where it works";
const THEIR_TERMINAL: &str = "it is a terminal the person opened";
/// How long the same refusal is counted instead of written again, in seconds.
const QUIET_FOR: i64 = 60;
const MAX_QUIET: usize = 64;
/// The longest typed line that is followed. A longer one makes the session's line unknown.
const MAX_TYPED: usize = 16 * 1024;
/// Longer text is put on record by its length only: cleaning it would take too long.
const MAX_DETAIL: usize = 32 * 1024;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NoArgs {}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TerminalArgs {
    session: Id,
    #[serde(default)]
    lines: Option<usize>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CommandArgs {
    host: Id,
    command: String,
    #[serde(default)]
    timeout_seconds: Option<u64>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InputArgs {
    session: Id,
    text: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PathArgs {
    host: Id,
    path: String,
    #[serde(default)]
    max_bytes: Option<usize>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FolderArgs {
    host: Id,
    path: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WriteArgs {
    host: Id,
    path: String,
    content: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ForwardArgs {
    forward: Id,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HostArgs {
    host: Id,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SessionArgs {
    session: Id,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TransferArgs {
    host: Id,
    /// The file on this computer.
    local: String,
    /// The file on the server.
    remote: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeleteArgs {
    host: Id,
    path: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SnippetArgs {
    host: Id,
    snippet: Id,
    #[serde(default)]
    timeout_seconds: Option<u64>,
}

enum Act {
    Hosts,
    Sessions,
    Forwards,
    Snippets,
    ReadTerminal {
        session: Id,
        lines: usize,
    },
    Run {
        host: Id,
        command: String,
        timeout: Duration,
    },
    Send {
        session: Id,
        text: String,
        shell: Shell,
        typed: OwnedMutexGuard<Line>,
    },
    ListFiles {
        host: Id,
        path: String,
    },
    ReadFile {
        host: Id,
        path: String,
        max: usize,
    },
    Write {
        host: Id,
        path: String,
        data: String,
    },
    Forward {
        id: Id,
        start: bool,
    },
    Open {
        host: Id,
        /// The name people know the host by, for the record.
        name: String,
    },
    /// `own`: it was the program's own when the call was planned, so nobody was asked.
    Close {
        session: Id,
        own: bool,
    },
    Upload {
        host: Id,
        local: std::path::PathBuf,
        remote: String,
    },
    Download {
        host: Id,
        remote: String,
        local: std::path::PathBuf,
    },
    Delete {
        host: Id,
        path: String,
    },
}

struct Plan {
    /// All of these have to be allowed.
    requests: Vec<Request>,
    act: Act,
    /// The host's name, for the record.
    host: Option<String>,
    /// The host's id, for the question: the window looks its name up.
    host_id: Option<Id>,
    /// For the record.
    detail: Option<String>,
    /// For the person, word for word.
    what: String,
    /// The terminal it is about, if it is about one.
    session: Option<Id>,
    /// That terminal is the person's: a yes to this call hands it to the program.
    share: bool,
    /// Why a person is asked whatever the rules allow, if so.
    must_ask: Option<&'static str>,
}

/// Where a call works.
enum Where {
    /// It isn't the kind of call that has a place.
    Nowhere,
    At(Place),
    Ask(PlaceQuestion),
}

impl Plan {
    fn new(request: Request, act: Act) -> Self {
        let what = request.tool.id().to_string();
        Self {
            requests: vec![request],
            act,
            host: None,
            host_id: None,
            detail: None,
            what,
            session: None,
            share: false,
            must_ask: None,
        }
    }
    fn on(mut self, session: &str) -> Self {
        self.session = Some(session.into());
        self
    }
    fn about(mut self, host: &HostInfo, detail: String, what: String) -> Self {
        self.host = Some(name_of(host));
        self.host_id = Some(host.id.clone());
        self.detail = Some(detail);
        self.what = what;
        self
    }
}

/// Keeps the list of calls and the record right, however a call ends.
struct Call<'a> {
    gate: &'a Gate,
    id: u64,
    client: &'a str,
    /// The name it gave itself.
    told: &'a str,
    program: Option<&'a str>,
    tool: &'a str,
    host: Option<String>,
    detail: Option<String>,
    open: bool,
}

impl Call<'_> {
    fn record(&self, event: Event, reason: Option<String>, bytes: Option<u64>) -> Result<()> {
        let entry = NewEntry {
            program: self.program.map(str::to_string),
            host: self.host.clone(),
            detail: self.detail.as_deref().map(bounded),
            reason,
            bytes,
            ..NewEntry::new(self.id, event, self.client, self.tool)
        };
        match self.gate.audit.record(entry) {
            Ok(_) => {
                self.gate.stirred();
                Ok(())
            }
            Err(_) => Err(Error::Denied(UNRECORDED.into())),
        }
    }
    fn refuse(&self, event: Event, why: &str) -> Error {
        match self.record(event, Some(why.to_string()), None) {
            Ok(()) => Error::Denied(why.to_string()),
            Err(e) => e,
        }
    }
}

impl Drop for Call<'_> {
    fn drop(&mut self) {
        lock(&self.gate.active).remove(&self.id);
        lock(&self.gate.pending).remove(&self.id);
        if self.open {
            let _ = self.record(Event::Cancelled, None, None);
        }
    }
}

impl Drop for Gate {
    fn drop(&mut self) {
        // Refusals still being counted when the app closes are put on record too.
        self.write_quiet();
    }
}

impl Gate {
    pub fn new(parts: GateParts) -> Arc<Self> {
        let audit = parts.audit.with_scrub(parts.scrub.clone());
        Arc::new(Self {
            workspace: parts.workspace,
            permissions: Mutex::new(parts.permissions),
            audit,
            approver: parts.approver,
            scrub: parts.scrub,
            options: parts.options,
            changes: watch::channel(0).0,
            status: watch::channel(0).0,
            next: AtomicU64::new(1),
            active: Mutex::default(),
            pending: Mutex::default(),
            typed: Mutex::default(),
            shares: Mutex::default(),
            saving: Mutex::default(),
            guesses: AtomicU32::new(0),
            programs: Mutex::default(),
            seen: Mutex::default(),
            quiet: Mutex::default(),
            since: Mutex::new((parts.clock.unix(), parts.clock.monotonic())),
            clock: parts.clock,
            guard: Guard::new(),
            here: Mutex::default(),
            eras: AtomicU64::new(0),
        })
    }

    /// Seconds since 1970, for deciding: the wall clock, but never behind the time the steady clock has
    /// counted since the gate was made or any time already observed. Setting the clock back doesn't open a grant
    /// that expired or a session that ran out.
    fn now(&self) -> i64 {
        let mut anchor = lock(&self.since);
        let steady = self.clock.monotonic();
        let passed = steady.saturating_sub(anchor.1).as_secs();
        let counted = anchor.0.saturating_add(i64::try_from(passed).unwrap_or(i64::MAX));
        let wall = self.clock.unix();
        if wall > counted {
            // Count steady time from every forward correction, even if the wall clock later goes back.
            *anchor = (wall, steady);
            wall
        } else {
            counted
        }
    }

    pub fn audit(&self) -> &Audit {
        &self.audit
    }

    pub fn permissions(&self) -> PermissionSet {
        lock(&self.permissions).clone()
    }

    /// Change the permissions. Calls the new rules refuse are stopped.
    pub fn update(&self, change: impl FnOnce(&mut PermissionSet)) {
        self.update_as("person", change);
    }

    /// [`Self::update`], on record under this name: "shellglow" for what nobody chose.
    fn update_as(&self, who: &str, change: impl FnOnce(&mut PermissionSet)) {
        let (was, is, turned_on, said) = {
            let mut p = lock(&self.permissions);
            let was = (p.enabled, p.kill_switch);
            let at = p.enabled_at;
            let before = Chosen::of(&p);
            change(&mut p);
            let said = before.changes(&Chosen::of(&p));
            (was, (p.enabled, p.kill_switch), p.enabled && (!was.0 || p.enabled_at != at), said)
        };
        // What a person changed about how much programs do alone, and where: each on record.
        for (program, what) in said {
            self.note_control(who, program.as_deref(), None, &what);
        }
        if turned_on {
            // Renewal resets only session duration, never the history of expired grants.
            lock(&self.permissions).enabled_at = Some(self.now());
        }
        self.stop_refused();
        if was != is {
            // What was counted while it was closed goes on record before it opens or closes again.
            self.write_quiet();
            let said = match is {
                (_, true) => "stopped with the kill switch",
                (true, false) => "turned on",
                (false, false) => "turned off",
            };
            // The change itself stands either way: a person's own switch can't wait for the record.
            if let Err(e) = self.audit.record(NewEntry {
                reason: Some(said.into()),
                ..NewEntry::new(0, Event::Control, who, "ai_access")
            }) {
                log::warn!("AI access was {said}, but that couldn't be put on record: {e}");
            }
        }
        self.changes.send_modify(|n| *n = n.wrapping_add(1));
        self.stirred();
    }

    /// A session of this host closed: yeses given in "Ask once per session" mode for it are forgotten.
    pub fn session_closed(&self, host: &str) {
        lock(&self.permissions).forget_once(host);
    }

    /// Whether the kill switch is on.
    pub fn killed(&self) -> bool {
        lock(&self.permissions).kill_switch
    }

    /// Stop every call now and refuse every new one until `release`. Profiles raised for a while end, and every
    /// terminal a program holds goes back to the person, with whatever runs there left alone.
    pub fn kill(&self) {
        self.kill_as("person");
    }

    fn kill_as(&self, who: &str) {
        self.update_as(who, |p| {
            p.kill_switch = true;
            p.elevations.clear();
        });
        self.workspace.let_go(None, None);
    }

    /// Take back the kill switch. Calls it stopped stay stopped.
    pub fn release(&self) {
        self.guesses.store(0, Ordering::SeqCst);
        self.update(|p| p.kill_switch = false);
    }

    /// The programs a person connected, each with its own key. Calls of a program that is no longer among
    /// them, or has a new key, are stopped.
    pub fn set_programs(&self, list: Vec<Program>) {
        let gone: Vec<String> = {
            let mut programs = lock(&self.programs);
            let gone = programs.iter().filter(|p| !p.still_in(&list)).map(|p| p.id.clone()).collect();
            *programs = list;
            gone
        };
        // What a program held doesn't stay with one that is no longer connected, or is another now.
        for id in &gone {
            let terminals = self.workspace.let_go(Some(Some(id)), None);
            if terminals > 0 {
                // The person's doing: they disconnected it, or set it up again with a new key.
                let what = format!("the program was disconnected: {terminals} terminals taken back");
                self.person_did(Some(id), None, &what);
            }
        }
        // Its open connections are no longer this program's: whoever comes in under that name is counted anew.
        {
            let mut here = lock(&self.here);
            for id in &gone {
                here.remove(&Some(id.clone()));
            }
        }
        // Nor does a profile raised for it: whoever comes in under that name next starts where the rules say.
        let ended: Vec<Elevation> = {
            let mut p = lock(&self.permissions);
            let (ended, kept) = std::mem::take(&mut p.elevations)
                .into_iter()
                .partition(|e| e.program.as_ref().is_some_and(|id| gone.contains(id)));
            p.elevations = kept;
            ended
        };
        for e in &ended {
            self.raise_ended("person", e, "the raised profile ended: the program was disconnected");
        }
        self.stop_refused();
        self.changes.send_modify(|n| *n = n.wrapping_add(1));
        self.stirred();
    }

    /// Whether a program known by its key at some point still is, with that key. Without a key there is
    /// nothing that could have changed.
    pub fn still_connected(&self, program: Option<&Program>) -> bool {
        program.is_none_or(|p| p.still_in(&lock(&self.programs)))
    }

    /// A connected program, by its id.
    pub fn program(&self, id: &str) -> Option<Program> {
        lock(&self.programs).iter().find(|p| p.id == id).cloned()
    }

    /// The connected program a key belongs to.
    pub fn identify(&self, key: &str) -> Option<Program> {
        programs::identify(&lock(&self.programs), key).cloned()
    }

    /// A program came in with its key and was let in: it really loaded Shellglow, not only has it in its
    /// settings.
    pub fn saw(&self, program: &Program) {
        let before = lock(&self.seen).insert(program.id.clone(), program.key_hash.clone());
        // Each connection comes in this way: only the first with a key is news to the page.
        if before.as_deref() != Some(program.key_hash.as_str()) {
            self.stirred();
        }
    }

    /// Whether a connected program came in with its key since Shellglow started. Set up again, with a new key,
    /// it counts only once it comes in with that one.
    pub fn has_seen(&self, id: &str) -> bool {
        let now = self.program(id);
        lock(&self.seen).get(id).is_some_and(|key| now.is_some_and(|p| programs::same(&p.key_hash, key)))
    }

    /// Changes whenever the permissions do.
    pub fn watch(&self) -> watch::Receiver<u64> {
        self.changes.subscribe()
    }

    /// Changes whenever something the AI access page shows may have (see `status`).
    pub fn status(&self) -> watch::Receiver<u64> {
        self.status.subscribe()
    }
    /// Says that something the AI access page shows may have changed. For what is put on record past a call.
    pub(crate) fn stirred(&self) {
        self.status.send_modify(|n| *n = n.wrapping_add(1));
    }

    /// Why nothing is allowed right now, if so.
    pub fn closed(&self) -> Option<&'static str> {
        lock(&self.permissions).closed(self.now()).or(self.workspace.locked().then_some(LOCKED))
    }

    /// Why nothing is allowed for this program right now, if so: also when policy shuts it out, as it can
    /// the program `web`, or any program it doesn't list.
    pub fn closed_for(&self, program: Option<&str>) -> Option<&'static str> {
        lock(&self.permissions).closed_for(program, self.now()).or(self.workspace.locked().then_some(LOCKED))
    }

    /// The tools worth showing to this program.
    pub fn permitted_tools(&self, program: Option<&str>) -> Vec<Tool> {
        lock(&self.permissions).permitted_tools(program, self.now())
    }

    /// The tools worth showing to a program known by its key: none once it is disconnected or has a new key.
    pub fn tools_for(&self, program: Option<&Program>) -> Vec<Tool> {
        if !self.still_connected(program) {
            return Vec::new();
        }
        self.permitted_tools(program.map(|p| p.id.as_str()))
    }

    /// Allow the command a waiting question is about for good, as "always allow" offered it. The person still
    /// has to answer the question itself.
    pub fn allow_always(&self, id: u64) -> Result<Standing> {
        let standing = lock(&self.pending).get(&id).and_then(|q| q.standing.clone());
        let standing = standing.ok_or_else(|| Error::NotFound("that question".into()))?;
        standing.validate()?;
        self.update(|p| {
            p.standing.retain(|s| *s != standing);
            p.standing.push(standing.clone());
        });
        if let Err(e) = self.audit.record(NewEntry {
            host: Some(standing.host.clone()),
            detail: Some(standing.command.clone()),
            reason: Some("always allowed".into()),
            ..NewEntry::new(id, Event::Control, "person", standing.tool.id())
        }) {
            log::warn!("a command was allowed for good, but that couldn't be put on record: {e}");
        }
        Ok(standing)
    }

    /// Save which programs are paused. Read and saved in one step, so of two changes the later is what stays.
    fn save_pauses(&self) {
        let _one = lock(&self.saving);
        self.workspace.pauses_changed(&self.guard.pauses());
    }

    /// Save the answers a person kept about where programs work, like [`Self::save_pauses`].
    fn save_places(&self) {
        let _one = lock(&self.saving);
        let places = lock(&self.permissions).places.clone();
        self.workspace.places_changed(&places);
    }

    /// The person wants to be asked again where this program works on this host. False: nothing was kept.
    pub fn forget_place(&self, program: Option<&str>, host: &str, named: Option<&str>) -> bool {
        let was = {
            let mut p = lock(&self.permissions);
            let before = p.places.len();
            p.places.retain(|r| !(r.program.as_deref() == program && r.host == host));
            p.places.len() != before
        };
        if was {
            self.save_places();
            self.person_did(program, named, "wants to be asked again where the program works");
        }
        was
    }

    /// Drop the kept answers this says no to: those of a program the person disconnected, or about a host that
    /// isn't saved any more. They are asked again; nothing is given by it. How many.
    pub fn keep_places(&self, keep: impl Fn(&super::Remembered) -> bool) -> usize {
        let gone = {
            let mut p = lock(&self.permissions);
            let before = p.places.len();
            p.places.retain(|r| keep(r));
            before - p.places.len()
        };
        if gone > 0 {
            self.save_places();
        }
        gone
    }

    /// Call now and then. Puts on record the raised profiles whose time is over. True while AI access is on
    /// but has been on for as long as it may: what programs still hold then goes back to the person.
    pub fn tick(&self) -> bool {
        self.tidy();
        let now = self.now();
        lock(&self.permissions).time_is_over(now)
    }

    /// On record: Shellglow took terminals back from programs by itself, and why.
    pub fn took_back(&self, terminals: usize, why: &str) {
        self.note_control("shellglow", None, None, &format!("{why}: {terminals} terminals taken back"));
    }

    /// On record: a raised profile ended, under the name its host had when it was raised.
    fn raise_ended(&self, who: &str, e: &Elevation, what: &str) {
        self.note_control(who, e.program.as_deref(), Some(e.named.as_deref().unwrap_or(&e.host)), what);
    }

    /// On record: something a person did about a program, or about all of them.
    fn person_did(&self, program: Option<&str>, host: Option<&str>, what: &str) {
        self.note_control("person", program, host, what);
    }

    /// Put on record something that was done about a program without a call of its own: by the person, or by
    /// Shellglow itself. What takes something from a program stands also when it can't be written down.
    fn note_control(&self, who: &str, program: Option<&str>, host: Option<&str>, what: &str) {
        if let Err(e) = self.record_control(who, program, host, what) {
            log::warn!("{what}, but that couldn't be put on record: {e}");
        }
    }

    /// The same, with the error when it can't be written down: for what hands a program something, which is
    /// then undone.
    fn record_control(&self, who: &str, program: Option<&str>, host: Option<&str>, what: &str) -> Result<()> {
        let entry = NewEntry {
            program: program.map(str::to_string),
            host: host.map(str::to_string),
            reason: Some(what.to_string()),
            ..NewEntry::new(0, Event::Control, who, "ai_access")
        };
        let written = self.audit.record(entry).map(|_| ());
        self.stirred();
        written
    }

    /// The program as a terminal knows who holds it.
    fn holder(&self, program: Option<&str>) -> Holder {
        Holder {
            id: program.map(str::to_string),
            name: program.and_then(|p| self.program(p)).map(|p| p.name).unwrap_or_default(),
        }
    }

    /// The profile that counts for this program on this host right now, and what set it.
    pub fn effective(&self, host: Option<&HostScope>, program: Option<&str>) -> Effective {
        self.permissions().effective(host, program, self.now())
    }

    /// What this program may do on this host as the rules stand right now: the rules themselves are asked, the
    /// same way a call asks them.
    pub fn preview(&self, host: Option<&HostScope>, program: Option<&str>) -> Preview {
        self.permissions().preview(host, program, self.now())
    }

    /// The limits that count now.
    pub fn limits(&self) -> Limits {
        self.permissions().limits()
    }

    /// What a program's meter shows.
    pub fn reading(&self, program: Option<&str>) -> Reading {
        self.guard.reading(program, &self.limits(), self.clock.monotonic())
    }

    /// Why a program is paused, if it is.
    pub fn paused(&self, program: Option<&str>) -> Option<Pause> {
        self.guard.paused(program)
    }

    /// Every paused program.
    pub fn pauses(&self) -> Vec<(Option<String>, Pause)> {
        self.guard.pauses()
    }

    /// Put back the pauses saved before Shellglow was closed.
    pub fn restore_pauses(&self, all: Vec<(Option<String>, Pause)>) {
        self.guard.restore(all);
    }

    /// Who was paused couldn't be read when Shellglow started, so every program is: on record, as Shellglow's
    /// own doing.
    pub fn paused_everyone(&self) {
        self.note_control("shellglow", None, None, "paused every program: who was paused couldn't be read");
    }

    /// Save again what couldn't be saved before: who is paused, and the answers kept about where programs work.
    pub fn save_again(&self) {
        self.save_pauses();
        self.save_places();
    }

    /// A person pauses a program: nothing of it changes anything until they let it go on. What it already
    /// started on a server goes on there; it can still look. False when it was paused already.
    pub fn pause(&self, program: Option<&str>) -> bool {
        let did = self.guard.pause(program, self.clock.unix());
        if did {
            self.person_did(program, None, "paused the program");
            self.save_pauses();
        }
        did
    }

    /// A person lets a paused program go on. Its next change is looked at like any other, by the rules as they
    /// are then, and opens a new window. Refused while nothing is allowed at all.
    pub fn resume(&self, program: Option<&str>) -> Result<bool> {
        if let Some(why) = self.closed_for(program) {
            return Err(Error::Denied(why.into()));
        }
        let was = self.guard.resume(program);
        if was.is_some() {
            self.person_did(program, None, "let the program go on");
            self.save_pauses();
        }
        Ok(was.is_some())
    }

    /// A person stops what a program does on one host (by its id; None: everywhere): its calls
    /// there are cancelled, questions about them go away, the terminals it holds there go back to the person,
    /// and it is paused. What already runs on the server may go on there. How many calls were cancelled.
    pub fn stop_on(&self, program: Option<&str>, host: Option<&str>, named: Option<&str>) -> usize {
        // Paused first, so nothing new starts while the rest is stopped.
        let paused = self.guard.pause(program, self.clock.unix());
        let calls = self.cancel_where(program, host, None);
        let terminals = self.workspace.let_go(Some(program), host);
        // A terminal without a host has no "here": the program is stopped wherever it is.
        let place = if host.is_some() { "here" } else { "everywhere" };
        let what =
            format!("stopped the program {place}: {calls} calls cancelled, {terminals} terminals taken back");
        self.person_did(program, named, &what);
        if paused {
            self.save_pauses();
        }
        calls
    }

    /// A person took a terminal back from a program: its calls about that terminal are cancelled, with any
    /// question about them. How many.
    pub fn taken_over(&self, session: &str, from: Option<&str>, named: Option<&str>) -> usize {
        let calls = self.cancel_where(from, None, Some(session));
        self.person_did(from, named, "took the terminal back from the program");
        calls
    }

    /// A person shared a terminal of theirs with a program, from the terminal itself: called once it is handed
    /// over, after [`Self::sharing`]. A program that isn't connected right now has until
    /// [`GateOptions::handback_after`] to come in for it. An error: it couldn't be put on record, and the caller
    /// takes the terminal back.
    pub fn shared(self: &Arc<Self>, session: &str, to: Option<&str>, named: Option<&str>) -> Result<()> {
        // A question about this terminal that came in while it was handed over is answered by that too.
        self.cancel_where(to, None, Some(session));
        if let Err(e) = self.record_control("person", to, named, "shared a terminal with the program") {
            log::warn!("a terminal was shared, but that couldn't be put on record, so it is taken back: {e}");
            return Err(Error::Denied(UNSHARED_RECORD.into()));
        }
        let key = to.map(str::to_string);
        let away = {
            let mut here = lock(&self.here);
            let h = self.here_of(&mut here, &key);
            // Its time to come in for this one starts now, also when a wait for it is already under way.
            h.turn += 1;
            if h.open == 0 {
                h.left_at = Some(tokio::time::Instant::now());
            }
            h.open == 0
        };
        if away {
            self.hand_back_later(key);
        }
        Ok(())
    }

    /// A person is about to share a terminal of theirs with a program, from the terminal itself: called before
    /// it is handed over, so what waited about it is over by the time the program types there.
    pub fn sharing(&self, session: &str, to: Option<&str>) {
        // What the program still asked about this terminal is over, with any question about it: the person
        // answered by sharing it themselves, and nothing that waited is typed after that.
        self.cancel_where(to, None, Some(session));
        // One that waited its turn at the terminal behind those is told to come again. The line itself is left
        // alone: it starts anew with the turn the terminal is handed over for, and a program that has the
        // terminal already keeps what it typed there.
        *lock(&self.shares).entry(session.to_string()).or_default() += 1;
    }

    /// What is known of a program's connections, started when there is nothing yet. Each start has a number
    /// no earlier one had, so a connection from before a program was disconnected can't pass for one of now.
    fn here_of<'a>(
        &self,
        here: &'a mut HashMap<Option<String>, Here>,
        program: &Option<String>,
    ) -> &'a mut Here {
        here.entry(program.clone()).or_insert_with(|| Here {
            era: self.eras.fetch_add(1, Ordering::Relaxed).wrapping_add(1),
            ..Here::default()
        })
    }

    /// A program opened a connection (None: one without a key). Keep what this gives for as long as the
    /// connection is open, and drop it when it closes.
    pub fn connected(self: &Arc<Self>, program: Option<&Program>) -> Connection {
        let program = program.map(|p| p.id.clone());
        let era = {
            let mut here = lock(&self.here);
            let h = self.here_of(&mut here, &program);
            h.open += 1;
            h.turn += 1;
            h.era
        };
        Connection { gate: self.clone(), program, era }
    }

    /// Whether this program has a connection open right now.
    pub fn is_here(&self, program: Option<&str>) -> bool {
        lock(&self.here).get(&program.map(str::to_string)).is_some_and(|h| h.open > 0)
    }

    /// One connection of a program closed.
    fn left(self: &Arc<Self>, program: Option<String>, era: u64) {
        let away = {
            let mut here = lock(&self.here);
            // One from before the program was disconnected or given a new key is not this program's.
            let Some(h) = here.get_mut(&program).filter(|h| h.era == era) else { return };
            h.open = h.open.saturating_sub(1);
            h.turn += 1;
            if h.open == 0 {
                h.left_at = Some(tokio::time::Instant::now());
            }
            h.open == 0
        };
        if away {
            self.hand_back_later(program);
        }
    }

    /// Once a program has been away for [`GateOptions::handback_after`], the terminals it holds go back to the
    /// person. Whatever runs in them is left alone. One watch for each program.
    fn hand_back_later(self: &Arc<Self>, program: Option<String>) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            // Nothing to wait on: at once, rather than never.
            let now = lock(&self.here).get(&program).map(|h| (h.era, h.turn));
            if let Some((era, turn)) = now {
                self.hand_back(&program, era, turn);
            }
            return;
        };
        let era = {
            let mut here = lock(&self.here);
            let Some(h) = here.get_mut(&program) else { return };
            if h.waiting {
                return;
            }
            h.waiting = true;
            h.era
        };
        // Waiting keeps nothing alive: a gate that is gone by then has no terminals to give back.
        let (gate, wait) = (Arc::downgrade(self), self.options.handback_after);
        drop(runtime.spawn(async move {
            loop {
                let seen = gate.upgrade().and_then(|g| {
                    lock(&g.here).get(&program).filter(|h| h.era == era).map(|h| (h.turn, h.left_at))
                });
                let Some((turn, left_at)) = seen else { return };
                // From when it left, not from when this looked: coming and going adds nothing to the time.
                match left_at {
                    Some(at) => tokio::time::sleep_until(at + wait).await,
                    None => tokio::time::sleep(wait).await,
                }
                if gate.upgrade().is_none_or(|g| g.hand_back(&program, era, turn)) {
                    return;
                }
            }
        }));
    }

    /// Give a program's terminals back if it has been away since `turn`. False: it came and went meanwhile,
    /// so its time starts anew.
    fn hand_back(&self, program: &Option<String>, era: u64, turn: u64) -> bool {
        let terminals = {
            let mut here = lock(&self.here);
            // Disconnected or given a new key meanwhile: what it held went back then.
            let Some(h) = here.get_mut(program).filter(|h| h.era == era) else { return true };
            if h.open > 0 {
                // It is here: when it leaves, a new watch starts.
                h.waiting = false;
                return true;
            }
            if h.turn != turn {
                return false;
            }
            here.remove(program);
            // Release terminals while holding `here`, so a concurrent reconnect cannot acquire a fresh terminal
            // that this expired sweep would then take back. `let_go` only locks session hands, never `here`.
            self.workspace.let_go(Some(program.as_deref()), None)
        };
        if terminals > 0 {
            let what = format!("the program is not connected any more: {terminals} terminals taken back");
            self.note_control("shellglow", program.as_deref(), None, &what);
        }
        true
    }

    /// Whether a call of this program about this host, or about this terminal when one is named, is under way,
    /// and whether one of them waits for the person.
    pub fn busy(&self, program: Option<&str>, host: Option<&str>, session: Option<&str>) -> (bool, bool) {
        let waiting: Vec<u64> = lock(&self.pending).keys().copied().collect();
        let active = lock(&self.active);
        let mine = active.values().filter(|a| {
            a.program.as_deref() == program
                && match session {
                    Some(s) => a.session.as_deref() == Some(s),
                    None => a.session.is_none() && a.host.as_deref() == host && a.host.is_some(),
                }
        });
        mine.fold((false, false), |(busy, asks), a| {
            let asking = waiting.contains(&a.call.id);
            (busy || !asking, asks || asking)
        })
    }

    fn cancel_where(&self, program: Option<&str>, host: Option<&str>, session: Option<&str>) -> usize {
        lock(&self.active)
            .values()
            .filter(|a| a.program.as_deref() == program)
            .filter(|a| host.is_none_or(|h| a.host.as_deref() == Some(h)))
            .filter(|a| session.is_none_or(|s| a.session.as_deref() == Some(s)))
            .filter(|a| a.stop.send(true).is_ok())
            .count()
    }

    /// Raise the profile for one program on one host for some minutes (ADR 0021 R12). It gives nothing the
    /// rules don't: they are asked as before, under the other profile, and the organisation's limits stay.
    pub fn raise(
        &self,
        program: Option<&str>,
        host: &str,
        named: Option<&str>,
        level: Autonomy,
        minutes: u32,
    ) -> Result<Elevation> {
        if let Some(why) = self.closed_for(program) {
            return Err(Error::Denied(why.into()));
        }
        let now = self.now();
        let e = Elevation {
            id: crate::model::new_id(),
            program: program.map(str::to_string),
            host: host.to_string(),
            level,
            made_at: now,
            until: now.saturating_add(i64::from(minutes).saturating_mul(60)),
            named: named.map(str::to_string),
        };
        lock(&self.permissions).raise(e.clone())?;
        let said = format!("raised the profile to {} for {minutes} minutes", level.id());
        if let Err(err) = self.record_control("person", program, named, &said) {
            // It hands the program something, so it stands only on record.
            log::warn!(
                "a profile was raised, but that couldn't be put on record, so it is taken back: {err}"
            );
            lock(&self.permissions).lower(&e.id);
            return Err(Error::Denied(UNRAISED_RECORD.into()));
        }
        self.changes.send_modify(|n| *n = n.wrapping_add(1));
        Ok(e)
    }

    /// Take back a raised profile before its time. Calls that only it allowed are stopped.
    pub fn lower(&self, id: &str) -> bool {
        let Some(e) = lock(&self.permissions).lower(id) else { return false };
        self.raise_ended("person", &e, "took back the raised profile");
        self.recheck();
        true
    }

    /// End the raised profiles that have nothing left to raise: the rules give their program nothing to change
    /// on their host any more, or the host isn't saved any more. A rule that comes back later finds no raise
    /// waiting for it.
    pub fn end_unbacked(&self, ids: &[Id]) -> usize {
        let ended: Vec<Elevation> = {
            let mut p = lock(&self.permissions);
            ids.iter().filter_map(|id| p.lower(id)).collect()
        };
        for e in &ended {
            self.raise_ended("shellglow", e, "the raised profile ended: nothing is shared there any more");
        }
        if !ended.is_empty() {
            self.recheck();
        }
        ended.len()
    }

    /// End every raised profile: when Shellglow is locked, for one.
    pub fn end_elevations(&self, why: &str) -> usize {
        let ended = std::mem::take(&mut lock(&self.permissions).elevations);
        for e in &ended {
            self.raise_ended("shellglow", e, &format!("the raised profile ended: {why}"));
        }
        if !ended.is_empty() {
            self.recheck();
        }
        ended.len()
    }

    /// The profiles raised right now. Those whose time is over are taken out and put on record first.
    pub fn elevations(&self) -> Vec<Elevation> {
        self.tidy();
        lock(&self.permissions).elevations.clone()
    }

    /// Put on record the raised profiles whose time is over. They stopped counting the moment it was.
    fn tidy(&self) {
        let over = {
            let mut p = lock(&self.permissions);
            if p.elevations.is_empty() {
                return;
            }
            let now = self.now();
            p.ended_elevations(now)
        };
        for e in over {
            self.raise_ended("shellglow", &e, "the raised profile ended: its time is over");
        }
    }

    /// Calls being worked on, oldest first.
    pub fn active(&self) -> Vec<ActiveCall> {
        let pending = lock(&self.pending).keys().copied().collect::<Vec<_>>();
        lock(&self.active)
            .values()
            .map(|a| ActiveCall {
                waiting_for_person: pending.contains(&a.call.id),
                host_id: a.host.clone(),
                session: a.session.clone(),
                ..a.call.clone()
            })
            .collect()
    }

    /// Questions waiting for the person, oldest first.
    pub fn pending(&self) -> Vec<ApprovalRequest> {
        lock(&self.pending).values().cloned().collect()
    }

    /// Stop one call.
    pub fn cancel(&self, id: u64) -> bool {
        lock(&self.active).get(&id).is_some_and(|a| a.stop.send(true).is_ok())
    }

    /// Stop the calls that wouldn't be allowed now.
    pub fn recheck(&self) {
        self.stop_refused();
        self.changes.send_modify(|n| *n = n.wrapping_add(1));
    }

    fn stop_refused(&self) {
        let all: Vec<u64> = lock(&self.active).keys().copied().collect();
        let refused = self.refused(&all);
        let active = lock(&self.active);
        for id in refused {
            if let Some(a) = active.get(&id) {
                let _ = a.stop.send(true);
            }
        }
    }

    /// Those of these calls that wouldn't be allowed now.
    fn refused(&self, ids: &[u64]) -> Vec<u64> {
        let p = self.permissions();
        let now = self.now();
        if p.closed(now).is_some() || self.workspace.locked() {
            // Nothing to look at: everything stops.
            return ids.to_vec();
        }
        let connected = lock(&self.programs).clone();
        // Looked at without holding the list, which every call needs to start and end.
        let calls: Vec<_> = {
            let active = lock(&self.active);
            ids.iter()
                .filter_map(|id| active.get(id))
                .map(|a| (a.call.id, a.requests.clone(), a.known.clone(), a.approved, a.earlier_yes))
                .collect()
        };
        calls
            .into_iter()
            .filter(|(_, requests, known, approved, earlier_yes)| {
                known.as_ref().is_some_and(|k| !k.still_in(&connected))
                    || requests.iter().any(|r| match p.decide(&Request { now, ..r.clone() }) {
                        Decision::Deny(_) => true,
                        Decision::Ask(_) => {
                            // A yes given earlier let it through under a profile that takes one. It stops
                            // once the profile that counts takes none: then only that profile allowed it.
                            let takes_none = || {
                                p.effective(r.host.as_ref(), r.program.as_deref(), now)
                                    .level
                                    .is_some_and(|l| !l.reuses_a_yes())
                            };
                            *approved == Some(false) || (*earlier_yes && takes_none())
                        }
                        Decision::Allow => false,
                    })
            })
            .map(|(id, ..)| id)
            .collect()
    }

    /// Returns once this call wouldn't be allowed any more. Time alone can end what a call was allowed (a grant
    /// expires, AI access has been on for as long as policy allows) without anything else changing, so it is
    /// looked at again every so often while it runs.
    async fn until_refused(&self, id: u64) {
        loop {
            tokio::time::sleep(self.options.recheck_every).await;
            if !self.refused(&[id]).is_empty() {
                return;
            }
        }
    }

    /// Refuse a call that nothing has to be looked at for. The first of a kind is written; the same again within
    /// a minute is only counted, and the count is written with the next one after that.
    fn refuse_quietly(&self, client: &str, program: Option<&str>, tool: &str, why: &'static str) -> Error {
        let now = self.clock.unix();
        let key = (program.map(str::to_string), why);
        let ended = {
            let mut quiet = lock(&self.quiet);
            match quiet.get_mut(&key) {
                Some(q) if now >= q.since && now - q.since < QUIET_FOR => {
                    q.more += 1;
                    return Error::Denied(why.into());
                }
                _ => {}
            }
            let ended = quiet.remove(&key);
            // Only programs a person connected and a few reasons can be here, but in case.
            let full = if quiet.len() >= MAX_QUIET { quiet.drain().collect() } else { Vec::new() };
            quiet.insert(key, Quiet { client: client.into(), tool: tool.into(), since: now, more: 0 });
            ended.into_iter().map(|q| ((program.map(str::to_string), why), q)).chain(full).collect::<Vec<_>>()
        };
        for ((program, why), q) in ended {
            self.write_counted(program, why, q);
        }
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let entry = NewEntry {
            program: program.map(str::to_string),
            reason: Some(why.into()),
            ..NewEntry::new(id, Event::Denied, client, tool)
        };
        match self.audit.record(entry) {
            Ok(_) => Error::Denied(why.into()),
            Err(_) => Error::Denied(UNRECORDED.into()),
        }
    }

    fn write_counted(&self, program: Option<String>, why: &str, q: Quiet) {
        if q.more == 0 {
            return;
        }
        let _ = self.audit.record(NewEntry {
            program,
            reason: Some(format!("{} more calls were refused like this: {why}", q.more)),
            ..NewEntry::new(0, Event::Denied, &q.client, &q.tool)
        });
    }

    /// Put every count of refusals on record.
    fn write_quiet(&self) {
        let all: Vec<_> = lock(&self.quiet).drain().collect();
        for ((program, why), q) in all {
            self.write_counted(program, why, q);
        }
    }

    /// Run a tool for an assistant.
    pub async fn call(&self, tool: &str, args: Value) -> Result<Value> {
        self.call_as("assistant", tool, args).await
    }

    /// Run a tool for an assistant that gave itself a name.
    pub async fn call_as(&self, client: &str, tool: &str, args: Value) -> Result<Value> {
        self.call_from(client, None, tool, args).await
    }

    /// Run a tool for a program Shellglow knows by its id (None when it can't tell which one it is).
    pub async fn call_from(
        &self,
        client: &str,
        program: Option<&str>,
        tool: &str,
        args: Value,
    ) -> Result<Value> {
        self.enter(client, program.map(str::to_string), None, tool, args).await
    }

    /// Run a tool for a program Shellglow recognised by its key when it connected; `told` is the name it gave
    /// itself. Once that program is disconnected or given a new key, its calls are refused and those still running
    /// are stopped, even on a connection that stays open.
    pub async fn call_by(
        &self,
        told: &str,
        program: Option<&Program>,
        tool: &str,
        args: Value,
    ) -> Result<Value> {
        let client = client_name(program.map(|p| p.name.as_str()), told);
        self.enter_as(&client, told, program.map(|p| p.id.clone()), program.cloned(), tool, args).await
    }

    async fn enter(
        &self,
        client: &str,
        program: Option<String>,
        known: Option<Program>,
        tool: &str,
        args: Value,
    ) -> Result<Value> {
        self.enter_as(client, client, program, known, tool, args).await
    }

    async fn enter_as(
        &self,
        client: &str,
        told: &str,
        program: Option<String>,
        known: Option<Program>,
        tool: &str,
        args: Value,
    ) -> Result<Value> {
        let made_plain = |text: &str| -> String { plain_name(text).chars().take(64).collect() };
        let (client, told) = (made_plain(client), made_plain(told));
        let shown: String = plain(tool).chars().take(64).collect();
        let from = program.as_deref();
        // Refusals that need nothing looked at come first and are counted rather than each written, so a
        // caller that keeps trying can't fill the record or keep the computer busy.
        if !self.still_connected(known.as_ref()) {
            return Err(self.refuse_quietly(&client, from, &shown, GONE));
        }
        if let Some(why) = self.closed_for(from) {
            return Err(self.refuse_quietly(&client, from, &shown, why));
        }
        if weight(&args) > self.options.max_arguments {
            return Err(self.refuse_quietly(&client, from, &shown, "the arguments are too long"));
        }
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let (stop, mut stopped) = watch::channel(false);
        let full = {
            let mut active = lock(&self.active);
            let mine =
                // Assistants that gave no key share one limit of their own.
                active.values().filter(|a| a.program.as_deref() == from).count();
            if active.len() >= self.options.max_calls {
                Some("too many calls at once")
            } else if mine >= self.options.max_calls_per_program {
                Some("too many calls at once from this program")
            } else {
                let now = ActiveCall {
                    id,
                    client: client.clone(),
                    tool: shown.clone(),
                    host: None,
                    started_at: self.clock.unix(),
                    waiting_for_person: false,
                    program: program.clone(),
                    host_id: None,
                    session: None,
                };
                let a = Active {
                    call: now,
                    program: program.clone(),
                    known,
                    requests: Vec::new(),
                    approved: None,
                    earlier_yes: false,
                    host: None,
                    session: None,
                    stop,
                };
                active.insert(id, a);
                None
            }
        };
        if let Some(why) = full {
            return Err(self.refuse_quietly(&client, from, &shown, why));
        }
        let mut call = Call {
            gate: self,
            id,
            client: &client,
            told: &told,
            program: from,
            tool: &shown,
            host: None,
            detail: None,
            open: false,
        };
        let Some(tool) = Tool::from_id(tool) else {
            return Err(self.refuse_quietly(&client, from, &shown, "there is no such tool"));
        };
        // Before anything is done for it: what came in, as far as it may be kept.
        call.detail = summary(&args);
        if call.record(Event::Received, None, None).is_err() {
            return Err(Error::Denied(UNRECORDED.into()));
        }
        call.open = true;
        let result = tokio::select! {
            biased;
            _ = stopped.wait_for(|s| *s) => Err(Error::Cancelled),
            () = self.until_refused(id) => Err(Error::Cancelled),
            r = self.run(&mut call, from, tool, args) => {
                call.open = false;
                r
            }
        };
        // Whatever goes back, including what went wrong, is cleaned; what it said before is wiped.
        let mut e = match result {
            Ok(v) => return Ok(v),
            Err(e) => e,
        };
        // A refusal of the vault goes back in the category it had before it was typed: a denial stays a denial.
        let plain = match &e {
            Error::Vault(v) => v.plain(),
            _ => Error::Cancelled,
        };
        let seen = if matches!(e, Error::Vault(_)) { &plain } else { &e };
        let cleaned = match seen {
            Error::Denied(m) => Error::Denied(self.clean(m)),
            Error::Invalid(m) => Error::Invalid(self.clean(m)),
            Error::NotFound(m) => Error::NotFound(self.clean(m)),
            Error::Unsupported(m) => Error::Unsupported(self.clean(m)),
            Error::Busy(m) => Error::Busy(self.clean(m)),
            Error::Cancelled => Error::Cancelled,
            other => Error::Protocol(self.clean(&other.words())),
        };
        e.wipe();
        Err(cleaned)
    }

    fn clean(&self, text: &str) -> String {
        // The copies on the way may hold a secret; they are wiped.
        let plain = Zeroizing::new(plain(text));
        redact(&Zeroizing::new(self.scrub.scrub(&plain)))
    }

    /// Clean text that was cut off, then leave out its end, where the first half of a secret could be; at most
    /// `max` bytes, and at least half of what was there.
    fn clean_cut(&self, text: &str, max: usize) -> String {
        let text = Zeroizing::new(self.clean(text));
        let keep = text.len().saturating_sub(MARGIN).max(max.min(text.len() / 2)).min(max);
        // A copy of what is kept: the end left out is wiped with the rest, not only cut off.
        text.get(..text.floor_char_boundary(keep)).unwrap_or("").to_string()
    }

    /// Whether a secret the app keeps is in there.
    fn knows(&self, text: &str) -> bool {
        let text = Zeroizing::new(plain(text));
        *Zeroizing::new(self.scrub.scrub(&text)) != *text
    }

    /// An assistant has no way to know a saved secret, so naming one is a guess, and the answer would tell it
    /// whether it was right. It is put on record, and after a few everything stops. Only a call that would
    /// otherwise go ahead counts: one refused anyway tells nothing, and wrong or unknown arguments can't stop
    /// everything.
    fn note_guess(&self, call: &Call<'_>, guessed: bool) -> Result<()> {
        if !guessed {
            return Ok(());
        }
        let said = call.refuse(Event::Control, "it named a saved password or key");
        if self.guesses.fetch_add(1, Ordering::SeqCst) + 1 >= self.options.max_guesses {
            // Nobody pressed anything: Shellglow stops everything itself.
            self.kill_as("shellglow");
            self.workspace.stopped();
        }
        Err(said)
    }

    /// Clean every string, then cut what is too long. Cutting first could leave half a secret unnoticed.
    fn clean_value(&self, value: Value) -> Value {
        map_strings(value, &|s| {
            let mut s = Zeroizing::new(self.clean(s));
            let mut end = self.options.max_answer.min(s.len());
            while !s.is_char_boundary(end) {
                end -= 1;
            }
            // What is cut off is wiped with the whole.
            if end < s.len() {
                format!("{}\n[cut here]", s.get(..end).unwrap_or(""))
            } else {
                std::mem::take(&mut *s)
            }
        })
    }

    fn decide(&self, requests: &[Request]) -> Decision {
        self.decide_and_how(requests).0
    }

    /// What the rules say, and whether an allowed call is allowed only by a yes given earlier in the session.
    /// Both come from one copy of the rules at one moment: a grant expiring between two looks would otherwise
    /// pass for a person's yes.
    fn decide_and_how(&self, requests: &[Request]) -> (Decision, bool) {
        if self.workspace.locked() {
            return (Decision::Deny(LOCKED.into()), false);
        }
        self.tidy();
        // On a copy: however long it takes, the kill switch is never waiting for it.
        let mut p = self.permissions();
        let now = self.now();
        let mut asked = None;
        for r in requests {
            match p.decide(&Request { now, ..r.clone() }) {
                Decision::Deny(why) => return (Decision::Deny(why), false),
                Decision::Ask(why) => asked = asked.or(Some(why)),
                Decision::Allow => {}
            }
        }
        if let Some(why) = asked {
            return (Decision::Ask(why), false);
        }
        p.once.clear();
        let by_yes =
            requests.iter().any(|r| matches!(p.decide(&Request { now, ..r.clone() }), Decision::Ask(_)));
        (Decision::Allow, by_yes)
    }

    async fn run(
        &self,
        call: &mut Call<'_>,
        program: Option<&str>,
        tool: Tool,
        args: Value,
    ) -> Result<Value> {
        // Nothing is looked up for a tool that isn't given at all.
        if let Some(why) = self.closed_for(program) {
            return Err(call.refuse(Event::Denied, why));
        }
        if !self.permitted_tools(program).contains(&tool) {
            return Err(call.refuse(Event::Denied, "this tool isn't shared with AI access"));
        }
        // Looked at before the arguments are taken apart, and only counted once they turn out to be right.
        let guessed = any_string(&args, &|s| self.knows(s));
        let plan = match self.plan(tool, program, args).await {
            Ok(p) => p,
            Err(e) => {
                call.record(Event::Denied, Some(e.to_string()), None)?;
                return Err(e);
            }
        };
        call.host.clone_from(&plan.host);
        call.detail.clone_from(&plan.detail);
        if let Some(a) = lock(&self.active).get_mut(&call.id) {
            a.call.host.clone_from(&plan.host);
            a.requests.clone_from(&plan.requests);
            a.host.clone_from(&plan.host_id);
            a.session.clone_from(&plan.session);
        }
        // Only what changes something is held to the limits; looking never is (ADR 0021 R13).
        let changes = !tool.only_reads();
        let rules = self.permissions();
        let mut limits = rules.limits();
        let mut profile =
            rules.effective(plan.requests.first().and_then(|r| r.host.as_ref()), program, self.now());
        let (decision, by_earlier_yes) = self.decide_and_how(&plan.requests);
        // The rules asked about this very call, or it is about something only the person can give.
        let rules_ask = matches!(decision, Decision::Ask(_));
        let decision = match (decision, plan.must_ask) {
            (Decision::Allow, Some(why)) => Decision::Ask(why.into()),
            (other, _) => other,
        };
        if let Decision::Deny(why) = &decision {
            return Err(call.refuse(Event::Denied, why));
        }
        // A program that is paused, or busy on as many hosts as it may be, is told so before a person is asked.
        // A shell on this computer is on no host: it takes no place among the hosts a program is busy on.
        let on_host = plan.host_id.clone().filter(|h| !h.is_empty());
        if changes && let Err(stop) = self.guard.check(program, on_host.as_deref(), &limits) {
            return Err(call.refuse(Event::Denied, &stop.words()));
        }
        // Where it works is settled after whether it may, and never changes that (ADR 0021 R14).
        let wanted = match self.place_of(&plan, program, &rules) {
            Ok(w) => w,
            Err(why) => return Err(call.refuse(Event::Denied, why)),
        };
        drop(rules);
        let (mut place, place_asked) = match wanted {
            Where::Nowhere => (None, None),
            Where::At(p) => (Some(p), None),
            Where::Ask(q) => (None, Some(q)),
        };
        let asked_why = match (decision, &place_asked) {
            (Decision::Ask(why), _) => Some(why),
            (_, Some(_)) => Some(WHERE.to_string()),
            _ => None,
        };
        let approved;
        // The answer about where it works that the person wants kept: kept once the call runs.
        let mut keep = None;
        // Whether the person was asked about this very call. What nobody was asked about counts against the limits.
        let person_said_yes = asked_why.is_some() && (rules_ask || plan.must_ask.is_some());
        match asked_why {
            None => {
                // Allowed only by a yes given earlier in the session: a person approved this one too.
                approved = by_earlier_yes;
                self.note_guess(call, guessed)?;
                call.record(Event::Allowed, how(&profile, &plan.act, place.as_ref()), None)?;
            }
            Some(_) if !self.can_show(&plan.what) => {
                return Err(call.refuse(Event::Denied, "it is too long for a person to check"));
            }
            Some(why) => {
                self.note_guess(call, guessed)?;
                let question = ApprovalRequest {
                    id: call.id,
                    client: call.client.to_string(),
                    told: call.told.to_string(),
                    program: program.map(str::to_string),
                    // Only where the rules alone ask: a person's terminal, or a place, is asked about each time.
                    standing: (rules_ask && plan.must_ask.is_none())
                        .then(|| self.standing_for(&plan.requests))
                        .flatten(),
                    tool,
                    host: plan.host_id.clone(),
                    what: visible(&plan.what),
                    why,
                    asked_at: self.clock.unix(),
                    profile: profile.level,
                    place: place_asked.clone(),
                    share: plan.session.clone().filter(|_| plan.share),
                };
                let crowded = {
                    let mut pending = lock(&self.pending);
                    let mine = pending.values().filter(|q| q.program.as_deref() == program).count();
                    let crowded = mine >= self.options.max_questions_per_program;
                    if !crowded {
                        pending.insert(call.id, question.clone());
                    }
                    crowded
                };
                if crowded {
                    // So one program can't bury the person in questions.
                    return Err(call.refuse(
                        Event::Denied,
                        "too many questions from this program are waiting for the person",
                    ));
                }
                call.record(Event::Asked, Some(question.why.clone()), None)?;
                let _unread = Unread(&*self.approver, call.id);
                let asked = self.approver.ask(question);
                let answer = tokio::time::timeout(self.options.approval_timeout, asked).await;
                lock(&self.pending).remove(&call.id);
                let chosen = self.approver.placed(call.id);
                let no = match answer {
                    Ok(true) => None,
                    Ok(false) => Some("the person said no"),
                    Err(_) => Some("nobody answered in time"),
                };
                if let Some(why) = no {
                    return Err(call.refuse(Event::Refused, why));
                }
                // Things may have changed while the person was thinking.
                if let Decision::Deny(why) = self.decide(&plan.requests) {
                    return Err(call.refuse(Event::Denied, &why));
                }
                let rules = self.permissions();
                limits = rules.limits();
                profile =
                    rules.effective(plan.requests.first().and_then(|r| r.host.as_ref()), program, self.now());
                // A terminal of the person's: only one that was offered counts as chosen at all.
                let shares = plan.share
                    || chosen.as_ref().is_some_and(|c| {
                        matches!(c.place, Place::Shared(_))
                            && place_asked.as_ref().is_some_and(|q| q.offers(&c.place))
                    });
                if shares && !rules.may_share() {
                    return Err(call.refuse(Event::Denied, NO_SHARING));
                }
                if let Some(q) = &place_asked {
                    // Only a place that was offered: nothing else is fallen back on.
                    match chosen.filter(|c| q.offers(&c.place)) {
                        Some(c) => {
                            // Kept for this program on this host when the person said so. Never a terminal.
                            if c.remember
                                && q.can_remember
                                && let (Some(kept), Some(host)) = (c.place.lasting(), plan.host_id.as_deref())
                            {
                                keep = Some((host.to_string(), kept));
                            }
                            place = Some(c.place);
                        }
                        None => return Err(call.refuse(Event::Refused, NOT_PLACED)),
                    }
                }
                // Recheck the resolved placement (whether just chosen or fixed before the wait) against current
                // policy, so tightening policy while a question waited cannot run in a disallowed place.
                let place_disallowed = match place.as_ref() {
                    Some(Place::Background) => !rules.place_allowed(Handling::Background),
                    Some(Place::Dedicated) if matches!(plan.act, Act::Run { .. }) => {
                        !rules.place_allowed(Handling::Dedicated)
                    }
                    _ => false,
                };
                if place_disallowed {
                    return Err(call.refuse(Event::Denied, NO_PLACE));
                }
                call.record(Event::Approved, how(&profile, &plan.act, place.as_ref()), None)?;
                approved = person_said_yes || by_earlier_yes;
                if rules_ask {
                    // In "Ask once per session" mode the yes holds for this program, tool and host from now on.
                    let now = self.now();
                    let mut p = lock(&self.permissions);
                    for r in &plan.requests {
                        p.remember_once(&Request { now, ..r.clone() });
                    }
                    drop(p);
                }
            }
        }
        if let Some(active) = lock(&self.active).get_mut(&call.id) {
            active.approved = Some(approved);
            active.earlier_yes = by_earlier_yes && !person_said_yes;
        }
        if !self.refused(&[call.id]).is_empty() {
            return Err(call.refuse(Event::Denied, "the rules changed before the call could start"));
        }
        // Counted and started in one step, so calls that come together can't pass a limit together.
        let ticket = if changes {
            let (steady, wall) = (self.clock.monotonic(), self.clock.unix());
            match self.guard.start(program, on_host.as_deref(), !person_said_yes, &limits, steady, wall) {
                Ok(ticket) => Some(ticket),
                Err(stop) => {
                    if let Stop::Paused { pause, fresh: true } = stop {
                        self.paused_itself(program, call.client, pause);
                    }
                    return Err(call.refuse(Event::Denied, &stop.words()));
                }
            }
        } else {
            None
        };
        if let Some((host, kept)) = keep
            && kept != Handling::Ask
            && !host.is_empty()
        {
            // Only now that nothing else can refuse the call: an answer is kept for a call that runs. On record
            // first: an answer that can't be put there isn't kept.
            let what = format!("the person keeps this answer for the program on this host: {}", kept.id());
            call.record(Event::Control, Some(what), None)?;
            if lock(&self.permissions).remember_place(program, &host, kept) {
                self.save_places();
            }
        }
        if plan.share
            && let Some(session) = &plan.session
        {
            // The person said yes to this: the terminal listens to the program from here on. Only now that
            // nothing else can refuse the call, so a terminal is never handed over for a call that doesn't run.
            // A call that ends here counts as stopped, neither way.
            if let Err(e) = self.workspace.hand_over(session, &self.holder(program)) {
                return Err(call.refuse(Event::Denied, &e.to_string()));
            }
            let shared = "the person shared this terminal with the program";
            if let Err(e) = call.record(Event::Control, Some(shared.into()), None) {
                // Not on record, so not shared: the terminal goes back to the person.
                self.workspace.take_back(session);
                return Err(e);
            }
        }
        let result = self.act(tool, program, plan.act, place).await.map(|v| self.clean_value(v));
        if let Some(ticket) = ticket {
            // A call that couldn't be carried out went wrong. A command that ran and said so itself did not.
            let outcome = match &result {
                Ok(_) => Outcome::Finished,
                // Nothing was tried and it was told to come again: that is not a change that went wrong.
                Err(Error::Busy(_)) => Outcome::Untried,
                Err(_) => Outcome::Failed,
            };
            let limits = self.limits();
            if let Some(pause) = ticket.done(outcome, &limits, self.clock.unix()) {
                self.paused_itself(program, call.client, pause);
            }
        }
        match result {
            Ok(v) => {
                let bytes = u64::try_from(v.to_string().len()).ok();
                // An answer that can't be recorded is not handed out.
                call.record(Event::Finished, None, bytes)?;
                Ok(v)
            }
            Err(e) => {
                call.record(Event::Failed, Some(e.to_string()), None)?;
                Err(e)
            }
        }
    }

    /// A program reached one of its limits and is paused: on record, saved, and the page is told.
    fn paused_itself(&self, program: Option<&str>, client: &str, pause: Pause) {
        let entry = NewEntry {
            program: program.map(str::to_string),
            reason: Some(format!("paused: {}", pause.why.words())),
            ..NewEntry::new(0, Event::Control, client, "ai_access")
        };
        if let Err(e) = self.audit.record(entry) {
            log::warn!("a program was paused, but that couldn't be put on record: {e}");
        }
        self.save_pauses();
        self.stirred();
    }

    /// Where a call works: what the person said for this program on this host, or their choice for all, as far
    /// as the organisation allows it. Only running a command and opening a terminal have a place.
    fn place_of(
        &self,
        plan: &Plan,
        program: Option<&str>,
        p: &PermissionSet,
    ) -> std::result::Result<Where, &'static str> {
        let lasting =
            |h: Handling| if h == Handling::Dedicated { Place::Dedicated } else { Place::Background };
        match &plan.act {
            Act::Run { host, .. } => {
                match p.handling().ok_or(NO_PLACE)? {
                    Handling::Ask => {
                        // An answer the person kept stands in for the question and for nothing else: it
                        // counts for nothing once they chose one way for everything.
                        if let Some(h) = p.remembered(program, host) {
                            return Ok(Where::At(lasting(h)));
                        }
                        let choices: Vec<Handling> = [Handling::Dedicated, Handling::Background]
                            .into_iter()
                            .filter(|h| p.place_allowed(*h))
                            .collect();
                        match choices.as_slice() {
                            [] => Err(NO_PLACE),
                            [one] => Ok(Where::At(lasting(*one))),
                            _ => Ok(Where::Ask(PlaceQuestion {
                                choices,
                                terminals: Vec::new(),
                                can_remember: true,
                            })),
                        }
                    }
                    h => Ok(Where::At(lasting(h))),
                }
            }
            // A terminal it opens is its own, in a tab. Only a person who wants to be asked is offered theirs.
            Act::Open { host, .. } => {
                let ask = p.handling() == Some(Handling::Ask) && p.remembered(program, host).is_none();
                // One of theirs is offered only where the rules let this program type on this host at all.
                let scope = plan.requests.first().and_then(|r| r.host.as_ref());
                let types = p.outlook(Tool::SendInput, scope, program, self.now()) != Outlook::Refused;
                let terminals =
                    if ask && types && p.may_share() { self.workspace.shareable(host) } else { Vec::new() };
                if terminals.is_empty() {
                    Ok(Where::At(Place::Dedicated))
                } else {
                    Ok(Where::Ask(PlaceQuestion {
                        choices: vec![Handling::Dedicated],
                        terminals,
                        can_remember: true,
                    }))
                }
            }
            _ => Ok(Where::Nowhere),
        }
    }

    /// Whether typing into this terminal needs the person to share it first (true), or the program has it
    /// already. Refused when it is someone else's, or the person's and not to be had.
    fn typing_into(&self, session: &str, program: Option<&str>) -> Result<bool> {
        match self.workspace.control(session) {
            Control::Untracked => Ok(false),
            Control::Program { id, .. } if id.as_deref() == program => Ok(false),
            Control::Program { .. } => Err(Error::Denied(OTHERS.into())),
            Control::Person { barred: true, .. } => Err(Error::Denied(TAKEN_BACK.into())),
            Control::Person { .. } if !self.permissions().may_share() => {
                Err(Error::Denied(NO_SHARING.into()))
            }
            Control::Person { blocker: Some(why), .. } => Err(Error::Denied(format!(
                "that terminal can't be shared right now: {why}. open one of your own with open_session"
            ))),
            Control::Person { .. } => Ok(true),
        }
    }

    /// "Always allow" is offered only when it would be enough: one request, which the standing approval alone
    /// turns from a question into a yes.
    fn standing_for(&self, requests: &[Request]) -> Option<Standing> {
        let [r] = requests else { return None };
        let s = Standing::for_request(r, crate::model::new_id())?;
        let mut p = self.permissions();
        p.standing.push(s.clone());
        (p.decide(&Request { now: self.now(), ..r.clone() }) == Decision::Allow).then_some(s)
    }

    fn can_show(&self, what: &str) -> bool {
        let shown = visible(what);
        shown.len() <= self.options.max_question && shown.lines().count() <= self.options.max_question_lines
    }

    fn request(&self, tool: Tool, host: Option<&HostInfo>, program: Option<&str>) -> Request {
        let mut r = Request::new(tool, host.map(scope_of), self.now());
        r.program = program.map(str::to_string);
        r.shell = host.map_or(Shell::Unknown, shell_of);
        r
    }

    async fn host(&self, tool: Tool, id: &str, program: Option<&str>) -> Result<HostInfo> {
        let found = self.workspace.list_hosts().await?.into_iter().find(|h| h.id == id);
        // The same answer whether it doesn't exist or isn't shared.
        found
            .filter(|h| self.shares(tool, Some(&scope_of(h)), program))
            .ok_or_else(|| Error::Denied(UNSHARED.into()))
    }

    fn shares(&self, tool: Tool, host: Option<&HostScope>, program: Option<&str>) -> bool {
        self.permissions().shares(tool, host, program, self.now())
    }

    /// The host a session belongs to.
    async fn session(&self, tool: Tool, id: &str, program: Option<&str>) -> Result<HostInfo> {
        let sessions = self.workspace.list_sessions().await?;
        // What was typed into sessions that are gone is forgotten.
        lock(&self.typed).retain(|typed, line| {
            Arc::strong_count(line) > 1 || (sessions.iter().any(|s| s.id == *typed) && worth_keeping(line))
        });
        lock(&self.shares).retain(|shared, _| sessions.iter().any(|s| s.id == *shared));
        let Some(s) = sessions.into_iter().find(|s| s.id == id) else {
            return Err(Error::Denied(UNSHARED.into()));
        };
        match s.host {
            Some(host) => self.host(tool, &host, program).await,
            // A local session: an empty id stands for "no host".
            None if self.shares(tool, None, program) => {
                Ok(HostInfo { label: s.title, ..HostInfo::default() })
            }
            None => Err(Error::Denied(UNSHARED.into())),
        }
    }

    fn session_request(&self, tool: Tool, host: &HostInfo, program: Option<&str>) -> Request {
        self.request(tool, Some(host).filter(|h| !h.id.is_empty()), program)
    }

    /// Check a path as written, then find out where it really leads and check that too.
    async fn file(
        &self,
        tool: Tool,
        host: &HostInfo,
        path: &str,
        program: Option<&str>,
    ) -> Result<(Vec<Request>, String)> {
        let written = paths::normalise(path)?;
        let mut requests = Vec::new();
        let mut first = self.request(tool, Some(host), program);
        first.path = Some(written.clone());
        if written.starts_with('~') {
            // Folder rules can only be applied to where it leads.
            if paths::is_sensitive(&written) || (tool.changes_files() && paths::is_protected(&written)) {
                return Ok((vec![first], written));
            }
        } else {
            let refused = matches!(self.decide(std::slice::from_ref(&first)), Decision::Deny(_));
            requests.push(first);
            if refused {
                return Ok((requests, written));
            }
        }
        let resolved = paths::normalise(&self.workspace.resolve_path(&host.id, &written).await?)?;
        if resolved.starts_with('~') {
            return Err(Error::Denied("it isn't certain where that path leads".into()));
        }
        let mut second = self.request(tool, Some(host), program);
        second.path = Some(resolved.clone());
        requests.push(second);
        Ok((requests, resolved))
    }

    fn timeout(&self, seconds: Option<u64>) -> Duration {
        seconds
            .map_or(self.options.command_timeout, Duration::from_secs)
            .clamp(Duration::from_secs(1), self.options.max_command_timeout)
    }

    async fn plan(&self, tool: Tool, program: Option<&str>, args: Value) -> Result<Plan> {
        fn read<T: for<'de> Deserialize<'de>>(args: Value) -> Result<T> {
            let args = if args.is_null() { json!({}) } else { args };
            // Its own words: what was sent is not repeated.
            serde_json::from_value(args)
                .map_err(|_| Error::Invalid("the arguments don't fit this tool".into()))
        }
        let list = |act| Plan::new(self.request(tool, None, program), act);
        match tool {
            Tool::ListHosts => read::<NoArgs>(args).map(|_| list(Act::Hosts)),
            Tool::ListSessions => read::<NoArgs>(args).map(|_| list(Act::Sessions)),
            Tool::ListForwards => read::<NoArgs>(args).map(|_| list(Act::Forwards)),
            Tool::ListSnippets => read::<NoArgs>(args).map(|_| list(Act::Snippets)),
            Tool::ReadTerminal => {
                let a: TerminalArgs = read(args)?;
                let host = self.session(tool, &a.session, program).await?;
                let lines = a.lines.unwrap_or(100).clamp(1, 2000);
                let text = format!("read {lines} lines of the terminal");
                let act = Act::ReadTerminal { session: a.session, lines };
                Ok(Plan::new(self.session_request(tool, &host, program), act).about(
                    &host,
                    text.clone(),
                    text,
                ))
            }
            Tool::SendInput => {
                let a: InputArgs = read(args)?;
                if a.text.is_empty() {
                    return Err(Error::Invalid("there is nothing to type".into()));
                }
                let host = self.session(tool, &a.session, program).await?;
                let shared = self.shared_times(&a.session);
                let mut typed = self.typed(&a.session).lock_owned().await;
                // The person shared the terminal themselves while this waited for its turn at it: they answered
                // by that, and what waited is not typed afterwards.
                if self.shared_times(&a.session) != shared {
                    return Err(Error::Busy(LINE_ANEW.into()));
                }
                // Looked at once it is this call's turn at the terminal: who it listens to may have changed
                // while another call about it was under way.
                let share = self.typing_into(&a.session, program)?;
                // A line belongs to one turn at the terminal. A terminal changes hands only with nothing unsent
                // on its line, so what a program typed there in an earlier turn is not what the line holds now;
                // what it typed in this one is, however the terminal came to it. One that is about to be handed
                // over for this call starts its turn then.
                let turn = (!share).then(|| self.workspace.turn(&a.session));
                if share || typed.turn != turn {
                    *typed = Line { turn, ..Line::default() };
                }
                let mut request = self.session_request(tool, &host, program);
                // Together with what is already on the line, so a command can't be typed in halves.
                let line = format!("{}{}", typed.text, a.text);
                request.complete =
                    line.ends_with(['\n', '\r']) && !command::is_unfinished(&line, request.shell);
                request.line_unknown = typed.unknown;
                let shell = request.shell;
                request.secret = self.workspace.asks_secret(&a.session);
                // The person approves the whole line, not only the piece that ends it.
                let what = if typed.unknown {
                    format!("type: {}\n(what was typed on this line before is too long to show)", a.text)
                } else if typed.text.is_empty() {
                    format!("type: {}", a.text)
                } else {
                    format!("type: {}\nafter what was already typed, the line is: {line}", a.text)
                };
                request.command = Some(line);
                // It may answer a question for a password that we didn't recognise, so only how long it is.
                let detail = format!("typed {} characters", a.text.chars().count());
                let session = a.session.clone();
                let act = Act::Send { session: a.session, text: a.text, shell, typed };
                let mut plan = Plan::new(request, act).about(&host, detail, what).on(&session);
                if share {
                    // Theirs to give, whatever the rules allow, and asked about each time it would be given.
                    plan.share = true;
                    plan.must_ask = Some(THEIR_TERMINAL);
                    plan.what = format!("{SHARES_AND}{}", plan.what);
                }
                Ok(plan)
            }
            Tool::RunCommand => {
                let a: CommandArgs = read(args)?;
                let host = self.host(tool, &a.host, program).await?;
                Ok(self.command_plan(tool, &host, program, a.command, a.timeout_seconds))
            }
            Tool::RunSnippet => {
                let a: SnippetArgs = read(args)?;
                let host = self.host(tool, &a.host, program).await?;
                // Refused here when snippets are turned off.
                let all = self.workspace.list_snippets().await?;
                let Some(s) = all.into_iter().find(|s| s.id == a.snippet) else {
                    return Err(Error::NotFound("that snippet".into()));
                };
                // Only a person can answer what a snippet asks for: one with a blank and no default isn't run.
                let asked: Vec<String> = crate::snippets::asked(&s.script)
                    .into_iter()
                    .filter(|v| v.default.is_none())
                    .map(|v| format!("\"{}\"", v.name))
                    .collect();
                if !asked.is_empty() {
                    return Err(Error::Invalid(format!(
                        "this snippet asks for {}, which only a person can fill in; run it from Shellglow",
                        asked.join(", ")
                    )));
                }
                // The built-in variables, set in front of the script. The script is fixed here, before the person
                // approves it and before any connection, so unlike a person's run (which takes the address and
                // user the session signed in with) it uses the saved address and leaves the user to the server's
                // shell (`$(id -un)`), which reads the user it actually signed in as (ADR 0029).
                let here = crate::snippets::Here {
                    name: host.label.clone(),
                    address: host.address.clone(),
                    user: None,
                    not_posix: crate::snippets::not_posix(&host.os),
                };
                let script = crate::snippets::fill_here(
                    &s.script,
                    &std::collections::BTreeMap::new(),
                    crate::snippets::Quote::None,
                    &here,
                )?;
                Ok(self.command_plan(tool, &host, program, script, a.timeout_seconds))
            }
            Tool::ListFiles => {
                let a: FolderArgs = read(args)?;
                let host = self.host(tool, &a.host, program).await?;
                let (requests, path) = self.file(tool, &host, &a.path, program).await?;
                let act = Act::ListFiles { host: host.id.clone(), path: path.clone() };
                Ok(file_plan(requests, act, &host, &path, "list"))
            }
            Tool::ReadFile => {
                let a: PathArgs = read(args)?;
                let host = self.host(tool, &a.host, program).await?;
                let max = a.max_bytes.unwrap_or(64 * 1024).clamp(1, self.options.max_answer);
                let (requests, path) = self.file(tool, &host, &a.path, program).await?;
                let act = Act::ReadFile { host: host.id.clone(), path: path.clone(), max };
                Ok(file_plan(requests, act, &host, &path, "read"))
            }
            Tool::WriteFile => {
                let a: WriteArgs = read(args)?;
                if a.content.len() > 1 << 20 {
                    return Err(Error::Invalid("the text is too long".into()));
                }
                if a.content.contains(super::redact::HIDDEN) {
                    return Err(Error::Invalid(HIDDEN_BACK.into()));
                }
                let host = self.host(tool, &a.host, program).await?;
                let (requests, path) = self.file(tool, &host, &a.path, program).await?;
                let act = Act::Write { host: host.id.clone(), path: path.clone(), data: a.content.clone() };
                let mut plan = file_plan(requests, act, &host, &path, "write");
                plan.what = format!("write {path}:\n{}", a.content);
                Ok(plan)
            }
            Tool::StartForward | Tool::StopForward => {
                let a: ForwardArgs = read(args)?;
                let all = self.workspace.list_forwards().await?;
                let Some(f) = all.into_iter().find(|f| f.id == a.forward) else {
                    return Err(Error::Denied(UNSHARED.into()));
                };
                let host = self.host(tool, &f.host, program).await?;
                let start = tool == Tool::StartForward;
                let text =
                    format!("{} forward {} ({})", if start { "start" } else { "stop" }, f.label, f.summary);
                let act = Act::Forward { id: f.id, start };
                Ok(Plan::new(self.request(tool, Some(&host), program), act).about(&host, text.clone(), text))
            }
            Tool::OpenSession => {
                let a: HostArgs = read(args)?;
                let host = self.host(tool, &a.host, program).await?;
                let text = "open a session".to_string();
                let act = Act::Open { host: host.id.clone(), name: name_of(&host) };
                Ok(Plan::new(self.request(tool, Some(&host), program), act).about(&host, text.clone(), text))
            }
            Tool::CloseSession => {
                let a: SessionArgs = read(args)?;
                let host = self.session(tool, &a.session, program).await?;
                let text = "close the session".to_string();
                let (must_ask, own) = match self.workspace.control(&a.session) {
                    Control::Program { id, .. } if id.as_deref() != program => {
                        return Err(Error::Denied(OTHERS.into()));
                    }
                    Control::Program { own: true, .. } => (None, true),
                    // One the person opened and shared with it is still theirs to close.
                    Control::Program { .. } | Control::Person { .. } => (Some(THEIR_TERMINAL), false),
                    Control::Untracked => (None, false),
                };
                let session = a.session.clone();
                let act = Act::Close { session: a.session, own };
                let mut plan = Plan::new(self.session_request(tool, &host, program), act)
                    .about(&host, text.clone(), text)
                    .on(&session);
                plan.must_ask = must_ask;
                Ok(plan)
            }
            Tool::UploadFile | Tool::DownloadFile => {
                let a: TransferArgs = read(args)?;
                let host = self.host(tool, &a.host, program).await?;
                let up = tool == Tool::UploadFile;
                // This computer's side first: only the folders the person shared (ADR 0021 R3).
                let folders = self.permissions().local_folders;
                let local = super::local::inside(&a.local, &folders, up)?;
                let (requests, remote) = self.file(tool, &host, &a.remote, program).await?;
                let shown = local.to_string_lossy().trim_start_matches(r"\\?\").to_string();
                let (act, what) = if up {
                    (
                        Act::Upload { host: host.id.clone(), local, remote: remote.clone() },
                        format!("upload {shown} to {remote}"),
                    )
                } else {
                    (
                        Act::Download { host: host.id.clone(), remote: remote.clone(), local },
                        format!("download {remote} to {shown}"),
                    )
                };
                let mut plan =
                    file_plan(requests, act, &host, &remote, if up { "upload to" } else { "download" });
                plan.what = what;
                Ok(plan)
            }
            Tool::DeleteFile => {
                let a: DeleteArgs = read(args)?;
                let host = self.host(tool, &a.host, program).await?;
                let (requests, path) = self.file(tool, &host, &a.path, program).await?;
                let act = Act::Delete { host: host.id.clone(), path: path.clone() };
                Ok(file_plan(requests, act, &host, &path, "delete"))
            }
        }
    }

    fn command_plan(
        &self,
        tool: Tool,
        host: &HostInfo,
        program: Option<&str>,
        command: String,
        seconds: Option<u64>,
    ) -> Plan {
        let mut request = self.request(tool, Some(host), program);
        request.command = Some(command.clone());
        let what = format!("run: {command}");
        let timeout = self.timeout(seconds);
        let act = Act::Run { host: host.id.clone(), command: command.clone(), timeout };
        Plan::new(request, act).about(host, command, what)
    }

    fn typed(&self, session: &str) -> Typed {
        lock(&self.typed).entry(session.to_string()).or_default().clone()
    }
    /// How often a person shared this terminal from its tab.
    fn shared_times(&self, session: &str) -> u64 {
        lock(&self.shares).get(session).copied().unwrap_or(0)
    }

    /// How many sessions a typed line is kept for.
    #[cfg(test)]
    pub(crate) fn typed_sessions(&self) -> usize {
        lock(&self.typed).len()
    }

    async fn act(&self, tool: Tool, program: Option<&str>, act: Act, place: Option<Place>) -> Result<Value> {
        let w = &self.workspace;
        // The name people see, for the mark on a session's tab.
        let named = || program.and_then(|p| self.program(p)).map(|p| p.name).unwrap_or_default();
        // One copy of the rules for a whole list.
        let (p, now) = (self.permissions(), self.now());
        let shares =
            |tool: Tool, host: Option<&HostInfo>| p.shares(tool, host.map(scope_of).as_ref(), program, now);
        match act {
            Act::Hosts => {
                let mut all = w.list_hosts().await?;
                all.retain(|h| shares(tool, Some(h)));
                Ok(json!({ "hosts": all }))
            }
            Act::Sessions => {
                let hosts = w.list_hosts().await?;
                let mut all = w.list_sessions().await?;
                all.retain(|s| match &s.host {
                    Some(id) => hosts.iter().any(|h| h.id == *id && shares(tool, Some(h))),
                    None => shares(tool, None),
                });
                Ok(json!({ "sessions": all }))
            }
            Act::Forwards => {
                let hosts = w.list_hosts().await?;
                let mut all = w.list_forwards().await?;
                all.retain(|f| hosts.iter().any(|h| h.id == f.host && shares(tool, Some(h))));
                Ok(json!({ "forwards": all }))
            }
            Act::Snippets => {
                let hosts = w.list_hosts().await?;
                let mut all = w.list_snippets().await?;
                // A snippet meant for particular hosts is shown only to who may run it on one of them.
                all.retain(|s| {
                    s.targets.is_empty()
                        || hosts.iter().any(|h| {
                            let meant =
                                s.targets.contains(&h.id) || h.groups.iter().any(|g| s.targets.contains(g));
                            meant && shares(Tool::RunSnippet, Some(h))
                        })
                });
                Ok(json!({ "snippets": all }))
            }
            Act::ReadTerminal { session, lines } => {
                let text = w.read_terminal(&session, lines).await?;
                w.used_by(&session, &named());
                Ok(json!({ "text": text }))
            }
            Act::Run { host, command, timeout } => {
                // The same command, run the same way and once. In the program's own tab, what it prints is also
                // shown there as it arrives.
                let by = self.holder(program);
                let run = match place {
                    Some(Place::Dedicated) => w.run_shown(&host, &command, timeout, &by),
                    // The workspace keeps time too; this is for when it doesn't.
                    _ => w.run_command(&host, &command, timeout),
                };
                match tokio::time::timeout(timeout + Duration::from_secs(5), run).await {
                    Ok(out) => {
                        let mut out = out?;
                        if out.cut {
                            // What is at the very end may be the first half of a secret: cleaned, then left out.
                            let stdout = self.clean_cut(&out.stdout, out.stdout.len());
                            let stderr = self.clean_cut(&out.stderr, out.stderr.len());
                            drop(Zeroizing::new(std::mem::replace(&mut out.stdout, stdout)));
                            drop(Zeroizing::new(std::mem::replace(&mut out.stderr, stderr)));
                        }
                        let value = serde_json::to_value(&out);
                        out.stdout.zeroize();
                        out.stderr.zeroize();
                        Ok(value?)
                    }
                    Err(_) => Err(Error::Protocol("the command took too long".into())),
                }
            }
            Act::Send { session, text, shell, mut typed } => {
                // Followed before it is sent: a call that is stopped while sending is taken to have arrived.
                // Typed only in the turn its line belongs to. Handed over for this very call, that turn began
                // with the hand-over.
                let turn = *typed.turn.get_or_insert_with(|| w.turn(&session));
                let before = typed.clone();
                follow(&mut typed, &text, shell);
                w.used_by(&session, &named());
                if let Err(e) = w.send_input_as(&session, &text, program, turn).await {
                    // Refused: nothing was typed, so the line is what it was.
                    *typed = before;
                    return Err(e);
                }
                Ok(json!({ "sent": true }))
            }
            Act::ListFiles { host, path } => {
                Ok(json!({ "path": path, "files": w.list_files(&host, &path).await? }))
            }
            Act::ReadFile { host, path, max } => {
                // A little more than asked for, so a secret isn't cut in half and missed.
                let mut data = Zeroizing::new(w.read_file(&host, &path, max + MARGIN).await?);
                let more = data.len() > max;
                let text = match std::str::from_utf8(&data) {
                    Ok(t) => t,
                    // The last character may have been cut in half.
                    Err(e) if e.error_len().is_none() => {
                        data.get(..e.valid_up_to()).and_then(|d| std::str::from_utf8(d).ok()).unwrap_or("")
                    }
                    Err(_) => return Err(Error::Unsupported("only text files can be read".into())),
                };
                if text.contains('\0') {
                    return Err(Error::Unsupported("only text files can be read".into()));
                }
                // What is at the very end may be the first half of something.
                let text = if more { self.clean_cut(text, max) } else { self.clean(text) };
                data.zeroize();
                Ok(json!({ "path": path, "text": text, "cut": more }))
            }
            Act::Write { host, path, data } => {
                w.write_file(&host, &path, data.as_bytes()).await?;
                Ok(json!({ "path": path, "written": data.len() }))
            }
            Act::Forward { id, start } => {
                if start {
                    w.start_forward(&id).await?;
                } else {
                    w.stop_forward(&id).await?;
                }
                Ok(json!({ "running": start }))
            }
            Act::Open { host, name } => {
                let by = self.holder(program);
                let session = match place {
                    // The person picked one of theirs for it instead.
                    Some(Place::Shared(session)) => {
                        // Offered a while ago: handed over only while it is still the person's to share. One
                        // the program has by now is its already, with the line it typed there.
                        if !w.shareable(&host).iter().any(|c| c.session == session) {
                            return Err(Error::Denied(NOT_THEIRS_NOW.into()));
                        }
                        w.hand_over(&session, &by)?;
                        let said = "shared a terminal with the program";
                        let on = Some(name.as_str()).filter(|h| !h.is_empty());
                        if let Err(e) = self.record_control("person", program, on, said) {
                            // Not on record, so not shared.
                            log::warn!("a terminal was shared, but that couldn't be put on record: {e}");
                            w.take_back(&session);
                            return Err(Error::Denied(UNSHARED_RECORD.into()));
                        }
                        session
                    }
                    _ => w.open_session_for(&host, &by).await?,
                };
                w.used_by(&session, &named());
                Ok(json!({ "session": session }))
            }
            Act::Close { session, own } => {
                if own {
                    // Nobody was asked because it was the program's: closed only while it still is.
                    w.close_own_session(&session, program).await?;
                } else {
                    // Approved while the person owned it: refuse atomically if another program now holds it.
                    w.close_approved_session(&session, program).await?;
                }
                Ok(json!({ "closed": true }))
            }
            Act::Upload { host, local, remote } => {
                let sent = w.upload_file(&host, &local, &remote).await?;
                Ok(json!({ "remote": remote, "sent": sent }))
            }
            Act::Download { host, remote, local } => {
                let received = w.download_file(&host, &remote, &local).await?;
                Ok(json!({ "local": local.to_string_lossy(), "received": received }))
            }
            Act::Delete { host, path } => {
                w.delete_file(&host, &path).await?;
                Ok(json!({ "deleted": path }))
            }
        }
    }
}

/// What a person chose about how much programs do alone and where they work, to tell when it changed.
#[derive(PartialEq)]
struct Chosen {
    autonomy: Option<Autonomy>,
    handling: Handling,
    limits: Limits,
    sharing: bool,
    raised: Vec<Elevation>,
}

impl Chosen {
    fn of(p: &PermissionSet) -> Self {
        Self {
            autonomy: p.autonomy,
            handling: p.handling,
            limits: p.limits(),
            sharing: p.may_share(),
            raised: p.elevations.clone(),
        }
    }

    /// What is different now, in words for the record: each with the program it is about, where it is about one.
    fn changes(&self, now: &Self) -> Vec<(Option<String>, String)> {
        let mut said = Vec::new();
        if self.autonomy != now.autonomy {
            let level = now.autonomy.map_or("not chosen", Autonomy::id);
            said.push((None, format!("the profile is now {level}")));
        }
        if self.handling != now.handling {
            said.push((None, format!("programs now work: {}", now.handling.id())));
        }
        if self.limits != now.limits {
            said.push((None, "the limits on what programs do on their own changed".into()));
        }
        if self.sharing != now.sharing {
            let may = if now.sharing { "may" } else { "may no longer" };
            said.push((None, format!("terminals a person opened {may} be shared with programs")));
        }
        for e in &self.raised {
            let on = e.named.as_deref().unwrap_or(&e.host);
            match now.raised.iter().find(|n| n.id == e.id) {
                None => said.push((e.program.clone(), format!("the raised profile on {on} ended early"))),
                Some(n) if n.until < e.until => {
                    said.push((e.program.clone(), format!("the raised profile on {on} now ends sooner")));
                }
                Some(_) => {}
            }
        }
        said
    }
}

/// How a call that goes ahead is judged and shown, for the record: the profile, when the person chose one, and
/// where a command's output is shown.
fn how(profile: &Effective, act: &Act, place: Option<&Place>) -> Option<String> {
    let level = profile.level.map(Autonomy::id);
    let shown = match (act, place) {
        (Act::Run { .. }, Some(Place::Dedicated)) => Some("shown in the program's own tab"),
        (Act::Open { .. }, Some(Place::Shared(_))) => Some("in a terminal the person shared"),
        _ => None,
    };
    let said: Vec<&str> = level.into_iter().chain(shown).collect();
    (!said.is_empty()).then(|| said.join("; "))
}

/// The most characters of what a program says of itself that the record keeps.
const TOLD_MAX: usize = 64;

/// Who calls, as the record names it: a program known by its key goes by the name the person knows it by, with
/// what it says of itself after it, quoted, when that differs (`Claude Code ("Your bank")`); unknown, by what it
/// says. Both parts are made plain before they are put together, so neither can act on the other; what it says is
/// cut to [`TOLD_MAX`] characters (ending in `…`), and its own `"` become `'`, so it can't close the quotes and
/// pass for more of the name. A name the record keeps for someone else ([`KEPT_NAMES`]) is put in quotes, so no
/// program is on record as the person, as Shellglow or as the organisation.
pub fn client_name(known: Option<&str>, told: &str) -> String {
    let told = plain_name(told);
    let told = if told.chars().count() > TOLD_MAX {
        told.chars().take(TOLD_MAX - 1).chain(['…']).collect()
    } else {
        told
    };
    let name = match known.map(plain_name) {
        Some(name) if name.eq_ignore_ascii_case(&told) => name,
        Some(name) => format!("{name} (\"{}\")", told.replace('"', "'")),
        None => told,
    };
    let read = read_as(&name);
    if KEPT_NAMES.iter().any(|kept| read == read_as(kept)) {
        return format!("\"{}\"", name.trim());
    }
    name
}

/// Who the record names for what no program did: the person, Shellglow itself, the organisation's rules, and
/// what Shellglow's own assistant and its downloads leave there.
const KEPT_NAMES: [&str; 5] = ["person", "shellglow", "policy", "assist", "download"];

/// A name as a person reads it, for telling whether it passes for a kept one: its letters and digits only, in
/// lower case, with the letters of other alphabets that look like Latin ones, and the wide forms, read as those.
/// What can be mistaken for an `l` is one. This is a best effort: not every look-alike there is.
fn read_as(name: &str) -> String {
    name.chars()
        // Fillers count as letters, and show as nothing.
        .filter(|c| c.is_alphanumeric() && !matches!(c, '\u{115f}' | '\u{1160}' | '\u{3164}' | '\u{ffa0}'))
        .flat_map(char::to_lowercase)
        // The wide forms of a to z and of the digits, before what looks alike is read as one letter.
        .map(|c| match c {
            '\u{ff41}'..='\u{ff5a}' => char::from_u32(u32::from(c) - 0xff41 + u32::from('a')).unwrap_or(c),
            '\u{ff10}'..='\u{ff19}' => char::from_u32(u32::from(c) - 0xff10 + u32::from('0')).unwrap_or(c),
            c => c,
        })
        .map(|c| match c {
            'а' | 'α' => 'a',
            'с' | 'ϲ' => 'c',
            'е' | 'ё' | 'ҽ' => 'e',
            'ɡ' | 'ց' => 'g',
            'һ' | 'հ' => 'h',
            'і' | 'ι' | 'ı' | 'ӏ' | 'i' | '1' | 'ǀ' => 'l',
            'ո' | 'п' => 'n',
            'о' | 'ο' | 'օ' | '0' => 'o',
            'р' | 'ρ' => 'p',
            'г' | 'ꭇ' => 'r',
            'ѕ' | 'ꜱ' => 's',
            'ԝ' | 'ѡ' | 'ω' => 'w',
            'у' | 'ү' | 'γ' => 'y',
            c => c,
        })
        .collect()
}

fn file_plan(requests: Vec<Request>, act: Act, host: &HostInfo, path: &str, verb: &str) -> Plan {
    let text = format!("{verb} {path}");
    Plan {
        requests,
        act,
        host: Some(name_of(host)),
        host_id: Some(host.id.clone()),
        detail: Some(text.clone()),
        what: text,
        session: None,
        share: false,
        must_ask: None,
    }
}

fn name_of(h: &HostInfo) -> String {
    if h.label.is_empty() { h.id.clone() } else { h.label.clone() }
}

fn scope_of(h: &HostInfo) -> HostScope {
    HostScope { id: h.id.clone(), address: h.address.clone(), groups: h.groups.clone() }
}

fn shell_of(h: &HostInfo) -> Shell {
    let os = h.os.to_lowercase();
    if os.is_empty() {
        Shell::Unknown
    } else if os.contains("windows") {
        Shell::Windows
    } else {
        Shell::Posix
    }
}

/// Follow what is typed into a session, so the next piece is judged together with the rest of its line.
fn follow(typed: &mut Line, text: &str, shell: Shell) {
    // Ctrl-C starts the line again, whatever came before, unless Ctrl-V put it in the line as it is. A key put
    // in that way (Enter that doesn't run, a quote that doesn't close) makes what is on the line unknown.
    let (mut fresh, mut literal) = (None, false);
    for (i, c) in text.char_indices() {
        if typed.quoting {
            typed.quoting = false;
            literal = true;
        } else if c == '\u{16}' {
            typed.quoting = true;
        } else if c == '\u{3}' {
            fresh = Some(i + c.len_utf8());
            literal = false;
        }
    }
    match fresh.and_then(|i| text.get(i..)) {
        Some(rest) => {
            typed.text = rest.to_string();
            typed.unknown = false;
        }
        None => typed.text.push_str(text),
    }
    if literal || typed.quoting {
        typed.unknown = true;
    }
    if typed.unknown {
        // Nothing of it can be followed until then.
        typed.text.clear();
        return;
    }
    // A line the shell still waits for the rest of isn't over.
    if !command::is_unfinished(&typed.text, shell)
        && let Some(i) = typed.text.rfind(['\n', '\r'])
    {
        typed.text.drain(..=i);
    }
    if typed.text.len() >= MAX_TYPED {
        // Too long to follow: forgetting it would let the rest of a command pass as a new one.
        typed.text.clear();
        typed.unknown = true;
    }
}

/// A typed line that says something: an empty one is the same as none.
fn worth_keeping(line: &Typed) -> bool {
    line.try_lock().map_or(true, |l| l.unknown || !l.text.is_empty())
}

/// Text for the record: what is too long to clean in good time only by its length.
fn bounded(text: &str) -> String {
    if text.len() > MAX_DETAIL { format!("({} bytes)", text.len()) } else { text.to_string() }
}

/// About how much text a call's arguments hold.
fn weight(value: &Value) -> usize {
    match value {
        Value::String(s) => s.len(),
        Value::Array(all) => all.iter().fold(all.len(), |n, v| n.saturating_add(weight(v))),
        Value::Object(all) => {
            all.iter().fold(all.len(), |n, (k, v)| n.saturating_add(k.len()).saturating_add(weight(v)))
        }
        _ => 8,
    }
}

/// What a call is about, without what may be a password or the contents of a file.
fn summary(args: &Value) -> Option<String> {
    let of = |key: &str| {
        // Up to the longest command the rules accept (as long as the longest typed line that is followed).
        args.get(key).and_then(Value::as_str).map(|v| {
            if v.len() > MAX_TYPED { format!("{key}: ({} bytes)", v.len()) } else { format!("{key}: {v}") }
        })
    };
    let parts: Vec<String> =
        ["host", "session", "forward", "snippet", "path", "command"].into_iter().filter_map(of).collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

fn any_string(value: &Value, test: &dyn Fn(&str) -> bool) -> bool {
    match value {
        Value::String(s) => test(s),
        Value::Array(all) => all.iter().any(|v| any_string(v, test)),
        Value::Object(all) => all.iter().any(|(k, v)| test(k) || any_string(v, test)),
        _ => false,
    }
}

/// Text a person can trust to be what it looks like.
fn visible(text: &str) -> String {
    text.chars()
        .flat_map(|c| {
            let odd = (c.is_control() && c != '\n')
                || plain(&c.to_string()).is_empty()
                || (c.is_whitespace() && !matches!(c, ' ' | '\n'));
            if odd { c.escape_unicode().collect::<Vec<_>>() } else { vec![c] }
        })
        .collect()
}
