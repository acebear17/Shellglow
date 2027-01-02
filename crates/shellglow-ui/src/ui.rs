// SPDX-License-Identifier: GPL-3.0-only
//! The adapter's heart: holds what is on screen and passes messages both ways.

use crate::term::{PaneView, Tab, ToClose};
use crate::{
    Api, App, AskData, AskField, Crumb, GroupRow, HostRow, Look, PaletteRow, PlainRow, TabRow, TabWindow,
    TagRow, Theme, ToastRow, Words,
};
use shellglow_core::engine::{Core, Event, NotRun, Toast};
use shellglow_core::fs::FileSystem;
use shellglow_core::hosts::{self, Arrange, Filter};
use shellglow_core::model::{Host, Id, Protocol};
use shellglow_core::secret::Secret;
use shellglow_core::session::x11::NoUntrusted;
use shellglow_core::session::{Answer, Question};
use shellglow_core::shortcuts::ACTIONS;
use shellglow_core::{Error, Result};
use slint::{ComponentHandle, Global, Model, ModelRc, SharedString, VecModel};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::future::Future;
use std::rc::Rc;
use std::sync::Arc;

thread_local! {
    static UI: RefCell<Option<Rc<Ui>>> = const { RefCell::new(None) };
}

/// Do something with the window, on its own thread.
pub fn with_ui(f: impl FnOnce(&Rc<Ui>)) {
    let ui = UI.with(|u| u.borrow().clone());
    if let Some(ui) = ui {
        f(&ui);
    }
}

/// How long something new is on screen before it can be answered.
const SETTLE: std::time::Duration = std::time::Duration::from_millis(if cfg!(test) { 0 } else { 400 });
/// How long after a key typed in a terminal a question that comes doesn't take the keyboard.
pub(crate) const TYPED: std::time::Duration = std::time::Duration::from_secs(2);

/// How long a desktop that lost its tray has to bring it back before a window left in it is shown again.
const TRAY_BACK: std::time::Duration = std::time::Duration::from_secs(10);

/// What a prompt's second way forward answers with.
pub const OTHER: &str = "\u{0}other";
/// Between the parts of a palette command about a terminal an AI program holds: the terminal, whose it was
/// when the command was offered, and what to do.
pub(crate) const AI_PART: char = '\u{1f}';
/// "Hide grouped" on the Hosts page, remembered.
pub const HIDE_GROUPED: &str = "hosts.hide_grouped";

pub type Then = Box<dyn FnOnce(&Rc<Ui>, bool, String)>;
/// A core id as the window's number, and back. An id too big for it is never shown rather than shown as another.
pub fn small(id: u64) -> Option<i32> {
    i32::try_from(id).ok()
}
pub fn big(id: i32) -> Option<u64> {
    u64::try_from(id).ok()
}
/// A small question waiting for the one before it.
pub struct Asked {
    title: String,
    note: String,
    field: Option<String>,
    yes: String,
    danger: bool,
    other: Option<String>,
    secret: bool,
    /// Only its own button closes it: what it shows mustn't be lost to a stray click (a recovery code).
    held: bool,
    /// Escape or a click beside it is no answer: only its buttons are (the organisation's notice).
    must: bool,
    /// The note says what was wrong with the last try.
    bad: bool,
    /// What is typed is a recovery code.
    mono: bool,
    /// What a yes goes on to close, when it asks about that.
    closing: Option<ToClose>,
    then: Then,
}

/// One side of the file page.
#[derive(Default)]
pub struct Side {
    pub host: Option<Id>,
    pub fs: Option<Arc<dyn FileSystem>>,
    pub path: String,
    pub files: Vec<shellglow_core::fs::Entry>,
    pub shown: Vec<usize>,
    pub chosen: std::collections::BTreeSet<usize>,
    pub filter: String,
    pub hidden: bool,
    pub sort: i32,
    pub down: bool,
    pub busy: bool,
    pub problem: String,
    /// The entry a run with Shift starts at.
    pub last: Option<usize>,
    /// The entry the keyboard is on.
    pub cursor: Option<usize>,
    /// The terminal whose server this shows.
    pub session: Option<Id>,
    /// Dropped, and waiting for a folder to go to.
    pub pending: Vec<std::path::PathBuf>,
    pub asking: bool,
    /// The newest thing it was asked to show.
    pub turn: i32,
    /// Where the terminal was last seen.
    pub followed: Option<String>,
}

#[derive(Default)]
pub struct State {
    /// AI rules removed a moment ago, for Undo.
    pub grants_gone: Vec<shellglow_core::access::Grant>,
    pub tabs: Vec<Tab>,
    pub tab: usize,
    pub views: HashMap<Id, PaneView>,
    pub group: Option<Id>,
    pub tags: Vec<String>,
    /// 0 and 1 are the file page; from 10 on, the panes beside terminals.
    pub sides: BTreeMap<i32, Side>,
    pub docks: HashMap<Id, i32>,
    pub place_ids: Vec<Option<Id>>,
    pub form_groups: Vec<Option<Id>>,
    pub form_identities: Vec<Option<Id>>,
    pub form_keys: Vec<Option<Id>>,
    pub form_jumps: Vec<Option<Id>>,
    pub form_snippets: Vec<Option<Id>>,
    pub form_macros: Vec<Option<Id>>,
    /// Highlighting profiles, by their place in the host editor's choice.
    pub form_highlights: Vec<Option<Id>>,
    /// Highlighting chosen for a session, until it closes, and Settings' Highlighting page (ADR 0054).
    pub highlight_sessions: HashMap<Id, Id>,
    pub highlight: crate::highlight::Page,
    /// Where hosts are being imported from, and what was found.
    pub import_from: String,
    pub importing: Option<shellglow_core::engine::Preview>,
    /// The sheet being imported, while its columns can be chosen.
    pub import_sheet: Option<shellglow_core::import::Sheet>,
    /// The tab in front in each window that isn't the main one.
    pub fronts: BTreeMap<u32, String>,
    /// Where the text being looked over in each window goes, and whether it ended with a line end.
    pub paste_to: BTreeMap<u32, (Id, bool)>,
    /// The two places being compared, and which of them is being picked.
    pub compare: [Option<Id>; 2],
    pub comparing: usize,
    pub form_ports: Vec<String>,
    pub form_speeds: Vec<u32>,
    pub form_wsl: Vec<String>,
    pub form_host: Host,
    /// Whether the form is of a host or group that was saved when it opened. One from a quick connection or of
    /// WSL has an id too, and is saved for the first time here.
    pub form_was_saved: bool,
    pub original_host: crate::HostForm,
    pub original_snippet: crate::SnippetForm,
    pub macro_draft: crate::macros::MacroDraft,
    /// The folder the form's inherited choices are shown for.
    pub form_shown_group: Option<String>,
    /// Which of the form's X11 choices (forwarding, untrusted) the person made: folders no longer change them.
    pub form_x11_chosen: (bool, bool),
    /// A form is on its way to the vault.
    pub saving: bool,
    pub forward_hosts: Vec<Id>,
    /// The snippets page: the hosts chosen and the run on show.
    pub snippets: crate::runs::State,
    pub palette: Vec<(String, String)>,
    /// What the palette searches, read once when it opens.
    pub palette_items: Option<Rc<Vec<PaletteItem>>>,
    /// The host form on screen, so that a save finished late closes only its own.
    pub form_turn: i32,
    /// Forwards being started or stopped: pressing again waits for them.
    pub forwards_busy: HashSet<String>,
    /// File sides to read again in a moment, once transfers into them settle.
    pub refresh_soon: std::collections::BTreeSet<i32>,
    /// The question each transfer in the list was shown with, so that a button answers that one and no other.
    pub job_asks: HashMap<u64, u64>,
    /// Where each transfer is going, to know which sides it changes.
    pub job_dest: HashMap<u64, Arc<dyn FileSystem>>,
    /// Transfers whose failure was already told away from the Files page, so it is told once.
    pub told_failed: HashSet<u64>,
    /// Files dropped on the Files page from another program, gathered until the drop is over, and the side the
    /// pointer was over when the system said.
    pub drop_batch: Vec<std::path::PathBuf>,
    pub drop_side: Option<i32>,
    /// Where each side would have copied a drop whose side wasn't known, until the person picks one.
    pub drop_offer: Option<crate::sides::DropOffer>,
    /// What the transfer history is filtered by.
    pub history_find: String,
    /// The log search going on, to stop it when another begins.
    pub log_cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    pub toasts: Vec<(i32, String, i32, String, String)>,
    /// The folder each message that stays opens, kept as the system names it (it need not be text).
    pub kept_folders: HashMap<i32, std::path::PathBuf>,
    /// The folder each message offers to type the way to into its terminal (Change Directory Here).
    pub cd_offers: HashMap<i32, crate::sides::CdTo>,
    pub next: i32,
    pub ask: Vec<Secret>,
    /// What each window's question and menu are about: what the question closes, if it does, and what its answer
    /// does.
    pub prompt: BTreeMap<u32, (Option<ToClose>, Then)>,
    /// How many matches the search in the terminal of each window found.
    pub find_total: BTreeMap<u32, usize>,
    /// Questions asked while another was open in the same window, asked in turn.
    pub prompts_waiting: BTreeMap<u32, std::collections::VecDeque<Asked>>,
    pub menu_for: BTreeMap<u32, String>,
    pub tool_cancel: Option<shellglow_core::tools::Cancel>,
    pub setting_groups: Vec<String>,
    /// The terminal pane that has the keyboard, if one does: keys its programs use go on to it (ADR 0033 §5).
    pub typing_in: Option<String>,
    /// New keys being recorded for an action on the Keyboard shortcuts page.
    pub recorder: Option<shellglow_core::shortcuts::Recorder>,
    /// A password manager is being connected: which, and set to take that back.
    pub connecting: Option<(&'static str, Arc<std::sync::atomic::AtomicBool>)>,
    /// When that connect started.
    pub connecting_since: Option<std::time::Instant>,
    /// Password managers turned off since their last connect began: one of theirs that ends late isn't said.
    pub manager_off: HashSet<&'static str>,
    /// The password managers being asked how they are, those to ask once more after their answer, and what
    /// each said (`None`: not yet).
    pub managers_asking: HashSet<&'static str>,
    pub managers_again: HashSet<&'static str>,
    pub managers_said: Vec<(&'static str, Option<shellglow_core::secrets::ProviderStatus>)>,
    /// Password managers to ask again the next time their page shows: the one whose switch changed, or all of them
    /// when Settings is opened anew. Each keeps showing the state last known for it meanwhile.
    pub managers_recheck: HashSet<&'static str>,
    /// The question held back while something is being typed in, so the person is told only once.
    pub question_held: Option<i32>,
    /// The logins offered with the sign-in shown, in the order shown (ADR 0025). Names only.
    pub ask_logins: Vec<shellglow_core::secrets::Login>,
    /// The host editor's logins: those kept for its address, every one (for searching by name), and those
    /// shown, in the order shown. Names only.
    pub form_logins: Option<crate::logins::FormLogins>,
    pub form_logins_shown: Vec<shellglow_core::secrets::Login>,
    /// Moves on each time the host editor's logins are forgotten (the lock, another form), so a lookup that
    /// ends afterwards shows nothing.
    pub logins_turn: i32,
    /// The update is ready to install, and waits for what is being typed in to close before it shows.
    pub update_waiting: bool,
    /// The person was told the update waits, so they are told only once.
    pub update_told: bool,
    /// The documents the person chose not to save when they agreed to install: not asked about again when
    /// the install is done.
    pub update_gave_up: Vec<(Id, u64)>,
    /// A password manager to connect, whose dialog waits for what is open to close.
    pub manager_waiting: Option<String>,
    /// Proton Pass was just turned on: its install dialog shows if its program turns out not to be found.
    pub pass_offer: bool,
    /// Password managers being turned on or off after a connect on its way, and what they should end as.
    pub manager_pending: HashMap<&'static str, bool>,
    /// The latest connecting of a password manager that finished well, by its run.
    pub manager_kept: HashMap<&'static str, u32>,
    /// AI programs being connected (true) or disconnected, and the same way of taking it back.
    pub ai_working: BTreeMap<String, (bool, Arc<std::sync::atomic::AtomicBool>)>,
    /// What each choice of the AI rule editor stands for: hosts and groups, then programs (None: every one).
    pub ai_scopes: Vec<shellglow_core::access::Scope>,
    pub ai_programs: Vec<Option<String>>,
    /// The programs the question about sharing a terminal offers, per window: each one's id and name.
    pub sharing: HashMap<u32, Vec<(String, String)>>,
    /// The parts of Settings › AI access that are open, by the key of their line.
    pub ai_more: std::collections::BTreeSet<&'static str>,
    /// The profile the question before choosing one is about, while it is open.
    pub ai_asking: Option<shellglow_core::access::Autonomy>,
    /// The remembered answers Settings › AI access shows, as it shows them: each one's program and host.
    pub ai_forgettable: Vec<(Option<String>, Id)>,
    /// What the question about raising a profile offers, per window, while it is open.
    pub raising: HashMap<u32, crate::autonomy::Raising>,
    /// The kinds of entry the AI audit log leaves out, by their place in `pages::AUDIT_KINDS`; none at first.
    pub audit_hidden: std::collections::BTreeSet<usize>,
    /// Questions a notification was shown for.
    pub noticed: std::collections::BTreeSet<i32>,
    /// Settings › Assist: what the AI app chosen said about itself, asked when the page shows (never at start-up).
    pub assist_said: Option<crate::assist::Said>,
    /// It is being asked.
    pub assist_asking: bool,
    /// A model typed by hand is being tried.
    pub assist_testing: bool,
    /// The robot button was pressed on, and the AI app is being looked at.
    pub assist_pressing: bool,
}

/// The door for assistants on the web, and the tunnel to it, while they are open.
pub struct Web {
    pub door: shellglow_mcp::WebDoor,
    pub tunnel: Option<shellglow_core::reach::Tunnel>,
}

/// A window that follows the pointer: how far the pointer is from its corner, and its size then.
pub struct Carry {
    pub win: u32,
    pub dx: i32,
    pub dy: i32,
    pub size: (u32, u32),
}

/// A finger or a pen on a window, which the system won't carry a window with: the window it carries, if any, is
/// moved here as it goes, and how far it is from that window's corner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Finger {
    pub win: u32,
    pub id: u64,
    pub carries: Option<(u32, i32, i32)>,
}

pub struct Ui {
    pub core: Arc<Core>,
    pub app: App,
    pub state: RefCell<State>,
    pub blink: Cell<bool>,
    pub beats: Cell<u32>,
    /// AI programs can reach us: the door is opened once, the gate behind it decides.
    pub ai_door: Cell<bool>,
    /// The gate is being built beside the window's thread, for a page that shows AI access.
    pub ai_warming: Cell<bool>,
    /// What the strip of each terminal a program holds says, for as long as nothing it says changed: worked
    /// out when who holds it, how that program is doing or a setting changes, not for every frame drawn.
    pub ai_bars: RefCell<
        std::collections::HashMap<shellglow_core::model::Id, (shellglow_core::live::Held, crate::AiBarData)>,
    >,
    /// Where AI programs connect. Dropped at the end, so nothing is left that points to it.
    pub ai_endpoint: RefCell<Option<shellglow_mcp::Endpoint>>,
    pub web: RefCell<Option<Web>>,
    /// The window that has the keyboard.
    pub focused_win: Cell<Option<u32>>,
    /// The window being worked in: 0 is the main one.
    pub win: Cell<u32>,
    /// Windows of tabs that were dragged out.
    pub wins: RefCell<BTreeMap<u32, TabWindow>>,
    pub tab_rows: Rc<VecModel<TabRow>>,
    /// The lists behind the tab strips of the other windows.
    pub tab_lists: RefCell<BTreeMap<u32, Rc<VecModel<TabRow>>>>,
    pub pointer: Cell<(f32, f32)>,
    /// Where the pointer is on the screen, and whether its main button is held.
    pub screen: Cell<(i32, i32)>,
    pub held: Cell<bool>,
    /// A finger or a pen on a window, in place of the mouse.
    pub finger: Cell<Option<Finger>>,
    /// A window being carried by its tab.
    pub carry: RefCell<Option<Carry>>,
    /// What panes show that isn't a terminal, and the kinds of it that exist (see `content.rs`).
    pub contents: RefCell<crate::content::Contents>,
    /// The documents open in panes, and the editor's parts of each window (see `doc.rs`).
    pub documents: crate::doc::Documents,
    /// Lua scripts: the library, the engine once something runs, and what their runs ask.
    pub scripts: crate::scripts::Scripts,
    /// What the command line asked for, and other starts since (ADR 0057), until the person has unlocked.
    pub waiting: RefCell<Vec<shellglow_core::cli::Action>>,
    /// A PIN was offered this run (ADR 0020 D12): it is offered once.
    pub pin_offered: Cell<bool>,
    /// A PIN offer is on screen or waiting: a lock that takes it away means it wasn't really made.
    pub pin_pending: Cell<bool>,
    /// A PIN offer a lock took away: made again once the person is back with the master password (ADR 0027).
    pub pin_owed: Cell<bool>,
    /// The organisation's notice hasn't been answered yet in this run.
    pub notice_due: Cell<bool>,
    /// How many times the windows were covered this run: a lock that was to follow something already happened.
    pub locks: Cell<u32>,
    /// The recovery code and new master password typed on the lock screen so far (ADR 0020 D5b).
    pub restoring: RefCell<Option<crate::vault::Restoring>>,
    /// A recovery code that was on screen when the windows were covered: kept here, out of the window, until
    /// they are uncovered.
    pub held_codes: RefCell<BTreeMap<u32, Secret>>,
    /// "Quit Shellglow" on the lock screen was selected once while sessions run.
    pub quit_armed: Cell<bool>,
    /// The person chose to close once the transfers are done (quit.rs).
    pub quit_waiting: Cell<bool>,
    /// When the question on screen came up.
    pub asked_at: Cell<Option<std::time::Instant>>,
    /// When a key was last typed in a terminal.
    pub typed_at: Cell<Option<std::time::Instant>>,
    /// When the AI requests on screen last changed.
    pub approvals_at: Cell<Option<std::time::Instant>>,
    /// When the way to let each paused program go on came on screen, by when that program was paused. A press
    /// on it counts once it has been there for a moment: sooner, it may have been meant for what was there
    /// before (pausing, or stopping).
    pub resume_shown: RefCell<std::collections::HashMap<Option<String>, (i64, std::time::Instant)>>,
    /// When the lines of what AI programs are doing right now last changed places.
    pub now_shape_at: Cell<Option<std::time::Instant>>,
    /// The ends of raised profiles that are waited for, so what is shown is read anew the moment one is over.
    pub raise_ends: RefCell<std::collections::BTreeSet<i64>>,
    /// The newest run of each kind of work: what an older one brings is left out.
    runs: RefCell<BTreeMap<&'static str, u32>>,
    /// How much larger everything is than usual, from the command line.
    pub dpi: Cell<f32>,
    /// What the person asked of the whole system: honoured on top of Shellglow's own settings.
    pub system_looks: Cell<shellglow_osbind::SystemLooks>,
    /// Whether the system may be asked yet (once the first frame is up), and whether it is being asked now.
    pub looks_ready: Cell<bool>,
    pub looks_asked: Cell<bool>,
    /// The icon in the system tray, while there is one.
    pub tray: RefCell<Option<crate::tray::Tray>>,
    /// Branding pictures already read, by the kept copy's path.
    logo: RefCell<std::collections::BTreeMap<std::path::PathBuf, slint::Image>>,
    /// Hosts' names by id, for titles drawn many times a second; emptied whenever the hosts are shown anew.
    pub labels: RefCell<HashMap<String, String>>,
    /// The list of transfers is about to be drawn again.
    pub jobs_soon: Cell<bool>,
    /// Follows the pointer while files from another program are held over the Files page, to show the side they
    /// would go to.
    pub drag_watch: slint::Timer,
    /// The shared transfer rows model across windows, updated in place.
    pub job_rows: Rc<slint::VecModel<crate::JobRow>>,
    /// External editing sessions shown on Files and in the file dock.
    pub edit_rows: Rc<slint::VecModel<crate::EditRow>>,
    /// Transfer job ids aligned with `job_rows` (newest first = descending).
    pub job_ids: RefCell<Vec<shellglow_core::transfer::queue::JobId>>,
    /// Last transfer queue revision reflected in `job_rows`.
    pub jobs_rev: Cell<u64>,
    /// The panes are about to be made again at a new size of text.
    pub redress_soon: Cell<bool>,
    /// What was open when it was last kept for next time.
    pub kept_open: RefCell<Option<shellglow_core::workspace::Workspace>>,
    /// When cloudflared was last looked for, and whether it was found.
    pub tunnel_seen: Cell<Option<(std::time::Instant, bool)>>,
    /// Hosts' options with their groups' filled in, by host id; emptied with the names.
    pub options: RefCell<HashMap<String, shellglow_core::model::Options>>,
    /// What the hosts page lists, read once and searched in memory; emptied when something is saved.
    host_cache: RefCell<Option<Rc<HostCache>>>,
    /// The help window, once it has been opened (ADR 0026).
    pub help: RefCell<Option<Rc<crate::help::Viewer>>>,
}

/// What the hosts page searches through.
pub struct HostCache {
    pub hosts: Vec<Host>,
    pub groups: hosts::GroupTree,
    /// How many hosts each group and the groups inside it hold; one without any isn't named.
    counts: HashMap<Id, usize>,
    /// Sessions opened before. Only what is shown is kept.
    pub visits: Vec<Past>,
    /// Shells and WSL systems of this computer: (id, name, kind).
    pub local: Vec<(String, String, String)>,
}

/// A session opened before, as History lists it.
pub struct Past {
    pub id: String,
    pub title: String,
    /// Where it went, as its host card says it.
    pub what: String,
    pub icon: &'static str,
    pub at: i64,
    /// The saved host when it is still kept, so the card is lit as its host card is; none for this computer.
    pub host: Option<Host>,
}

/// One thing the palette can find, with its title in small letters for matching.
pub struct PaletteItem {
    pub id: String,
    pub title: String,
    pub detail: String,
    pub icon: &'static str,
    pub used: Option<i64>,
    pub low: String,
    /// Other words it is found by, which nobody needs translated.
    pub also: &'static str,
}

/// What people who know another program may type for something called otherwise here.
fn also(id: &str) -> &'static str {
    match id {
        "do:broadcast" => "broadcast input",
        "do:record" => "log script",
        "do:stop-ai" => "mcp",
        "do:files-on-host" => "sftp",
        "do:new-document" => "editor notepad text file",
        "do:open-document" => "editor edit text file",
        "tool:ports" => "nmap",
        "tool:network" => "ip scanner",
        "tool:ping" => "ping tcping",
        "tool:dns" => "dns nslookup dig",
        "tool:http" => "curl http",
        "tool:wake" => "wol wake on lan",
        "tool:subnet" => "cidr ipcalc",
        "tool:listen" => "netstat ss lsof",
        "tool:processes" => "ps top processes",
        "tool:system" => "uname neofetch",
        "tool:diff" | "tool:folders" => "diff",
        "tool:search" => "grep",
        "tool:convert" => "base64 url hash json",
        _ => "",
    }
}

