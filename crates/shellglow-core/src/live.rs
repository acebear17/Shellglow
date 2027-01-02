// SPDX-License-Identifier: GPL-3.0-only
//! A live session: one terminal, the connection behind it, and what happens when that drops.

use crate::assist::screen::secret_question;
use crate::logs::Recorder;
use crate::macros;
use crate::model::{Id, Protocol};
use crate::monitor::Sample;
use crate::scrollback::Scrollback;
use crate::session::cd;
use crate::session::folder::Place;
use crate::session::ssh::Ssh;
use crate::session::{FromRemote, Link, ToRemote};
use crate::terminal::{CursorLine, TermEvent, TermOptions, Terminal};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, watch};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Connecting(String),
    Ready,
    /// Lost; trying again in this many seconds.
    Retrying(u64),
    Ended(String),
}

/// What became of something an AI program typed ([`Live::type_as`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sent {
    Yes,
    /// There was nothing to send, or the terminal only shows.
    Nothing,
    /// The host is still typing what it types when it connects.
    SettingUp,
    /// Nothing is connected to send it to.
    NotConnected,
    /// The terminal doesn't listen to that program.
    NotTheirs,
    /// It listens to that program, but changed hands since the turn this was judged for.
    Late,
}

/// What the owner of a session is told.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    /// New output; sent once until the screen is painted.
    Output,
    /// An AI program used this session for the first time (ADR 0003 #4).
    UsedByAi,
    /// A session log stopped accepting output.
    RecordingFailed,
    /// What Assist shows on this session changed: [`crate::engine::Core::assist_overlay`] (ADR 0032).
    Assist,
    State(State),
    Term(TermEvent),
    /// A remote desktop copied text: [`crate::desktop::Desktop::take_copied`] has it.
    Clipboard,
    /// Who the terminal listens to changed: [`Live::hands`] (ADR 0021 R15).
    Hands,
    /// A person typed into a terminal an AI program holds. Nothing of it was sent.
    Kept,
}

/// What an AI program has of a terminal (ADR 0021 R15).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeldAs {
    /// A terminal the program opened for itself.
    Own,
    /// A terminal of the person's, which they shared with it.
    Shared,
    /// Not a terminal: what the program's commands print is shown here, and nothing can be typed.
    View,
}

/// The AI program a terminal listens to, or whose commands a view shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Held {
    /// Its id (None: one without a key).
    pub program: Option<String>,
    /// The name people see.
    pub name: String,
    pub kind: HeldAs,
}

/// Who a terminal listens to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hands {
    /// The program that types here. None: the person does.
    pub held: Option<Held>,
    /// The person took it back from a program: none gets it again unless the person shares it anew.
    pub taken: bool,
    /// Moves every time it changes hands, so what was decided before knows it is late.
    pub turn: u64,
}

/// Why a terminal can't be handed to a program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotHanded {
    /// Another program has it, by the name people see.
    Busy(String),
    /// The person took it back, and hasn't shared it again.
    Taken,
    /// It can't be typed into right now.
    Unfit(&'static str),
}

/// A connection that is still to type what its host types by itself ([`Live::set_up`]).
pub(crate) struct SettingUp(Arc<Live>);
impl Drop for SettingUp {
    fn drop(&mut self) {
        self.0.setup.fetch_sub(1, Ordering::AcqRel);
    }
}

/// How often a person typing into a held terminal is told so.
const KEPT_EVERY: Duration = Duration::from_millis(800);

/// Why a terminal with an unfinished line isn't handed to an AI program.
const UNSENT: &str = "something typed on its line hasn't been sent; press Enter or Ctrl+C there first";

/// Tells the owner of a session (by id) what happened.
pub type Tell = Arc<dyn Fn(&str, Notice) + Send + Sync>;

pub struct Live {
    pub id: Id,
    pub host: Option<Id>,
    pub protocol: Protocol,
    /// What to run when it isn't a saved host.
    pub shell: Option<crate::session::local::Program>,
    /// The shell chooser selection. An empty value follows the default; other programs have no entry.
    pub(crate) shell_choice: std::sync::OnceLock<String>,
    title: Mutex<String>,
    term: Mutex<Terminal>,
    waiting: AtomicUsize,
    dirty: AtomicBool,
    state: Mutex<State>,
    out: Mutex<Option<mpsc::Sender<ToRemote>>>,
    /// The screen's size, while the server hasn't been told it yet.
    unsent_size: Mutex<Option<(u16, u16)>>,
    resized: tokio::sync::Notify,
    pub ssh: Mutex<Option<Ssh>>,
    folder: Mutex<Option<String>>,
    /// Where a shell of this computer is. None for anything whose files are elsewhere: another computer, a WSL
    /// system, a recording.
    pub(crate) place: Mutex<Option<Place>>,
    pub recorder: Mutex<Option<Recorder>>,
    pub macro_recorder: Mutex<Option<macros::Recorder>>,
    watchers: Mutex<Vec<mpsc::Sender<String>>>,
    /// The start of a character the last output to the watchers ended in the middle of.
    watched_tail: Mutex<Vec<u8>>,
    pub samples: Mutex<Vec<(Instant, Sample)>>,
    /// The name and password typed for this tab, so connecting again doesn't ask. Memory only.
    pub typed: Mutex<Option<(String, crate::secret::Secret)>>,
    pub read_only: AtomicBool,
    /// Counts the times this was connected, so an old try knows to stop.
    pub runs: std::sync::atomic::AtomicU64,
    /// Connections made so far, the first and every one after a drop: what is typed once a session connects is
    /// for that connection only.
    pub links: std::sync::atomic::AtomicU64,
    /// Counts what it was connected to ([`Live::connection_number`]).
    connection: std::sync::atomic::AtomicU64,
    /// How many connections are still to type what the host types by itself when it connects (its start
    /// snippet or macro). While any is, an AI program that holds the terminal waits its turn.
    setup: std::sync::atomic::AtomicU32,
    /// Counts the monitors started, so an old one knows to stop.
    pub monitors: std::sync::atomic::AtomicU64,
    started: Instant,
    /// When output last arrived, in milliseconds after `started` (ADR 0032 §4: a prompt is quiet).
    last_output: std::sync::atomic::AtomicU64,
    closed: watch::Sender<bool>,
    tell: Tell,
    /// The AI program that used this session, by the name people see (empty when unknown). Until it closes.
    ai: Mutex<Option<String>>,
    /// Where its scrollback counts (ADR 0059), and how much it counted last.
    memory: std::sync::OnceLock<Arc<Scrollback>>,
    weight: AtomicUsize,
    shown: Mutex<Shown>,
    /// Who it listens to. Memory only: after a restart every terminal is the person's.
    hands: Mutex<Hands>,
    /// Whether the person typed something on the line that they haven't sent yet, as far as that can be followed.
    unsent: AtomicBool,
    /// The same for changing its folder, which looks at the line too: so Ctrl-D, Ctrl-L and Ctrl-Z don't count. What a
    /// shell puts there for one of them, it shows.
    on_line: AtomicBool,
    /// Whether anything was shown since Enter was last sent, or since it was connected.
    answered: AtomicBool,
    /// When the person was last told that their typing was kept back.
    kept_at: Mutex<Option<Instant>>,
    /// For a view of an AI program's commands: how many it began to show, and how many of those ended.
    pub(crate) view_runs: (std::sync::atomic::AtomicU64, std::sync::atomic::AtomicU64),
    /// Whether something waits to close this view once it rests.
    pub(crate) view_watched: AtomicBool,
}

/// When a terminal was on the screen; in order, the one to compact first comes first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Shown {
    #[default]
    Never,
    Until(Instant),
    Now,
}

impl Drop for Live {
    fn drop(&mut self) {
        if let Some(m) = self.memory.get() {
            m.changed(self.weight.load(Ordering::Relaxed), 0);
        }
    }
}

/// How long the size must stay still before the server is told (a trailing debounce). Short enough that a
/// program redraws for the new width before anyone notices; long enough that a dragged splitter sends one.
pub const RESIZE_SETTLE: Duration = Duration::from_millis(75);

fn clamp16(n: usize) -> u16 {
    u16::try_from(n).unwrap_or(u16::MAX)
}