/// How the action of a toast starts when the toast says where something was left; the place follows. Such a
/// toast stays until the person closes it.
const KEPT: &str = "kept:";
/// Whether the toast with this action stays until it is closed, rather than going by itself after a while.
fn stays(action: &str) -> bool {
    action.starts_with(KEPT) || action.starts_with(WHILE)
}
/// How the action of a toast starts that is shown for as long as something is so; what it is about follows.
const WHILE: &str = "while:";
pub fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}
pub fn strings(v: impl IntoIterator<Item = impl Into<SharedString>>) -> ModelRc<SharedString> {
    model(v.into_iter().map(Into::into).collect())
}

impl State {
    /// The tabs of one window, in order.
    pub fn tabs_of(&self, win: u32) -> Vec<usize> {
        self.tabs.iter().enumerate().filter(|(_, t)| t.win == win).map(|(i, _)| i).collect()
    }
    /// Which tab is in front in a window; a number no tab has when there is none.
    pub fn at(&self, win: u32) -> usize {
        if win == 0 {
            return if self.tabs.get(self.tab).is_some_and(|t| t.win == 0) { self.tab } else { usize::MAX };
        }
        let front = self.fronts.get(&win);
        let named = self.tabs.iter().position(|t| t.win == win && Some(&t.id) == front);
        named.or_else(|| self.tabs.iter().position(|t| t.win == win)).unwrap_or(usize::MAX)
    }
    /// Make sure the main window's tab in front is one of its own.
    pub fn settle(&mut self) {
        if self.tabs.get(self.tab).is_some_and(|t| t.win == 0) {
            return;
        }
        let mine = |(_, t): &(usize, &Tab)| t.win == 0;
        let before = self.tabs.iter().enumerate().take(self.tab).rfind(mine).map(|(i, _)| i);
        let any = self.tabs.iter().enumerate().find(mine).map(|(i, _)| i);
        self.tab = before.or(any).unwrap_or(0);
    }
}

impl Ui {
    pub fn start(core: Arc<Core>, app: App) -> Rc<Self> {
        let ui = Rc::new(Self {
            scripts: crate::scripts::Scripts::new(&core),
            core,
            app,
            state: RefCell::default(),
            blink: Cell::new(true),
            beats: Cell::new(0),
            ai_door: Cell::new(false),
            ai_warming: Cell::new(false),
            ai_bars: RefCell::default(),
            ai_endpoint: RefCell::new(None),
            web: RefCell::new(None),
            focused_win: Cell::new(Some(0)),
            win: Cell::new(0),
            wins: RefCell::default(),
            tab_rows: Rc::new(VecModel::default()),
            tab_lists: RefCell::default(),
            pointer: Cell::new((0.0, 0.0)),
            screen: Cell::new((0, 0)),
            held: Cell::new(false),
            finger: Cell::new(None),
            carry: RefCell::default(),
            contents: RefCell::default(),
            documents: crate::doc::Documents::default(),
            waiting: RefCell::default(),
            pin_offered: Cell::default(),
            pin_pending: Cell::default(),
            pin_owed: Cell::default(),
            notice_due: Cell::default(),
            locks: Cell::default(),
            restoring: RefCell::default(),
            held_codes: RefCell::default(),
            quit_armed: Cell::default(),
            quit_waiting: Cell::default(),
            asked_at: Cell::new(None),
            typed_at: Cell::new(None),
            approvals_at: Cell::new(None),
            resume_shown: RefCell::default(),
            now_shape_at: Cell::new(None),
            raise_ends: RefCell::default(),
            runs: RefCell::default(),
            dpi: Cell::new(1.0),
            system_looks: Cell::default(),
            looks_ready: Cell::new(false),
            looks_asked: Cell::new(false),
            logo: RefCell::default(),
            labels: RefCell::default(),
            jobs_soon: Cell::new(false),
            drag_watch: slint::Timer::default(),
            job_rows: Rc::new(slint::VecModel::default()),
            edit_rows: Rc::new(slint::VecModel::default()),
            job_ids: RefCell::default(),
            jobs_rev: Cell::new(0),
            redress_soon: Cell::new(false),
            kept_open: RefCell::default(),
            tunnel_seen: Cell::new(None),
            options: RefCell::default(),
            tray: RefCell::default(),
            host_cache: RefCell::default(),
            help: RefCell::default(),
        });
        ui.api().set_tabs(ModelRc::from(ui.tab_rows.clone()));
        ui.api().set_jobs(ModelRc::from(ui.job_rows.clone()));
        ui.api().set_edits(ModelRc::from(ui.edit_rows.clone()));
        // The kinds of content panes can show besides terminals.
        ui.register_desktops();
        ui.register_documents();
        let dock =
            ui.core.store.settings().ok().and_then(|s| s.into_iter().find(|(k, _)| k == "window.dock"));
        ui.api().set_dock_open(dock.is_some_and(|(_, v)| v == serde_json::Value::Bool(true)));
        UI.with(|u| *u.borrow_mut() = Some(ui.clone()));
        ui
    }
    pub fn end() {
        UI.with(|u| u.borrow_mut().take());
    }
    pub fn api(&self) -> Api<'_> {
        let other = self
            .wins
            .borrow()
            .get(&self.win.get())
            .and_then(|w| Global::<TabWindow>::as_weak(&w.global::<Api>()).upgrade());
        other.unwrap_or_else(|| self.app.global::<Api>())
    }
    /// Do something in every window.
    pub fn each_window(&self, f: impl Fn(Api<'_>)) {
        f(self.app.global::<Api>());
        for w in self.wins.borrow().values() {
            f(w.global::<Api>());
        }
    }
    /// Work in the main window, bringing it forward when another one asked.
    pub fn in_main<T>(&self, f: impl FnOnce() -> T) -> T {
        if self.win.get() != 0 {
            crate::raise(self.app.window());
        }
        self.within(0, f)
    }
    /// Work on one window's interface, by its number (0 is the main window).
    fn with_api(&self, win: u32, f: impl FnOnce(Api<'_>)) {
        if win == 0 {
            return f(self.app.global::<Api>());
        }
        if let Some(w) = self.wins.borrow().get(&win) {
            f(w.global::<Api>());
        }
    }
    /// The windows showing something only once (a recovery code).
    fn held_prompts(&self) -> Vec<u32> {
        let mut held = Vec::new();
        let main = self.app.global::<Api>();
        if main.get_prompt_open() && main.get_prompt_held() {
            held.push(0);
        }
        for (id, w) in self.wins.borrow().iter() {
            let a = w.global::<Api>();
            if a.get_prompt_open() && a.get_prompt_held() {
                held.push(*id);
            }
        }
        held
    }
    /// Cover every window, or uncover them.
    pub fn cover(&self, on: bool) {
        let was_covered = self.app.global::<Api>().get_locked();
        // Codes shown once that were waiting behind another question: asked again once the windows are covered.
        let mut requeue = Vec::new();
        if on {
            self.core.forget_typed();
            self.close_edit_conflict();
            if !self.app.global::<Api>().get_locked() {
                self.restoring.borrow_mut().take();
            }
            // A question asked before the lock isn't left for whoever comes next, nor answered after it. A
            // recovery code on screen stays, under the cover, until its own button: it is shown only once.
            let held = self.held_prompts();
            {
                let mut st = self.state.borrow_mut();
                st.prompt.retain(|win, _| held.contains(win));
                // A pasted text waiting to be looked at goes too (it may be a password or a key).
                st.paste_to.clear();
                for (win, waiting) in std::mem::take(&mut st.prompts_waiting) {
                    // A new recovery code already replaced the old one: it is never lost with the questions.
                    requeue.extend(waiting.into_iter().filter(|a| a.held).map(|a| (win, a)));
                }
            }
            // Out of the window while covered: nothing under the cover can be read, not even by a screen reader.
            for win in held {
                self.with_api(win, |a| {
                    let text = a.get_prompt_text();
                    if !text.is_empty() {
                        self.held_codes.borrow_mut().insert(win, Secret::new(text.to_string()));
                        a.set_prompt_text("".into());
                    }
                });
            }
        } else {
            let codes = std::mem::take(&mut *self.held_codes.borrow_mut());
            for (win, code) in codes {
                self.with_api(win, |a| a.set_prompt_text(code.expose().into()));
            }
        }
        let mode = self.lock_mode();
        let recovery = self.core.vault_rules().allow_recovery;
        let no_tray = !self.has_tray();
        if on && !self.api().get_locked() {
            // A Quit selected once under an earlier lock doesn't carry over.
            self.quit_armed.set(false);
            self.locks.set(self.locks.get().wrapping_add(1));
            // A PIN offered but not answered goes with the lock: offered again once the person is back.
            if self.pin_pending.replace(false) {
                self.pin_offered.set(false);
                self.pin_owed.set(true);
            }
            // So does a password manager being connected.
            self.manager_cancel();
        }
        self.each_window(|a| {
            // Already covered: an unlock under way keeps its state.
            let fresh = on && !a.get_locked();
            a.set_locked(on);
            if on && !(a.get_prompt_open() && a.get_prompt_held()) {
                a.set_prompt_open(false);
                a.set_prompt_text("".into());
            }
            if fresh {
                a.set_lock_mode(mode);
                a.set_lock_recovery(recovery);
                a.set_lock_busy(false);
                a.set_lock_problem("".into());
                a.set_lock_skip(false);
                a.set_lock_account(false);
                a.set_lock_quit(no_tray);
                a.set_lock_note("".into());
                a.set_lock_focus(0);
                // What the password managers' dialogs hold (a private key, a passphrase) goes with them.
                a.set_passbolt_open(false);
                a.set_passbolt_key("".into());
                a.set_bitwarden_open(false);
                a.set_paste_open(false);
                a.set_paste_text("".into());
                // Nothing half done is left for whoever comes next.
                a.set_palette_open(false);
                a.set_menu_open(false);
                a.set_share_open(false);
                a.set_raise_open(false);
                a.set_ai_full_open(false);
                // Asked again once the person is back: it must not take what is typed as the PIN.
                a.set_asking(false);
            }
        });
        if on {
            // The question before a profile went with the lock, and so did what it asked about.
            self.state.borrow_mut().ai_asking = None;
            // A host's password half typed isn't kept behind the cover; the rest of the form stays.
            let a = self.app.global::<Api>();
            let mut f = a.get_form();
            if !f.password.is_empty() {
                f.password = "".into();
                a.set_form(f);
            }
            // Nor does a password manager's dialog open by itself once the person is back.
            self.state.borrow_mut().manager_waiting = None;
        }
        if on {
            // What a script asks doesn't wait behind the cover: each question is answered as closed.
            with_ui(|ui| ui.scripts_locked());
        }
        // What isn't a terminal lets go of what it shows, and its pane's row of the picture it had.
        for c in self.contents_open() {
            c.locked(self, on);
            self.touch_pane(c.id());
        }
        // Covered now: each is kept out of the window until it is uncovered, or waits behind one that is.
        for (win, asked) in requeue {
            self.within(win, || self.ask_or_wait(asked));
        }
        if was_covered && !on {
            // The lock's field had the keyboard and is gone; a dialog or a terminal behind it takes it from here.
            self.app.invoke_take_keyboard();
            // The organisation's notice isn't shown over the lock, and goes with it: it is asked now.
            self.show_notice();
        }
    }
    /// Whether the person has to come back in first: the vault is locked, or the windows are covered (while the
    /// vault is checked, or once it can't be opened any more). Nothing gets past a covered window.
    pub fn is_locked(&self) -> bool {
        let locked = self.core.secrets.is_locked();
        let covered = self.app.global::<Api>().get_locked();
        if locked && !covered {
            // Its time was up before anyone noticed.
            self.core.lock();
            self.cover(true);
        }
        locked || covered
    }
    /// The main window's X: to the tray, or the end of the program, as the person chose. The first time, they
    /// are asked.
    pub fn close_main(self: &Rc<Self>) -> slint::CloseRequestResponse {
        use slint::CloseRequestResponse::{HideWindow, KeepWindowShown};
        // Closing the window with a notice that must be accepted still in it declines it.
        let a = self.app.global::<Api>();
        if a.get_prompt_open() && a.get_prompt_must() && !self.is_locked() {
            let _ = slint::quit_event_loop();
            return HideWindow;
        }
        let way = if self.has_tray() { self.core.settings.text("ui.close_to_tray") } else { "quit".into() };
        match way.as_str() {
            "tray" => HideWindow,
            // Nothing is asked of whoever is at a locked window: it only goes to the tray.
            "ask" if self.is_locked() => HideWindow,
            // Nor are running sessions ended from it: the window goes down instead ("Quit Shellglow" on the lock
            // screen ends them where the vault can't be opened here).
            _ if self.is_locked() && !self.closing_loses_nothing() => {
                self.app.window().set_minimized(true);
                KeepWindowShown
            }
            "ask" => {
                self.ask_about_tray(self.tray_answer_kept());
                KeepWindowShown
            }
            _ if self.may_quit() => {
                let _ = slint::quit_event_loop();
                HideWindow
            }
            _ => KeepWindowShown,
        }
    }
    /// Whether the answer to "close to the tray?" is kept: only the first time, when nobody has chosen yet. Once
    /// the person (or their organisation) picks Ask, it asks every time.
    pub fn tray_answer_kept(&self) -> bool {
        self.core.settings.get("ui.close_to_tray").origin == shellglow_policy::Origin::Default
    }
    /// Whether a tray is there to leave the window in, and to bring it back from.
    pub fn has_tray(&self) -> bool {
        self.tray.borrow().as_ref().is_some_and(crate::tray::Tray::is_there)
    }
    /// The desktop's tray came or went (Linux), or the menu bar took the item (macOS). Gone for good, nothing
    /// would bring a window left in it back, so it is shown again; a panel that only starts over is given the
    /// time to.
    #[cfg_attr(
        not(any(target_os = "linux", target_os = "macos")),
        allow(dead_code, reason = "elsewhere the tray is there from the start")
    )]
    pub fn tray_changed(self: &Rc<Self>) {
        self.reword_tray();
        if self.api().get_page() == "settings" {
            self.refresh_settings();
        }
        if !self.has_tray() {
            // Without a tray, the lock screen is the way to leave.
            if self.is_locked() {
                self.each_window(|a| a.set_lock_quit(true));
            }
            slint::Timer::single_shot(TRAY_BACK, || with_ui(|ui| ui.leave_lost_tray()));
        }
    }
    /// Show a window left in a tray that is no longer there.
    pub fn leave_lost_tray(&self) {
        if !self.has_tray() && !self.app.window().is_visible() {
            self.show_main();
        }
    }
    fn reword_tray(&self) {
        if let Some(t) = self.tray.borrow().as_ref() {
            t.reword(|word| self.say(word, "", ""));
        }
    }
    fn ask_about_tray(self: &Rc<Self>, keep: bool) {
        let word = |id: &str| self.say(id, "", "");
        self.prompt_with_other(
            &word("tray-title"),
            &word("tray-note"),
            &word("tray-keep"),
            &word("tray-close"),
            Box::new(move |ui, yes, text| {
                let other = text == OTHER;
                if !yes && !other {
                    return;
                }
                let way = if yes { "tray" } else { "quit" };
                if keep
                    && let Err(e) =
                        ui.core.change_setting("ui.close_to_tray", shellglow_policy::Value::Str(way.into()))
                {
                    ui.toast_error(&e);
                }
                if yes {
                    let _ = ui.app.window().hide();
                } else if ui.may_quit() {
                    let _ = slint::quit_event_loop();
                }
            }),
        );
    }
    /// Another start of Shellglow left this here and ended (ADR 0057), or this one was started with it. The window
    /// comes forward, unless it is to stay as it is, and does it, or first asks to be unlocked.
    pub fn handed(self: &Rc<Self>, handed: shellglow_core::instance::Handed) {
        if !handed.hidden {
            self.show_main();
        }
        if handed.updated {
            self.toast(&self.say("handed-updated", "", ""), 1);
        }
        if self.is_locked() {
            self.waiting.borrow_mut().push(handed.action);
        } else {
            self.in_main(|| crate::start_action(self, &handed.action));
        }
    }
    /// What the tray's menu asked for.
    pub fn tray_do(self: &Rc<Self>, what: &str) {
        let show = || {
            let _ = self.app.window().show();
            crate::raise(self.app.window());
        };
        // While locked the tray only shows the lock, locks, stops AI access or quits.
        if self.is_locked() && matches!(what, "new" | "palette") {
            return show();
        }
        match what {
            "show" => show(),
            "new" => {
                show();
                self.local_shell();
            }
            "palette" => {
                show();
                self.in_main(|| {
                    self.api().set_palette_open(true);
                    self.palette_search("");
                });
            }
            // Already locked: only the lock is shown, so nothing is asked behind it.
            "lock" if self.is_locked() => show(),
            "lock" => {
                // A master password may be asked for first: the window has to be there for that.
                if self.lock_asks() {
                    show();
                }
                self.action("lock");
            }
            "stop-ai" => self.ai_kill(),
            "quit" => {
                show();
                // Locked: what is running isn't ended from the tray at once; the lock screen asks to quit again.
                if self.is_locked() && !self.closing_loses_nothing() {
                    // Never in the middle of opening or writing the vault; chosen again, it quits.
                    if self.api().get_lock_busy() {
                        return;
                    }
                    if self.quit_armed.get() {
                        let _ = slint::quit_event_loop();
                        return;
                    }
                    self.quit_armed.set(true);
                    let problem = self.quit_again_words();
                    self.each_window(|a| {
                        a.set_lock_quit(true);
                        a.set_lock_problem(problem.as_str().into());
                    });
                } else if self.may_quit() {
                    let _ = slint::quit_event_loop();
                }
            }
            _ => {}
        }
    }
    /// An item of the macOS app menu (ADR 0067). Quit is the tray's, so Command-Q asks first when something would
    /// be lost, and the lock screen's rule holds. About and Settings bring up the main window, and go to their page
    /// only as its own keys would: not while locked, nor while a dialog or sheet covers it, whose work would be lost.
    pub fn app_menu(self: &Rc<Self>, what: &str) {
        let covered = self.app.global::<Api>().get_covered();
        match what {
            "quit" => self.tray_do("quit"),
            "about" | "settings" if !self.is_locked() && !covered => {
                self.tray_do("show");
                self.in_main(|| match what {
                    "about" => self.open_settings("about"),
                    _ => self.action("settings"),
                });
            }
            _ => self.tray_do("show"),
        }
    }
    /// Whether an installer that has to replace Shellglow may close it (ADR 0034). Not while anything would be lost,
    /// whatever the person chose for closing it themselves: then they are asked here.
    #[cfg_attr(not(windows), allow(dead_code, reason = "only Windows' installer asks"))]
    pub fn setup_may_close(self: &Rc<Self>) -> bool {
        let a = self.app.global::<Api>();
        // In the middle of opening or writing the vault.
        if a.get_lock_busy() {
            return false;
        }
        if !self.setup_loses(true) {
            return true;
        }
        // Nothing is asked of whoever is at a locked window.
        if self.is_locked() {
            return false;
        }
        // What isn't saved is asked about first, by itself: it can be saved, which nothing else here can.
        let panes = self.content_panes();
        let unsaved = self.unsaved_in(&panes);
        if unsaved.is_empty() {
            self.setup_ask();
            return false;
        }
        let (title, ..) = self.unsaved_question(&unsaved);
        if !self.is_asking(0, &title) {
            self.show_main();
            self.in_main(|| {
                self.ask_unsaved(&panes, |ui| {
                    // Saved or given up. The installer is waiting: the rest is asked about now.
                    if ui.setup_loses(false) {
                        ui.setup_ask();
                    } else {
                        let _ = slint::quit_event_loop();
                    }
                });
            });
        }
        false
    }
    /// Whether closing for an installer would end or lose something; `unsaved` leaves out what isn't saved,
    /// once the person has said what becomes of that.
    #[cfg_attr(not(windows), allow(dead_code, reason = "only Windows' installer asks"))]
    fn setup_loses(&self, unsaved: bool) -> bool {
        use shellglow_core::live::State;
        use shellglow_core::transfer::queue::JobState;
        let a = self.app.global::<Api>();
        let moving = |s: JobState| {
            matches!(s, JobState::Preparing | JobState::Running | JobState::Verifying | JobState::Finalising)
        };
        !self.activity_with(unsaved).is_empty()
            || self.core.sessions().iter().any(|s| s.state() == State::Ready)
            || self.core.transfers.jobs().iter().any(|j| moving(j.state))
            || self.core.servers.any_running()
            || a.get_sheet_open()
            || a.get_import_step() > 0
    }
    /// Asks whether Shellglow may close for an installer, once however often the installer tries.
    #[cfg_attr(not(windows), allow(dead_code, reason = "only Windows' installer asks"))]
    fn setup_ask(self: &Rc<Self>) {
        let a = self.app.global::<Api>();
        let title = self.say("quit-title", "", "");
        if !(a.get_prompt_open() && a.get_prompt_title() == title.as_str()) {
            self.show_main();
            self.in_main(|| {
                let then: Then = Box::new(|_, yes, _| {
                    if yes {
                        let _ = slint::quit_event_loop();
                    }
                });
                self.prompt(
                    &title,
                    &self.say("setup-text", "", ""),
                    None,
                    &self.say("close", "", ""),
                    true,
                    then,
                );
            });
        }
    }
    /// Open a file with the system's own program. Programs aren't started, only looked into.
    pub fn open_file(&self, path: &std::path::Path) {
        // In a Flatpak the computer is asked which programs it has, which can take a moment: not on the window.
        if shellglow_osbind::host::sandboxed() {
            let path = path.to_path_buf();
            let work =
                async move { tokio::task::spawn_blocking(move || crate::outside::open_file(&path)).await };
            return self.spawn(work, |ui, r| {
                if let Ok(Err(e)) = r {
                    ui.file_not_opened(e);
                }
            });
        }
        if let Err(e) = crate::outside::open_file(path) {
            self.file_not_opened(e);
        }
    }

    /// Say why a file wasn't opened. A program is not started by opening it, and is offered for editing
    /// instead; wanting an editor and finding none is something else.
    pub(crate) fn file_not_opened(&self, e: Error) {
        match e {
            Error::Unsupported(name) if !crate::outside::no_editor(&name) => {
                self.toast(&self.say("edit-program", &name, ""), 1)
            }
            e => self.toast_error(&e),
        }
    }
    /// Do something in one window, then go back to the one before.
    pub fn within<T>(&self, win: u32, f: impl FnOnce() -> T) -> T {
        let before = self.win.replace(win);
        let r = f();
        self.win.set(before);
        r
    }
    /// Words in the person's language, and in this system's terms (a Mac's tray is the menu bar).
    pub fn say(&self, id: &str, a: &str, b: &str) -> String {
        let id = crate::tray::word(id);
        self.app.global::<Words>().invoke_say(id.into(), a.into(), b.into()).into()
    }
    /// An engine error, in the person's language where the kind is known.
    pub fn explain(&self, e: &Error) -> String {
        if let Some((id, a)) = crate::outside::words(e) {
            return self.say(id, a, "");
        }
        if let shellglow_core::Error::Vault(v) = e {
            return self.vault_words(v);
        }
        let t = e.to_string();
        let rest = |p: &str| t.strip_prefix(p).unwrap_or(&t).to_string();
        match e {
            Error::Auth(m) => self.sign_in_words(m),
            Error::Connect(_) => {
                self.say("fail-connect", &self.connect_words(&rest("could not connect: ")), "")
            }
            Error::Denied(_) => self.say("fail-denied", &shellglow_core::words::plain(e), ""),
            _ => self.say("fail", &shellglow_core::words::plain(e), ""),
        }
    }
    /// Why a sign-in failed, in the person's language where the engine's words for it are known.
    pub fn sign_in_words(&self, why: &str) -> String {
        shellglow_core::session::refused::translated(why).unwrap_or_else(|| self.say("fail-auth", why, ""))
    }
    /// Why a connection couldn't be made, in the person's language where the engine's words for it are known.
    pub fn connect_words(&self, why: &str) -> String {
        match why.strip_suffix(shellglow_core::session::ssh::NOT_ANSWERING) {
            Some(host) if !host.is_empty() => self.say("not-answering", host, ""),
            _ => why.to_string(),
        }
    }
    /// Where an AI program's download left something, in the person's language.
    pub fn left_words(&self, partial: bool, at: &std::path::Path) -> String {
        let words = if partial { "left-partial" } else { "left-beside" };
        self.say(words, &at.display().to_string(), "")
    }
    /// Says where something was left. It stays until the person closes it, with a button that opens the folder
    /// it is in: whoever was away when it came still finds it, and the place, which may be written nowhere else.
    fn left_behind(&self, partial: bool, at: &std::path::Path) {
        let words = self.left_words(partial, at);
        let kept = format!("{KEPT}{}", at.display());
        let n = self.toast_with(&words, 1, &self.say("open-folder", "", ""), &kept);
        let folder = at.parent().unwrap_or(at).to_path_buf();
        self.state.borrow_mut().kept_folders.insert(n, folder);
    }

    /// Shows a warning for as long as `on`: once, however often it is said, and gone when it no longer holds.
    fn warn_while(&self, about: &str, words: &str, on: bool) {
        let id = format!("{WHILE}{about}");
        let shown = self.state.borrow().toasts.iter().find(|t| t.4 == id).map(|t| t.0);
        match (on, shown) {
            (true, None) => {
                self.toast_with(&self.say(words, "", ""), 1, "", &id);
            }
            (false, Some(n)) => self.close_toast(n),
            _ => {}
        }
    }

    /// Begin a run of some kind of work; older ones don't count any more.
    pub fn begin_run(&self, kind: &'static str) -> u32 {
        let mut runs = self.runs.borrow_mut();
        let n = runs.entry(kind).or_insert(0);
        *n = n.wrapping_add(1);
        *n
    }
    pub fn is_newest(&self, kind: &'static str, run: u32) -> bool {
        self.runs.borrow().get(kind) == Some(&run)
    }

    /// Run work off this thread, then come back with the result.
    pub fn spawn<T: Send + 'static>(
        &self,
        work: impl Future<Output = T> + Send + 'static,
        then: impl FnOnce(&Rc<Ui>, T) + Send + 'static,
    ) {
        self.spawn_for(work, false, then);
    }
    /// The same for work whose result someone must take (a server that listens now): when the window that asked
    /// has closed meanwhile, the main one takes it.
    pub fn spawn_kept<T: Send + 'static>(
        &self,
        work: impl Future<Output = T> + Send + 'static,
        then: impl FnOnce(&Rc<Ui>, T) + Send + 'static,
    ) {
        self.spawn_for(work, true, then);
    }
    fn spawn_for<T: Send + 'static>(
        &self,
        work: impl Future<Output = T> + Send + 'static,
        kept: bool,
        then: impl FnOnce(&Rc<Ui>, T) + Send + 'static,
    ) {
        // The answer belongs to the window that asked.
        let win = self.win.get();
        self.core.runtime.spawn(async move {
            let r = work.await;
            let _ = slint::invoke_from_event_loop(move || {
                with_ui(|ui| {
                    // A window that closed meanwhile has no one to tell: its answer would land in the main one.
                    let gone = win != 0 && !ui.wins.borrow().contains_key(&win);
                    if gone && !kept {
                        return;
                    }
                    ui.within(if gone { 0 } else { win }, || then(ui, r));
                })
            });
        });
    }
    /// [`Ui::spawn`], showing a failure as a toast.
    pub fn attempt<T: Send + 'static>(
        &self,
        work: impl Future<Output = Result<T>> + Send + 'static,
        then: impl FnOnce(&Rc<Ui>, T) + Send + 'static,
    ) {
        self.spawn(work, move |ui, r| match r {
            Ok(v) => then(ui, v),
            Err(Error::Cancelled) => {}
            Err(e) => ui.toast_error(&e),
        });
    }

    // ---- toasts ----

    pub fn toast(&self, text: &str, kind: i32) {
        self.toast_with(text, kind, "", "");
    }
    pub fn toast_error(&self, e: &Error) {
        // Not only what is missing: the way to it.
        if matches!(e, Error::Denied(why) if why == shellglow_core::engine::NO_VAULT) {
            let (text, set_up) = (self.say("no-vault", "", ""), self.say("set-up", "", ""));
            self.toast_with(&text, 1, &set_up, "vault:make");
            return;
        }
        self.toast(&self.explain(e), 2);
    }
    /// Says what was done, with a button to undo it. `change` is the number the change itself returned: another
    /// may have been saved by the time this is shown. Without one there is nothing to undo.
    pub fn toast_undo(&self, text: &str, change: Option<u64>) {
        let Some(n) = change else { return self.toast(text, 0) };
        self.toast_with(text, 0, &self.say("undo", "", ""), &format!("undo:{n}"));
    }
    pub fn toast_with(&self, text: &str, kind: i32, action: &str, id: &str) -> i32 {
        let n = {
            let mut s = self.state.borrow_mut();
            s.next += 1;
            let n = s.next;
            s.toasts.push((n, text.into(), kind, action.into(), id.into()));
            // The newest four of those that go by themselves; one that stays makes no room for another.
            let passing = s.toasts.iter().filter(|t| !stays(&t.4)).count();
            let mut extra = passing.saturating_sub(4);
            s.toasts.retain(|t| {
                let goes = extra > 0 && !stays(&t.4);
                extra -= usize::from(goes);
                !goes
            });
            // What a message offered goes with it.
            let State { toasts, cd_offers, .. } = &mut *s;
            cd_offers.retain(|offer, _| toasts.iter().any(|t| t.0 == *offer));
            n
        };
        self.show_toasts();
        // Behind the lock screen no one reads it: it is timed once the person is back.
        if !self.api().get_locked() && !stays(id) {
            Self::time_toast(n, kind);
        }
        n
    }
    fn time_toast(n: i32, kind: i32) {
        let secs = if kind == 2 { 9 } else { 5 };
        slint::Timer::single_shot(std::time::Duration::from_secs(secs), move || {
            with_ui(|ui| ui.close_toast(n));
        });
    }
    /// The messages shown while the window was locked start their time now. Not those that stay.
    pub fn time_toasts(&self) {
        for (n, _, kind, _, id) in &self.state.borrow().toasts {
            if !stays(id) {
                Self::time_toast(*n, *kind);
            }
        }
    }
    fn show_toasts(&self) {
        let rows = self
            .state
            .borrow()
            .toasts
            .iter()
            .map(|(id, text, kind, action, _)| ToastRow {
                id: *id,
                text: text.into(),
                kind: *kind,
                action: action.into(),
            })
            .collect();
        let rows: Vec<ToastRow> = rows;
        self.each_window(|a| a.set_toasts(model(rows.clone())));
    }
    pub fn close_toast(&self, id: i32) {
        {
            let mut s = self.state.borrow_mut();
            s.toasts.retain(|t| t.0 != id);
            s.kept_folders.remove(&id);
            s.cd_offers.remove(&id);
        }
        self.show_toasts();
    }
    pub fn toast_action(self: &Rc<Self>, id: i32) {
        let what = self.state.borrow().toasts.iter().find(|t| t.0 == id).map(|t| t.4.clone());
        let cd_offer = self.state.borrow_mut().cd_offers.remove(&id);
        let folder = self.state.borrow().kept_folders.get(&id).cloned();
        if let Some(folder) = folder {
            // It stays, place and all, until the person closes it: the folder may not open.
            if let Err(e) = crate::outside::open_folder(&folder) {
                self.toast_error(&e);
            }
            return;
        }
        self.close_toast(id);
        if let Some(to) = cd_offer {
            return self.cd_send(to, shellglow_core::session::cd::How::Type);
        }
        if let Some(text) = what.as_deref().and_then(|w| w.strip_prefix("copy:")) {
            return self.copy(text);
        }
        if what.as_deref().is_some_and(Self::is_quit_wait) {
            return self.stop_quit_wait();
        }
        if let Some(id) = what.as_deref().and_then(|w| w.strip_prefix("grant:")) {
            return self.grant_back(id);
        }
        if let Some(program) = what.as_deref().and_then(|w| w.strip_prefix(crate::hands::RESUME)) {
            return self.ai_resume(Some(program).filter(|p| !p.is_empty()));
        }
        if let Some(raised) = what.as_deref().and_then(|w| w.strip_prefix(crate::autonomy::LOWER)) {
            return self.ai_end_raised(raised);
        }
        if what.as_deref() == Some("vault:make") {
            return self.setup_vault(crate::vault::After::Nothing);
        }
        if what.as_deref() == Some("transfers:show") {
            return self.in_main(|| {
                self.api().set_page("files".into());
                self.refresh_places();
            });
        }
        if what.as_deref() == Some("crashes:") {
            let folder = self.core.profile().join(shellglow_core::crash::FOLDER);
            if let Err(e) = crate::outside::open_folder(&folder) {
                self.toast_error(&e);
            }
            return;
        }
        if let Some(n) = what.as_deref().and_then(|w| w.strip_prefix("undo:")).and_then(|n| n.parse().ok()) {
            match self.core.undo(n) {
                Ok(_) => self.toast(&self.say("undone", "", ""), 0),
                Err(e) => self.toast_error(&e),
            }
        }
    }

    // ---- small questions ----

    /// Ask with two ways forward besides Cancel. The second one answers `(false, OTHER)`.
    pub fn prompt_with_other(&self, title: &str, note: &str, yes: &str, other: &str, then: Then) {
        self.ask_or_wait(Asked {
            title: title.into(),
            note: note.into(),
            field: None,
            yes: yes.into(),
            danger: false,
            other: Some(other.into()),
            secret: false,
            held: false,
            bad: false,
            mono: false,
            must: false,
            closing: None,
            then,
        });
    }
    pub fn prompt_other(self: &Rc<Self>) {
        self.api().set_prompt_open(false);
        let then = self.state.borrow_mut().prompt.remove(&self.win.get());
        if let Some((_, f)) = then {
            f(self, false, OTHER.into());
        }
        self.next_prompt();
        // A question held back while it was open (it waits again for a prompt that comes next).
        self.show_question();
    }
    /// Ask before something closes. With `lose`, a yes saves it first, and `lose` is the button that closes it
    /// without; that one answers `(false, OTHER)`.
    pub fn prompt_closing(
        &self,
        closing: Option<ToClose>,
        title: &str,
        note: &str,
        yes: &str,
        lose: Option<&str>,
        then: Then,
    ) {
        self.ask_or_wait(Asked {
            title: title.into(),
            note: note.into(),
            field: None,
            yes: yes.into(),
            danger: lose.is_none(),
            other: lose.map(String::from),
            secret: false,
            held: false,
            bad: false,
            mono: false,
            must: false,
            closing,
            then,
        });
    }
    /// Whether the window being worked in asks about closing this already, on screen or behind another question.
    pub fn is_asking_to_close(&self, close: &ToClose) -> bool {
        let win = self.win.get();
        let st = self.state.borrow();
        let shown = st.prompt.get(&win).and_then(|(closing, _)| closing.as_ref());
        let waiting = st.prompts_waiting.get(&win).into_iter().flatten().filter_map(|a| a.closing.as_ref());
        shown.into_iter().chain(waiting).any(|c| c.same(close))
    }
    /// Ask for a line of text, or a yes.
    pub fn prompt(&self, title: &str, note: &str, field: Option<&str>, yes: &str, danger: bool, then: Then) {
        self.ask_or_wait(Asked {
            title: title.into(),
            note: note.into(),
            field: field.map(String::from),
            yes: yes.into(),
            danger,
            other: None,
            secret: false,
            held: false,
            bad: false,
            mono: false,
            must: false,
            closing: None,
            then,
        });
    }
    /// Show something to copy that is shown only once (a recovery code): only its button closes it.
    pub fn prompt_code(&self, title: &str, note: &str, code: &str, yes: &str, then: Then) {
        self.ask_or_wait(Asked {
            title: title.into(),
            note: note.into(),
            field: Some(code.into()),
            yes: yes.into(),
            danger: false,
            other: None,
            secret: false,
            held: true,
            bad: false,
            mono: false,
            must: false,
            closing: None,
            then,
        });
    }
    /// Ask for something not to be shown while typed (a PIN).
    pub fn prompt_secret(&self, title: &str, note: &str, yes: &str, then: Then) {
        self.ask_or_wait(Asked {
            title: title.into(),
            note: note.into(),
            field: Some(String::new()),
            yes: yes.into(),
            danger: false,
            other: None,
            secret: true,
            held: false,
            bad: false,
            mono: false,
            must: false,
            closing: None,
            then,
        });
    }
    /// Ask again for something typed, saying what was wrong with the last try.
    pub fn prompt_again(&self, title: &str, problem: &str, secret: bool, yes: &str, then: Then) {
        self.ask_or_wait(Asked {
            title: title.into(),
            note: problem.into(),
            field: Some(String::new()),
            yes: yes.into(),
            danger: false,
            other: None,
            secret,
            held: false,
            bad: true,
            mono: false,
            must: false,
            closing: None,
            then,
        });
    }
    /// Ask for a recovery code: shown while typed, in letters told apart easily; with \`problem\`, asked again.
    pub fn prompt_code_entry(&self, title: &str, note: &str, problem: bool, yes: &str, then: Then) {
        self.ask_or_wait(Asked {
            title: title.into(),
            note: note.into(),
            field: Some(String::new()),
            yes: yes.into(),
            danger: false,
            other: None,
            secret: false,
            held: false,
            bad: problem,
            mono: true,
            must: false,
            closing: None,
            then,
        });
    }
    /// One question at a time in a window: a second waits for the first to be answered.
    /// Whether a question with this title is on screen in that window, or waits there behind another.
    pub fn is_asking(&self, win: u32, title: &str) -> bool {
        let shown = self.within(win, || {
            let a = self.api();
            a.get_prompt_open() && a.get_prompt_title() == title
        });
        shown
            || self
                .state
                .borrow()
                .prompts_waiting
                .get(&win)
                .is_some_and(|q| q.iter().any(|x| x.title == title))
    }
    fn ask_or_wait(&self, asked: Asked) {
        let win = self.win.get();
        // Before the state is borrowed: the check may cover the windows, which changes it.
        let locked = self.is_locked();
        // Covered meanwhile (slow work came back after a lock): nothing is asked behind the cover; a code shown
        // once waits there, out of the window, until it is uncovered.
        if locked && !asked.held {
            return;
        }
        let mut st = self.state.borrow_mut();
        if st.prompt.contains_key(&win) {
            st.prompts_waiting.entry(win).or_default().push_back(asked);
            return;
        }
        st.prompt.insert(win, (asked.closing, asked.then));
        drop(st);
        self.show_prompt(&asked.title, &asked.note, asked.field.as_deref(), &asked.yes, asked.danger);
        if locked {
            let a = self.api();
            self.held_codes.borrow_mut().insert(win, Secret::new(a.get_prompt_text().to_string()));
            a.set_prompt_text("".into());
        }
        let a = self.api();
        a.set_prompt_other(asked.other.unwrap_or_default().into());
        a.set_prompt_secret(asked.secret);
        a.set_prompt_held(asked.held);
        a.set_prompt_bad(asked.bad);
        a.set_prompt_mono(asked.mono);
        a.set_prompt_must(asked.must);
    }
    /// The question that waited, if any.
    fn next_prompt(&self) {
        let win = self.win.get();
        let next = self.state.borrow_mut().prompts_waiting.get_mut(&win).and_then(|q| q.pop_front());
        if let Some(asked) = next {
            self.ask_or_wait(asked);
        }
    }
    fn show_prompt(&self, title: &str, note: &str, field: Option<&str>, yes: &str, danger: bool) {
        let a = self.api();
        a.set_prompt_title(title.into());
        a.set_prompt_note(note.into());
        a.set_prompt_field(field.is_some());
        a.set_prompt_secret(false);
        a.set_prompt_other("".into());
        a.set_prompt_held(false);
        a.set_prompt_bad(false);
        a.set_prompt_mono(false);
        a.set_prompt_must(false);
        a.set_prompt_text(field.unwrap_or("").into());
        a.set_prompt_yes(yes.into());
        a.set_prompt_danger(danger);
        a.set_prompt_open(true);
    }
    /// The code shown once, copied for a password manager: kept out of the clipboard's history, and off the
    /// clipboard again in a minute.
    pub fn prompt_copy(&self) {
        let a = self.api();
        if !a.get_prompt_open() || !a.get_prompt_held() || self.is_locked() {
            return;
        }
        let code = Secret::new(a.get_prompt_text().to_string());
        if crate::outside::set_secret_clipboard(code.expose(), std::time::Duration::from_secs(60)) {
            self.toast(&self.say("copied-for-a-minute", "", ""), 0);
        }
    }
    pub fn prompt_done(self: &Rc<Self>, yes: bool) {
        // What was only shown (a recovery code) isn't copied anywhere on its way out.
        let text: String =
            if self.api().get_prompt_held() { String::new() } else { self.api().get_prompt_text().into() };
        self.api().set_prompt_open(false);
        self.api().set_prompt_text("".into());
        let then = self.state.borrow_mut().prompt.remove(&self.win.get());
        if let Some((_, f)) = then {
            f(self, yes, text);
        }
        self.next_prompt();
        // A question held back while it was open (it waits again for a prompt that comes next).
        self.show_question();
    }

    // ---- look ----

    /// Apply colours, size, motion and language.
    pub fn dress(&self) {
        let dark = crate::system_is_dark(&self.app);
        self.dress_one(self.app.global::<Theme>(), Some(self.app.global::<Api>()), dark);
        for w in self.wins.borrow().values() {
            self.dress_one(w.global::<Theme>(), Some(w.global::<Api>()), dark);
        }
        self.dress_help(dark);
        self.show_key_hints();
        self.reword_tray();
        // What documents drew is theirs to draw again in the new colours.
        self.recolour_documents();
    }
    /// Ask the system again what the person wants of it: at start, and each time a window comes back to the
    /// front, which it does after its settings were changed. Off the window's thread.
    /// Once at a time: a window that comes to the front while the answer is on its way doesn't ask again.
    pub fn ask_system_looks(&self) {
        if !self.looks_ready.get() || self.looks_asked.replace(true) {
            return;
        }
        self.spawn(
            async { tokio::task::spawn_blocking(shellglow_osbind::system_looks).await },
            |ui, looks| {
                ui.looks_asked.set(false);
                if let Ok(looks) = looks {
                    ui.system_looks_are(looks);
                }
            },
        );
    }
    /// What the system is set to now. Only a change dresses the windows again.
    pub fn system_looks_are(&self, looks: shellglow_osbind::SystemLooks) {
        if self.system_looks.replace(looks) == looks {
            return;
        }
        self.dress();
        if self.api().get_page() == "settings" {
            self.refresh_settings();
        }
    }
    /// Dress one window: its look, and, for those that have one, what the bar shows.
    pub fn dress_one(&self, t: Theme<'_>, api: Option<Api<'_>>, dark: bool) {
        let s = &self.core.settings;
        t.set_look(match s.text("ui.theme").as_str() {
            "light" => Look::Light,
            "high_contrast" => Look::Contrast,
            "auto" if !dark => Look::Light,
            _ => Look::Dark,
        });
        t.set_scale(self.dpi.get() * (s.int("ui.text_scale_percent").clamp(80, 200) as f32) / 100.0);
        let system = self.system_looks.get();
        t.set_still(s.bool("ui.reduced_motion") || system.less_motion);
        t.set_solid(s.bool("ui.reduced_transparency") || system.less_transparency);
        t.set_has_brand(false);
        if let Some(accent) = readable(s.accent().as_str(), t.get_look()) {
            t.set_brand(accent);
            t.set_has_brand(true);
        }
        let spoken = language(&s.text("ui.language"));
        // Tests each have a window of their own, and run side by side: the words said outside the window are
        // one language for the whole process, so they are left alone there.
        #[cfg(not(test))]
        shellglow_core::words::use_language(&spoken);
        let _ = slint::select_bundled_translation(&spoken);
        let Some(a) = api else { return };
        a.set_company(one_line(&s.text("branding.company_name"), 80).into());
        a.set_company_logo(self.picture("branding.logo_path"));
        a.set_about_logo(self.picture("branding.about_logo_path"));
        a.set_splash_logo(self.picture("branding.splash_logo_path"));
        a.set_title_suffix(one_line(&s.text("branding.window_title_suffix"), 80).into());
        a.set_helpdesk_name(one_line(&s.text("branding.helpdesk_name"), 80).into());
        a.set_helpdesk_phone(one_line(&s.text("branding.helpdesk_phone"), 40).into());
        let email = s.text("branding.helpdesk_email");
        // Only an address: nothing that would add a subject, a copy or a body to the message.
        let plain = email.contains('@')
            && email.len() <= 200
            && !email.chars().any(|c| c.is_whitespace() || c.is_control() || "?&#%<>\"\\".contains(c));
        a.set_helpdesk_email(if plain { email.as_str() } else { "" }.into());
        let url = s.text("branding.support_url");
        a.set_helpdesk_url(if url.starts_with("https://") { url.as_str() } else { "" }.into());
        a.set_welcome(s.text("branding.welcome_message").chars().take(1000).collect::<String>().into());
        let docs: Vec<crate::PlainRow> = s
            .list("branding.docs_links")
            .iter()
            .filter_map(|entry| {
                let (label, link) = entry.split_once('|')?;
                let (label, link) = (one_line(label, 60), link.trim());
                let fine = link.starts_with("https://")
                    && !link.chars().any(|c| c.is_whitespace() || c.is_control());
                (fine && !label.is_empty()).then(|| crate::PlainRow {
                    id: link.into(),
                    title: label.into(),
                    ..Default::default()
                })
            })
            .take(12)
            .collect();
        a.set_docs(model(docs));
        a.set_forwards_off(!s.bool("forwarding.enabled"));
        a.set_snippets_off(!s.bool("snippets.enabled"));
        a.set_macros_off(!s.bool("macros.enabled"));
        a.set_record_locked(!self.core.may_record());
        a.set_sftp_off(self.sftp_off());
        a.set_ai_on(s.bool("ai_access.enabled"));
        a.set_ai_state(self.say(if s.bool("ai_access.enabled") { "ai-on" } else { "ai-off" }, "", "").into());
    }

    /// Whether files on SSH hosts can't be opened here: turned off, or not among the allowed protocols.
    pub fn sftp_off(&self) -> bool {
        self.core.allowed(Protocol::Sftp).is_err()
    }
    /// Says why something the organisation turned off can't be used.
    pub fn say_off(&self, feature: &str) {
        self.toast(&self.say("turned-off", feature, ""), 1);
    }

    /// A branding picture by its policy key: the kept copy, read once (ADR 0005 B2). Empty when there is none.
    fn picture(&self, key: &str) -> slint::Image {
        let Some(path) = self.core.branding_picture(key) else { return slint::Image::default() };
        if let Some(i) = self.logo.borrow().get(&path) {
            return i.clone();
        }
        let read = slint::Image::load_from_path(&path).unwrap_or_default();
        self.logo.borrow_mut().insert(path, read.clone());
        read
    }

    /// At start: the organisation's start-up logo for a moment, its notice, its welcome, and fetching the
    /// branding pictures in the background (ADR 0005 B1, B2). Nothing here waits for a network.
    pub fn brand_start(self: &Rc<Self>) {
        if self.api().get_splash_logo().size().width > 0 {
            self.api().set_splash_shown(true);
            slint::Timer::single_shot(std::time::Duration::from_millis(1500), || {
                with_ui(|ui| ui.api().set_splash_shown(false));
            });
        }
        self.core.fetch_branding();
        self.core.fetch_managed();
        self.notice_due.set(true);
        self.show_notice();
        let welcome = self.core.settings.text("branding.welcome_message");
        if !welcome.trim().is_empty() {
            self.toast(&welcome.chars().take(1000).collect::<String>(), 0);
        }
    }

    /// The organisation's notice, until it is answered once in this run. A locked window shows it when it opens.
    fn show_notice(&self) {
        if !self.notice_due.get() || self.is_locked() {
            return;
        }
        let s = &self.core.settings;
        let banner = s.text("branding.login_banner");
        if banner.trim().is_empty() {
            return;
        }
        let must = s.bool("branding.notice_must_accept");
        let then: Then = Box::new(move |ui, agreed, _| {
            ui.notice_due.set(false);
            // Declining a notice that must be accepted closes Shellglow.
            if must && !agreed {
                let _ = slint::quit_event_loop();
            }
        });
        self.within(0, || {
            self.ask_or_wait(Asked {
                title: self.say("notice-title", "", ""),
                note: banner,
                field: None,
                yes: self.say(if must { "accept" } else { "ok" }, "", ""),
                danger: false,
                other: None,
                secret: false,
                held: false,
                bad: false,
                mono: false,
                must,
                closing: None,
                then,
            });
        });
    }

    // ---- hosts ----

    /// Only hosts' sessions, or whether they answer, changed: their marks are touched, the lists stay as they
    /// are. With "Hide offline" on, a host that went offline or came back shows the lists again.
    pub fn refresh_live(&self) {
        let dots = self.host_dots();
        let a = self.api();
        let cache = self.host_cache();
        let (rows, hidden) = self.host_rows(&self.host_filter(), &cache, &dots);
        a.set_reach_on(self.core.checks_on());
        a.set_hide_offline(self.hide_offline());
        a.set_hidden_offline(i32::try_from(hidden).unwrap_or(i32::MAX));
        let hosts = a.get_hosts();
        let same = hosts.row_count() == rows.len()
            && rows.iter().enumerate().all(|(i, r)| hosts.row_data(i).is_some_and(|o| o.id == r.id));
        if same {
            for (i, r) in rows.into_iter().enumerate() {
                if hosts.row_data(i).is_some_and(|o| o != r) {
                    hosts.set_row_data(i, r);
                }
            }
        } else {
            // A host left out by "Hide offline" went, or came back.
            a.set_hosts(model(rows));
        }
        let local = a.get_local_hosts();
        for i in 0..local.row_count() {
            let Some(mut r) = local.row_data(i) else { continue };
            let state = dots.get(r.id.as_str()).copied().unwrap_or(-1);
            if r.state != state {
                r.state = state;
                local.set_row_data(i, r);
            }
        }
    }
    /// What the hosts list is filtered and sorted by now.
    fn host_filter(&self) -> Filter {
        let a = self.api();
        let st = self.state.borrow();
        Filter {
            text: a.get_host_search().into(),
            tags: st.tags.clone(),
            group: st.group.clone(),
            arrange: match a.get_host_sort() {
                1 => Arrange::Recent,
                2 => Arrange::Address,
                _ => Arrange::Name,
            },
            hide_grouped: self.core.settings.bool(HIDE_GROUPED),
        }
    }
    /// The host cards as filtered, and how many offline ones "Hide offline" left out.
    fn host_rows(
        &self,
        filter: &Filter,
        cache: &HostCache,
        dots: &HashMap<Id, i32>,
    ) -> (Vec<HostRow>, usize) {
        let hide = self.hide_offline();
        let mut hidden = 0;
        let rows = hosts::find(filter, &cache.hosts, &cache.groups)
            .into_iter()
            .filter(|h| !shellglow_core::import::is_hidden(h))
            .filter_map(|h| {
                let (reach, note) = self.reach_of(h, &cache.groups);
                if !crate::dots::shown(reach, hide) {
                    hidden += 1;
                    return None;
                }
                Some(HostRow {
                    id: h.id.as_str().into(),
                    title: h.label.as_str().into(),
                    detail: detail(self, h, &cache.groups).into(),
                    icon: icon(h.protocol).into(),
                    tone: h.color.as_str().into(),
                    state: dots.get(&h.id).copied().unwrap_or(-1),
                    reach,
                    reach_note: note.into(),
                    favorite: h.favorite,
                    tags: h.tags.join(", ").into(),
                    group: cache.groups.path(h.group.as_deref()).into(),
                })
            })
            .collect();
        (rows, hidden)
    }
    /// Each host's dot, from the states of its sessions: the same numbers their tabs show.
    fn host_dots(&self) -> HashMap<Id, i32> {
        let mut by: HashMap<Id, Vec<shellglow_core::live::State>> = HashMap::new();
        for s in self.core.sessions() {
            if let Some(h) = &s.host {
                by.entry(h.clone()).or_default().push(s.state());
            }
        }
        by.into_iter().map(|(h, states)| (h, crate::dots::host_dot(states))).collect()
    }
    /// Whether "Hide offline" leaves hosts out now.
    fn hide_offline(&self) -> bool {
        self.core.checks_on() && self.core.settings.bool(shellglow_core::engine::HIDE_OFFLINE)
    }
    /// "Hide offline" on the Hosts page, remembered.
    pub fn set_hide_offline(&self, on: bool) {
        let key = shellglow_core::engine::HIDE_OFFLINE;
        if let Err(e) = self.core.settings.set(key, shellglow_policy::Value::Bool(on)) {
            self.toast_error(&e);
        }
        self.show_hosts();
    }
    /// "Hide grouped" on the Hosts page, remembered: hosts in a group show only inside it.
    pub fn set_hide_grouped(&self, on: bool) {
        if let Err(e) = self.core.settings.set(HIDE_GROUPED, shellglow_policy::Value::Bool(on)) {
            self.toast_error(&e);
        }
        self.show_hosts();
    }
    /// A host carried onto a group (`""`: the top level, in no group) goes into it, with Undo.
    pub fn move_host(&self, id: &str, group: &str) {
        let Some(mut h) = self.core.host(id) else { return };
        let to = (!group.is_empty()).then(|| group.to_string());
        if h.group == to {
            return;
        }
        let place = match &to {
            Some(g) => hosts::path(Some(g), &self.host_cache().groups),
            None => String::new(),
        };
        h.group = to;
        let name = h.label.clone();
        // The organisation's hosts and groups are refused here, as everywhere (ADR 0004 M4).
        match self.core.save_host_undoable(h) {
            Ok((_, change)) => {
                let said = if place.is_empty() {
                    self.say("moved-out", &name, "")
                } else {
                    self.say("moved-in", &name, &place)
                };
                self.toast_undo(&said, change);
                self.refresh_hosts();
            }
            Err(e) => self.toast_error(&e),
        }
    }
    /// Whether a host answers (0 unknown, 1 online, 2 offline), and its last check in words.
    fn reach_of(&self, h: &Host, groups: &impl hosts::Groups) -> (i32, String) {
        use shellglow_core::online::{Found, Reach};
        // On this computer: whether its program is there, not a check over the network.
        if let Some(r) = self.core.local_reach(h) {
            let note = if r == Reach::Offline { self.say("local-missing", "", "") } else { String::new() };
            return (crate::dots::local_number(r), note);
        }
        let seen = self.core.host_reach(&h.id);
        let n = crate::dots::reach_number(seen);
        let Some((found, at)) = seen.and_then(|s| s.last) else { return (n, String::new()) };
        let port = shellglow_core::online::target(h, &hosts::effective(h, groups)).map_or(0, |(_, p)| p);
        let why = match found {
            Found::Refused => self.say("why-refused", &port.to_string(), ""),
            Found::Silent => self.say("why-silent", &port.to_string(), ""),
            Found::NoName => self.say("why-no-name", "", ""),
            Found::NoRoute => self.say("why-no-route", "", ""),
            Found::Answered | Found::Unsure => String::new(),
        };
        let when = self.when(at);
        let note = match seen.map(|s| (s.reach, s.doubt)) {
            Some((Reach::Offline, _)) => self.say("reach-offline", &why, &when),
            Some((_, true)) => self.say("reach-doubt", &why, &when),
            Some((Reach::Online, false)) => self.say("reach-online", &when, ""),
            _ => String::new(),
        };
        (n, note)
    }
    /// Whether hosts answer changed: shown a moment later, once for a round of checks.
    pub fn reach_changed_soon(&self) {
        let run = self.begin_run("reach");
        slint::Timer::single_shot(std::time::Duration::from_millis(300), move || {
            with_ui(|ui| {
                if ui.is_newest("reach", run) {
                    ui.within(0, || ui.refresh_live());
                }
            });
        });
    }
    /// Read the hosts anew and show them.
    pub fn refresh_hosts(&self) {
        self.host_cache.borrow_mut().take();
        // An open palette finds what was just saved too.
        if let Ok(mut st) = self.state.try_borrow_mut() {
            st.palette_items = None;
        }
        self.labels.borrow_mut().clear();
        self.options.borrow_mut().clear();
        self.follow_hosts();
        self.show_hosts();
    }
    /// The hosts, groups, history and shells, read once until something is saved.
    pub fn host_cache(&self) -> Rc<HostCache> {
        if let Some(c) = self.host_cache.borrow().as_ref() {
            return c.clone();
        }
        let mut groups = self.core.groups();
        // The organisation's group, in the person's language (ADR 0004 M4).
        for g in groups.iter_mut().filter(|g| g.id == shellglow_core::managed::GROUP) {
            g.name = self.say("managed", "", "");
        }
        let groups = hosts::GroupTree::new(groups);
        let hosts = self.core.hosts();
        let visits = self
            .core
            .visits()
            .into_iter()
            .map(|v| {
                if let Some(protocol) = v.desktop {
                    let h = self.core.host(&v.id).filter(|h| h.protocol == protocol);
                    let what =
                        h.as_ref().map_or_else(|| protocol.id().to_uppercase(), |h| detail(self, h, &groups));
                    let title = h.as_ref().map_or(v.title, |h| {
                        if h.label.is_empty() { h.address.clone() } else { h.label.clone() }
                    });
                    return Past { id: v.id, title, what, icon: icon(protocol), at: v.at, host: h };
                }
                let what = match &v.host {
                    Some(h) => detail(self, h, &groups),
                    None => self.say("local", "", ""),
                };
                let icon = v.host.as_ref().map_or("terminal", |h| icon(h.protocol));
                let host = v.host.map(|h| hosts.iter().find(|k| k.id == h.id).cloned().unwrap_or(h));
                Past { id: v.id, title: v.title, what, icon, at: v.at, host }
            })
            .collect();
        let counts = groups.counts(&hosts);
        let c = Rc::new(HostCache { hosts, groups, counts, visits, local: self.local_rows() });
        *self.host_cache.borrow_mut() = Some(c.clone());
        c
    }
    /// What is typed in the hosts search, a moment after the last key.
    pub fn search_hosts_soon(&self) {
        let run = self.begin_run("host-search");
        slint::Timer::single_shot(std::time::Duration::from_millis(120), move || {
            with_ui(|ui| {
                if ui.is_newest("host-search", run) {
                    ui.within(0, || ui.show_hosts());
                }
            });
        });
    }
    /// Show the hosts as searched, sorted and grouped now, from what was read before.
    pub fn show_hosts(&self) {
        // A search still waiting for its moment is this one.
        self.begin_run("host-search");
        let a = self.api();
        let cache = self.host_cache();
        let (all, groups) = (&cache.hosts, &cache.groups);
        let filter = self.host_filter();
        let st = self.state.borrow();
        let dots = self.host_dots();
        let (rows, hidden) = self.host_rows(&filter, &cache, &dots);
        a.set_reach_on(self.core.checks_on());
        a.set_hide_offline(self.hide_offline());
        a.set_hide_grouped(filter.hide_grouped);
        a.set_hidden_offline(i32::try_from(hidden).unwrap_or(i32::MAX));
        a.set_hosts(model(rows));
        let want: Vec<String> = filter.text.to_lowercase().split_whitespace().map(str::to_string).collect();
        let local: Vec<HostRow> = if st.group.is_some() || !st.tags.is_empty() {
            Vec::new()
        } else {
            cache
                .local
                .iter()
                .filter(|(_, t, _)| want.iter().all(|w| t.to_lowercase().contains(w)))
                .map(|(id, title, detail)| HostRow {
                    state: dots.get(id.as_str()).copied().unwrap_or(-1),
                    id: id.into(),
                    title: title.into(),
                    detail: detail.into(),
                    icon: "terminal".into(),
                    // Listed only when found on this computer: available, as an online host is (ADR 0028).
                    reach: crate::dots::local_number(shellglow_core::online::Reach::Online),
                    ..HostRow::default()
                })
                .collect()
        };
        a.set_local_hosts(model(local));
        let on = self.core.settings.bool("history.enabled") && st.group.is_none() && st.tags.is_empty();
        let visits = if on { cache.visits.as_slice() } else { &[] };
        let rows: Vec<HostRow> = visits
            .iter()
            .filter(|p| {
                let t = format!("{} {}", p.title, p.what).to_lowercase();
                want.iter().all(|w| t.contains(w))
            })
            .take(12)
            .map(|Past { id, title, what, icon, at, host }| {
                // Online, offline and open the same as the host's own card; a shell of this computer is
                // available, as the ones under "This computer" are.
                let (reach, note) = host.as_ref().map_or_else(
                    || (crate::dots::local_number(shellglow_core::online::Reach::Online), String::new()),
                    |h| self.reach_of(h, groups),
                );
                HostRow {
                    id: format!("visit:{id}").into(),
                    title: title.into(),
                    detail: format!("{what}  ·  {}", self.when(*at)).into(),
                    icon: (*icon).into(),
                    tone: host.as_ref().map_or("", |h| h.color.as_str()).into(),
                    state: host.as_ref().and_then(|h| dots.get(&h.id).copied()).unwrap_or(-1),
                    reach,
                    reach_note: note.into(),
                    ..HostRow::default()
                }
            })
            .collect();
        a.set_history_shown(on);
        a.set_history(model(rows));
        let searching = !filter.text.trim().is_empty();
        let sub: Vec<GroupRow> = groups
            .list()
            .iter()
            .filter(|g| !searching && g.parent == st.group)
            .map(|g| GroupRow {
                id: g.id.as_str().into(),
                name: g.name.as_str().into(),
                count: cache.counts.get(&g.id).map_or(0, |n| i32::try_from(*n).unwrap_or(i32::MAX)),
            })
            .collect();
        a.set_groups(model(sub));
        // The top of the tree carries the product's name, which isn't translated.
        let mut crumbs = vec![Crumb { id: "".into(), name: "Shellglow".into() }];
        for g in hosts::ancestors(st.group.as_deref(), groups).into_iter().rev() {
            crumbs.push(Crumb { id: g.id.as_str().into(), name: g.name.as_str().into() });
        }
        a.set_crumbs(model(crumbs));
        let tags = hosts::tags(all)
            .into_iter()
            .take(6)
            .map(|(name, _)| TagRow { on: st.tags.contains(&name), name: name.into() })
            .collect();
        a.set_tags(model(tags));
        a.set_host_total(all.len() as i32);
        a.set_group_id(st.group.clone().unwrap_or_default().into());
    }

    /// What this computer offers without being set up: shells and WSL systems (id, name, kind).
    pub fn local_rows(&self) -> Vec<(String, String, String)> {
        let mut v: Vec<(String, String, String)> = Vec::new();
        // The README's pictures show a made-up company, never this computer's shells or WSL systems.
        if crate::showcase::ON.load(std::sync::atomic::Ordering::Relaxed) {
            return v;
        }
        if self.core.allowed(Protocol::Shell).is_ok() {
            // WSL systems are listed one by one, so the plain "WSL" shell would be a repeat.
            for s in self.core.shells().into_iter().filter(|s| s.label != "WSL") {
                v.push((format!("shell:{}", s.label), s.label, self.say("local", "", "")));
            }
        }
        // One that is already in the person's own list isn't shown twice.
        let own: Vec<Host> = self.core.hosts().into_iter().filter(|h| h.protocol == Protocol::Wsl).collect();
        for h in self.core.wsl_hosts() {
            if own.iter().any(|o| o.address.eq_ignore_ascii_case(&h.address)) {
                continue;
            }
            v.push((h.id, h.label, "WSL".into()));
        }
        v
    }
    /// Open whatever a host is.
    pub fn connect_host(self: &Rc<Self>, id: &str) {
        if let Some(shell) = id.strip_prefix("shell:") {
            return self.new_shell(shell);
        }
        self.within(0, || self.connect_here(id));
    }
    /// "Today 14:05", or the date.
    fn when(&self, at: i64) -> String {
        let (then, now) = (crate::sides::date(at), crate::sides::date(self.core.now()));
        match (then.split_once(' '), now.split_once(' ')) {
            (Some((a, time)), Some((b, _))) if a == b => self.say("today", time, ""),
            _ => then,
        }
    }
    fn connect_here(self: &Rc<Self>, id: &str) {
        if let Some(v) = id.strip_prefix("visit:") {
            if let Some(shell) = v.strip_prefix("shell:") {
                return self.new_shell(shell);
            }
            return match self.core.visit_host(v) {
                Some(h) => self.connect_here(&h),
                None => self.toast_error(&Error::NotFound("that session".into())),
            };
        }
        let Some(h) = self.core.host(id) else { return };
        use Protocol as P;
        match h.protocol {
            P::Sftp | P::Ftp | P::S3 | P::WebDav | P::AzureBlob | P::Gcs => self.open_files(id),
            // A remote desktop: in a pane here or in the system's own program, as the host, the settings
            // and policy say (ADR 0038).
            P::Vnc | P::Rdp => match self.core.desktop_client(&h) {
                Ok(shellglow_core::engine::Client::Embedded) => self.open_desktop(id),
                Ok(shellglow_core::engine::Client::System) => self.open_outside(&h),
                Err(e) => self.toast_error(&e),
            },
            P::Serial if h.serial.as_ref().is_none_or(|s| s.port.is_empty()) => self.choose_port(id),
            P::Xdmcp | P::Browser | P::File => self.open_outside(&h),
            _ => self.open_in_tab(id),
        }
    }
    fn open_outside(&self, h: &Host) {
        if let Err(e) = self.core.allowed(h.protocol) {
            return self.toast_error(&e);
        }
        if h.protocol == Protocol::File {
            // It may be a program, and whoever shared the host chose it.
            let host = h.clone();
            return self.prompt(
                &self.say("open-file-title", "", ""),
                &h.address,
                None,
                &self.say("open", "", ""),
                true,
                Box::new(move |ui, yes, _| {
                    if yes {
                        ui.start_outside(&host);
                    }
                }),
            );
        }
        self.start_outside(h);
    }
    fn start_outside(&self, h: &Host) {
        // As for a file: in a Flatpak, asked of the computer away from the window.
        if shellglow_osbind::host::sandboxed() {
            let (host, label) = (h.clone(), h.label.clone());
            let work = async move { tokio::task::spawn_blocking(move || crate::outside::open(&host)).await };
            return self.spawn(work, move |ui, r| match r {
                Ok(Ok(())) => ui.toast(&ui.say("external", &label, ""), 0),
                Ok(Err(e)) => ui.toast_error(&e),
                Err(_) => {}
            });
        }
        match crate::outside::open(h) {
            Ok(()) => self.toast(&self.say("external", &h.label, ""), 0),
            Err(e) => self.toast_error(&e),
        }
    }
    /// A serial host with no fixed port: ask which one, now.
    fn choose_port(&self, id: &str) {
        let ports = shellglow_core::session::serial::ports();
        if ports.is_empty() {
            return self.toast(&self.say("no-port", "", ""), 1);
        }
        let rows = ports
            .into_iter()
            .map(|p| PlainRow {
                title: p.label().into(),
                id: p.name.into(),
                icon: "serial".into(),
                ..PlainRow::default()
            })
            .collect();
        self.menu_rows(&format!("port:{id}"), rows);
    }
    fn open_port(self: &Rc<Self>, id: &str, port: &str) {
        let Some(mut h) = self.core.host(id) else { return };
        h.id = String::new();
        let mut s = h.serial.clone().unwrap_or_default();
        s.port = port.into();
        h.serial = Some(s);
        match shellglow_core::cli::parse_quick_connect("serial COM1") {
            Ok(mut q) => {
                q.host = h;
                let id = self.core.loose_host(q);
                self.open_in_tab(&id);
            }
            Err(e) => self.toast_error(&e),
        }
    }
    pub fn quick_connect(self: &Rc<Self>, text: &str) {
        let text = text.trim();
        // What was typed last may still be waiting to be searched for.
        self.within(0, || self.show_hosts());
        // One match on screen: that is what the person means.
        let rows = self.app.global::<Api>().get_hosts();
        let low = text.to_lowercase();
        if rows.row_count() == 1
            && let Some(r) = rows.row_data(0)
        {
            // Unless an address was typed, and this isn't quite it.
            let address = text.contains(['.', ':', '@', ' ']);
            let exact =
                r.title.to_lowercase() == low || r.detail.to_lowercase().split(['@', ' ']).any(|w| w == low);
            if exact || !address {
                return self.connect_host(&r.id);
            }
        }
        self.connect_to(text);
    }
    /// Connect to exactly what was typed.
    fn connect_to(self: &Rc<Self>, text: &str) {
        match shellglow_core::cli::parse_quick_connect(text) {
            Ok(q) => {
                for w in &q.warnings {
                    self.toast(w, 1);
                }
                let id = self.core.loose_host(q);
                self.connect_host(&id);
            }
            Err(e) => self.toast_error(&e),
        }
    }

    // ---- events from the engine ----

    /// Why a host's "Run when connected" didn't run.
    fn not_run_words(&self, why: &NotRun) -> String {
        match why {
            NotRun::SnippetsOff(name) => self.say("start-snippets-off", name, &self.say("managed", "", "")),
            NotRun::MacrosOff(name) => self.say("start-macros-off", name, &self.say("managed", "", "")),
            NotRun::SnippetGone => self.say("start-snippet-gone", "", ""),
            NotRun::MacroGone => self.say("start-macro-gone", "", ""),
            NotRun::Asks { snippet, variables } => self.say("start-asks", snippet, &variables.join(", ")),
            NotRun::Refused { name, why } => self.say("start-refused", name, why),
        }
    }

    pub fn event(self: &Rc<Self>, e: Event) {
        match e {
            Event::Session(id, n) => self.session_event(&id, n),
            Event::Ask(_) => self.show_question(),
            Event::Highlighting => self.highlight_changed(),
            Event::Servers(change) => self.servers_changed(change),
            Event::Saved => {
                self.refresh_hosts();
                self.highlight_changed();
                // Settings show themselves what they change, and something may be half typed there.
                if self.app.global::<Api>().get_page() != "settings" {
                    self.refresh_page();
                }
            }
            Event::Forwards => self.refresh_forwards(),
            Event::Monitor(id) => self.within(self.win_of(&id), || self.refresh_load()),
            Event::X11ProgramRefused(id, why) => self.within(self.win_of(&id), || {
                let (words, said) = match why {
                    NoUntrusted::NoServer => ("x11-program-no-server", String::new()),
                    NoUntrusted::NoXauth => ("x11-program", String::new()),
                    NoUntrusted::Failed(said) => ("x11-program", said),
                };
                let text = self.say(words, &said, "");
                self.connection_log(&id, &text);
                self.toast(&text, 1);
            }),
            Event::X11ServerRefused(id) => self.within(self.win_of(&id), || {
                let text = self.say("x11-server-refused", "", "");
                self.connection_log(&id, &text);
                self.toast(&text, 1);
            }),
            Event::X11Refused(id, why) => self.within(self.win_of(&id), || {
                let (words, said) = match why {
                    NoUntrusted::NoServer => ("x11-no-server", String::new()),
                    NoUntrusted::NoXauth => ("x11-no-xauth", String::new()),
                    NoUntrusted::Failed(said) => ("x11-failed", said),
                };
                let text = self.say(words, &said, "");
                self.connection_log(&id, &text);
                // The pane's note goes once the shell is there; this stays long enough to be read.
                self.toast(&text, 1);
            }),
            Event::NotRun(id, why) => self.within(self.win_of(&id), || {
                let text = self.not_run_words(&why);
                self.connection_log(&id, &text);
                self.toast(&text, 1);
            }),
            Event::Log(id, line) => self.connection_log(&id, &line),
            Event::Toast(Toast::Done(t)) => self.toast(&t, 0),
            Event::Toast(Toast::Warning(t)) => self.toast(&t, 1),
            Event::Toast(Toast::LeftBehind { partial, at }) => self.left_behind(partial, &at),
            Event::Toast(Toast::Error(t)) => self.toast(&t, 2),
            Event::StopsUnsaved(on) => self.warn_while("stops", "stops-unsaved", on),
            Event::TransfersUnsaved(on) => self.warn_while("transfers", "transfers-unsaved", on),
            Event::TransfersRestored(n) => self.in_main(|| {
                self.refresh_jobs();
                let words = self.say("transfers-restored", &n.to_string(), "");
                self.toast_with(&words, 1, &self.say("show-transfers", "", ""), "transfers:show");
            }),
            Event::Edits => {
                self.refresh_edits();
                let recovered = self.core.edit_manager.list().iter().filter(|e| e.is_recovered).count();
                if recovered > 0 {
                    self.toast(&self.say("edit-recovered-toast", &recovered.to_string(), ""), 1);
                }
            }
            Event::Locked => {
                // What the password managers listed goes with the lock.
                self.forget_form_logins();
                self.cover(true);
            }
            Event::Update => self.refresh_update(),
            // A branding picture arrived or failed: the windows dress again, and About → Policies says why.
            Event::Branding => {
                self.dress();
                if self.app.global::<Api>().get_page() == "settings" {
                    self.refresh_settings();
                }
            }
            // Sessions an AI program opened or closed (ADR 0021 R3).
            Event::Opened(id) => {
                if let Some(s) = self.core.session(&id) {
                    self.session_opened(&s);
                }
            }
            Event::Closed(id) => self.close_pane(&id),
            // Whether saved hosts answer (ADR 0028).
            Event::Reach => self.reach_changed_soon(),
        }
    }

    /// Open a page from the side. A new tab has no terminal, so that goes to one that has.
    pub fn open_page(self: &Rc<Self>, page: &str) {
        if page == "terminal" {
            let other = {
                let st = self.state.borrow();
                let blank = st.tabs.get(st.at(0)).is_some_and(|t| t.blank);
                blank.then(|| st.tabs.iter().rposition(|t| t.win == 0 && !t.blank)).flatten()
            };
            if let Some(i) = other {
                return self.pick_tab(i);
            }
        }
        self.go(page);
        self.refresh_tabs();
    }
    pub fn dismiss_editor(&self, snippet: bool) {
        let a = self.api();
        let dirty = if snippet {
            a.get_snippet_form() != self.state.borrow().original_snippet
        } else {
            a.get_form() != self.state.borrow().original_host
        };
        let turn = self.state.borrow().form_turn;
        self.close_asking(dirty, move |ui| {
            if snippet {
                ui.api().set_snippet_open(false);
            } else if ui.state.borrow().form_turn == turn {
                ui.close_sheet();
            }
        });
    }
    /// Close an editor with `close`, asking first when it is `dirty`: something in it would be lost.
    pub fn close_asking(&self, dirty: bool, close: impl FnOnce(&Self) + 'static) {
        if !dirty {
            return close(self);
        }
        self.prompt(
            &self.say("discard-title", "", ""),
            &self.say("discard-note", "", ""),
            None,
            &self.say("discard", "", ""),
            true,
            Box::new(move |ui, yes, _| {
                if yes {
                    close(ui);
                }
            }),
        );
    }
    /// Close the host sheet, taking with it a password typed there and not saved.
    pub fn close_sheet(&self) {
        // The sheet is only in the main window.
        let a = self.app.global::<Api>();
        let mut f = a.get_form();
        if !f.password.is_empty() || !f.proxy_password.is_empty() {
            f.password = "".into();
            f.proxy_password = "".into();
            a.set_form(f);
        }
        a.set_sheet_open(false);
    }
    /// A host form's save came back: the sheet closes only if it is still that form.
    pub fn form_saved(&self, turn: i32) {
        if self.state.borrow().form_turn == turn {
            self.close_sheet();
        }
    }
    /// Take the server form's password off the screen.
    pub fn clear_server_password(&self) {
        let a = self.app.global::<Api>();
        let mut f = a.get_server_form();
        if !f.password.is_empty() {
            f.password = "".into();
            a.set_server_form(f);
        }
    }
    pub fn go(self: &Rc<Self>, page: &str) {
        self.in_main(|| {
            let a = self.api();
            if a.get_page() == "servers" && page != "servers" {
                self.clear_server_password();
            }
            a.set_page(page.into());
            if page != "settings" {
                self.highlight_page(false);
            }
            // Nothing stays carried across pages: a drag whose release never came (a screenshot took the
            // pointer) leaves no dimmed card or floating copy behind.
            a.set_host_drag("".into());
            a.set_host_drop_on(false);
            a.set_ghost("".into());
            self.close_sheet();
            self.refresh_page();
            // Asking Windows takes a few seconds, so only when the page is opened.
            if page == "servers" {
                self.check_firewall();
            }
        });
    }
    /// A notification about an AI program's question was pressed: bring Shellglow forward, at the question.
    pub fn open_question(self: &Rc<Self>) {
        let _ = self.app.window().show();
        crate::raise(self.app.window());
        if !self.is_locked() {
            self.open_page("ai");
        }
    }
    /// Read again whatever the page in view shows.
    pub fn refresh_page(self: &Rc<Self>) {
        match self.api().get_page().as_str() {
            "hosts" => self.refresh_hosts(),
            "files" => self.refresh_places(),
            "forwards" => self.refresh_forwards(),
            "snippets" => self.refresh_snippets(),
            "scripts" => self.refresh_scripts(),
            "keys" => self.refresh_keys(),
            "logs" => self.refresh_logs(),
            "tools" | "servers" => self.refresh_servers(),
            "ai" => self.refresh_ai(),
            "settings" => self.refresh_settings_anew(),
            _ => {}
        }
    }

    // ---- questions from a connection ----

    /// Whatever is open that something opening by itself (the update) would cover: a question, a prompt, a
    /// menu, or a dialog or sheet being typed in.
    pub(crate) fn busy_typing(&self) -> bool {
        let a = self.api();
        [
            a.get_asking(),
            a.get_prompt_open(),
            a.get_share_open(),
            a.get_raise_open(),
            a.get_ai_full_open(),
            a.get_paste_open(),
            a.get_menu_open(),
            a.get_passbolt_open(),
            a.get_bitwarden_open(),
            a.get_sheet_open(),
            a.get_palette_open(),
            a.get_reservations_open(),
            a.get_ai_add_open(),
            a.get_picker_open(),
            a.get_import_step() > 0,
            a.get_run_review_open(),
            a.get_script_form_open(),
        ]
        .into_iter()
        .any(|b| b)
            || self.wins.borrow().values().any(|w| {
                // A dragged-out window's prompt, share/raise/profile dialog, paste preview or menu.
                let a = w.global::<Api>();
                a.get_prompt_open()
                    || a.get_share_open()
                    || a.get_raise_open()
                    || a.get_ai_full_open()
                    || a.get_paste_open()
                    || a.get_menu_open()
            })
    }

    /// What waited for something being typed in to close (a connection's question, the update), tried again:
    /// at each beat, so every way of closing it is covered.
    pub fn retry_waiting(self: &Rc<Self>) {
        let (question, update, manager) = {
            let st = self.state.borrow();
            (st.question_held.is_some(), st.update_waiting, st.manager_waiting.clone())
        };
        if question {
            self.show_question();
        }
        // Only once nothing is being typed in: the whole update view isn't remade at each beat meanwhile.
        if update && !self.busy_typing() {
            self.refresh_update();
        }
        if let Some(id) = manager {
            self.manager_ask(&id);
        }
    }

    /// Questions are asked in the main window, so there is only ever one place to look.
    pub fn show_question(&self) {
        if self.core.secrets.is_locked() {
            return;
        }
        self.within(0, || self.show_question_here());
    }
    fn show_question_here(&self) {
        let a = self.api();
        let Some(p) = self.core.questions().into_iter().next() else {
            a.set_asking(false);
            // Nothing waits any more (it ended while held back).
            self.state.borrow_mut().question_held = None;
            return;
        };
        // Still the same question: what was typed so far stays. The logins found for it may have come.
        let Some(id) = small(p.id) else { return };
        if a.get_asking() && a.get_ask().id == id {
            return self.show_logins(&p);
        }
        // Not while something else is being typed in (a master password, the vault's password, a PIN, a
        // host's password), where its fields would take what is typed. What is drawn over the question (a
        // prompt, the paste preview, the update, a menu) holds back even one replacing the question shown; what
        // is drawn under it holds back one that would open. It comes once that closes.
        let over = [
            a.get_prompt_open(),
            a.get_share_open(),
            a.get_raise_open(),
            a.get_ai_full_open(),
            a.get_paste_open(),
            a.get_update_open(),
            a.get_menu_open(),
        ];
        let under = [
            a.get_passbolt_open(),
            a.get_bitwarden_open(),
            a.get_sheet_open(),
            a.get_palette_open(),
            a.get_reservations_open(),
            a.get_ai_add_open(),
            a.get_picker_open(),
            a.get_import_step() > 0,
            a.get_run_review_open(),
            a.get_script_form_open(),
        ];
        // It replaces one being answered, or comes while the person types in a terminal: what they type
        // next isn't meant for it, so its field waits to be clicked or tabbed to.
        let hold = a.get_asking() || self.typed_at.get().is_some_and(|t| t.elapsed() < TYPED);
        if over.into_iter().any(|o| o) || (!a.get_asking() && under.into_iter().any(|u| u)) {
            // One shown before is no longer the first (answered, or its connection ended).
            a.set_asking(false);
            if self.state.borrow_mut().question_held.replace(id) != Some(id) {
                self.toast(&self.say("asks-after", "", ""), 1);
            }
            return;
        }
        self.state.borrow_mut().question_held = None;
        a.set_ask_hold(hold);
        let secret = |label: String| AskField { label: label.into(), secret: true, text: "".into() };
        let mut d = AskData { id, kind: 1, ..AskData::default() };
        let mut fields = Vec::new();
        match p.question.clone() {
            Question::HostKey { host, algorithm, fingerprint, previous } => {
                d.kind = 0;
                d.danger = previous.is_some();
                let id = if d.danger { "key-changed" } else { "key-new" };
                d.title = self.say(id, &host, "").into();
                d.text = self.say(&format!("{id}-text"), "", "").into();
                let mut lines = vec![algorithm];
                match previous {
                    Some(old) => {
                        lines.push(self.say("key-was", &old, ""));
                        lines.push(self.say("key-now", &fingerprint, ""));
                    }
                    None => lines.push(fingerprint),
                }
                d.detail = lines.join("\n").into();
            }
            Question::Password { user, host, retry } => {
                d.title = self.say(if retry { "password-again" } else { "password" }, &user, &host).into();
                d.danger = false;
                fields.push(secret(self.say("field-password", "", "")));
            }
            Question::Passphrase { key, .. } => {
                d.title = self.say("passphrase", &key, "").into();
                fields.push(secret(self.say("field-passphrase", "", "")));
            }
            Question::SignIn { host, user, retry, .. } => {
                d.kind = 2;
                d.title = self.say("sign-in", &host, "").into();
                if retry {
                    d.text = self.say("sign-in-again", "", "").into();
                    d.danger = true;
                }
                a.set_ask_name(user.as_str().into());
                // Without a vault there is nowhere to save it yet: Lock makes one.
                a.set_ask_can_save(
                    self.core.can_keep_secrets()
                        && self.core.vault_status() != shellglow_core::secrets::VaultStatus::Missing,
                );
                a.set_ask_save(false);
                fields.push(AskField {
                    label: self.say("field-username", "", "").into(),
                    secret: false,
                    text: user.into(),
                });
                fields.push(secret(self.say("field-password", "", "")));
            }
            Question::Interactive { title, text, prompts } => {
                d.title = if title.is_empty() { self.say("field-password", "", "") } else { title }.into();
                d.text = text.into();
                for (label, echo) in prompts {
                    fields.push(AskField { label: label.trim().into(), secret: !echo, text: "".into() });
                }
            }
        }
        self.state.borrow_mut().ask = fields.iter().map(|f| Secret::new(f.text.as_str())).collect();
        d.fields = model(fields);
        a.set_ask(d);
        self.show_logins(&p);
        if !a.get_asking() && self.focused_win.get().is_some_and(|w| w != 0) {
            // The person is typing somewhere else: they are told, not interrupted.
            self.toast(&self.say("asks-main", "", ""), 1);
        }
        self.asked_at.set(Some(std::time::Instant::now()));
        a.set_asking(true);
    }
    pub fn ask_field(&self, i: usize, text: &str) {
        if let Some(f) = self.state.borrow_mut().ask.get_mut(i) {
            *f = Secret::new(text);
        }
    }
    pub fn answer(&self, id: i32, how: i32) {
        // Enter meant for what was there a moment ago is no answer.
        if how != 2 && how != 3 && self.asked_at.get().is_some_and(|t| t.elapsed() < SETTLE) {
            return;
        }
        // Escape (or a click beside it) meant for the terminal, where the person was typing as it came: a
        // question held off the keyboard isn't cancelled by it. Its Cancel button still is.
        let recent = |at: Option<std::time::Instant>| at.is_some_and(|t| t.elapsed() < TYPED);
        if how == 3
            && self.api().get_ask_hold()
            && (recent(self.asked_at.get()) || recent(self.typed_at.get()))
        {
            return;
        }
        let kind = self.api().get_ask().kind;
        let mut fields = std::mem::take(&mut self.state.borrow_mut().ask);
        if kind == 2 && self.api().get_ask_save() {
            fields.push(Secret::new("save"));
        }
        self.api().set_asking(false);
        self.api().set_ask(AskData::default());
        self.api().set_ask_name("".into());
        self.state.borrow_mut().ask_logins.clear();
        self.api().set_ask_logins(strings(Vec::<String>::new()));
        self.api().set_ask_logins_note("".into());
        self.api().set_ask_link(false);
        let a = match (kind, how) {
            (0, 0) => Answer::Trust,
            (0, 1) => Answer::Once,
            (1 | 2, 0) => Answer::Text(fields),
            _ => Answer::Cancel,
        };
        if let Some(id) = big(id) {
            self.core.answer(id, a);
        }
        // The next one gets a dialog of its own, with nothing left in its fields.
        slint::Timer::single_shot(std::time::Duration::from_millis(60), || {
            with_ui(|ui| ui.show_question());
        });
    }

    // ---- the palette ----

    pub fn palette_search(&self, text: &str) {
        use shellglow_core::palette::{Item, rank};
        // Read once when the palette opens; each key typed only searches.
        let cached = self.state.borrow().palette_items.clone();
        let items = match cached {
            Some(items) if !text.is_empty() => items,
            _ => {
                let items = Rc::new(self.palette_items());
                self.state.borrow_mut().palette_items = Some(items.clone());
                items
            }
        };
        let low = text.to_lowercase();
        let list: Vec<Item<'_>> = items
            .iter()
            .map(|p| Item {
                text: if text.len() < 2 || p.low.contains(&low) {
                    &p.title
                } else if !p.also.is_empty() && p.also.contains(&low) {
                    p.also
                } else if p.detail.is_empty() {
                    &p.title
                } else {
                    &p.detail
                },
                last_used: p.used,
            })
            .collect();
        let mut rows = Vec::new();
        let mut ids = Vec::new();
        let mut found = rank(text, &list, self.core.now(), 40);
        // A name typed in full comes before what only mentions it.
        found.sort_by_key(|r| items.get(r.index).is_none_or(|p| p.low != low));
        for r in found {
            let Some(p) = items.get(r.index) else { continue };
            rows.push(PaletteRow {
                id: p.id.as_str().into(),
                title: p.title.as_str().into(),
                detail: p.detail.as_str().into(),
                icon: p.icon.into(),
            });
            ids.push((p.id.clone(), p.title.clone()));
        }
        if shellglow_core::cli::parse_quick_connect(text).is_ok() && text.len() > 2 {
            let at = if rows.is_empty() { 0 } else { rows.len() };
            rows.insert(
                at,
                PaletteRow {
                    id: "quick".into(),
                    title: text.into(),
                    detail: self.say("connect", "", "").into(),
                    icon: "terminal".into(),
                },
            );
            ids.insert(at, (format!("quick:{text}"), String::new()));
        }
        self.state.borrow_mut().palette = ids;
        let a = self.api();
        a.set_palette(model(rows));
        a.set_palette_index(0);
    }
    /// Everything the palette can find.
    fn palette_items(&self) -> Vec<PaletteItem> {
        // (id, title, detail, icon, last used)
        let mut items: Vec<(String, String, String, &'static str, Option<i64>)> = Vec::new();
        // By its id: a tab closed while the palette is open moves the others.
        for t in &self.state.borrow().tabs {
            items.push((
                format!("tab:{}", t.id),
                t.title.clone(),
                self.say("open", "", ""),
                "terminal",
                Some(self.core.now()),
            ));
        }
        let cache = self.host_cache();
        for (id, title, detail) in &cache.local {
            items.push((format!("host:{id}"), title.clone(), detail.clone(), "terminal", None));
        }
        for h in &cache.hosts {
            let used = (h.last_used > 0).then_some(h.last_used);
            items.push((
                format!("host:{}", h.id),
                h.label.clone(),
                detail(self, h, &cache.groups),
                icon(h.protocol),
                used,
            ));
        }
        let word = |id: &str| self.say(id, "", "");
        // Each with its keys as they are now (ADR 0033).
        for (id, icon, action) in [
            ("new-host", "plus", "hosts.new"),
            ("import-hosts", "down", "hosts.import"),
            ("new-tab", "terminal", "tabs.new"),
            ("split-right", "splitv", "panes.split_right"),
            ("split-down", "splith", "panes.split_down"),
            ("find", "search", "terminal.find"),
            ("save-space", "save", "tabs.save_workspace"),
            ("rename-tab", "edit", "tabs.rename"),
            ("tab-menu", "more", "tabs.menu"),
            ("settings", "settings", "app.settings"),
        ] {
            items.push((format!("do:{id}"), word(id), self.keys_of(action), icon, None));
        }
        // What the organisation turned off says so, and says it again when it is chosen.
        let held =
            |feature: &str, off: bool| if off { self.say("turned-off", feature, "") } else { String::new() };
        let front = self.active().and_then(|id| self.core.session(&id));
        let recording = match &front {
            _ if !self.core.may_record() => held("recording", true),
            Some(s) if s.recording() => word("log-on"),
            _ => String::new(),
        };
        let ai = if self.core.settings.bool("ai_access.enabled") { String::new() } else { word("ai-off") };
        // By the name Settings gives them among the shortcuts.
        let named = |id: &str| {
            ACTIONS.iter().find(|a| a.id == id).map_or_else(String::new, |a| self.key_word(a.label))
        };
        for (id, title, detail, icon) in [
            ("lock", named("app.lock"), self.keys_of("app.lock"), "lock"),
            ("help", named("app.help"), self.keys_of("app.help"), "file"),
            (
                "export-hosts",
                word("hosts-export-title"),
                held("exports", self.core.may_export().is_err()),
                "save",
            ),
            ("files-on-host", word("files-on-host"), held("sftp", self.sftp_off()), "files"),
            ("record", word("record-output"), recording, "logs"),
            ("broadcast", word("broadcast-input"), String::new(), "terminal"),
            ("stop-ai", word("tray-stop-ai"), ai, "ai"),
            // A document in a tab (ADR 0055): an empty one, or a file of this computer.
            ("new-document", word("doc-new"), String::new(), "file"),
            ("open-document", word("doc-open"), String::new(), "file"),
        ] {
            items.push((format!("do:{id}"), title, detail, icon, None));
        }
        // The terminal in front: what its strip offers while an AI program holds it, or sharing it. Each names
        // that terminal and whose it is, so one picked after another terminal came to the front, or after this
        // one changed hands, does nothing to anyone it didn't name.
        if let Some(front) = self.active() {
            let whose = self.ai_whose(&front);
            for (id, title) in self.ai_commands() {
                let id = format!("ai:{front}{AI_PART}{whose}{AI_PART}{id}");
                items.push((id, title, word("page-ai"), "ai", None));
            }
        }
        for t in self.app.global::<crate::Tools>().get_list().iter() {
            let off = !self.tool_on(&t.id);
            let detail = if off { held("tool", true) } else { word("page-tools") };
            items.push((format!("tool:{}", t.id), t.name.into(), detail, "tools", None));
        }
        // The sizes of the panes in view, when there is more than one to share the room.
        if self.api().get_page() == "terminal" && self.active_panes() > 1 {
            for a in ACTIONS.iter().filter(|a| {
                a.id.starts_with("panes.resize_")
                    || matches!(a.id, "panes.bigger" | "panes.smaller" | "panes.even")
            }) {
                items.push((
                    format!("do:{}", a.id),
                    self.key_word(a.label),
                    self.keys_of(a.id),
                    "grid",
                    None,
                ));
            }
        }
        for page in [
            "hosts", "terminal", "files", "forwards", "snippets", "scripts", "keys", "logs", "tools",
            "servers", "ai",
        ] {
            items.push((format!("page:{page}"), word(&format!("page-{page}")), String::new(), "grid", None));
        }
        for page in crate::nav::pages() {
            items.push((
                format!("settings:{}", page.id),
                self.nav_word(page.label),
                word("settings"),
                "settings",
                None,
            ));
        }
        for s in self.visible_settings(None) {
            if let Some(page) = crate::nav::page(&s.category) {
                items.push((
                    format!("setting:{}", s.key),
                    self.setting_word(&s.title),
                    self.nav_word(page.label),
                    "settings",
                    None,
                ));
            }
        }
        // What the pane in front offers of its own, when it isn't a terminal.
        if let Some(c) = self.active().and_then(|id| self.content(&id)) {
            for a in c.actions(self) {
                items.push((format!("content:{}:{}", c.id(), a.id), a.title, c.title(self), a.icon, None));
            }
        }
        // Nothing that would only be refused.
        let on = |key: &str| self.core.settings.bool(key);
        let snippets = self.core.store.all::<shellglow_core::model::Snippet>().unwrap_or_default();
        for s in snippets.into_iter().filter(|_| on("snippets.enabled")) {
            items.push((format!("snippet:{}", s.id), s.label, s.package, "snippets", None));
        }
        let macros = self.core.store.all::<shellglow_core::model::Macro>().unwrap_or_default();
        for m in macros.into_iter().filter(|_| on("macros.enabled")) {
            items.push((format!("macro:{}", m.id), m.label, String::new(), "macro", None));
        }
        items.extend(self.script_palette());
        for w in self.core.store.all::<shellglow_core::workspace::Workspace>().unwrap_or_default() {
            if !w.name.is_empty() {
                items.push((format!("space:{}", w.id), w.name, String::new(), "grid", None));
            }
        }
        items
            .into_iter()
            .map(|(id, title, detail, icon, used)| PaletteItem {
                low: title.to_lowercase(),
                also: also(&id),
                id,
                title,
                detail,
                icon,
                used,
            })
            .collect()
    }
    pub fn palette_run(self: &Rc<Self>, i: i32) {
        let id = {
            let mut st = self.state.borrow_mut();
            st.palette_items = None;
            st.palette.get(i.max(0) as usize).map(|p| p.0.clone())
        };
        self.api().set_palette_open(false);
        let Some(id) = id else { return };
        let Some((kind, rest)) = id.split_once(':') else { return };
        match kind {
            "tab" => {
                let at = self.state.borrow().tabs.iter().position(|t| t.id == rest);
                if let Some(n) = at {
                    self.pick_tab(n);
                }
            }
            "page" => self.open_page(rest),
            "settings" => self.open_settings(rest),
            "setting" => {
                if let Some(s) = self.visible_settings(None).find(|s| s.key == rest) {
                    // One behind a line that opens: opened, so there is something to show.
                    self.ai_reveal(rest);
                    self.open_settings(&s.category);
                    self.api().set_setting_target(rest.into());
                }
            }
            "host" => self.connect_host(rest),
            "quick" => self.connect_to(rest.trim()),
            "snippet" => self.snippet_here(rest),
            "macro" => self.macro_play(rest),
            "script" => self.script_do("open", rest),
            "scripts" => self.script_do(rest, ""),
            "space" => self.workspace_open(rest),
            "do" => self.action(rest),
            "ai" => {
                let mut parts = rest.split(AI_PART);
                if let (Some(session), Some(whose), Some(what)) = (parts.next(), parts.next(), parts.next())
                    && self.ai_whose(session) == whose
                {
                    self.open_page("terminal");
                    self.ai_do(session, what);
                }
            }
            "tool" => self.open_tool(rest),
            "content" => {
                if let Some((pane, what)) = rest.split_once(':')
                    && let Some(c) = self.content(pane)
                {
                    c.act(self, what);
                }
            }
            _ => {}
        }
    }
    /// Whether a tool may be used: the organisation can turn some off.
    fn tool_on(&self, id: &str) -> bool {
        shellglow_core::tools::run::policy_key(id).is_none_or(|key| self.core.settings.bool(key))
    }
    /// The Tools page at one of its tools.
    fn open_tool(self: &Rc<Self>, id: &str) {
        if !self.tool_on(id) {
            return self.say_off("tool");
        }
        let at = self.app.global::<crate::Tools>().get_list().iter().position(|t| t.id == id);
        self.open_page("tools");
        if let Some(at) = at {
            self.api().set_tool_at(at as i32);
        }
    }
    /// A named action, from the palette or a menu.
    pub fn action(self: &Rc<Self>, id: &str) {
        match id {
            "new-host" => self.new_host(0),
            "import-hosts" => self.import_open(),
            "new-tab" => self.new_tab(),
            "split-right" => self.split(true),
            "split-down" => self.split(false),
            "find" => self.term_action("find"),
            "save-space" => self.term_action("workspace"),
            "rename-tab" => self.ask_rename_tab(),
            "tab-menu" => self.front_tab_menu(),
            "settings" => self.go("settings"),
            "lock" => self.lock_app(),
            "help" => self.help_open(),
            "new-document" => self.new_document(),
            "open-document" => self.pick_document(),
            "export-hosts" if self.core.may_export().is_err() => self.say_off("exports"),
            "export-hosts" => self.export_file(),
            "files-on-host" => {
                // Of the terminal in front, when its host has files; otherwise the page, to choose one.
                let front = self.active().and_then(|id| self.core.session(&id)).and_then(|s| s.host.clone());
                match front.filter(|h| self.core.host(h).is_some_and(|h| Self::keeps_files(&h))) {
                    Some(h) => self.open_files(&h),
                    None if self.sftp_off() => self.say_off("sftp"),
                    None => self.open_page("files"),
                }
            }
            "record" | "broadcast" => {
                if self.active().and_then(|id| self.core.session(&id)).is_none() {
                    return self.toast(&self.say("no-terminal", "", ""), 1);
                }
                self.open_page("terminal");
                if id == "record" {
                    return self.toggle_record();
                }
                let was = self.api().get_broadcast();
                self.toggle_broadcast();
                let on = self.api().get_broadcast();
                // Not switched on from a terminal an AI program holds: the terminal itself says why.
                if on == was {
                    return;
                }
                self.toast(
                    &self.say(if on { "broadcast-on" } else { "broadcast-off" }, "", ""),
                    i32::from(on),
                );
            }
            "stop-ai" => {
                self.ai_kill();
                if !self.core.settings.bool("ai_access.enabled") {
                    self.toast(&self.say("ai-off", "", ""), 0);
                }
            }
            shortcut if shortcut.starts_with("panes.") => {
                self.run_action(shortcut);
            }
            _ => {}
        }
    }
    // ---- menus ----

    pub fn menu(&self, target: &str, items: &[(&str, &str, &str, bool)]) {
        let rows = items
            .iter()
            .map(|(id, icon, hint, danger)| PlainRow {
                id: (*id).into(),
                // A shortcut's action is named as the Keyboard shortcuts page names it.
                title: shellglow_core::shortcuts::action(id)
                    .map_or_else(|| self.say(id, "", ""), |a| self.key_word(a.label))
                    .into(),
                detail: (*hint).into(),
                on: *danger,
                icon: (*icon).into(),
            })
            .collect();
        self.menu_rows(target, rows);
    }
    /// A menu whose words are names, such as ports.
    pub fn menu_rows(&self, target: &str, rows: Vec<PlainRow>) {
        self.state.borrow_mut().menu_for.insert(self.win.get(), target.into());
        let a = self.api();
        a.set_menu(model(rows));
        let (x, y) = self.pointer.get();
        a.set_menu_x(x);
        a.set_menu_y(y);
        a.set_menu_open(true);
    }
    pub fn host_menu(&self, id: &str) {
        if let Some(v) = id.strip_prefix("visit:") {
            let target = format!("visit:{v}");
            return self.menu(&target, &[("connect", "terminal", "", false), ("forget", "trash", "", false)]);
        }
        let mut items = vec![
            ("connect", "terminal", "", false),
            ("files-here", "files", "", false),
            ("edit", "edit", "", false),
            ("duplicate", "copy", "", false),
            ("favorite", "star", "", false),
            ("copy-link", "link", "", false),
            ("delete", "trash", "", true),
        ];
        if !self.core.host(id).is_some_and(|h| Self::keeps_files(&h)) || self.files_refused(id) {
            items.retain(|i| i.0 != "files-here");
        }
        self.menu(&format!("host:{id}"), &items);
    }
    pub fn menu_pick(self: &Rc<Self>, id: &str) {
        match id {
            "files-0" | "files-1" | "files-2" => {
                return self.file_menu(self.which(id.trim_start_matches("files-").parse().unwrap_or(0)));
            }
            "folder-0" | "folder-1" | "folder-2" => {
                return self.ask_folder(self.which(id.trim_start_matches("folder-").parse().unwrap_or(0)));
            }
            "rename-tab" => return self.ask_rename_tab(),
            _ => {}
        }
        let target = self.state.borrow().menu_for.get(&self.win.get()).cloned().unwrap_or_default();
        let (kind, rest) = target.split_once(':').unwrap_or((target.as_str(), ""));
        match kind {
            "host" => match id {
                "connect" => self.connect_host(rest),
                "files-here" => self.open_files(rest),
                "edit" => self.edit_host(rest),
                "duplicate" => {
                    if let Err(e) = self.core.duplicate_host(rest) {
                        self.toast_error(&e);
                    }
                }
                "favorite" => self.favorite(rest),
                "copy-link" => self.copy_link(rest),
                "delete" => self.remove_host(rest),
                _ => {}
            },
            "term" => self.term_action(id),
            // The controls of a terminal an AI program holds, from its strip's menu.
            "ai" => self.ai_do(rest, id),
            "highlight" => self.highlight_session(rest, id),
            "content" => {
                if let Some(c) = self.content(rest) {
                    c.act(self, id);
                }
            }
            "side" => self.side_action(rest.parse().unwrap_or(-1), id),
            "drop" => self.drop_to(id.parse().unwrap_or(-1)),
            "shell" => self.new_shell(id),
            "port" => self.open_port(rest, id),
            "visit" => {
                if id == "connect" {
                    self.connect_host(&target);
                } else if let Err(e) = self.core.forget_visits(Some(rest)) {
                    self.toast_error(&e);
                }
                self.within(0, || self.refresh_hosts());
            }
            "tab" => {
                let (tab_id, offered) = rest.split_once('\x1f').unwrap_or((rest, ""));
                match id {
                    "back" => self.dock(tab_id, 0, i32::MAX),
                    "own-window" => self.detach_tab(tab_id, None),
                    "keep-session" | "keep-name" => self.keep_tab(tab_id),
                    // The terminal in front of that tab when the menu opened: shared with an AI program,
                    // or taken back from one. Refuses silently if the active pane or its ownership changed.
                    "share-ai" | "take-over" => {
                        let active = self
                            .state
                            .borrow()
                            .tabs
                            .iter()
                            .find(|t| t.id == tab_id)
                            .map(|t| t.active.clone());
                        if let Some(session) = active.filter(|s| offered.is_empty() || s == offered) {
                            let held = self.core.session(&session).map(|s| s.held());
                            let ok = match (id, held) {
                                ("take-over", Some(Some(h))) => h.kind != shellglow_core::live::HeldAs::View,
                                ("share-ai", Some(None)) => true,
                                _ => false,
                            };
                            if ok {
                                self.ai_do(&session, if id == "share-ai" { "share" } else { "take-over" });
                            }
                        }
                    }
                    "rename" => {
                        if let Some(i) = self.tab_index(tab_id) {
                            self.pick_tab(i);
                            self.ask_rename_tab();
                        }
                    }
                    _ => self.close_tab(tab_id),
                }
            }
            _ => {}
        }
    }
    pub fn favorite(&self, id: &str) {
        if let Some(mut h) = self.core.host(id) {
            h.favorite = !h.favorite;
            if let Err(e) = self.core.save_host(h) {
                self.toast_error(&e);
            }
        }
    }
    pub fn copy_link(&self, id: &str) {
        if let Some(l) = self.core.host(id).and_then(|h| shellglow_core::cli::share_link(&h)) {
            self.copy(&l);
        }
    }
    pub fn remove_host(&self, id: &str) {
        let name = self.core.host(id).map(|h| h.label).unwrap_or_default();
        match self.core.remove_hosts(&[id.to_string()]) {
            Ok(change) => {
                self.close_sheet();
                self.toast_undo(&self.say("removed", &name, ""), change);
            }
            Err(e) => self.toast_error(&e),
        }
    }

    // ---- clipboard ----

    pub fn copy(&self, text: &str) {
        if crate::outside::set_clipboard(text) {
            self.toast(&self.say("copied", "", ""), 0);
        }
    }
}