/// A lock that outlives a panic elsewhere: the data is still whole enough to show.
pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Live {
    pub fn new(
        id: &str,
        title: &str,
        host: Option<Id>,
        protocol: Protocol,
        size: (usize, usize),
        options: TermOptions,
        tell: Tell,
    ) -> Arc<Self> {
        Arc::new(Self {
            id: id.into(),
            host,
            protocol,
            shell: None,
            shell_choice: Default::default(),
            title: Mutex::new(title.into()),
            term: Mutex::new(Terminal::new(size.0, size.1, options)),
            waiting: AtomicUsize::new(0),
            dirty: AtomicBool::new(false),
            state: Mutex::new(State::Connecting(String::new())),
            out: Mutex::new(None),
            unsent_size: Mutex::new(None),
            resized: tokio::sync::Notify::new(),
            ssh: Mutex::new(None),
            folder: Mutex::new(None),
            place: Mutex::new(None),
            recorder: Mutex::new(None),
            macro_recorder: Mutex::new(None),
            watchers: Mutex::new(Vec::new()),
            watched_tail: Mutex::new(Vec::new()),
            samples: Mutex::new(Vec::new()),
            typed: Mutex::new(None),
            runs: std::sync::atomic::AtomicU64::new(0),
            links: std::sync::atomic::AtomicU64::new(0),
            connection: std::sync::atomic::AtomicU64::new(0),
            setup: std::sync::atomic::AtomicU32::new(0),
            monitors: std::sync::atomic::AtomicU64::new(0),
            read_only: AtomicBool::new(false),
            started: Instant::now(),
            last_output: std::sync::atomic::AtomicU64::new(0),
            ai: Mutex::new(None),
            memory: std::sync::OnceLock::new(),
            weight: AtomicUsize::new(0),
            shown: Mutex::default(),
            hands: Mutex::default(),
            unsent: AtomicBool::new(false),
            on_line: AtomicBool::new(false),
            answered: AtomicBool::new(false),
            kept_at: Mutex::new(None),
            view_runs: Default::default(),
            view_watched: AtomicBool::new(false),
            closed: watch::channel(false).0,
            tell,
        })
    }

    /// Use the terminal. The thread that feeds it steps aside while someone waits here.
    pub fn with<T>(&self, f: impl FnOnce(&mut Terminal) -> T) -> T {
        self.waiting.fetch_add(1, Ordering::AcqRel);
        let mut t = lock(&self.term);
        self.waiting.fetch_sub(1, Ordering::AcqRel);
        let out = f(&mut t);
        self.weigh(&t);
        out
    }
    /// Count its scrollback towards this limit from now on.
    pub fn count_in(&self, memory: &Arc<Scrollback>) {
        let _ = self.memory.set(memory.clone());
        self.with(|_| ());
    }
    /// Tell what it takes now. With the terminal held, so the numbers come in order.
    fn weigh(&self, t: &Terminal) {
        if let Some(m) = self.memory.get() {
            let now = t.weight();
            m.changed(self.weight.swap(now, Ordering::Relaxed), now);
        }
    }
    /// Whether the terminal is on the screen now.
    pub fn on_screen(&self, on: bool) {
        let mut s = lock(&self.shown);
        *s = match *s {
            _ if on => Shown::Now,
            Shown::Now => Shown::Until(Instant::now()),
            before => before,
        };
    }
    pub fn shown(&self) -> Shown {
        *lock(&self.shown)
    }
    /// Change the terminal in the background: whoever wants it goes first.
    fn step(&self, f: impl FnOnce(&mut Terminal) -> bool) -> bool {
        for _ in 0..50 {
            if self.waiting.load(Ordering::Acquire) == 0 {
                break;
            }
            std::thread::sleep(Duration::from_micros(200));
        }
        let mut t = lock(&self.term);
        let did = f(&mut t);
        self.weigh(&t);
        did
    }
    /// One step of [`Terminal::compact`].
    pub(crate) fn compact(&self, fresh: usize) -> bool {
        self.step(|t| t.compact(fresh))
    }
    /// One step of [`Terminal::let_oldest_go`].
    pub(crate) fn let_oldest_go(&self) -> bool {
        let did = self.step(Terminal::let_oldest_go);
        if did {
            self.to_paint();
        }
        did
    }
    /// What is shown changed: the window is told once, until it paints.
    fn to_paint(&self) {
        if !self.dirty.swap(true, Ordering::AcqRel) {
            (self.tell)(&self.id, Notice::Output);
        }
    }
    /// Call before painting: the next output sends a notice again.
    pub fn painting(&self) {
        self.dirty.store(false, Ordering::Release);
    }
    pub fn title(&self) -> String {
        lock(&self.title).clone()
    }
    /// An AI program used this session. Its tab shows that from now until the session closes.
    pub fn used_by_ai(&self, program: &str) {
        let name: String = program.chars().filter(|c| !c.is_control()).take(60).collect();
        let changed = {
            let mut ai = lock(&self.ai);
            let changed = ai.as_deref() != Some(name.as_str());
            *ai = Some(name);
            changed
        };
        if changed {
            (self.tell)(&self.id, Notice::UsedByAi);
        }
    }
    /// The AI program that used this session, if one did.
    pub fn ai_user(&self) -> Option<String> {
        lock(&self.ai).clone()
    }
    pub fn set_title(&self, t: &str) {
        *lock(&self.title) = t.chars().filter(|c| !c.is_control()).take(120).collect();
    }
    pub fn state(&self) -> State {
        lock(&self.state).clone()
    }
    pub fn set_state(&self, s: State) {
        *lock(&self.state) = s.clone();
        (self.tell)(&self.id, Notice::State(s));
    }
    /// Ready, for one that has no connection of its own (a view). Nobody is told: it says nothing about
    /// whether its host answers.
    pub(crate) fn set_shown(&self) {
        *lock(&self.state) = State::Ready;
    }
    /// The folder it is in, if that is known. Nobody checked that it exists.
    pub fn folder(&self) -> Option<String> {
        let told = lock(&self.folder).clone();
        match &*lock(&self.place) {
            Some(place) => place.now(told),
            None => told,
        }
    }
    /// The folder to reopen it in: where it is, or else where it was last found (at first where it started).
    /// Quick, so nothing is checked.
    pub(crate) fn saved_folder(&self) -> Option<String> {
        self.folder().or_else(|| lock(&self.place).as_ref().map(|p| p.last.clone()))
    }
    /// A folder was said in the terminal. Of a shell of this computer not everyone is believed, but it may be the
    /// moment to look where it is.
    fn told_folder(&self, code: Option<&str>, folder: String) {
        let believed = lock(&self.place).as_ref().map_or(code.is_none(), |p| p.believes(code));
        if believed {
            *lock(&self.folder) = Some(folder.clone());
        }
        if believed || self.is_here() {
            (self.tell)(&self.id, Notice::Term(TermEvent::Folder(folder)));
        }
    }
    /// It starts anew: what it said before no longer counts.
    pub(crate) fn forget_folder(&self) {
        *lock(&self.folder) = None;
    }
    /// Whether what runs here works with this computer's files.
    pub fn is_here(&self) -> bool {
        lock(&self.place).is_some()
    }
    pub fn is_closed(&self) -> bool {
        *self.closed.borrow()
    }
    pub async fn until_closed(&self) {
        let mut c = self.closed.subscribe();
        if c.wait_for(|c| *c).await.is_err() {
            std::future::pending::<()>().await;
        }
    }
    /// Whether the line with the cursor looks like a question for a password (see [`secret_question`]). A program
    /// that asks in words of its own can't be told from any other output.
    pub fn asks_secret(&self) -> bool {
        secret_question(&self.with(|t| t.question_text()))
    }
    /// The last lines as text, unless a secret is being asked for: looked at and read as one, so nothing the
    /// server sends comes in between. `None`: it is.
    pub fn tail_unless_secret(&self, lines: usize) -> Option<String> {
        self.with(|t| (!secret_question(&t.question_text())).then(|| t.tail_text(lines)))
    }
    /// [`send`](Self::send), unless a secret is being asked for on the screen as it is at that moment. `None`: it
    /// is, and nothing was sent.
    pub fn send_unless_secret(&self, bytes: &[u8]) -> Option<bool> {
        if self.read_only.load(Ordering::Relaxed) || bytes.is_empty() {
            return Some(false);
        }
        let mut recorder = lock(&self.macro_recorder);
        let (line, sent) = self.with(|t| {
            let line = t.cursor_line();
            (!secret_question(&t.question_text())).then(|| (line, self.send_person(bytes.to_vec())))
        })?;
        let Some(sent) = sent else {
            drop(recorder);
            self.tell_kept();
            return Some(false);
        };
        if sent {
            self.record(&mut recorder, bytes, &line, false);
        }
        Some(sent)
    }
    /// Adds what is typed to the macro being recorded, if one is. The recorder is held from before it is sent, so that
    /// what is sent after it is recorded after it too.
    fn record(&self, recorder: &mut Option<macros::Recorder>, bytes: &[u8], line: &CursorLine, hidden: bool) {
        if let Some(r) = recorder {
            r.type_chunk(&String::from_utf8_lossy(bytes), self.now_ms(), line, hidden);
        }
    }
    /// How long ago this was opened, in milliseconds: what is typed and shown is timed by it.
    fn now_ms(&self) -> u64 {
        u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX)
    }
    pub fn uptime(&self) -> Duration {
        self.started.elapsed()
    }
    /// Whether this view of a program's commands closes by itself once nothing has run in it for a while.
    pub fn closes_when_resting(&self) -> bool {
        self.view_watched.load(Ordering::Acquire)
    }
    /// How long no output has arrived.
    pub fn quiet_for(&self) -> Duration {
        let last = Duration::from_millis(self.last_output.load(Ordering::Relaxed));
        self.started.elapsed().saturating_sub(last)
    }
    /// Tell the owner that what Assist shows changed.
    pub fn assist_changed(&self) {
        (self.tell)(&self.id, Notice::Assist);
    }

    /// Who the terminal listens to.
    pub fn hands(&self) -> Hands {
        lock(&self.hands).clone()
    }
    /// The AI program that types here, or whose commands this view shows.
    pub fn held(&self) -> Option<Held> {
        lock(&self.hands).held.clone()
    }
    /// Whether this is a view of what a program's commands print, not a terminal.
    pub fn is_view(&self) -> bool {
        lock(&self.hands).held.as_ref().is_some_and(|h| h.kind == HeldAs::View)
    }
    /// Why it can't be handed to an AI program right now, if so. What is on the screen is looked at as it is at
    /// this moment; nothing is typed, cleared or sent to find out.
    pub fn unfit_for_ai(&self) -> Option<&'static str> {
        if self.read_only.load(Ordering::Relaxed) {
            return Some("it only shows, nothing can be typed there");
        }
        if self.is_closed() || self.state() != State::Ready {
            return Some("it isn't connected");
        }
        let (asks, full) = self.with(|t| (secret_question(&t.question_text()), t.alt_screen()));
        if asks {
            return Some("it is asking for a password");
        }
        if full {
            return Some("a full-screen program is open in it");
        }
        if self.unsent.load(Ordering::Relaxed) {
            return Some(UNSENT);
        }
        None
    }
    /// Hand the terminal to an AI program: from now on only it types here. `anew`: the person shared it
    /// themselves just now, which is the only way back after they took it from a program. One step, so two
    /// programs can't both get it. The turn it is held for.
    pub fn hand_to(&self, to: Held, anew: bool) -> std::result::Result<u64, NotHanded> {
        // A terminal the program opens for itself isn't looked at: nobody typed there yet.
        let shared = to.kind == HeldAs::Shared;
        let unfit = if shared { self.unfit_for_ai() } else { None };
        let turn = {
            let mut h = lock(&self.hands);
            match &h.held {
                // The same program again: it has it already, as what it had it.
                Some(now) if now.program == to.program && now.kind != HeldAs::View => return Ok(h.turn),
                Some(now) => return Err(NotHanded::Busy(now.name.clone())),
                None => {}
            }
            if h.taken && !anew {
                return Err(NotHanded::Taken);
            }
            if let Some(why) = unfit {
                return Err(NotHanded::Unfit(why));
            }
            // Once more, now that nobody can type in between: what a person sends is followed while the hands
            // are held ([`send_person`](Self::send_person)), so either their typing came first and is seen here,
            // or it comes after and is kept back.
            if shared && self.unsent.load(Ordering::Relaxed) {
                return Err(NotHanded::Unfit(UNSENT));
            }
            h.held = Some(to);
            h.taken = false;
            h.turn += 1;
            h.turn
        };
        (self.tell)(&self.id, Notice::Hands);
        Ok(turn)
    }
    /// Make this the view of what a program's commands print. Only for one made for that.
    pub(crate) fn show_for(&self, program: Held) {
        {
            let mut h = lock(&self.hands);
            h.held = Some(Held { kind: HeldAs::View, ..program });
            h.turn += 1;
        }
        (self.tell)(&self.id, Notice::Hands);
    }
    /// The person takes the terminal back, or it is taken from the program for them. Nothing is typed, and what
    /// runs there goes on. The program that had it; None when the person had it already, or it is a view.
    pub fn take_back(&self) -> Option<Held> {
        let was = {
            let mut h = lock(&self.hands);
            if h.held.as_ref().is_none_or(|x| x.kind == HeldAs::View) {
                return None;
            }
            h.taken = true;
            h.turn += 1;
            h.held.take()
        };
        // A line the program left unfinished stays what it is: the terminal isn't shared anew until it is sent
        // or cleared.
        (self.tell)(&self.id, Notice::Hands);
        was
    }
    /// Undo a handoff only if this exact turn is still the active holder, so a concurrent replacement share
    /// is never revoked by an earlier rollback.
    pub fn take_back_turn(&self, turn: u64) -> Option<Held> {
        let was = {
            let mut h = lock(&self.hands);
            if h.turn != turn || h.held.as_ref().is_none_or(|x| x.kind == HeldAs::View) {
                return None;
            }
            h.taken = true;
            h.turn += 1;
            h.held.take()
        };
        (self.tell)(&self.id, Notice::Hands);
        was
    }
    /// Close the terminal for the program that holds it: looked at and closed in one step, so one the person
    /// took back a moment before is not closed for them. False: it isn't that program's, and it stays open.
    pub fn close_as(&self, program: Option<&str>) -> bool {
        {
            let h = lock(&self.hands);
            let its =
                h.held.as_ref().is_some_and(|x| x.kind != HeldAs::View && x.program.as_deref() == program);
            if !its {
                return false;
            }
            // Closed while the hands are held; the rest of closing takes locks of its own, after.
            self.closed.send_replace(true);
        }
        self.close();
        true
    }
    /// Close a terminal that is not held by another AI program: looked at and closed in one step, so one shared
    /// with another program while a close question waited stays open. False: another program holds it.
    pub fn close_not_others(&self, program: Option<&str>) -> bool {
        {
            let h = lock(&self.hands);
            let other =
                h.held.as_ref().is_some_and(|x| x.kind != HeldAs::View && x.program.as_deref() != program);
            if other {
                return false;
            }
            self.closed.send_replace(true);
        }
        self.close();
        true
    }
    /// Send what an AI program types. Only the program the terminal listens to may; checked and sent in one
    /// step, so nothing arrives after the person took it back. `None`: it isn't that program's.
    pub fn send_as(&self, program: Option<&str>, bytes: Vec<u8>) -> Option<bool> {
        match self.type_as(program, None, bytes) {
            Sent::Yes => Some(true),
            Sent::Nothing | Sent::SettingUp | Sent::NotConnected | Sent::Late => Some(false),
            Sent::NotTheirs => None,
        }
    }
    /// [`Self::send_as`], saying why nothing was sent: looked at in the same step as the sending. `turn`: the
    /// turn ([`Hands::turn`]) this was judged for; in any other, nothing is typed. So what was judged against
    /// the line of one turn never lands on the line of another, however quickly the terminal changed hands.
    pub fn type_as(&self, program: Option<&str>, turn: Option<u64>, bytes: Vec<u8>) -> Sent {
        if self.read_only.load(Ordering::Relaxed) || bytes.is_empty() {
            return Sent::Nothing;
        }
        let h = lock(&self.hands);
        match &h.held {
            Some(held) if held.kind != HeldAs::View && held.program.as_deref() == program => {
                if turn.is_some_and(|t| t != h.turn) {
                    return Sent::Late;
                }
                // The host is still typing what it types when it connects: the program's turn comes after.
                if self.setting_up() {
                    return Sent::SettingUp;
                }
                if self.type_now(bytes).is_ok() { Sent::Yes } else { Sent::NotConnected }
            }
            _ => Sent::NotTheirs,
        }
    }
    /// Whether what the host types by itself when it connects is under way, or about to be.
    pub fn setting_up(&self) -> bool {
        self.setup.load(Ordering::Acquire) > 0
    }
    /// Say that it is, for as long as what this gives is kept.
    pub(crate) fn set_up(self: &Arc<Self>) -> SettingUp {
        self.setup.fetch_add(1, Ordering::AcqRel);
        SettingUp(self.clone())
    }
    /// Send what the host itself types when it connects (its start snippet or macro). That is part of
    /// connecting, the person's standing word for this host and nobody's typing: it is typed whoever the
    /// terminal listens to, in the same step as anything else that is sent, and never into one that only shows.
    pub(crate) fn send_setup(&self, bytes: Vec<u8>) -> bool {
        if self.read_only.load(Ordering::Relaxed) || bytes.is_empty() {
            return false;
        }
        let _hands = lock(&self.hands);
        self.type_now(bytes).is_ok()
    }
    /// Send what a person types, unless an AI program holds the terminal: looked at and sent in one step, like
    /// [`send_as`](Self::send_as), so nothing of theirs arrives after the terminal was handed over, and a line
    /// they left unfinished is known before it is. `None`: a program holds it, and nothing was sent.
    fn send_person(&self, bytes: Vec<u8>) -> Option<bool> {
        let h = lock(&self.hands);
        if h.held.is_some() {
            return None;
        }
        Some(self.type_now(bytes).is_ok())
    }
    /// Say to the window that what a person typed was kept back because a program holds the terminal, not more
    /// often than is useful.
    fn tell_kept(&self) {
        let tell = {
            let mut at = lock(&self.kept_at);
            let due = at.is_none_or(|t| t.elapsed() >= KEPT_EVERY);
            if due {
                *at = Some(Instant::now());
            }
            due
        };
        if tell {
            (self.tell)(&self.id, Notice::Kept);
        }
    }
    /// Send what whoever may type here types, the hands being held, and follow whether that leaves something on the
    /// line. Only Enter and Ctrl-C end a line for sure: what other keys clear depends on the shell and on where the
    /// cursor is. If it can't be sent now, the connection being full, or closed as when there is none, nothing changed.
    fn type_now(&self, bytes: Vec<u8>) -> Result<(), mpsc::error::TrySendError<()>> {
        let out = lock(&self.out);
        let room = out.as_ref().ok_or(mpsc::error::TrySendError::Closed(()))?.try_reserve()?;
        let ends_line = matches!(bytes.last(), Some(b'\r' | b'\n' | 0x03));
        self.unsent.store(!ends_line, Ordering::Relaxed);
        // For these most shells put nothing there. The screen shows the character that Ksh and mksh put there for
        // Ctrl-Z and dash for Ctrl-L, and what Fish brings back on Ctrl-Z.
        if !matches!(*bytes, [0x04 | 0x0c | 0x1a]) {
            self.on_line.store(!ends_line, Ordering::Relaxed);
        }
        // What Enter starts may take its time to show anything; other keys some shells don't answer at all. Before it
        // is sent, as the answer may come at once.
        if bytes.iter().any(|b| matches!(b, b'\r' | b'\n')) {
            self.answered.store(false, Ordering::Relaxed);
        }
        room.send(ToRemote::Data(bytes));
        Ok(())
    }

    /// Type for the person what takes the shell to a folder
    /// ([`Core::change_folder`](crate::engine::Core::change_folder)), if what the terminal shows at this moment allows
    /// it. `probe` is what the system said of the shell, asked at `asked`: it counts only while nothing was shown
    /// since, nor an Enter sent that is still to be answered. All of it is looked at, sent and recorded in one step, so
    /// nothing comes in between.
    pub(crate) fn change_folder(
        &self,
        to: &cd::Destination,
        how: cd::How,
        probe: cd::Probe,
        asked: Instant,
    ) -> cd::Outcome {
        let refused = |why| Err(cd::Outcome::Refused(why));
        // The recorder, the screen, the hands: in this order, as everything else that holds two of them.
        let mut recorder = lock(&self.macro_recorder);
        let kept = self.with(|t| {
            let hands = lock(&self.hands);
            if self.read_only.load(Ordering::Relaxed) {
                return refused(cd::Refused::ReadOnly);
            }
            if hands.held.is_some() {
                return refused(cd::Refused::Held);
            }
            // Output is timed in whole milliseconds: what came in the same one may have come after the question.
            let as_asked =
                u128::from(self.last_output.load(Ordering::Relaxed)) < (asked - self.started).as_millis();
            let counts = as_asked && self.answered.load(Ordering::Relaxed) && !t.holding();
            let area = t.input_area();
            let seen = cd::Seen {
                probe,
                area: area.as_ref(),
                mark: t.shell_mark(),
                in_command: t.in_command(),
                secret: secret_question(&t.question_text()),
                setting_up: self.setting_up(),
                typed: self.on_line.load(Ordering::Relaxed),
                quiet: counts.then(|| self.quiet_for()),
                marks_pastes: t.bracketed_paste(),
                recorded: recorder.is_some(),
            };
            let (typed, kept) = cd::to_type(to, how, &seen)?;
            self.type_now(typed).map_err(|e| match e {
                // It has yet to take what was sent before.
                mpsc::error::TrySendError::Full(()) => cd::waits(to, probe.shell, cd::Wait::Busy),
                mpsc::error::TrySendError::Closed(()) => cd::Outcome::Refused(cd::Refused::NotConnected),
            })?;
            // As with any key, the line it is typed on comes into view.
            t.scroll_to_bottom();
            Ok((kept, t.cursor_line()))
        });
        let (kept, line) = match kept {
            Ok(typed) => typed,
            Err(outcome) => return outcome,
        };
        if let Some(r) = recorder.as_mut() {
            r.type_on_empty(&kept, self.now_ms(), &line);
        }
        cd::Outcome::Done
    }

    /// Send typed bytes. False when nothing is connected, the session only shows, or an AI program holds it
    /// (ADR 0021 R15): then nothing is sent and nothing is kept for later.
    pub fn send(&self, bytes: Vec<u8>) -> bool {
        if self.read_only.load(Ordering::Relaxed) || bytes.is_empty() {
            return false;
        }
        if lock(&self.hands).held.is_some() {
            self.tell_kept();
            return false;
        }
        let mut recorder = lock(&self.macro_recorder);
        let recording = recorder.is_some();
        // Nothing typed into a hidden question is ever recorded.
        let hidden = recording && self.asks_secret();
        let line = if recording { self.with(|t| t.cursor_line()) } else { CursorLine::default() };
        // Looked at once more in the step that sends: the terminal may have been handed over meanwhile. What
        // was kept back is not recorded either.
        let typed = if recording { bytes.clone() } else { Vec::new() };
        let Some(sent) = self.send_person(bytes) else {
            drop(recorder);
            self.tell_kept();
            return false;
        };
        if sent {
            self.record(&mut recorder, &typed, &line, hidden);
        }
        sent
    }
    /// Send bytes the terminal itself answers with. Nothing is sent but here and in [`Self::type_now`], and only from
    /// this file: who may type is decided before it.
    fn reply(&self, bytes: Vec<u8>) {
        if let Some(tx) = lock(&self.out).as_ref() {
            let _ = tx.try_send(ToRemote::Data(bytes));
        }
    }
    /// Fit the screen to a new size at once. The server is told once the size stops changing
    /// ([`RESIZE_SETTLE`]), so dragging a panel open sends it one window change, not dozens.
    pub fn resize(&self, cols: usize, rows: usize) {
        self.refit(|t| t.resize(cols, rows));
    }
    /// Keep a row free under the screen, or give it back ([`Terminal::keep_row`]). `keep` is asked while the
    /// terminal is held, so that of two changes at once the last one counts.
    pub(crate) fn keep_row(&self, keep: impl FnOnce() -> bool) {
        self.refit(|t| t.keep_row(keep()));
    }
    fn refit(&self, f: impl FnOnce(&mut Terminal)) {
        let changed = self.with(|t| {
            let before = t.size();
            f(t);
            let now = t.size();
            // With the terminal held: `size_to_ask` finds the new size and what is to be told of it, or neither.
            if before != now {
                *lock(&self.unsent_size) = Some((clamp16(now.cols), clamp16(now.rows)));
            }
            before != now
        });
        if changed {
            self.resized.notify_one();
        }
    }
    /// The size to open the terminal at the far side with: the screen's as it is now, not as connecting began, since
    /// the window may have changed while the server was being signed in to. Only what changes after this is told.
    pub(crate) fn size_to_ask(&self) -> (u16, u16) {
        self.with(|t| {
            *lock(&self.unsent_size) = None;
            let size = t.size();
            (clamp16(size.cols), clamp16(size.rows))
        })
    }
    /// Tell the server the size the screen settled on, if it hasn't been told. False when the way to it is full:
    /// the size is kept, to be sent again shortly.
    fn send_size(&self) -> bool {
        let Some((cols, rows)) = lock(&self.unsent_size).take() else { return true };
        let full = lock(&self.out).as_ref().is_some_and(|tx| {
            matches!(tx.try_send(ToRemote::Resize { cols, rows }), Err(mpsc::error::TrySendError::Full(_)))
        });
        if full {
            // A newer size, if one came meanwhile, is the one to send.
            lock(&self.unsent_size).get_or_insert((cols, rows));
        }
        !full
    }
    pub fn close(&self) {
        self.closed.send_replace(true);
        if let Some(tx) = lock(&self.out).take() {
            let _ = tx.try_send(ToRemote::Close);
        }
        *lock(&self.ssh) = None;
        self.flush_recording();
    }
    /// Notify once, outside the recorder lock. Keep the error for an explicit stop.
    pub(crate) fn update_recording(&self, update: impl FnOnce(&mut Recorder)) {
        let failed = {
            let mut slot = lock(&self.recorder);
            let Some(r) = slot.as_mut() else { return };
            if r.failure.is_some() {
                return;
            }
            update(r);
            r.failure.is_some()
        };
        if failed {
            (self.tell)(&self.id, Notice::RecordingFailed);
        }
    }
    pub fn flush_recording(&self) {
        self.update_recording(Recorder::flush);
    }
    pub fn recording(&self) -> bool {
        lock(&self.recorder).as_ref().is_some_and(|r| r.failure.is_none())
    }
    /// A copy of the output as text, for macros that wait for something.
    pub fn watch_output(&self) -> mpsc::Receiver<String> {
        let (tx, rx) = mpsc::channel(256);
        lock(&self.watchers).push(tx);
        rx
    }

    /// Show bytes, as if they had arrived.
    pub fn feed(&self, bytes: &[u8]) {
        let events = {
            // Held for all of this, so whoever looks at it knows when it last changed.
            let mut t = lock(&self.term);
            if !self.answered.swap(true, Ordering::Relaxed) {
                t.after_enter();
            }
            t.feed(bytes);
            self.weigh(&t);
            self.last_output.store(self.now_ms(), Ordering::Relaxed);
            crate::terminal::collapse(t.take_events())
        };
        for e in events {
            match e {
                TermEvent::Reply(b) => self.reply(b),
                TermEvent::Title(t) => {
                    self.set_title(&t);
                    (self.tell)(&self.id, Notice::Term(TermEvent::Title(t)));
                }
                TermEvent::Folder(f) => self.told_folder(None, f),
                TermEvent::FolderWithCode { code, folder } => self.told_folder(Some(&code), folder),
                e => (self.tell)(&self.id, Notice::Term(e)),
            }
        }
        self.to_paint();
    }

    /// Which connection it has, or had last, counted from 1: another number for each link it serves, however that
    /// came about and whatever became of its host. 0 before the first.
    pub fn connection_number(&self) -> u64 {
        self.connection.load(Ordering::Acquire)
    }

    /// Serve a link until it ends. Returns the exit code and the reason.
    pub async fn serve(
        &self,
        link: Link,
        clock: &(dyn Fn() -> String + Send + Sync),
    ) -> (Option<i32>, String) {
        let Link { tx, mut rx } = link;
        let shown = self.with(|t| {
            // With the hands held, so nothing is sent in between.
            let _hands = lock(&self.hands);
            // What is at the other end of a serial line was there all the time: it goes on where it was.
            let shown = self.protocol != Protocol::Serial && t.begin_again();
            // What was typed belongs to the connection that ended. No shell behind a serial line is taken anywhere.
            self.on_line.store(false, Ordering::Relaxed);
            self.answered.store(false, Ordering::Relaxed);
            *lock(&self.out) = Some(tx);
            shown
        });
        if shown {
            self.to_paint();
        }
        // Before it is ready: whoever sees that it is connected sees which connection it is.
        self.connection.fetch_add(1, Ordering::AcqRel);
        self.set_state(State::Ready);
        let mut closed = self.closed.subscribe();
        // When to tell the server the new size: the last change, plus a short settle.
        let mut due: Option<tokio::time::Instant> = None;
        loop {
            let m = tokio::select! {
                m = rx.recv() => m,
                () = self.resized.notified() => {
                    due = Some(tokio::time::Instant::now() + RESIZE_SETTLE);
                    continue;
                }
                () = tokio::time::sleep_until(due.unwrap_or_else(tokio::time::Instant::now)), if due.is_some() => {
                    due = (!self.send_size()).then(|| tokio::time::Instant::now() + RESIZE_SETTLE);
                    continue;
                }
                _ = closed.wait_for(|c| *c) => {
                    *lock(&self.out) = None;
                    return (None, "closed".into());
                }
            };
            match m {
                Some(FromRemote::Data(mut b)) => {
                    // Take what else is ready, so a flood is drawn in big steps.
                    while b.len() < 65_536 {
                        match rx.try_recv() {
                            Ok(FromRemote::Data(more)) => b.extend(more),
                            Ok(FromRemote::Closed { code, reason }) => {
                                self.show(&b, clock);
                                *lock(&self.out) = None;
                                return (code, reason);
                            }
                            Err(_) => break,
                        }
                    }
                    self.show(&b, clock);
                    // Fairness: painting and typing go first.
                    let mut spins = 0;
                    while self.waiting.load(Ordering::Acquire) > 0 && spins < 20 {
                        tokio::time::sleep(Duration::from_micros(200)).await;
                        spins += 1;
                    }
                    // So does making room, when the scrollback of all terminals is over its limit.
                    spins = 0;
                    while self.memory.get().is_some_and(|m| m.full()) && spins < 25 {
                        tokio::time::sleep(Duration::from_millis(1)).await;
                        spins += 1;
                    }
                    tokio::task::yield_now().await;
                }
                Some(FromRemote::Closed { code, reason }) => {
                    *lock(&self.out) = None;
                    return (code, reason);
                }
                None => {
                    *lock(&self.out) = None;
                    return (None, crate::session::ended::LOST.into());
                }
            }
        }
    }

    fn show(&self, b: &[u8], clock: &(dyn Fn() -> String + Send + Sync)) {
        self.update_recording(|r| r.write(b, &clock()));
        {
            let mut w = lock(&self.watchers);
            let mut tail = lock(&self.watched_tail);
            if w.is_empty() {
                tail.clear();
            } else {
                let text = whole_text(&mut tail, b);
                // What isn't read in time is skipped, so a flood doesn't pile up.
                w.retain(|tx| {
                    !matches!(tx.try_send(text.clone()), Err(mpsc::error::TrySendError::Closed(_)))
                });
            }
        }
        for chunk in b.chunks(16_384) {
            self.feed(chunk);
        }
    }
}