/// "ana@10.0.0.4" or what there is to say.
pub fn detail(ui: &Ui, h: &Host, groups: &hosts::GroupTree) -> String {
    let user = groups.username(h).unwrap_or_default();
    let at = match h.protocol {
        Protocol::Serial => h.serial.as_ref().map(|s| format!("{} {}", s.port, s.baud)).unwrap_or_default(),
        _ => h.address.clone(),
    };
    let base = if user.is_empty() || at.is_empty() { at } else { format!("{user}@{at}") };
    if h.protocol == Protocol::Ssh {
        base
    } else {
        format!("{} {base}", protocol_name(ui, h.protocol)).trim().into()
    }
}
/// What a kind of connection is called: initials for what is known by them, names that aren't translated, and
/// words in the person's language for the rest.
pub fn protocol_name(ui: &Ui, p: Protocol) -> String {
    match p {
        Protocol::Mosh => "Mosh".into(),
        Protocol::Telnet => "Telnet".into(),
        Protocol::Rlogin => "Rlogin".into(),
        Protocol::Serial => ui.say("proto-serial", "", ""),
        Protocol::Shell => ui.say("proto-shell", "", ""),
        Protocol::Browser => ui.say("proto-browser", "", ""),
        Protocol::File => ui.say("proto-file", "", ""),
        Protocol::WebDav => "WebDAV".into(),
        Protocol::AzureBlob => "Azure Blob Storage".into(),
        Protocol::Gcs => "Google Cloud Storage".into(),
        p => p.id().to_uppercase(),
    }
}
pub fn icon(p: Protocol) -> &'static str {
    use Protocol as P;
    match p {
        P::Ssh => "hosts",
        P::Mosh | P::Telnet | P::Rlogin | P::Shell | P::Wsl => "terminal",
        P::Serial => "serial",
        P::Sftp | P::Ftp | P::WebDav => "files",
        P::S3 | P::AzureBlob | P::Gcs => "cloud",
        P::Vnc | P::Rdp | P::Xdmcp => "screen",
        P::Browser => "globe",
        P::File => "file",
    }
}
/// The translation folder for the language setting: "pt-PT", "de", "fr", "es", "en", or the system's.
pub(crate) fn language(setting: &str) -> String {
    match setting {
        "pt-PT" => "pt_PT".into(),
        "de" => "de".into(),
        "fr" => "fr".into(),
        "es" => "es".into(),
        "en" => String::new(),
        _ => os_language(),
    }
}
/// The system's language, as a translation folder name: English when Shellglow has no translation for it.
fn os_language() -> String {
    folder_for(&shellglow_core::words::system_locale())
}
/// The translation folder for a system language such as "de-AT" or "fr_CA".
pub(crate) fn folder_for(system: &str) -> String {
    shellglow_core::words::folder_for(system).into()
}

/// An accent colour (`#rrggbb`) as that look shows it: lighter or darker where it would be hard to read (ADR 0005
/// B3). None for anything else.
pub(crate) fn readable(accent: &str, look: Look) -> Option<slint::Color> {
    if !accent.starts_with('#') {
        return None;
    }
    let ground = match look {
        Look::Light => "#f3efe4",
        Look::Contrast => "#000000",
        Look::Dark => "#14161a",
    };
    let fixed = shellglow_policy::fix_accent(accent, ground, 4.5);
    let n = u32::from_str_radix(fixed.trim_start_matches('#'), 16).ok()?;
    Some(slint::Color::from_rgb_u8((n >> 16) as u8, (n >> 8) as u8, n as u8))
}

/// Policy text shown on one line: no line breaks or control characters, and not too long.
fn one_line(text: &str, most: usize) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(most)
        .collect::<String>()
        .trim()
        .to_string()
}