/// `b` after what was kept in `tail` last time, as text. A character cut off at the end is kept in `tail` for the
/// next piece instead of turning into a replacement mark in both.
fn whole_text(tail: &mut Vec<u8>, b: &[u8]) -> String {
    tail.extend_from_slice(b);
    let len = tail.len();
    // A UTF-8 character is at most 4 bytes, so an unfinished one is at most 3.
    let unfinished = (1..=len.min(3)).find(|n| {
        let end = tail.get(len - n..).unwrap_or_default();
        matches!(std::str::from_utf8(end), Err(e) if e.valid_up_to() == 0 && e.error_len().is_none())
    });
    let rest = tail.split_off(len - unfinished.unwrap_or(0));
    let text = String::from_utf8_lossy(tail).into_owned();
    *tail = rest;
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assist::screen::QUIET;
    use crate::session::replay;
    #[test]
    fn a_character_split_between_pieces_stays_whole() {
        let mut tail = Vec::new();
        let all = "é→😀".as_bytes();
        let pieces: Vec<String> = all.chunks(1).map(|b| whole_text(&mut tail, b)).collect();
        assert_eq!(pieces.concat(), "é→😀");
        assert!(tail.is_empty());
        // Broken bytes in the middle still become one mark each, and an unfinished end waits.
        assert_eq!(whole_text(&mut tail, b"a\xffb\xe2\x86"), "a\u{fffd}b");
        assert_eq!(tail, b"\xe2\x86");
        assert_eq!(whole_text(&mut tail, b"\x92!"), "\u{2192}!");
    }
    fn live() -> (Arc<Live>, Arc<Mutex<Vec<Notice>>>) {
        let seen: Arc<Mutex<Vec<Notice>>> = Arc::default();
        let s2 = seen.clone();
        let tell: Tell = Arc::new(move |_, n| lock(&s2).push(n));
        (Live::new("1", "t", None, Protocol::Shell, (40, 5), TermOptions::default(), tell), seen)
    }
    #[test]
    fn a_flood_of_titles_and_bells_reaches_the_window_once_each() {
        let (l, seen) = live();
        let mut flood = Vec::new();
        for i in 0..2000 {
            flood.extend(
                format!("\x1b]2;t{i}\x07\x07\x1b]9;4;1;{}\x07\x1b]7;file://h/tmp/{i}\x07", i % 100).bytes(),
            );
        }
        l.feed(&flood);
        let seen = lock(&seen);
        let count = |f: fn(&Notice) -> bool| seen.iter().filter(|n| f(n)).count();
        assert_eq!(count(|n| matches!(n, Notice::Term(TermEvent::Title(_)))), 1);
        assert_eq!(count(|n| matches!(n, Notice::Term(TermEvent::Bell))), 1);
        assert_eq!(count(|n| matches!(n, Notice::Term(TermEvent::Progress(..)))), 1);
        assert_eq!(count(|n| matches!(n, Notice::Term(TermEvent::Folder(_)))), 1);
        assert_eq!(l.title(), "t1999");
        assert!(seen.contains(&Notice::Term(TermEvent::Folder("/tmp/1999".into()))));
        assert!(seen.contains(&Notice::Term(TermEvent::Progress(1, 99))));
    }
    #[test]
    fn a_title_restored_to_none_keeps_what_was_set_however_the_bytes_arrive() {
        let (whole, _) = live();
        whole.feed(b"\x1b[22t\x1b]2;new\x07\x1b[23t");
        let (split, _) = live();
        split.feed(b"\x1b[22t\x1b]2;new\x07");
        split.feed(b"\x1b[23t");
        assert_eq!(split.title(), "new");
        assert_eq!(whole.title(), split.title());
    }
    #[test]
    fn recording_failure_notifies_once_and_keeps_the_terminal_running() {
        let (session, events) = live();
        let path = std::env::temp_dir().join(crate::model::new_id());
        *lock(&session.recorder) = Some(Recorder::create(&path, false, None).unwrap());
        for _ in 0..3 {
            session.update_recording(|r| r.failure = Some(std::io::ErrorKind::WriteZero));
        }
        session.flush_recording();
        assert!(!session.recording());
        assert_eq!(lock(&events).iter().filter(|n| matches!(n, Notice::RecordingFailed)).count(), 1);
        assert!(!session.is_closed());
        drop(session);
        std::fs::remove_file(path).unwrap();
    }
    /// Whether a secret is being asked for, on a terminal this wide that shows this.
    fn asking(shown: &str, cols: usize) -> bool {
        let (l, _) = live();
        l.resize(cols, 5);
        l.with(|t| t.feed(shown.as_bytes()));
        let asked = l.asks_secret();
        // Reading and typing follow the same answer.
        assert_eq!(l.tail_unless_secret(5).is_none(), asked, "{shown:?}");
        assert_eq!(l.send_unless_secret(b"x").is_none(), asked, "{shown:?}");
        asked
    }
    #[test]
    fn questions_for_a_secret_are_recognised_as_the_terminal_shows_them() {
        for shown in [
            "[sudo] password for ana: ",
            "[sudo: authenticate] Password: ",
            "ana@web01's password: ",
            "(ana@web01) Password: ",
            "Password for ana@EXAMPLE.ORG: ",
            "Password for CORP\\ana: ",
            "Password for 'https://ana@git.example.org': ",
            "Enter passphrase for key '/home/ana/.ssh/id_ed25519': ",
            "Enter passphrase for key 'C:\\Users\\ana\\.ssh\\id_ed25519': ",
            "Enter passphrase for key '~/.ssh/id_ed25519': ",
            "Enter PIN for authenticator: ",
            "Verification code: ",
            "Passcode or option (1-3): ",
            "One-time password (OATH) for ana: ",
            "Retype new password: ",
            "AWS Secret Access Key [None]: ",
            // Colours, a title, and a line drawn again.
            "\x1b]0;web01\x07\x1b[1;31mPassword:\x1b[0m ",
            "loading...\r\x1b[KPassword: ",
            "Last login: Monday\r\nPassword: ",
            // Some programs show a mark for each letter.
            "[sudo] password for ana: *****",
            "Passphrase: ●●●",
            // Other languages, with their accents as one character or as two.
            "[sudo] Passwort für ana: ",
            "Mot de passe : ",
            "[sudo] contraseña para ana: ",
            "Contrasen\u{303}a: ",
            "Contrasenya: ",
            "Palavra-passe: ",
            "[sudo] senha para ana: ",
            "Wachtwoord: ",
            "Hasło: ",
            "Heslo: ",
            "Lösenord: ",
            "Adgangskode: ",
            "Passord: ",
            "Salasana: ",
            "Parola: ",
            "Jelszó: ",
            "Пароль: ",
            "パスワード: ",
            "密码：",
            "[sudo] ana 的密碼：",
            "암호: ",
        ] {
            assert!(asking(shown, 120), "{shown:?}");
            // So narrow that the question takes several rows.
            assert!(asking(shown, 12), "{shown:?} in a narrow window");
        }
    }
    #[test]
    fn what_only_mentions_a_secret_is_no_question() {
        for shown in [
            "",
            "ana@web01:~$ ",
            "ana@web01:~/password$ ",
            "ana@web01 ~/secret> ",
            "C:\\password> ",
            "PS C:\\Users\\ana\\token> ",
            "router-pin# ",
            "ana@web01:~$ passwd",
            "Spinning up: ",
            "Host key: ",
            "Password changed.\r\nana@web01:~$ ",
            // It was answered, and the program goes on.
            "Password: \r\n",
            "Password: \r\nWelcome\r\nana@web01:~$ ",
        ] {
            assert!(!asking(shown, 120), "{shown:?}");
        }
    }
    #[tokio::test]
    async fn a_recorded_session_shows_and_ends() {
        let (l, seen) = live();
        let end =
            l.serve(replay(vec![(0, b"hi\x1b]2;T\x07".to_vec()), (1, b" you".to_vec())]), &String::new).await;
        assert_eq!(end.0, Some(0));
        assert_eq!(l.with(|t| t.row_text(0)), "hi you");
        assert_eq!(l.title(), "T");
        let s = lock(&seen);
        // One notice until it is painted, however much arrives.
        assert_eq!(s.iter().filter(|n| **n == Notice::Output).count(), 1);
    }
    /// A shell takes it that its prompt starts in the first column: after a line half typed when the connection was
    /// lost, it wouldn't.
    #[tokio::test]
    async fn another_session_in_a_terminal_starts_on_a_line_of_its_own() {
        for (protocol, second, shown) in [
            (Protocol::Ssh, "$ ls", ["$ half a line", "$ ls"]),
            // What is at the other end of a serial line was there all the time.
            (Protocol::Serial, " and more", ["$ half a line and more", ""]),
        ] {
            let l = Live::new("1", "t", None, protocol, (40, 5), TermOptions::default(), Arc::new(|_, _| {}));
            for said in ["$ half a line", second] {
                l.serve(replay(vec![(0, said.into())]), &String::new).await;
            }
            assert_eq!(l.with(|t| [t.row_text(0), t.row_text(1)]), shown);
        }
    }
    /// The clock is paused: it goes on only once nobody has anything left to do, to what is due next. So the size is
    /// told before the test looks, however long the computer stood still.
    #[tokio::test(start_paused = true)]
    async fn many_resizes_tell_the_server_once_with_the_last_size() {
        let (l, _) = live();
        let (link, mut end) = crate::session::link();
        let l2 = l.clone();
        let job = tokio::spawn(async move { l2.serve(link, &String::new).await });
        while l.state() != State::Ready {
            tokio::task::yield_now().await;
        }
        // A side panel dragged open: a new size at every step, before the last one has settled, with the session's loop
        // running in between.
        for (i, cols) in (41..=60).enumerate() {
            l.resize(cols, 5 + i % 3);
            tokio::time::sleep(RESIZE_SETTLE / 2).await;
        }
        // The screen follows at once; the server only when the size stops changing.
        assert_eq!(l.with(|t| t.size().cols), 60);
        assert!(end.rx.try_recv().is_err(), "told while still resizing");
        tokio::time::sleep(RESIZE_SETTLE * 3).await;
        assert_eq!(end.rx.try_recv(), Ok(ToRemote::Resize { cols: 60, rows: 6 }));
        assert!(end.rx.try_recv().is_err(), "told more than once");
        // Back to a size it already has: nothing more to say.
        l.resize(60, 6);
        tokio::time::sleep(RESIZE_SETTLE * 3).await;
        assert!(end.rx.try_recv().is_err());
        l.close();
        let _ = job.await;
    }
    /// The window lays a terminal out while its server is still being signed in to. The clock is paused here too.
    #[tokio::test(start_paused = true)]
    async fn only_what_changed_since_the_size_was_asked_for_is_told() {
        for changed in [false, true] {
            let (l, _) = live();
            l.resize(60, 9);
            assert_eq!(l.size_to_ask(), (60, 9));
            if changed {
                l.resize(61, 9);
            }
            let (link, mut end) = crate::session::link();
            let l2 = l.clone();
            let job = tokio::spawn(async move { l2.serve(link, &String::new).await });
            tokio::time::sleep(RESIZE_SETTLE * 3).await;
            assert_eq!(end.rx.try_recv().ok(), changed.then_some(ToRemote::Resize { cols: 61, rows: 9 }));
            assert!(end.rx.try_recv().is_err(), "told more than once");
            l.close();
            let _ = job.await;
        }
    }
    /// The clock is paused here too, so the size finds the way full before there is room again.
    #[tokio::test(start_paused = true)]
    async fn a_size_that_finds_the_way_full_is_sent_once_there_is_room() {
        let (l, _) = live();
        let (link, mut end) = crate::session::link();
        let l2 = l.clone();
        let job = tokio::spawn(async move { l2.serve(link, &String::new).await });
        while l.state() != State::Ready {
            tokio::task::yield_now().await;
        }
        // Typing filled the way to the server.
        let mut sent = 0;
        while l.send(b"x".to_vec()) {
            sent += 1;
        }
        assert!(sent > 0);
        l.resize(70, 9);
        tokio::time::sleep(RESIZE_SETTLE * 3).await;
        // Room again: the size still goes.
        let mut got = Vec::new();
        let began = tokio::time::Instant::now();
        while began.elapsed() < Duration::from_secs(3)
            && !got.contains(&ToRemote::Resize { cols: 70, rows: 9 })
        {
            while let Ok(m) = end.rx.try_recv() {
                got.push(m);
            }
            tokio::time::sleep(RESIZE_SETTLE).await;
        }
        assert!(got.contains(&ToRemote::Resize { cols: 70, rows: 9 }), "the size was lost");
        l.close();
        let _ = job.await;
    }
    #[tokio::test]
    async fn closing_stops_at_once_and_read_only_sends_nothing() {
        let (l, _) = live();
        let l2 = l.clone();
        let job = tokio::spawn(async move { l2.serve(replay(vec![(60_000, vec![])]), &String::new).await });
        while l.state() != State::Ready {
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        assert!(l.send(b"x".to_vec()));
        l.read_only.store(true, Ordering::Relaxed);
        assert!(!l.send(b"x".to_vec()));
        l.close();
        let (_, why) = tokio::time::timeout(Duration::from_secs(2), job).await.unwrap().unwrap();
        assert_eq!(why, "closed");
    }

    // Who a terminal listens to (ADR 0021 R15).

    type Served = tokio::task::JoinHandle<(Option<i32>, String)>;
    /// Connect a terminal to a server, whose end this is.
    async fn connect(l: &Arc<Live>) -> (crate::session::LinkEnd, Served) {
        let (link, end) = crate::session::link();
        let l2 = l.clone();
        let job = tokio::spawn(async move { l2.serve(link, &String::new).await });
        while l.state() != State::Ready || lock(&l.out).is_none() {
            tokio::task::yield_now().await;
        }
        (end, job)
    }
    /// A terminal with a server at the other end.
    async fn connected() -> (Arc<Live>, Arc<Mutex<Vec<Notice>>>, crate::session::LinkEnd, Served) {
        let (l, seen) = live();
        let (end, job) = connect(&l).await;
        (l, seen, end, job)
    }
    /// Everything the server was sent since the last look, as text.
    fn arrived(end: &mut crate::session::LinkEnd) -> String {
        let mut all = Vec::new();
        while let Ok(m) = end.rx.try_recv() {
            if let ToRemote::Data(d) = m {
                all.extend(d);
            }
        }
        String::from_utf8_lossy(&all).into_owned()
    }
    fn program(id: &str, kind: HeldAs) -> Held {
        Held { program: Some(id.into()), name: format!("{id} program"), kind }
    }
    fn count(seen: &Arc<Mutex<Vec<Notice>>>, what: &Notice) -> usize {
        lock(seen).iter().filter(|n| *n == what).count()
    }

    #[tokio::test]
    async fn only_the_one_a_terminal_listens_to_types_into_it() {
        let (l, seen, mut end, job) = connected().await;
        assert_eq!(l.hands(), Hands::default());
        assert!(l.send(b"ls\r".to_vec()));
        assert_eq!(arrived(&mut end), "ls\r");
        // Handed to a program: the person's keys, pastes, snippets and scripts all end here, and go nowhere.
        assert_eq!(l.hand_to(program("claude", HeldAs::Shared), false), Ok(1));
        assert_eq!(count(&seen, &Notice::Hands), 1);
        for _ in 0..50 {
            assert!(!l.send(b"rm -rf /\r".to_vec()));
            assert_eq!(l.send_unless_secret(b"rm -rf /\r"), Some(false));
        }
        assert_eq!(arrived(&mut end), "");
        assert_eq!(count(&seen, &Notice::Kept), 1, "said once, not for every key");
        // The program it listens to types; no other does, and none without a key passes for it.
        assert_eq!(l.send_as(Some("claude"), b"uptime\r".to_vec()), Some(true));
        assert_eq!(l.send_as(Some("codex"), b"id\r".to_vec()), None);
        assert_eq!(l.send_as(None, b"id\r".to_vec()), None);
        assert_eq!(arrived(&mut end), "uptime\r");
        // What was judged for this turn is typed in it, and in no other: not one before, not one to come.
        assert_eq!(l.type_as(Some("claude"), Some(1), b"w\r".to_vec()), Sent::Yes);
        assert_eq!(l.type_as(Some("claude"), Some(0), b"id\r".to_vec()), Sent::Late);
        assert_eq!(l.type_as(Some("claude"), Some(2), b"id\r".to_vec()), Sent::Late);
        assert_eq!(arrived(&mut end), "w\r");
        // What the terminal itself answers the server still goes: that is nobody's typing.
        l.feed(b"\x1b[6n");
        assert_eq!(arrived(&mut end), "\x1b[1;1R");
        // Taken back: the person types at once, the program not at all, and nothing typed meanwhile turns up.
        assert_eq!(l.take_back().map(|h| h.program), Some(Some("claude".into())));
        assert_eq!(l.send_as(Some("claude"), b"uptime\r".to_vec()), None);
        assert!(l.send(b"x".to_vec()));
        assert_eq!(arrived(&mut end), "x");
        assert_eq!(count(&seen, &Notice::Hands), 2);
        // A terminal that only shows sends for nobody.
        assert_eq!(l.hand_to(program("claude", HeldAs::Own), true), Ok(3));
        // It has the terminal again, in a new turn: what was judged for the one before is typed in neither.
        assert_eq!(l.type_as(Some("claude"), Some(1), b"boot\r".to_vec()), Sent::Late);
        assert_eq!(arrived(&mut end), "");
        l.read_only.store(true, Ordering::Relaxed);
        assert_eq!(l.send_as(Some("claude"), b"uptime\r".to_vec()), Some(false));
        assert_eq!(arrived(&mut end), "");
        l.close();
        let _ = job.await;
    }

    #[test]
    fn a_terminal_goes_to_one_program_at_a_time_and_back_only_by_the_person() {
        let (l, seen) = live();
        let own = |id: &str| program(id, HeldAs::Own);
        assert_eq!(l.take_back(), None, "there is nothing to take from oneself");
        assert_eq!(l.hand_to(own("claude"), false), Ok(1));
        // The same program again has it already; another is told who has it.
        assert_eq!(l.hand_to(own("claude"), false), Ok(1));
        assert_eq!(l.hand_to(program("claude", HeldAs::Shared), false), Ok(1));
        assert_eq!(l.held().map(|h| h.kind), Some(HeldAs::Own), "held as what it was given as");
        assert_eq!(l.hand_to(own("codex"), false), Err(NotHanded::Busy("claude program".into())));
        assert_eq!(l.hand_to(own("codex"), true), Err(NotHanded::Busy("claude program".into())));
        assert_eq!(count(&seen, &Notice::Hands), 1);
        // Taken back: no program gets it by asking, not the one that had it and not another.
        assert!(l.take_back().is_some());
        let h = l.hands();
        assert_eq!((h.held, h.taken, h.turn), (None, true, 2));
        assert_eq!(l.hand_to(own("claude"), false), Err(NotHanded::Taken));
        assert_eq!(l.hand_to(own("codex"), false), Err(NotHanded::Taken));
        assert_eq!(l.hands().turn, 2);
        // Only the person shares it anew, and then it is that program's.
        assert_eq!(l.hand_to(own("codex"), true), Ok(3));
        let h = l.hands();
        assert_eq!((h.held.map(|x| x.program), h.taken), (Some(Some("codex".into())), false));
        // Every change of hands moves the turn, so an answer that comes late can tell it is late.
        assert!(l.take_back().is_some());
        assert_eq!(l.hands().turn, 4);
        assert_eq!(count(&seen, &Notice::Hands), 4);
    }

    #[test]
    fn two_programs_asking_at_the_same_moment_cannot_both_get_a_terminal() {
        for round in 0..200 {
            let (l, _) = live();
            let start = Arc::new(std::sync::Barrier::new(2));
            let ask = |id: &'static str| {
                let (l, start) = (l.clone(), start.clone());
                std::thread::spawn(move || {
                    start.wait();
                    l.hand_to(program(id, HeldAs::Own), false).is_ok()
                })
            };
            let (a, b) = (ask("claude"), ask("codex"));
            let got = [a.join().unwrap(), b.join().unwrap()];
            assert_eq!(got.iter().filter(|g| **g).count(), 1, "round {round}: {got:?}");
            let winner = if got[0] { "claude" } else { "codex" };
            assert_eq!(l.held().and_then(|h| h.program).as_deref(), Some(winner));
            assert_eq!(l.hands().turn, 1);
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn what_a_person_types_while_a_terminal_is_handed_over_is_never_joined_with_the_programs() {
        let (l, _, mut end, job) = connected().await;
        for round in 0..300 {
            let start = Arc::new(std::sync::Barrier::new(2));
            let (typing, starting) = (l.clone(), start.clone());
            let person = std::thread::spawn(move || {
                starting.wait();
                typing.send(b"sudo rm -rf ./build".to_vec())
            });
            let (sharing, starting) = (l.clone(), start.clone());
            let share = std::thread::spawn(move || {
                starting.wait();
                sharing.hand_to(program("claude", HeldAs::Shared), true)
            });
            let (typed, handed) = (person.join().unwrap(), share.join().unwrap());
            let there = arrived(&mut end);
            match handed {
                // Handed over: nothing of the person's is on the line the program types on.
                Ok(_) => {
                    assert!(!typed && there.is_empty(), "round {round}: {typed} {there:?}");
                    assert_eq!(l.send_as(Some("claude"), b"uptime\r".to_vec()), Some(true));
                    assert_eq!(arrived(&mut end), "uptime\r");
                    assert!(l.take_back().is_some());
                }
                // The person was first: their line is theirs alone, and the terminal stays theirs.
                Err(why) => {
                    assert!(matches!(why, NotHanded::Unfit(_)), "round {round}: {why:?}");
                    assert!(typed && there == "sudo rm -rf ./build", "round {round}: {typed} {there:?}");
                    assert!(l.held().is_none());
                    assert!(l.send(vec![0x03]));
                    assert_eq!(arrived(&mut end), "\x03");
                }
            }
        }
        l.close();
        let _ = job.await;
    }

    #[tokio::test]
    async fn a_terminal_that_is_not_fit_to_be_typed_into_is_not_shared() {
        let shared = || program("claude", HeldAs::Shared);
        // Not connected.
        let (l, _) = live();
        assert_eq!(l.unfit_for_ai(), Some("it isn't connected"));
        assert_eq!(l.hand_to(shared(), true), Err(NotHanded::Unfit("it isn't connected")));
        assert_eq!(l.hands(), Hands::default());

        let (l, _, mut end, job) = connected().await;
        assert_eq!(l.unfit_for_ai(), None);
        // Something the person typed and didn't send: a program's text would be added to it.
        assert!(l.send(b"sudo rm".to_vec()));
        assert!(l.unfit_for_ai().is_some_and(|why| why.starts_with("something typed")));
        assert!(matches!(l.hand_to(shared(), true), Err(NotHanded::Unfit(_))));
        // Enter or Ctrl-C end it, by the person's own hand: nothing is cleared for them.
        for end_of_line in [b"\r".to_vec(), vec![0x03]] {
            assert!(l.send(b"x".to_vec()));
            assert!(l.unfit_for_ai().is_some());
            assert!(l.send(end_of_line));
            assert_eq!(l.unfit_for_ai(), None);
        }
        // Ctrl-U doesn't: what it clears depends on the shell and on where the cursor is.
        assert!(l.send(b"x".to_vec()));
        assert!(l.send(vec![0x15]));
        assert!(l.unfit_for_ai().is_some());
        assert!(l.send(vec![0x03]));
        assert_eq!(l.unfit_for_ai(), None);
        // A question for a password on the screen.
        l.feed(b"\r\n[sudo] password for admin: ");
        assert_eq!(l.unfit_for_ai(), Some("it is asking for a password"));
        assert!(matches!(l.hand_to(shared(), true), Err(NotHanded::Unfit(_))));
        l.feed(b"\r\n$ ");
        assert_eq!(l.unfit_for_ai(), None);
        // A full-screen program (an editor, a pager).
        l.feed(b"\x1b[?1049h");
        assert_eq!(l.unfit_for_ai(), Some("a full-screen program is open in it"));
        l.feed(b"\x1b[?1049l");
        assert_eq!(l.unfit_for_ai(), None);
        // Finding out typed nothing: the server got only what the person sent.
        assert_eq!(arrived(&mut end), "sudo rmx\rx\x03x\x15\x03");
        // One that only shows.
        l.read_only.store(true, Ordering::Relaxed);
        assert!(l.unfit_for_ai().is_some());
        l.read_only.store(false, Ordering::Relaxed);
        // Fit: shared. A terminal a program opens for itself is not looked at, nobody typed there yet.
        assert_eq!(l.hand_to(shared(), true), Ok(1));
        // A line the program left unfinished is still there once the person has the terminal back: another
        // program's text would be added to it, so it isn't shared anew until the person ends or clears it.
        assert_eq!(l.send_as(Some("claude"), b"half".to_vec()), Some(true));
        assert!(l.take_back().is_some());
        assert!(l.unfit_for_ai().is_some_and(|why| why.starts_with("something typed")));
        assert!(matches!(l.hand_to(program("codex", HeldAs::Shared), true), Err(NotHanded::Unfit(_))));
        assert!(l.send(vec![0x03]));
        assert_eq!(l.hand_to(program("codex", HeldAs::Shared), true), Ok(3));
        // A line the program ended leaves nothing behind.
        assert_eq!(l.send_as(Some("codex"), b"uptime\r".to_vec()), Some(true));
        assert!(l.take_back().is_some());
        assert_eq!(l.unfit_for_ai(), None);
        l.close();
        let _ = job.await;
        // Closed: not connected any more.
        assert_eq!(l.unfit_for_ai(), Some("it isn't connected"));
    }

    #[tokio::test]
    async fn what_a_host_types_when_it_connects_is_typed_whoever_holds_the_terminal_and_first() {
        let (l, _, mut end, job) = connected().await;
        assert_eq!(l.hand_to(program("claude", HeldAs::Own), false), Ok(1));
        let setting_up = l.set_up();
        assert!(l.setting_up());
        // The program waits its turn, the host's own start is typed, and a person's typing is kept back as ever.
        assert_eq!(l.send_as(Some("claude"), b"early\r".to_vec()), Some(false));
        // Why nothing was sent is said in the same step, so it is never mistaken for a lost connection.
        assert_eq!(l.type_as(Some("claude"), None, b"early\r".to_vec()), Sent::SettingUp);
        assert_eq!(l.type_as(Some("codex"), None, b"early\r".to_vec()), Sent::NotTheirs);
        assert_eq!(l.type_as(Some("claude"), None, Vec::new()), Sent::Nothing);
        assert!(l.send_setup(b"export A=1\r".to_vec()));
        assert!(!l.send(b"x".to_vec()));
        assert_eq!(arrived(&mut end), "export A=1\r");
        // Two connections one after the other: done when both are.
        let again = l.set_up();
        drop(setting_up);
        assert!(l.setting_up());
        drop(again);
        assert!(!l.setting_up());
        assert_eq!(l.send_as(Some("claude"), b"uptime\r".to_vec()), Some(true));
        assert_eq!(arrived(&mut end), "uptime\r");
        // A line it leaves unfinished is known, like anyone's; and nothing is typed into one that only shows.
        assert!(l.take_back().is_some());
        assert!(l.send_setup(b"half".to_vec()));
        assert!(l.unfit_for_ai().is_some_and(|why| why.starts_with("something typed")));
        l.read_only.store(true, Ordering::Relaxed);
        assert!(!l.send_setup(b"x\r".to_vec()));
        assert_eq!(arrived(&mut end), "half");
        l.close();
        let _ = job.await;
    }

    #[tokio::test]
    async fn a_program_closes_a_terminal_only_while_it_is_its_own() {
        let (l, _, _end, job) = connected().await;
        // The person's, another program's, and one the person took back: none of them is closed for it.
        assert!(!l.close_as(Some("claude")));
        assert_eq!(l.hand_to(program("codex", HeldAs::Own), false), Ok(1));
        assert!(!l.close_as(Some("claude")) && !l.close_as(None));
        assert!(l.take_back().is_some());
        assert!(!l.close_as(Some("codex")));
        assert!(!l.is_closed());
        // Its own: closed.
        assert_eq!(l.hand_to(program("claude", HeldAs::Shared), true), Ok(3));
        assert!(l.close_as(Some("claude")));
        assert!(l.is_closed());
        let _ = job.await;
        // A view is nobody's to close this way.
        let (v, _) = live();
        v.show_for(program("claude", HeldAs::Own));
        assert!(!v.close_as(Some("claude")) && !v.is_closed());
    }

    // Change Directory Here.

    /// Change to `/x y` in a shell, the system having said at `asked` whether it is alone in its terminal.
    fn change_in(
        shell: cd::Kind,
        l: &Live,
        how: cd::How,
        alone: Option<bool>,
        asked: Instant,
    ) -> cd::Outcome {
        let probe = cd::Probe { shell, alone, edits: Some(true) };
        l.change_folder(&cd::Destination::new("/x y", false).unwrap(), how, probe, asked)
    }
    /// The same in Bash.
    fn change_since(l: &Live, how: cd::How, alone: Option<bool>, asked: Instant) -> cd::Outcome {
        change_in(cd::Kind::Bash, l, how, alone, asked)
    }
    /// The same, the system asked only now, with nothing shown for long enough.
    async fn change(l: &Live, how: cd::How, alone: Option<bool>) -> cd::Outcome {
        rests(l).await;
        change_since(l, how, alone, Instant::now())
    }
    /// Until nothing was shown for long enough.
    async fn rests(l: &Live) {
        while l.quiet_for() <= QUIET {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }
    /// Nothing typed, for this reason, and the line for the person to type.
    fn waits(why: cd::Wait) -> cd::Outcome {
        cd::Outcome::Waits { why, line: Some("cd '/x y'".into()) }
    }

    #[tokio::test]
    async fn a_folder_change_runs_only_at_an_empty_prompt_of_a_shell_alone_in_its_terminal() {
        use cd::{How, Outcome, Wait};
        let (l, _, mut end, job) = connected().await;
        assert_eq!(change(&l, How::Run, Some(true)).await, waits(Wait::Busy), "nothing was shown yet");
        l.feed(&b"Welcome\r\n".repeat(50));
        assert_eq!(change(&l, How::Run, Some(true)).await, waits(Wait::Unsure { looks: false }));
        l.feed(b"ana@web:~$ ");
        // The person looks at what came before.
        l.with(|t| t.scroll(3));
        assert_eq!(change(&l, How::Run, Some(false)).await, waits(Wait::Busy));
        assert_eq!(change(&l, How::Type, Some(false)).await, waits(Wait::Busy));
        assert_eq!(change(&l, How::Run, None).await, waits(Wait::Unsure { looks: true }));
        assert_eq!((arrived(&mut end).as_str(), l.with(|t| t.offset())), ("", 3));
        assert_eq!(change(&l, How::Run, Some(true)).await, Outcome::Done);
        assert_eq!((arrived(&mut end).as_str(), l.with(|t| t.offset())), ("cd /'x'\\ 'y/'\r", 0));
        // Nothing more until the shell has answered.
        assert_eq!(change(&l, How::Run, Some(true)).await, waits(Wait::Busy));
        l.feed(b"cd /'x'\\ 'y/'\r\nana@web:/x y$ ");
        // Typed for the person to look at, it is on their line, and stays there.
        assert_eq!(change(&l, How::Type, None).await, Outcome::Done);
        l.feed(b"cd '/x y'");
        assert_eq!(arrived(&mut end), "cd '/x y'");
        for how in [How::Run, How::Type] {
            assert_eq!(change(&l, how, Some(true)).await, waits(Wait::Typed));
        }
        // As what they type themselves is, until they send it or clear it.
        assert!(l.send(vec![3]));
        l.feed(b"^C\r\nana@web:~$ ");
        assert!(l.send(b"git st".to_vec()));
        l.feed(b"git st");
        assert_eq!(arrived(&mut end), "\x03git st");
        assert_eq!(change(&l, How::Run, Some(true)).await, waits(Wait::Typed));
        assert!(l.send(vec![3]));
        // A shell that asks for pastes to be marked gets it as one.
        l.feed(b"^C\r\n\x1b[?2004hana@web:~$ ");
        assert_eq!(change(&l, How::Run, Some(true)).await, Outcome::Done);
        assert_eq!(arrived(&mut end), "\x03\x1b[200~cd /'x'\\ 'y/'\x1b[201~\r");
        // Some shells show nothing for keys that do nothing: Ctrl+C, Ctrl+Z, Backspace or Left where nothing was typed.
        for keys in ["\x03", "\x1a", "\x7f\x03", "\x1b[D\x03"] {
            assert!(l.send(vec![3]));
            l.feed(b"\r\nana@web:~$ ");
            assert!(l.send(keys.into()));
            assert_eq!(change(&l, How::Type, Some(true)).await, Outcome::Done, "{keys:?}");
        }
        // Of an update that isn't whole yet nothing is seen.
        assert!(l.send(vec![3]));
        l.feed(b"\r\nana@web:~$ \x1b[?2026h\r\nName: ");
        assert_eq!(change(&l, How::Run, Some(true)).await, waits(Wait::Busy));
        l.close();
        let _ = job.await;
    }

    #[tokio::test]
    async fn what_the_system_says_of_a_shell_counts_only_while_nothing_came_or_went_since() {
        use cd::{How, Outcome, Wait};
        let (l, _, mut end, job) = connected().await;
        l.feed(b"$ ");
        rests(&l).await;
        // Shown in the same millisecond, it may have come after.
        let shown = l.started + Duration::from_millis(l.last_output.load(Ordering::Relaxed));
        assert_eq!(change_since(&l, How::Type, Some(true), shown), waits(Wait::Busy));
        let after = shown + Duration::from_millis(1);
        assert_eq!(change_since(&l, How::Type, Some(true), after), Outcome::Done);
        assert!(l.send(vec![3]));
        l.feed(b"^C\r\n$ ");
        let _ = arrived(&mut end);
        // Something was shown since: a program may have started, however long ago that is by now.
        let asked = Instant::now();
        l.feed(b"\r\n$ ");
        assert_eq!(change_since(&l, How::Run, Some(true), asked), waits(Wait::Busy));
        assert_eq!(change(&l, How::Type, Some(false)).await, waits(Wait::Busy));
        assert_eq!(change_since(&l, How::Run, Some(true), asked), waits(Wait::Busy));
        // The person started one, which shows nothing, not even once they press Ctrl+C. The Enter may be in what they
        // pasted.
        for sent in [&["python3\r"][..], &["python3\r", "\x03"], &["python3\nx", "\x03"]] {
            l.feed(b"\r\n$ ");
            let asked = Instant::now();
            assert!(sent.iter().all(|keys| l.send((*keys).into())));
            assert_eq!(change_since(&l, How::Run, Some(true), asked), waits(Wait::Busy));
            assert_eq!(change(&l, How::Run, Some(true)).await, waits(Wait::Busy));
            assert_eq!(arrived(&mut end), sent.concat());
        }
        l.close();
        let _ = job.await;
    }

    #[tokio::test]
    async fn what_was_typed_counts_until_it_is_sent_or_cleared_whatever_is_shown() {
        use cd::{How, Outcome, Wait};
        let (l, _, mut end, job) = connected().await;
        // Anything can show a full-screen program's screen, before something is typed or after, and draw over the line.
        for (before, after) in [("", "rm -r \x1b[?1049h"), ("\x1b[?1049h", "rm -r ")] {
            l.feed(format!("\r\n$ {before}").as_bytes());
            assert!(l.send(b"rm -r ".to_vec()));
            l.feed(after.as_bytes());
            l.feed(b"\x1b[?1049l\r\x1b[K$ ");
            for how in [How::Run, How::Type] {
                assert_eq!(change(&l, how, Some(true)).await, waits(Wait::Typed), "{before:?}");
            }
            assert!(l.send(vec![3]));
        }
        // These keys leave it as it was.
        for key in [0x04, 0x0c, 0x1a] {
            assert!(l.send(b"rm -r ".to_vec()) && l.send(vec![key]));
            l.feed(b"\r\n$ ");
            assert_eq!(change(&l, How::Run, Some(true)).await, waits(Wait::Typed), "{key}");
            assert!(l.send(vec![3]) && l.send(vec![key]));
            // For sharing it they count, as any key does.
            l.feed(b"\r\n$ ");
            assert_eq!(l.unfit_for_ai(), Some(UNSENT));
            let _ = arrived(&mut end);
            assert_eq!(change(&l, How::Run, Some(true)).await, Outcome::Done, "{key}");
            assert_eq!(arrived(&mut end), "cd /'x'\\ 'y/'\r");
        }
        l.close();
        let _ = job.await;
    }

    #[tokio::test]
    async fn what_finds_the_way_full_was_never_typed() {
        use cd::{How, Outcome, Wait};
        let (l, _, mut end, job) = connected().await;
        while l.send(b"\r".to_vec()) {}
        l.feed(b"\r\n$ ");
        assert!(!l.send(b"rm -r ".to_vec()));
        assert_eq!(change(&l, How::Run, Some(true)).await, waits(Wait::Busy), "it is connected");
        // Room again: the line is as empty as it was.
        assert!(!arrived(&mut end).contains("cd"));
        assert_eq!(change(&l, How::Run, Some(true)).await, Outcome::Done);
        assert_eq!(arrived(&mut end), "cd /'x'\\ 'y/'\r");
        l.close();
        let _ = job.await;
    }

    #[tokio::test]
    async fn a_folder_change_never_goes_into_a_program_a_question_or_another_s_hands() {
        use cd::{How, Outcome, Refused, Wait};
        let (l, _, mut end, job) = connected().await;
        for (shown, why) in [
            // A full-screen program.
            (&b"$ \x1b[?1049h"[..], Wait::FullScreen),
            (b"\x1b[?1049l\r\n[sudo] password for ana: ", Wait::Secret),
            // One that takes two rows here.
            (b"\r\nEnter passphrase for key '/home/ana/.ssh/id_work': ", Wait::Secret),
            // A function of the shell's own that asks something.
            (b"\r\n\x1b]133;C\x07Name: ", Wait::Busy),
        ] {
            l.feed(shown);
            for how in [How::Run, How::Type] {
                assert_eq!(change(&l, how, Some(true)).await, waits(why), "{why:?}");
            }
        }
        // The same, marked as a prompt by the one shell that is known to mark the end of every command.
        l.feed(b"\r\n\x1b]133;A;click_events=1\x07Name> ");
        rests(&l).await;
        let asks = change_in(cd::Kind::Fish, &l, How::Run, Some(true), Instant::now());
        assert_eq!(asks, waits(Wait::Unsure { looks: true }));
        l.feed(b"\r\n\x1b]133;D\x07\x1b]133;A\x07$ \x1b]133;B\x07");
        // The host still types what it types when it connects.
        let setting_up = l.set_up();
        assert_eq!(change(&l, How::Run, Some(true)).await, waits(Wait::Busy));
        drop(setting_up);
        // Not the person's to type into: an AI program holds it. One that only shows, as a view of what a program's
        // commands print, says that instead.
        assert_eq!(l.hand_to(program("claude", HeldAs::Shared), false), Ok(1));
        for (shows, why) in [(false, Refused::Held), (true, Refused::ReadOnly)] {
            l.read_only.store(shows, Ordering::Relaxed);
            for how in [How::Run, How::Type] {
                assert_eq!(change(&l, how, Some(true)).await, Outcome::Refused(why));
            }
        }
        l.read_only.store(false, Ordering::Relaxed);
        assert!(l.take_back().is_some());
        assert_eq!(arrived(&mut end), "");
        l.close();
        let _ = job.await;
        assert_eq!(change(&l, How::Run, Some(true)).await, Outcome::Refused(Refused::NotConnected));
    }

    #[tokio::test]
    async fn every_connection_has_a_number_of_its_own_by_the_time_it_is_ready() {
        // The number it has each time that it is said to be ready.
        let said: Arc<Mutex<Vec<u64>>> = Arc::default();
        let itself: Arc<std::sync::OnceLock<std::sync::Weak<Live>>> = Arc::default();
        let (said2, itself2) = (said.clone(), itself.clone());
        let tell: Tell = Arc::new(move |_, n| {
            if n == Notice::State(State::Ready) {
                lock(&said2).extend(itself2.get().and_then(|l| l.upgrade()).map(|l| l.connection_number()));
            }
        });
        let l = Live::new("1", "t", None, Protocol::Shell, (40, 5), TermOptions::default(), tell);
        itself.set(Arc::downgrade(&l)).unwrap();
        assert_eq!(l.connection_number(), 0);
        for n in 1..=3 {
            l.set_state(State::Connecting(String::new()));
            let (end, job) = connect(&l).await;
            // Ready said again is the same connection.
            l.set_state(State::Ready);
            assert_eq!(std::mem::take(&mut *lock(&said)), [n, n]);
            drop(end);
            job.await.unwrap();
            assert_eq!(l.connection_number(), n);
        }
    }

    #[tokio::test]
    async fn a_new_connection_has_nothing_on_its_line_and_no_prompt_until_it_shows_one() {
        use cd::{How, Outcome, Wait};
        let (l, _, end, job) = connected().await;
        l.feed(b"$ ");
        assert!(l.send(b"rm -r".to_vec()));
        assert_eq!(change(&l, How::Run, Some(true)).await, waits(Wait::Typed));
        // Lost, with that on its line and a full-screen program open.
        l.feed(b"\x1b[?1049h");
        drop(end);
        assert_eq!(job.await.unwrap().1, crate::session::ended::LOST);
        let (mut end, job) = connect(&l).await;
        assert_eq!(change(&l, How::Run, Some(true)).await, waits(Wait::Busy));
        assert!(l.send(vec![3]));
        assert_eq!(change(&l, How::Run, Some(true)).await, waits(Wait::Busy));
        l.feed(b"$ ");
        assert_eq!(change(&l, How::Run, Some(true)).await, Outcome::Done);
        assert_eq!(arrived(&mut end), "\x03cd /'x'\\ 'y/'\r");
        l.close();
        let _ = job.await;
    }

    /// Windows' console shows its whole screen again once the window has another size. The line breaks in that aren't
    /// the command's, but the one after its Enter is.
    #[tokio::test]
    async fn a_command_that_goes_on_is_known_after_the_screen_was_shown_again() {
        let (l, _, mut end, job) = connected().await;
        // It may come in pieces.
        let pieces =
            ["\r\n\x1b]133;A\x07$ \x1b]133;B\x07", "\x1b[Hone\x1b[K", "\r\n$ \x1b[K\r\n\x1b[K\x1b[2;3H"];
        let prompt = || pieces.iter().for_each(|piece| l.feed(piece.as_bytes()));
        prompt();
        assert_eq!(change(&l, cd::How::Run, Some(true)).await, cd::Outcome::Done);
        prompt();
        assert!(l.send(b"if a\r".to_vec()));
        for shown in ["if a\r\n$ ", "\r\x1b[K$ "] {
            l.feed(shown.as_bytes());
            for how in [cd::How::Run, cd::How::Type] {
                assert_eq!(change(&l, how, Some(true)).await, waits(cd::Wait::Unsure { looks: false }));
            }
        }
        assert_eq!(arrived(&mut end), "cd /'x'\\ 'y/'\rif a\r");
        l.close();
        let _ = job.await;
    }

    /// Record what is typed, without the pauses.
    fn record_macro(l: &Live) {
        let options = macros::RecorderOptions { shortest_wait_ms: u64::MAX, ..Default::default() };
        *lock(&l.macro_recorder) = Some(macros::Recorder::new(options));
    }
    /// Until what is being sent waits for the screen. It is to have the recorder by then.
    fn waits_with_the_recorder(l: &Live) {
        let from = Instant::now();
        while l.waiting.load(Ordering::Acquire) == 0 {
            assert!(from.elapsed() < Duration::from_secs(10), "it doesn't look at the screen");
            std::thread::yield_now();
        }
        assert!(l.macro_recorder.try_lock().is_err(), "it would be recorded in a step of its own");
    }

    #[tokio::test]
    async fn a_macro_that_is_recorded_changes_folder_too() {
        let (l, _, _end, job) = connected().await;
        // A prompt that the shell marks can end in anything.
        for (question, prompt, kept) in [
            ("Code: ", "$ ", &["\x03", "cd '/x y'\r"][..]),
            ("Password: ", "\x1b]133;A\x07~/src \x1b]133;B\x07", &["cd '/x y'\r"]),
        ] {
            record_macro(&l);
            // An answer that isn't shown is not part of it, here once the question is given up. A line may be cleared
            // first. The key that gives it up is, unless it is for a password.
            l.feed(format!("\r\n{question}").as_bytes());
            assert!(l.send(b"\x15hunter2".to_vec()) && l.send(vec![3]));
            l.feed(format!("^C\r\n{prompt}").as_bytes());
            assert_eq!(change(&l, cd::How::Run, Some(true)).await, cd::Outcome::Done);
            // As any shell reads it, and after a pause, which alone parts it from that key.
            let recorded = lock(&l.macro_recorder).take().unwrap().finish();
            let typed = recorded.steps.iter().filter_map(|step| match step {
                crate::model::MacroStep::Type { text } => Some(text.as_str()),
                _ => None,
            });
            assert_eq!(typed.collect::<Vec<_>>(), kept);
        }
        l.close();
        let _ = job.await;
    }

    #[tokio::test]
    async fn what_is_typed_next_is_recorded_after_a_folder_change() {
        let (l, _, mut end, job) = connected().await;
        record_macro(&l);
        l.feed(b"$ ");
        rests(&l).await;
        std::thread::scope(|threads| {
            // Both wait for the screen, the person's keys behind the change.
            l.with(|_| {
                threads.spawn(|| change_since(&l, cd::How::Run, Some(true), Instant::now()));
                waits_with_the_recorder(&l);
                threads.spawn(|| l.send(b"ls".to_vec()));
            });
        });
        assert_eq!(arrived(&mut end), "cd /'x'\\ 'y/'\rls");
        let recorded = lock(&l.macro_recorder).take().unwrap().finish();
        let steps = ["cd '/x y'\r", "ls"].map(|text| crate::model::MacroStep::Type { text: text.into() });
        assert_eq!(recorded.steps, steps);
        l.close();
        let _ = job.await;
    }

    #[tokio::test]
    async fn what_is_typed_is_recorded_before_what_is_sent_after_it() {
        let (l, _, mut end, job) = connected().await;
        record_macro(&l);
        l.feed(b"$ ");
        let ways: [fn(&Live) -> bool; 2] =
            [|l| l.send(b"ls\r".to_vec()), |l| l.send_unless_secret(b"ls\r") == Some(true)];
        for send in ways {
            std::thread::scope(|threads| {
                let typed = l.with(|_| {
                    let typed = threads.spawn(|| send(&l));
                    waits_with_the_recorder(&l);
                    typed
                });
                assert!(typed.join().unwrap());
            });
        }
        assert_eq!(arrived(&mut end), "ls\rls\r");
        let recorded = lock(&l.macro_recorder).take().unwrap().finish();
        assert_eq!(
            recorded.steps,
            ["ls\r"; 2].map(|text| crate::model::MacroStep::Type { text: text.into() })
        );
        l.close();
        let _ = job.await;
    }

    #[test]
    fn what_could_not_be_sent_is_not_recorded() {
        let (l, _) = live();
        record_macro(&l);
        // Its prompt is still shown, but nothing is connected.
        l.feed(b"$ ");
        assert!(!l.send(b"ls\r".to_vec()));
        assert_eq!(l.send_unless_secret(b"ls\r"), Some(false));
        assert_eq!(lock(&l.macro_recorder).take().unwrap().finish().steps, []);
    }

    #[tokio::test]
    async fn what_the_person_changes_on_a_line_that_was_typed_for_them_is_recorded_too() {
        let (l, _, mut end, job) = connected().await;
        l.feed(b"\x1b[?2004h");
        let enter: [fn(&Live) -> bool; 2] =
            [|l| l.send(b"\r".to_vec()), |l| l.send_unless_secret(b"\r") == Some(true)];
        // Also where the line goes on in the next row.
        for (folder, enter) in ["~", &"/srv".repeat(18)].into_iter().flat_map(|f| enter.map(|e| (f, e))) {
            record_macro(&l);
            l.feed(format!("\r\n{folder}$ ").as_bytes());
            assert_eq!(change(&l, cd::How::Type, Some(true)).await, cd::Outcome::Done);
            assert!(l.send(b"\x7f/'".to_vec()));
            l.feed(b"cd '/x y/'");
            assert!(enter(&l));
            assert_eq!(arrived(&mut end), "\x1b[200~cd '/x y'\x1b[201~\x7f/'\r");
            let recorded = lock(&l.macro_recorder).take().unwrap().finish();
            assert_eq!(recorded.steps, [crate::model::MacroStep::Type { text: "cd '/x y/'\r".into() }]);
        }
        l.close();
        let _ = job.await;
    }

    #[tokio::test]
    async fn an_answer_that_isn_t_shown_isn_t_recorded_though_its_question_holds_its_first_letters() {
        let (l, _, _end, job) = connected().await;
        let ways: [fn(&Live, u8) -> bool; 2] =
            [|l, key| l.send(vec![key]), |l, key| l.send_unless_secret(&[key]) == Some(true)];
        for (question, send) in [
            // It takes two rows, and nothing in it says that the answer is secret.
            "To open the door of the hunters' lodge, write what its keeper told you last week, then Enter> ",
            "What do hunters say? ",
        ]
        .into_iter()
        .flat_map(|q| ways.map(|send| (q, send)))
        {
            record_macro(&l);
            // It is asked again: in the next row, right after the first, and in place of it.
            for start in ["\r\n", "\r\n", "", "\r\x1b[K"] {
                l.feed(format!("{start}{question}").as_bytes());
                assert!(b"hunter2\r".iter().all(|key| send(&l, *key)));
            }
            l.feed(b"\r\n$ ");
            assert!(send(&l, b'w'));
            l.feed(b"w");
            assert!(send(&l, b'\r'));
            let recorded = lock(&l.macro_recorder).take().unwrap().finish();
            assert_eq!(recorded.steps, [crate::model::MacroStep::Type { text: "w\r".into() }], "{question}");
        }
        l.close();
        let _ = job.await;
    }

    #[tokio::test]
    async fn a_view_is_typed_into_by_nobody_and_is_never_a_terminal_of_anyones() {
        let (l, seen, mut end, job) = connected().await;
        l.show_for(program("claude", HeldAs::Own));
        assert!(l.is_view());
        assert_eq!(l.held().map(|h| h.kind), Some(HeldAs::View));
        // Not the person, not the program whose commands it shows, not another.
        assert!(!l.send(b"ls\r".to_vec()));
        assert_eq!(l.send_unless_secret(b"ls\r"), Some(false));
        assert_eq!(l.send_as(Some("claude"), b"ls\r".to_vec()), None);
        assert_eq!(l.send_as(Some("codex"), b"ls\r".to_vec()), None);
        assert_eq!(arrived(&mut end), "");
        assert_eq!(count(&seen, &Notice::Kept), 1);
        // It can't be taken over or handed on: there is nothing in it to hold.
        assert_eq!(l.take_back(), None);
        assert!(l.is_view());
        assert!(matches!(l.hand_to(program("claude", HeldAs::Own), true), Err(NotHanded::Busy(_))));
        assert!(matches!(l.hand_to(program("codex", HeldAs::Shared), true), Err(NotHanded::Busy(_))));
        assert_eq!(l.send_as(Some("claude"), b"ls\r".to_vec()), None);
        l.close();
        let _ = job.await;
    }
}
