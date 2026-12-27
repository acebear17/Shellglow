// SPDX-License-Identifier: GPL-3.0-only
//! Tabs, panes, keys, mouse and painting.

use crate::content::{Content, Ending, Unsaved};
use crate::dots::number;
use crate::ui::{Ui, model, strings, with_ui};
use crate::{DividerRow, MeterRow, PaneRow, PlainRow, TabRow};
use shellglow_core::hosts;
use shellglow_core::live::{Live, Notice, State as LiveState, lock};
use shellglow_core::model::{Id, Options, Protocol};
use shellglow_core::monitor::{self, Level};
use shellglow_core::terminal::input::{Key, KeyOptions, Mods, Mouse, encode_key};
use shellglow_core::terminal::paste::{self, Checks, Concern};
use shellglow_core::terminal::render::{Overlay, Renderer};
use shellglow_core::terminal::{SelectKind, TermEvent, theme};
use shellglow_core::workspace::{Area, Node, SavedPane, SavedTab, Split, Toward, Workspace, grid};
use slint::{ComponentHandle, Image, Model, ModelRc, Rgb8Pixel, SharedPixelBuffer, VecModel};
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

/// What is done once every document that was to be saved has been ([`Ui::ask_unsaved`]).
type AfterAll = Box<dyn FnOnce(&Rc<Ui>)>;

/// The words that ask about closing what is still connected: the title and the text, for a tab (or a window) and
/// for one pane of several.
const STOP_TAB: [&str; 2] = ["stop-title", "stop-text"];
const STOP_PANE: [&str; 2] = ["stop-pane-title", "stop-pane-text"];

/// A pane, and which of what it held one after another: a state of its text, a connection or a run. An answer is
/// about one of them, and never about the next.
type Which = (Id, u64);

/// What the person closes, by its id.
#[derive(Clone, Debug, PartialEq, Eq)]
enum What {
    Window(u32),
    Tab(String),
    Pane(Id),
}

/// What is to be closed, with the panes it had when that was asked for. Every question on the way is about these
/// panes, and its answer closes these: nobody was asked about what comes beside them meanwhile.
#[derive(Clone, Debug)]
pub struct ToClose {
    what: What,
    panes: Vec<Id>,
    /// What the person chose to lose: the pane, and which state of it they were asked about
    /// ([`Content::revision`]). What is changed in it after that is asked about.
    given_up: Vec<Which>,
    /// What the person agreed to end: the pane, and which connection or run in it they were asked about
    /// ([`Ui::connection`], [`Ending::which`]). What connected or began to run after that is asked about.
    agreed: Vec<Which>,
}

impl ToClose {
    fn new(what: What, panes: Vec<Id>) -> Self {
        Self { what, panes, given_up: Vec::new(), agreed: Vec::new() }
    }
    /// Whether both ask for the same: one window, tab or pane, or the same panes (a window and its only tab).
    pub fn same(&self, other: &Self) -> bool {
        self.what == other.what
            || self.panes.len() == other.panes.len() && self.panes.iter().all(|p| other.panes.contains(p))
    }
}

/// The place of a pane that is alone in its tab, or shown alone.
const WHOLE: Area = Area { x: 0.0, y: 0.0, w: 1.0, h: 1.0 };

pub struct Tab {
    pub id: String,
    pub title: String,
    pub color: String,
    pub pinned: bool,
    pub layout: Node,
    pub active: Id,
    pub focus_mode: bool,
    pub unseen: bool,
    pub renamed: bool,
    /// A new tab: it shows the hosts until one is chosen.
    pub blank: bool,
    /// The window it is in: 0 is the main one.
    pub win: u32,
}

/// What a host and its folders say about how its terminals look.
#[derive(Clone, PartialEq)]
pub struct HostLook {
    font_size: Option<u16>,
    theme: Option<String>,
    highlight: Option<String>,
}

impl HostLook {
    fn of(o: &Options) -> Self {
        Self { font_size: o.font_size, theme: o.theme.clone(), highlight: o.highlight.clone() }
    }
}

pub struct PaneView {
    pub renderer: Renderer,
    /// What its host asked for when the renderer was made or last changed.
    pub look: HostLook,
    pub rows: Rc<VecModel<Image>>,
    pub size: (f32, f32),
    pub chosen: bool,
    pub last_paint: Instant,
    pub queued: bool,
    pub note: String,
    pub clicks: (Instant, u8, usize, usize),
    pub dragging: bool,
    pub focused: bool,
    /// What Assist shows over this pane, drawn once per change: never in the terminal's rows (ADR 0032 §4).
    pub assist: crate::assist::Shown,
    /// Someone typed here while an AI program holds it: whether the words about that show, and which showing it
    /// is, so the one that hides them knows when it is late (`hands.rs`).
    pub kept: (bool, u64),
}

impl Ui {
    pub(crate) fn scale(&self) -> f32 {
        use slint::ComponentHandle;
        match self.wins.borrow().get(&self.win.get()) {
            Some(w) => w.window().scale_factor(),
            None => self.app.window().scale_factor(),
        }
    }

    /// The options a session's host works with, its groups' filled in. Asked on every key, so kept.
    pub fn options_of(&self, s: &Live) -> Option<shellglow_core::model::Options> {
        let h = s.host.as_deref()?;
        if let Some(o) = self.options.borrow().get(h) {
            return Some(o.clone());
        }
        let o = hosts::effective(&self.core.host(h)?, &self.core.groups());
        self.options.borrow_mut().insert(h.to_string(), o.clone());
        Some(o)
    }

    /// The colours a terminal with these options has.
    pub fn theme_of(&self, o: &Options) -> theme::TermTheme {
        let mut name = o.theme.clone().unwrap_or_else(|| self.core.settings.text("terminal.theme"));
        if name == "auto" {
            name = match self.app.global::<crate::Theme>().get_look() {
                crate::Look::Light => "Yard Day",
                crate::Look::Contrast => "High Contrast",
                crate::Look::Dark => "Yard Night",
            }
            .into();
        }
        theme::by_name(&name)
    }
    /// A renderer with the font, size and colours a terminal with these options has.
    pub fn renderer_of(&self, o: &Options) -> Option<Renderer> {
        let set = &self.core.settings;
        let pt = self.core.decided_number(o.font_size.map(u32::from), "terminal.font_size");
        let pt = f32::from(u16::try_from(pt).unwrap_or(13));
        let font = shellglow_core::terminal::fonts::find(&set.text("terminal.font_family"));
        let size = pt * 1.15 * self.scale();
        Renderer::with_font(size, 1.0, self.theme_of(o), &font)
            .or_else(|| Renderer::new(size, 1.0, theme::default_theme(), None))
    }
    /// A renderer dressed for one session.
    fn view_for(&self, s: &Live) -> Option<PaneView> {
        let o = self.options_of(s).unwrap_or_default();
        let mut renderer = self.renderer_of(&o)?;
        renderer.set_highlighter(Some(self.highlighter_for(s, &o)));
        let (w, h) = renderer.cell();
        s.with(|t| t.set_cell_px(w as u16, h as u16));
        Some(PaneView {
            renderer,
            look: HostLook::of(&o),
            rows: Rc::new(VecModel::default()),
            size: (0.0, 0.0),
            chosen: true,
            last_paint: Instant::now() - Duration::from_secs(1),
            queued: false,
            note: String::new(),
            clicks: (Instant::now() - Duration::from_secs(9), 0, 0, 0),
            dragging: false,
            focused: false,
            assist: crate::assist::Shown::default(),
            kept: (false, 0),
        })
    }

    /// What a session is called in tabs and pane titles: the host's name as it was saved or typed, or for a
    /// terminal of this computer, the title its program gives itself.
    pub fn name_of(&self, s: &Live) -> String {
        let host = s.host.as_deref().and_then(|h| {
            if let Some(l) = self.labels.borrow().get(h) {
                return Some(l.clone());
            }
            let label = self.core.host(h).map(|x| x.label)?;
            self.labels.borrow_mut().insert(h.to_string(), label.clone());
            Some(label)
        });
        host.filter(|l| !l.is_empty()).unwrap_or_else(|| s.title())
    }
    /// A pane's title: its name, and what the server says it is doing.
    fn pane_title(&self, s: &Live) -> String {
        let (name, live) = (self.name_of(s), s.title());
        if live.is_empty() || live == name { name } else { format!("{name}  ·  {live}") }
    }

    // ---- opening ----

    /// The size a terminal has at this place among the panes of the window worked in, before its pane is there.
    /// `load`: with the strip of a server's load under the panes; `held`: with an AI program's in its pane. None
    /// where it has no room, or while a remote desktop fills the screen, which says nothing about the window after.
    fn size_at(&self, o: &Options, load: bool, held: bool, at: Area) -> Option<(usize, usize)> {
        let room = match self.wins.borrow().get(&self.win.get()) {
            Some(w) => w.invoke_room(at.x, at.y, at.w, at.h, load, held),
            None => self.app.invoke_room(at.x, at.y, at.w, at.h, load, held),
        };
        if room.w < 20.0 || room.h < 20.0 || self.api().get_fullscreen() {
            return None;
        }
        let k = self.scale();
        self.renderer_of(o).map(|r| r.fit(room.w * k, room.h * k))
    }
    /// The size to open a terminal with that gets the keyboard at this place. It has it from the start: a shell may
    /// read its width only as a line begins (FreeBSD's `sh` does), and would go on wrapping its first line by the
    /// one it was opened with, whatever it is told next.
    fn first_size(&self, o: &Options, protocol: Protocol, at: Area) -> (usize, usize) {
        // Where it can't be known, the pane says it once it can.
        self.size_at(o, self.shows_load(o, protocol), false, at).unwrap_or((100, 30))
    }
    fn host_size(&self, id: &str, at: Area) -> (usize, usize) {
        let h = self.core.host(id).unwrap_or_default();
        self.first_size(&hosts::effective(&h, &self.core.groups()), h.protocol, at)
    }
    fn shell_size(&self, at: Area) -> (usize, usize) {
        self.first_size(&Options::default(), Protocol::Shell, at)
    }
    /// The size of a program of this computer in a new tab.
    pub fn new_size(&self) -> (usize, usize) {
        self.within(0, || self.shell_size(WHOLE))
    }
    /// Tell the terminals of the tab this pane is in the sizes they have in its window, or will have once it is in
    /// front: some were opened, or connect again, before their place was known.
    fn fit_tab(&self, pane: &str) {
        let (win, active, places) = {
            let st = self.state.borrow();
            let Some(t) = st.tabs.iter().find(|t| holds(&t.layout, pane)) else { return };
            let alone = t.focus_mode.then_some(t.active.as_str());
            (
                t.win,
                t.active.clone(),
                t.layout.panes().into_iter().map(|p| (place_of(&t.layout, alone, &p), p)).collect::<Vec<_>>(),
            )
        };
        let load = self.core.session(&active).is_some_and(|s| self.has_load(&s));
        for (at, pane) in places {
            // A view of what an AI program runs has no shell to tell.
            if let Some(s) = self.core.session(&pane).filter(|s| !s.is_view()) {
                let o = self.options_of(&s).unwrap_or_default();
                if let Some(size) = self.within(win, || self.size_at(&o, load, s.held().is_some(), at)) {
                    s.resize(size.0, size.1);
                }
            }
        }
    }
    /// The same for the tabs behind in the window worked in that are still connecting, whose shells are yet to be
    /// told a size.
    fn fit_waiting(&self) {
        for s in self.core.sessions() {
            if matches!(s.state(), LiveState::Connecting(_))
                && self.pane_win(&s.id) == Some(self.win.get())
                && !self.laid_out(&s.id)
            {
                self.fit_tab(&s.id);
            }
        }
    }

    /// `front`: the new tab comes to the front, as a tab the person opened does. Otherwise it is added behind
    /// what they are looking at, and nothing they are doing is disturbed.
    fn add_tab(self: &Rc<Self>, s: &Live, front: bool) {
        // It comes in the main window, whichever it is opened from.
        let Some(v) = self.within(0, || self.view_for(s)) else {
            self.core.close_session(&s.id);
            return;
        };
        let color = s.host.as_deref().and_then(|h| self.core.host(h)).map(|h| h.color).unwrap_or_default();
        let shown = {
            let mut st = self.state.borrow_mut();
            st.views.insert(s.id.clone(), v);
            let tab = Tab {
                id: s.id.clone(),
                title: self.name_of(s),
                color,
                pinned: false,
                layout: Node::pane(&s.id),
                active: s.id.clone(),
                focus_mode: false,
                unseen: false,
                renamed: false,
                blank: false,
                win: 0,
            };
            // A host chosen in a new tab opens in that tab.
            let here = st.at(0);
            let on_hosts = self.app.global::<crate::Api>().get_page() == "hosts";
            match st.tabs.get_mut(here) {
                Some(t) if front && t.blank && on_hosts => *t = tab,
                _ => {
                    st.tabs.push(tab);
                    if front {
                        st.tab = st.tabs.len() - 1;
                    }
                }
            }
            // Behind: it is still the one in view when the main window had no tab of its own.
            front || st.tabs.get(st.at(0)).is_some_and(|t| t.id == s.id)
        };
        self.within(0, || {
            if front {
                self.api().set_page("terminal".into());
                self.close_sheet();
            }
            self.refresh_tabs();
            if shown {
                self.refresh_panes();
            }
        });
    }
    /// A tab for something that isn't a terminal (see `content.rs`).
    pub fn add_content_tab(self: &Rc<Self>, c: Rc<dyn Content>) {
        let id = c.id().to_string();
        let color = c.host().and_then(|h| self.core.host(&h)).map(|h| h.color).unwrap_or_default();
        let title = c.title(self);
        self.hold_content(c);
        {
            let mut st = self.state.borrow_mut();
            let tab = Tab {
                id: id.clone(),
                title,
                color,
                pinned: false,
                layout: Node::pane(&id),
                active: id,
                focus_mode: false,
                unseen: false,
                renamed: false,
                blank: false,
                win: 0,
            };
            let here = st.at(0);
            let on_hosts = self.app.global::<crate::Api>().get_page() == "hosts";
            match st.tabs.get_mut(here) {
                Some(t) if t.blank && on_hosts => *t = tab,
                _ => {
                    st.tabs.push(tab);
                    st.tab = st.tabs.len() - 1;
                }
            }
        }
        self.within(0, || {
            self.api().set_page("terminal".into());
            self.close_sheet();
            self.refresh_tabs();
            self.refresh_panes();
        });
    }
    pub fn open_in_tab(self: &Rc<Self>, host: &str) {
        let size = self.within(0, || self.host_size(host, WHOLE));
        match self.core.open_host(host, size) {
            Ok(s) => self.add_tab(&s, true),
            Err(e) => self.toast_error(&e),
        }
    }
    pub fn show_session(self: &Rc<Self>, s: &Live) {
        self.add_tab(s, true);
    }
    /// A session the core opened by itself gets its tab. One an AI program holds (a terminal it opened, a view of
    /// what it runs) comes in behind what the person is doing, unless they asked for it in front; any other comes
    /// to the front as it always did.
    pub fn session_opened(self: &Rc<Self>, s: &Live) {
        let behind = s.held().is_some() && !self.core.settings.bool("ai_terminals.focus_new");
        self.add_tab(s, !behind);
        self.fit_tab(&s.id);
    }
    /// A new tab starts where every connection starts: the hosts.
    pub fn new_tab(self: &Rc<Self>) {
        let title = self.say("new-tab", "", "");
        self.in_main(|| {
            {
                let mut st = self.state.borrow_mut();
                st.next += 1;
                let id = format!("new-{}", st.next);
                st.tabs.push(Tab {
                    layout: Node::pane(&id),
                    active: id.clone(),
                    id,
                    title,
                    color: String::new(),
                    pinned: false,
                    focus_mode: false,
                    unseen: false,
                    renamed: false,
                    blank: true,
                    win: 0,
                });
                st.tab = st.tabs.len() - 1;
                st.group = None;
            }
            self.show_blank();
        });
    }
    /// The hosts, ready for typing.
    fn show_blank(self: &Rc<Self>) {
        let a = self.api();
        a.set_host_search("".into());
        self.go("hosts");
        a.set_host_turn(a.get_host_turn() + 1);
        self.refresh_tabs();
    }
    /// Open the first shell of this computer.
    pub fn local_shell(self: &Rc<Self>) {
        self.open_shell_choice("");
    }
    pub fn new_shell(self: &Rc<Self>, label: &str) {
        if let Some(p) = self.core.shells().into_iter().find(|p| p.label == label) {
            self.open_shell_choice(&p.path);
        }
    }
    fn open_shell_choice(self: &Rc<Self>, choice: &str) {
        match self.core.open_shell(choice, None, self.new_size()) {
            Ok(s) => {
                self.core.remember_shell(&s.title());
                self.add_tab(&s, true);
            }
            Err(e) => self.toast_error(&e),
        }
    }

    /// Put the first demo session beside the second, in one tab.
    pub fn demo_join(self: &Rc<Self>, other: &str) {
        {
            let mut st = self.state.borrow_mut();
            st.tabs.retain(|t| t.id != other);
            st.tab = 0;
            if let Some(t) = st.tabs.first_mut() {
                let me = t.active.clone();
                t.layout.split(&me, other, Split::Columns);
                t.layout.set_ratio(&[], 0.6);
            }
        }
        self.refresh_tabs();
        self.refresh_panes();
    }

    // ---- tabs ----

    pub fn refresh_tabs(&self) {
        let wins: Vec<u32> = std::iter::once(0).chain(self.wins.borrow().keys().copied()).collect();
        for win in wins {
            self.refresh_strip(win);
        }
    }
    /// The tab strip of one window.
    fn refresh_strip(&self, win: u32) {
        let st = self.state.borrow();
        let front = st.at(win);
        let rows: Vec<TabRow> = st
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, t)| t.win == win)
            .map(|(i, t)| {
                let none = if t.blank { -1 } else { 3 };
                let panes = t.layout.panes();
                // A terminal an AI program holds says so whatever the settings; its own mark stands for the
                // program, so the mark of one that only passed by isn't drawn beside it.
                let held = if t.blank { None } else { self.held_mark(&panes, &t.active) };
                // The mark stays while any session of the tab was used by an AI program. It shows what passed, so
                // it is left out when the person turned such marks off.
                let ai = panes
                    .iter()
                    .find_map(|p| self.core.session(p).and_then(|s| s.ai_user()))
                    .filter(|_| held.is_none() && self.core.settings.bool("ai_terminals.activity_marks"));
                // What isn't a terminal says its own icon and how it is.
                let content = self.content(&t.active);
                let icon = match &content {
                    Some(c) => c.icon(),
                    None if t.blank => "new",
                    None => "terminal",
                };
                let state = match &content {
                    Some(c) => number(&c.state()),
                    None => self.core.session(&t.active).map_or(none, |s| number(&s.state())),
                };
                // The program's name is in the tab's own words too, not only in its mark.
                let title = match &held {
                    Some(h) => Self::held_title(&t.title, &h.holder),
                    None => t.title.clone(),
                };
                TabRow {
                    ai_used: ai.is_some(),
                    ai: ai.unwrap_or_default().into(),
                    id: t.id.as_str().into(),
                    title: title.into(),
                    icon: icon.into(),
                    state,
                    active: i == front,
                    unseen: t.unseen,
                    tone: t.color.as_str().into(),
                    panes: panes.len() as i32,
                    held: held.is_some(),
                    held_view: held.as_ref().is_some_and(|h| h.view),
                    held_state: held.as_ref().map_or(0, |h| h.state),
                    held_text: held.as_ref().map(|h| h.text.clone()).unwrap_or_default().into(),
                    holder: held.map(|h| h.holder).unwrap_or_default().into(),
                }
            })
            .collect();
        if let Some(w) = self.wins.borrow().get(&win) {
            w.set_name(st.tabs.get(front).map(|t| t.title.clone()).unwrap_or_default().into());
        }
        let terminals = st.tabs.iter().filter(|t| t.win == 0 && !t.blank).count() as i32;
        drop(st);
        let old = match self.tab_lists.borrow().get(&win) {
            Some(l) if win != 0 => l.clone(),
            _ => self.tab_rows.clone(),
        };
        self.within(win, || {
            self.api().set_lone(win != 0 && rows.len() == 1);
            self.api().set_terminals(terminals);
            // The robot button follows the tab in front.
            self.refresh_assist();
        });
        // Rows change in place: a new list would end the drag that is going on.
        let same = old.row_count() == rows.len() && old.iter().zip(&rows).all(|(a, b)| a.id == b.id);
        if same {
            for (i, r) in rows.into_iter().enumerate() {
                if old.row_data(i).as_ref() != Some(&r) {
                    old.set_row_data(i, r);
                }
            }
        } else {
            old.set_vec(rows);
        }
    }
    pub fn pick_tab(self: &Rc<Self>, i: usize) {
        let win = {
            let mut st = self.state.borrow_mut();
            let Some(t) = st.tabs.get_mut(i) else { return };
            t.unseen = false;
            let win = t.win;
            let id = t.id.clone();
            if win == 0 {
                st.tab = i;
            } else {
                st.fronts.insert(win, id);
            }
            win
        };
        // In another window: bring that forward.
        if win != self.win.get()
            && let Some(w) = self.wins.borrow().get(&win)
        {
            crate::raise(w.window());
        }
        self.within(win, || {
            if self.state.borrow().tabs.get(i).is_some_and(|t| t.blank) {
                return self.show_blank();
            }
            self.api().set_page("terminal".into());
            self.find_close();
            self.refresh_tabs();
            self.refresh_panes();
        });
    }
    pub fn tab_index(&self, id: &str) -> Option<usize> {
        self.state.borrow().tabs.iter().position(|t| t.id == id)
    }
    /// Put a tab at a place among the tabs of its window.
    pub fn place_tab(&self, id: &str, to: i32) {
        {
            let mut st = self.state.borrow_mut();
            let front = st.tabs.get(st.tab).map(|t| t.id.clone());
            let Some(i) = st.tabs.iter().position(|t| t.id == id) else { return };
            let t = st.tabs.remove(i);
            let at = st.tabs_of(t.win).get(to.max(0) as usize).copied().unwrap_or(st.tabs.len());
            st.tabs.insert(at, t);
            if let Some(n) = front.and_then(|f| st.tabs.iter().position(|t| t.id == f)) {
                st.tab = n;
            }
        }
        self.refresh_tabs();
    }
    pub fn next_tab(self: &Rc<Self>, by: i32) {
        let next = {
            let st = self.state.borrow();
            let win = self.win.get();
            let list = st.tabs_of(win);
            let front = st.at(win);
            let n = list.len() as i32;
            let at = list.iter().position(|i| *i == front).unwrap_or(0) as i32;
            if n == 0 { None } else { list.get((at + by).rem_euclid(n) as usize).copied() }
        };
        if let Some(i) = next {
            self.pick_tab(i);
        }
    }

    // ---- windows of their own ----

    /// Move a tab into a new window. `grab` is where in the tab the pointer holds it: then the window
    /// follows the pointer, as a browser's does.
    pub fn detach_tab(self: &Rc<Self>, id: &str, grab: Option<(f32, f32)>) {
        let Some(i) = self.tab_index(id) else { return };
        let from = match self.state.borrow().tabs.get(i) {
            Some(t) if !t.blank => t.win,
            _ => return,
        };
        if grab.is_some() {
            // The old window is done with this press.
            self.let_go(from);
        }
        let win = {
            let mut st = self.state.borrow_mut();
            st.next += 1;
            st.next as u32
        };
        let Some(w) = crate::new_window(self, win) else { return };
        let size = self.within(from, || match self.wins.borrow().get(&from) {
            Some(w) => w.window().size(),
            None => self.app.window().size(),
        });
        if let Some(t) = self.state.borrow_mut().tabs.get_mut(i) {
            t.win = win;
        }
        self.state.borrow_mut().settle();
        let list = Rc::new(VecModel::default());
        w.global::<crate::Api>().set_tabs(ModelRc::from(list.clone()));
        w.global::<crate::Api>().set_page("terminal".into());
        w.global::<crate::Api>().set_dock_open(self.within(from, || self.api().get_dock_open()));
        self.tab_lists.borrow_mut().insert(win, list);
        // A little smaller than where it came from, in sizes that mean the same on a screen of another
        // sharpness: the new window may open on another monitor.
        let k = self.app.window().scale_factor().max(0.25);
        let wide = (size.width as f32 / k * 0.8).max(640.0);
        let tall = (size.height as f32 / k * 0.8).max(420.0);
        w.window().set_size(slint::LogicalSize::new(wide, tall));
        let (x, y) = self.screen.get();
        let (gx, gy) = grab.unwrap_or((90.0, 16.0));
        w.window()
            .set_position(slint::LogicalPosition::new(x as f32 / k - 8.0 - gx, y as f32 / k - 6.0 - gy));
        let weak = w.as_weak();
        self.wins.borrow_mut().insert(win, w);
        self.dress();
        self.within(win, || {
            self.refresh_tabs();
            self.refresh_panes();
        });
        if let Some(w) = self.wins.borrow().get(&win) {
            let _ = w.show();
        }
        if from == 0 {
            self.after_move();
        } else if !self.state.borrow().tabs.iter().any(|t| t.win == from) {
            self.drop_window(from);
        } else {
            self.within(from, || self.refresh_panes());
        }
        if grab.is_some() {
            // Its real window exists a moment later.
            let _ = slint::spawn_local(async move {
                use slint::winit_030::WinitWindowAccessor;
                let Some(w) = weak.upgrade() else { return };
                if let Ok(n) = w.window().winit_window().await {
                    crate::ui::with_ui(|ui| ui.follow(win, &n, (gx, gy)));
                }
            });
        }
    }
    // ---- panes carried out of their tab, and tabs carried into another ----

    /// A pane is carried by its title: show where it would go, and put it there when let go.
    pub fn pane_drag(self: &Rc<Self>, id: &str, x: f32, y: f32, kind: i32) {
        let a = self.api();
        let scale = self.app.global::<crate::Theme>().get_scale();
        let outside = x < 0.0 || y < 0.0 || x >= a.get_win_width() || y >= a.get_win_height();
        let strip = a.get_strip_x();
        let on_strip = !outside && y < 44.0 * scale && x >= strip;
        let win = self.win.get();
        let at = {
            let n = self.state.borrow().tabs_of(win).len() as i32;
            (((x - strip) / a.get_slot().max(1.0)).round() as i32).clamp(0, n)
        };
        if kind == 0 {
            a.set_drag_pane(id.into());
            a.set_drag_x(x);
            a.set_drag_y(y);
            a.set_drag_hint(if on_strip {
                1
            } else if outside {
                2
            } else {
                0
            });
            a.set_drop_at(if on_strip { at } else { -1 });
            return;
        }
        a.set_drag_pane("".into());
        a.set_drag_hint(0);
        a.set_drop_at(-1);
        if kind != 1 {
            a.set_drop_pane("".into());
            return;
        }
        let onto = a.get_drop_pane().to_string();
        a.set_drop_pane("".into());
        if on_strip {
            self.pane_to_tab(id, at);
        } else if !onto.is_empty() && onto != id {
            self.swap_panes(id, &onto);
        } else if outside && let Some(tab) = self.pane_to_tab(id, i32::MAX) {
            self.detach_tab(&tab, None);
        }
    }
    /// Two panes of one tab change places.
    pub fn swap_panes(&self, a: &str, b: &str) {
        {
            let mut st = self.state.borrow_mut();
            let both = |t: &&mut Tab| {
                let p = t.layout.panes();
                p.iter().any(|x| x == a) && p.iter().any(|x| x == b)
            };
            let Some(t) = st.tabs.iter_mut().find(both) else { return };
            t.layout.swap(a, b);
            t.active = a.into();
        }
        self.refresh_panes();
    }
    /// Take a pane out of its tab and make it a tab of its own, beside the others. Returns the new tab.
    pub fn pane_to_tab(self: &Rc<Self>, id: &str, at: i32) -> Option<String> {
        let (tab, win) = {
            let mut st = self.state.borrow_mut();
            let i = st.tabs.iter().position(|t| holds(&t.layout, id))?;
            let t = st.tabs.get_mut(i)?;
            // The only one is a tab already.
            let rest = t.layout.clone().remove(id).filter(|_| t.layout.panes().len() > 1)?;
            t.layout = rest;
            if t.active == id {
                t.active = t.layout.panes().into_iter().next().unwrap_or_default();
            }
            t.focus_mode = false;
            let (win, color) = (t.win, t.color.clone());
            st.next += 1;
            let tab = format!("pane-{}", st.next);
            let title = match self.content(id) {
                Some(c) => c.title(self),
                None => self.core.session(id).map(|s| self.name_of(&s)).unwrap_or_default(),
            };
            st.tabs.push(Tab {
                id: tab.clone(),
                title,
                color,
                pinned: false,
                layout: Node::pane(id),
                active: id.into(),
                focus_mode: false,
                unseen: false,
                renamed: false,
                blank: false,
                win,
            });
            (tab, win)
        };
        self.within(win, || self.place_tab(&tab, at));
        if let Some(i) = self.tab_index(&tab) {
            self.within(win, || self.pick_tab(i));
        }
        Some(tab)
    }
    /// A carried tab is held over another tab: that one comes forward, so the carried one can be dropped
    /// into its terminals.
    pub fn peek_tab(self: &Rc<Self>, at: i32) {
        let win = self.win.get();
        let found = {
            let st = self.state.borrow();
            let mine = st.tabs_of(win);
            usize::try_from(at).ok().and_then(|n| mine.get(n).copied()).filter(|i| st.at(win) != *i)
        };
        let Some(i) = found else { return };
        if self.state.borrow().tabs.get(i).is_some_and(|t| !t.blank) {
            self.pick_tab(i);
        }
    }
    /// The tab in front is carried over its own terminals: its neighbour comes forward, so it can go beside
    /// that one.
    pub fn tab_make_room(self: &Rc<Self>, id: &str) {
        let win = self.win.get();
        let next = {
            let st = self.state.borrow();
            let mine = st.tabs_of(win);
            let at = mine.iter().position(|i| st.tabs.get(*i).is_some_and(|t| t.id == id));
            let usable = |i: &&usize| st.tabs.get(**i).is_some_and(|t| !t.blank && t.id != id);
            let before = at.and_then(|at| mine.iter().take(at).rev().find(usable));
            before.or_else(|| mine.iter().find(usable)).copied()
        };
        if let Some(i) = next {
            self.pick_tab(i);
        }
    }
    /// A tab let go over the terminals of a window: its panes go beside the tab in front there.
    pub fn tab_into(self: &Rc<Self>, id: &str) {
        let to = self.win.get();
        self.join_tab(id, to);
    }
    fn join_tab(self: &Rc<Self>, id: &str, to: u32) {
        let from = {
            let mut st = self.state.borrow_mut();
            let Some(i) = st.tabs.iter().position(|t| t.id == id && !t.blank) else { return };
            let front = st.at(to);
            let Some(target) = st.tabs.get(front).filter(|t| !t.blank && t.id != id) else { return };
            let Some(source) = st.tabs.get(i) else { return };
            let Some(joined) = target.layout.clone().join(source.layout.clone(), Split::Columns) else {
                drop(st);
                return self.toast(&self.say("too-many-panes", "", ""), 1);
            };
            let from = source.win;
            let moved = st.tabs.remove(i);
            if i < st.tab {
                st.tab -= 1;
            }
            let front = if i < front { front - 1 } else { front };
            if let Some(t) = st.tabs.get_mut(front) {
                t.layout = joined;
                t.active = moved.active;
                t.focus_mode = false;
            }
            st.settle();
            from
        };
        if from != to && !self.state.borrow().tabs.iter().any(|t| t.win == from) {
            self.drop_window(from);
        } else if from != to {
            self.within(from, || {
                self.refresh_tabs();
                self.refresh_panes();
            });
        }
        if from == 0 || to == 0 {
            self.after_move();
        }
        self.within(to, || {
            self.refresh_tabs();
            self.refresh_panes();
        });
    }

    /// End a press or a tab drag in a window, whatever became of the mouse button.
    pub fn let_go(&self, win: u32) {
        use slint::platform::{PointerEventButton, WindowEvent};
        self.within(win, || self.api().set_drag_from(-1));
        let up = WindowEvent::PointerReleased {
            position: slint::LogicalPosition::new(-1000.0, -1000.0),
            button: PointerEventButton::Left,
        };
        // The list of windows is let go before the event: what it sets off may open or close one.
        let w = self.wins.borrow().get(&win).map(ComponentHandle::clone_strong);
        match w {
            Some(w) => w.window().dispatch_event(up),
            None if win == 0 => self.app.window().dispatch_event(up),
            None => {}
        }
    }
    /// A drag that lost its mouse button or its window (a screenshot, another program) ends.
    pub fn end_lost_drag(&self, win: u32) {
        let dragging = self.within(win, || self.api().get_drag_from() >= 0);
        if dragging {
            self.let_go(win);
        }
    }
    /// A finger or a pen on window `win` came down, moved or lifted, at `at` on the screen. A window it carries
    /// follows it; lifted, the window is let go as a mouse would let it go.
    pub fn touched(
        self: &Rc<Self>,
        win: u32,
        id: u64,
        phase: slint::winit_030::winit::event::TouchPhase,
        at: Option<(i32, i32)>,
    ) {
        use slint::winit_030::WinitWindowAccessor;
        use slint::winit_030::winit::event::TouchPhase;
        let mine = |f: &crate::ui::Finger| f.win == win && f.id == id;
        match phase {
            TouchPhase::Started => {
                if self.finger.get().is_none() {
                    self.finger.set(Some(crate::ui::Finger { win, id, carries: None }));
                }
            }
            TouchPhase::Moved => {
                let Some(f) = self.finger.get().filter(mine) else { return };
                let (Some((cw, dx, dy)), Some((x, y))) = (f.carries, at) else { return };
                let to = slint::winit_030::winit::dpi::PhysicalPosition::new(x - dx, y - dy);
                let go = |n: &slint::winit_030::winit::window::Window| n.set_outer_position(to);
                let w = self.wins.borrow().get(&cw).map(ComponentHandle::clone_strong);
                match w {
                    Some(w) => w.window().with_winit_window(go),
                    None if cw == 0 => self.app.window().with_winit_window(go),
                    None => None,
                };
            }
            TouchPhase::Ended | TouchPhase::Cancelled => {
                if self.finger.get().is_some_and(|f| mine(&f)) {
                    self.finger.set(None);
                    // After the window has seen it.
                    let ui = self.clone();
                    slint::Timer::single_shot(Duration::ZERO, move || ui.land());
                }
            }
        }
    }
    /// A finger or a pen holds the pointer: window `win` (its system window `n`) follows it from now on. False
    /// for the mouse, or where a window can't be placed (Wayland): then the system carries it.
    fn carried_by_finger(&self, win: u32, n: &slint::winit_030::winit::window::Window) -> bool {
        let Some(f) = self.finger.get() else { return false };
        let Ok(o) = n.outer_position() else { return false };
        let (x, y) = self.screen.get();
        self.finger.set(Some(crate::ui::Finger { carries: Some((win, x - o.x, y - o.y)), ..f }));
        true
    }
    /// Let a new window hang on the pointer by its tab.
    fn follow(&self, win: u32, n: &slint::winit_030::winit::window::Window, (gx, gy): (f32, f32)) {
        let k = n.scale_factor() as f32;
        let (Ok(o), Ok(i)) = (n.outer_position(), n.inner_position()) else {
            // No positions here (Wayland): the system can still carry it.
            if self.held.get() {
                crate::carry_window(n);
            }
            return;
        };
        let dx = i.x - o.x + ((8.0 + gx) * k) as i32;
        let dy = i.y - o.y + ((6.0 + gy) * k) as i32;
        let (x, y) = self.screen.get();
        n.set_outer_position(slint::winit_030::winit::dpi::PhysicalPosition::new(x - dx, y - dy));
        if self.held.get() || self.finger.get().is_some() {
            let s = n.inner_size();
            *self.carry.borrow_mut() = Some(crate::ui::Carry { win, dx, dy, size: (s.width, s.height) });
            if !self.carried_by_finger(win, n) {
                crate::carry_window(n);
            }
        }
    }
    /// Bring the main window up and forward, from the tray or wherever it was (where the PIN is typed).
    pub fn show_main(&self) {
        let _ = self.app.window().show();
        crate::raise(self.app.window());
    }
    /// What our own title bar asks of the window.
    pub fn window_do(&self, what: &str) {
        use slint::winit_030::WinitWindowAccessor;
        if what == "main" {
            return self.show_main();
        }
        let win = self.win.get();
        let act = |w: &slint::Window| match what {
            "min" => w.set_minimized(true),
            "max" => w.set_maximized(!w.is_maximized()),
            "restore" => crate::raise(w),
            "drag" => {
                w.with_winit_window(|n| {
                    if !self.carried_by_finger(win, n) {
                        crate::carry_window(n);
                    }
                });
            }
            _ => {}
        };
        let w = self.wins.borrow().get(&win).map(ComponentHandle::clone_strong);
        match w {
            Some(w) => act(w.window()),
            None => act(self.app.window()),
        }
        if what == "close" {
            // Once the button's own callback has ended.
            slint::Timer::single_shot(Duration::ZERO, move || {
                crate::ui::with_ui(|ui| {
                    if win == 0 {
                        ui.app.window().dispatch_event(slint::platform::WindowEvent::CloseRequested);
                    } else {
                        let _ = ui.ask_close_window(win);
                    }
                });
            });
        }
    }
    /// The only tab of a window is dragged: the window goes along.
    pub fn move_window(&self) {
        use slint::winit_030::WinitWindowAccessor;
        let win = self.win.get();
        let Some(w) = self.wins.borrow().get(&win).map(ComponentHandle::clone_strong) else { return };
        let (x, y) = self.screen.get();
        w.window().with_winit_window(|n| {
            if let Ok(o) = n.outer_position() {
                let s = n.inner_size();
                let c = crate::ui::Carry { win, dx: x - o.x, dy: y - o.y, size: (s.width, s.height) };
                *self.carry.borrow_mut() = Some(c);
            }
            if !self.carried_by_finger(win, n) {
                crate::carry_window(n);
            }
        });
    }
    /// The window and place among its tabs that a carried window is held over; `-1` is over its terminals.
    fn target(&self) -> Option<(u32, i32)> {
        use slint::winit_030::WinitWindowAccessor;
        let carry = self.carry.borrow();
        let c = carry.as_ref()?;
        let (x, y) = {
            let wins = self.wins.borrow();
            let at = wins.get(&c.win)?.window().with_winit_window(|n| {
                let s = n.inner_size();
                // Snapped to an edge of the screen: it isn't on the pointer any more.
                let same = (s.width, s.height) == c.size;
                n.outer_position().ok().filter(|_| same)
            });
            let at = at.flatten()?;
            (at.x + c.dx, at.y + c.dy)
        };
        let mut others: Vec<u32> = std::iter::once(0).chain(self.wins.borrow().keys().copied()).collect();
        others.retain(|w| *w != c.win);
        for win in others {
            let spot = |w: &slint::Window| {
                w.with_winit_window(|n| {
                    let i = n.inner_position().ok().filter(|_| n.is_minimized() != Some(true))?;
                    let k = n.scale_factor() as f32;
                    let s = n.inner_size();
                    Some((
                        (x - i.x) as f32 / k,
                        (y - i.y) as f32 / k,
                        s.width as f32 / k,
                        s.height as f32 / k,
                    ))
                })
                .flatten()
            };
            let found = match self.wins.borrow().get(&win) {
                Some(w) => spot(w.window()),
                None => spot(self.app.window()),
            };
            let Some((lx, ly, wide, tall)) = found else { continue };
            let size = self.app.global::<crate::Theme>().get_scale();
            let (strip, slot) = self.within(win, || (self.api().get_strip_x(), self.api().get_slot()));
            if (0.0..44.0 * size).contains(&ly) && lx >= strip && lx < wide {
                let n = self.state.borrow().tabs_of(win).len() as i32;
                let at = ((lx - strip) / slot.max(1.0)).round() as i32;
                return Some((win, at.clamp(0, n)));
            }
            let shows = self.within(win, || {
                self.api().get_page() == "terminal" && self.api().get_panes().row_count() > 0
            });
            if shows && lx >= 0.0 && lx < wide && ly >= 44.0 * size && ly < tall {
                return Some((win, -1));
            }
        }
        None
    }
    /// While a window is carried: show where its tab would land.
    pub fn carried(&self) {
        if self.carry.borrow().is_none() {
            return;
        }
        let t = self.target();
        self.each_window(|a| {
            a.set_drop_at(-1);
            a.set_drop_panes(false);
        });
        match t {
            Some((win, -1)) => self.within(win, || self.api().set_drop_panes(true)),
            Some((win, at)) => self.within(win, || self.api().set_drop_at(at)),
            None => {}
        }
    }
    /// The carried window was let go: over a tab strip, its tab joins that window.
    pub fn land(self: &Rc<Self>) {
        let t = self.target();
        let Some(c) = self.carry.borrow_mut().take() else { return };
        self.each_window(|a| {
            a.set_drop_at(-1);
            a.set_drop_panes(false);
        });
        let Some((win, at)) = t else { return };
        let ids: Vec<String> = {
            let st = self.state.borrow();
            st.tabs.iter().filter(|t| t.win == c.win).map(|t| t.id.clone()).collect()
        };
        for id in ids {
            if at < 0 {
                self.join_tab(&id, win);
            } else {
                self.dock(&id, win, at);
            }
        }
    }
    /// Move a tab to another window, at a place among its tabs.
    pub fn dock(self: &Rc<Self>, id: &str, to: u32, at: i32) {
        let Some(i) = self.tab_index(id) else { return };
        let from = {
            let mut st = self.state.borrow_mut();
            let Some(t) = st.tabs.get_mut(i) else { return };
            std::mem::replace(&mut t.win, to)
        };
        if from == to {
            return;
        }
        self.place_tab(id, at);
        if from == 0 {
            self.state.borrow_mut().settle();
            self.after_move();
        } else if !self.state.borrow().tabs.iter().any(|t| t.win == from) {
            self.drop_window(from);
        } else {
            self.within(from, || self.refresh_panes());
        }
        if let Some(i) = self.tab_index(id) {
            self.within(to, || self.pick_tab(i));
        }
    }
    /// Close a window, after asking when something in it is still running. True when it is gone.
    pub fn ask_close_window(self: &Rc<Self>, win: u32) -> bool {
        let panes: Vec<Id> = {
            let st = self.state.borrow();
            st.tabs.iter().filter(|t| t.win == win).flat_map(|t| t.layout.panes()).collect()
        };
        // Locked: sessions still running are never ended unasked, nor a recovery code shown once thrown away; the
        // window goes down instead.
        if self.is_locked() && (self.running(&panes) || self.held_codes.borrow().contains_key(&win)) {
            if let Some(w) = self.wins.borrow().get(&win) {
                w.window().set_minimized(true);
            }
            return false;
        }
        self.ask_to_close(ToClose::new(What::Window(win), panes));
        !self.state.borrow().tabs.iter().any(|t| t.win == win)
    }
    /// Close this, after asking about what would be lost, in the window it is in. Asked for again while it is
    /// asked about, it stays one question.
    fn ask_to_close(self: &Rc<Self>, mut close: ToClose) {
        // First what is done in the background: a save that ended may be what this was waiting for already.
        self.documents_take_in();
        let Some(win) = self.still_to_close(&mut close) else { return };
        if !self.within(win, || self.is_asking_to_close(&close)) {
            self.close_or_ask(win, &close);
        }
    }
    /// Goes on with closing this after an answer.
    fn go_on_closing(self: &Rc<Self>, mut close: ToClose) {
        // First what is done in the background, such as a Replace all that ended while the question was open.
        self.documents_take_in();
        if let Some(win) = self.still_to_close(&mut close) {
            self.close_or_ask(win, &close);
        }
    }
    /// Asks the next thing there is to ask about closing this, or closes it when nothing is left. Things change
    /// while a question is open, so what is there now is looked at each time: an answer is about what the person
    /// was asked about, and about nothing else. A tab goes with its last pane, and a window with its last tab.
    fn close_or_ask(self: &Rc<Self>, win: u32, close: &ToClose) {
        if self.within(win, || self.asks_before_closing(close)) {
            return;
        }
        self.within(win, || close.panes.iter().for_each(|p| self.close_pane_now(p)));
        let empty = !self.state.borrow().tabs.iter().any(|t| t.win == win);
        if empty && matches!(close.what, What::Window(_)) {
            self.drop_window(win);
        }
    }
    /// Asks the next thing there is to ask before this closes, in the window being worked in. True when it can't
    /// close yet, false once nothing is left to ask.
    fn asks_before_closing(self: &Rc<Self>, close: &ToClose) -> bool {
        // What isn't saved is asked about first, by itself: it can be saved, which nothing else here can.
        let unsaved = self.unsaved_still(close);
        if !unsaved.is_empty() {
            // Nothing unsaved is thrown away behind the lock, and nobody is there to ask: it stays open.
            if !self.is_locked() {
                self.ask_save_then_close(unsaved, close.clone());
            }
            return true;
        }
        // A pane alone in its tab is that tab.
        let beside_others = |id: &str| {
            let st = self.state.borrow();
            st.tabs.iter().any(|t| holds(&t.layout, id) && t.layout.panes().len() > 1)
        };
        let stop = match &close.what {
            What::Pane(id) if beside_others(id) => STOP_PANE,
            What::Window(_) | What::Tab(_) | What::Pane(_) => STOP_TAB,
        };
        let Some((title, text, about)) = self.closing_question(close, stop) else { return false };
        let yes = self.say("close", "", "");
        let mut next = close.clone();
        self.prompt_closing(
            Some(close.clone()),
            &title,
            &text,
            &yes,
            None,
            Box::new(move |ui, yes, _| {
                if yes {
                    next.agreed.extend(about);
                    ui.go_on_closing(next);
                }
            }),
        );
        true
    }
    /// Asks what becomes of these unsaved changes, then goes on with closing.
    fn ask_save_then_close(self: &Rc<Self>, unsaved: Vec<Unsaved>, mut close: ToClose) {
        let state = |u: &Unsaved| Some((u.id.clone(), self.content(&u.id)?.revision(self)));
        let asked: Vec<Which> = unsaved.iter().filter_map(state).collect();
        self.ask_save(unsaved, Some(close.clone()), move |ui, saved| {
            if saved {
                // Saving takes a while, and the window can be used meanwhile: what was typed since, and what is
                // connected now, is asked about before anything closes.
                close.agreed.clear();
                ui.ask_to_close(close);
            } else {
                // They gave up the changes they were asked about, not those made while the question was open.
                close.given_up.extend(asked);
                ui.go_on_closing(close);
            }
        });
    }
    /// What closing this would lose that the person hasn't chosen to lose.
    fn unsaved_still(&self, close: &ToClose) -> Vec<Unsaved> {
        let given_up = |u: &Unsaved| {
            let now = self.content(&u.id).map(|c| c.revision(self));
            close.given_up.iter().any(|(id, then)| *id == u.id && Some(*then) == now)
        };
        self.unsaved_in(&close.panes).into_iter().filter(|u| !given_up(u)).collect()
    }
    /// Keeps in `close` only what is still there to close: not what has gone, nor what was taken out of that
    /// window or tab meanwhile. Returns the window it is in, or None when nothing is left of a tab or a pane.
    fn still_to_close(&self, close: &mut ToClose) -> Option<u32> {
        let what = &close.what;
        let panes = &mut close.panes;
        {
            let st = self.state.borrow();
            panes.retain(|p| {
                st.tabs.iter().find(|t| holds(&t.layout, p)).is_some_and(|t| match what {
                    What::Window(win) => t.win == *win,
                    What::Tab(id) => t.id == *id,
                    What::Pane(_) => true,
                })
            });
        }
        match what {
            What::Window(win) => Some(*win),
            What::Tab(_) | What::Pane(_) => panes.first().and_then(|p| self.pane_win(p)),
        }
    }
    /// What these panes hold and never saved is asked about before they close: save it, lose it, or stay.
    /// `then` runs once none of it stands in the way: it was saved, or the person chose to lose it. A save
    /// that fails, or isn't given a place, keeps everything open. It runs in the window that asked, whichever
    /// window the last document saved is in.
    pub fn ask_unsaved(self: &Rc<Self>, panes: &[Id], then: impl FnOnce(&Rc<Self>) + 'static) {
        self.ask_unsaved_then(panes, Box::new(then));
    }
    fn ask_unsaved_then(self: &Rc<Self>, panes: &[Id], then: AfterAll) {
        let win = self.win.get();
        let unsaved = self.unsaved_in(panes);
        if unsaved.is_empty() {
            return then(self);
        }
        // Nothing unsaved is thrown away behind the lock, and nobody is there to ask: it stays open.
        if self.is_locked() {
            return;
        }
        let (title, ..) = self.unsaved_question(&unsaved);
        if self.is_asking(win, &title) {
            return;
        }
        let panes = panes.to_vec();
        self.ask_save(unsaved, None, move |ui, saved| {
            ui.within(win, || {
                if saved {
                    // Saving takes a while, and asks where to: what was typed meanwhile into a document
                    // that was saved already, or had nothing to save, is asked about before anything closes.
                    ui.ask_unsaved_then(&panes, then);
                } else {
                    then(ui);
                }
            });
        });
    }
    /// Asks what becomes of what isn't saved. `then` runs, with true once all of it was saved and with false when
    /// the person chose to lose it; not after Cancel, nor after a save that failed or wasn't given a place.
    /// `closing` is what closes after it, unless that is all of Shellglow.
    fn ask_save(
        self: &Rc<Self>,
        unsaved: Vec<Unsaved>,
        closing: Option<ToClose>,
        then: impl FnOnce(&Rc<Self>, bool) + 'static,
    ) {
        let (title, text, yes) = self.unsaved_question(&unsaved);
        let lose = self.say("doc-lose", "", "");
        let ids: Vec<Id> = unsaved.into_iter().map(|u| u.id).collect();
        self.prompt_closing(
            closing,
            &title,
            &text,
            &yes,
            Some(&lose),
            Box::new(move |ui, yes, other| {
                if yes {
                    ui.save_each(ids, Box::new(move |ui| then(ui, true)));
                } else if other == crate::ui::OTHER {
                    then(ui, false);
                }
            }),
        );
    }
    /// The words of that question: about the one document by its name, about several by their names in a list.
    pub fn unsaved_question(&self, unsaved: &[Unsaved]) -> (String, String, String) {
        match unsaved {
            [one] => (one.title.clone(), one.text.clone(), self.say("doc-do-save", "", "")),
            many => {
                let names: Vec<String> = many.iter().map(|u| format!("•  {}", u.name)).collect();
                (
                    self.say("docs-unsaved-title", &many.len().to_string(), ""),
                    format!("{}\n\n{}", names.join("\n"), self.say("doc-unsaved-text", "", "")),
                    self.say("docs-save-all", "", ""),
                )
            }
        }
    }
    /// Saves these one after another, each shown while it is: what it asks (where to, what about a change
    /// made elsewhere) is asked where the person sees it. The first that isn't saved ends it there.
    fn save_each(self: &Rc<Self>, mut ids: Vec<Id>, then: AfterAll) {
        if ids.is_empty() {
            return then(self);
        }
        let id = ids.remove(0);
        let Some(c) = self.content(&id) else { return self.save_each(ids, then) };
        self.show_pane(&id);
        c.save_then(
            self,
            Box::new(move |ui, saved| {
                if saved {
                    ui.save_each(ids, then);
                }
            }),
        );
    }
    fn terminals_running(&self, panes: &[Id]) -> bool {
        panes.iter().filter_map(|p| self.core.session(p)).any(|s| s.state() == LiveState::Ready)
    }
    fn running(&self, panes: &[Id]) -> bool {
        self.terminals_running(panes)
            || panes
                .iter()
                .filter_map(|p| self.content(p))
                .any(|c| c.state() == LiveState::Ready || c.dirty())
    }
    /// The connection of this terminal, as a number that is another one for the next: core counts what it connects
    /// to and what it starts here. None when it isn't connected.
    fn connection(&self, id: &str) -> Option<u64> {
        // A view of what an AI program runs has no connection to lose.
        let s = self.core.session(id).filter(|s| s.state() == LiveState::Ready && !s.is_view())?;
        Some(s.links.load(Ordering::Acquire) + s.runs.load(Ordering::Acquire))
    }
    /// What closing this asks next, as a title and its words, and what that question is about: a yes is about
    /// that. None when nothing more would end. `stop` are the words for what is still connected; a remote desktop
    /// by itself has its own, which name it, and so has what isn't connected. Behind the lock the question isn't
    /// put to anyone, so what it is about stays open.
    fn closing_question(&self, close: &ToClose, stop: [&str; 2]) -> Option<(String, String, Vec<Which>)> {
        let ask = self.core.settings.bool("terminal.confirm_close_running");
        let terminal = |p: &Id| Some((p.clone(), self.connection(p).filter(|_| ask)?));
        let content = |p: &Id| {
            let e: Ending = self.content(p)?.ends(self)?;
            Some(((p.clone(), e.which), e))
        };
        let new = |about: &Which| !close.agreed.contains(about);
        let terminals: Vec<_> = close.panes.iter().filter_map(terminal).filter(new).collect();
        let contents: Vec<_> =
            close.panes.iter().filter_map(content).filter(|(about, _)| new(about)).collect();
        let connected = contents.iter().filter(|(_, e)| e.connected).map(|(about, _)| about);
        let connected: Vec<_> = terminals.iter().chain(connected).cloned().collect();
        if !terminals.is_empty() || connected.len() > 1 {
            let [title, text] = stop.map(|id| self.say(id, "", ""));
            return Some((title, text, connected));
        }
        contents.into_iter().next().map(|(about, e)| (e.title, e.text, vec![about]))
    }
    fn drop_window(&self, win: u32) {
        // Before the window goes: what its documents drew in it goes to the windows their tabs are in now.
        self.documents_leave(win);
        let w = self.wins.borrow_mut().remove(&win);
        self.tab_lists.borrow_mut().remove(&win);
        {
            // Whatever that window was asking or about to do goes with it.
            let mut st = self.state.borrow_mut();
            st.fronts.remove(&win);
            st.prompt.remove(&win);
            st.prompts_waiting.remove(&win);
            st.menu_for.remove(&win);
            st.paste_to.remove(&win);
        }
        if let Some(w) = w {
            let _ = w.hide();
            // Let the callback that asked for this finish first.
            slint::Timer::single_shot(Duration::from_millis(50), move || drop(w));
        }
        if self.focused_win.get() == Some(win) {
            self.focused_win.set(None);
        }
        if self.carry.borrow().as_ref().is_some_and(|c| c.win == win) {
            *self.carry.borrow_mut() = None;
        }
    }
    fn after_move(self: &Rc<Self>) {
        let none = !self.state.borrow().tabs.iter().any(|t| t.win == 0);
        self.within(0, || {
            if none && self.api().get_page() == "terminal" {
                self.go("hosts");
            }
            self.refresh_tabs();
            self.refresh_panes();
        });
    }
    /// The menu of the tab in front, under it.
    pub fn front_tab_menu(&self) {
        let found = {
            let st = self.state.borrow();
            let at = st.at(self.win.get());
            st.tabs.get(at).map(|t| (t.id.clone(), at))
        };
        let Some((id, at)) = found else { return };
        let a = self.api();
        // The strip is the title bar, so its foot is about where the bar ends.
        self.pointer.set((a.get_strip_x() + a.get_slot() * at as f32, 40.0));
        self.tab_menu(&id);
    }
    pub fn tab_menu(&self, id: &str) {
        let mut items = Vec::new();
        let (session, title) = {
            let st = self.state.borrow();
            let t = st.tabs.iter().find(|t| t.id == id);
            (t.map(|t| t.active.clone()).unwrap_or_default(), t.map(|t| t.title.clone()).unwrap_or_default())
        };
        // The terminal in front of the tab: one an AI program types into can be taken over; one of the person's
        // own can be shared, where AI access is on. A view is neither's to type into.
        match self.core.session(&session).map(|s| s.held()) {
            Some(Some(held)) if held.kind != shellglow_core::live::HeldAs::View => {
                items.push(("take-over", "terminal", "", false));
            }
            Some(None) if self.core.settings.bool("ai_access.enabled") => {
                items.push(("share-ai", "ai", "", false));
            }
            _ => {}
        }
        let host = self.core.session(&session).and_then(|s| s.host.clone());
        if let Some(h) = host {
            match self.core.store.get::<shellglow_core::model::Host>(&h).ok().flatten() {
                None => items.push(("keep-session", "save", "", false)),
                Some(h) if h.label != title => items.push(("keep-name", "save", "", false)),
                Some(_) => {}
            }
        }
        items.push(("rename", "edit", "", false));
        let (win, alone) = {
            let st = self.state.borrow();
            let win = st.tabs.iter().find(|t| t.id == id).map_or(0, |t| t.win);
            (win, st.tabs_of(win).len() == 1)
        };
        if !session.starts_with("new-") && (win == 0 || !alone) {
            items.push(("own-window", "screen", "", false));
        }
        if win != 0 {
            items.push(("back", "left", "", false));
        }
        items.push(("close", "close", "", false));
        self.menu(&format!("tab:{id}\x1f{session}"), &items);
    }
    /// Keep the host of a tab, under the tab's name.
    pub fn keep_tab(self: &Rc<Self>, id: &str) {
        let found = {
            let st = self.state.borrow();
            st.tabs.iter().find(|t| t.id == id).map(|t| (t.active.clone(), t.title.clone()))
        };
        let Some((session, title)) = found else { return };
        match self.core.keep_session(&session, &title) {
            Ok(_) => {
                self.toast(&self.say("kept", &title, ""), 0);
                self.within(0, || self.refresh_hosts());
            }
            Err(e) => self.toast_error(&e),
        }
    }
    /// The window a session is in.
    pub fn win_of(&self, session: &str) -> u32 {
        self.pane_win(session).unwrap_or(0)
    }
    /// The window a pane is in. None while it is in no tab.
    pub fn pane_win(&self, pane: &str) -> Option<u32> {
        let st = self.state.borrow();
        st.tabs.iter().find(|t| holds(&t.layout, pane)).map(|t| t.win)
    }
    /// A content is called something else now (its file was saved under another name, it has changes or no
    /// longer has): the tab it is in front of says so, unless the person named that tab.
    pub fn content_renamed(&self, id: &str) {
        let Some(c) = self.content(id) else { return };
        let title = c.title(self);
        {
            let mut st = self.state.borrow_mut();
            if let Some(t) = st.tabs.iter_mut().find(|t| t.active == id && !t.renamed) {
                t.title = title;
            }
        }
        self.refresh_tabs();
        self.touch_pane(id);
    }
    /// Bring a pane in front: its window, its tab, and itself among the panes of that tab.
    pub fn show_pane(self: &Rc<Self>, id: &str) {
        let found = {
            let st = self.state.borrow();
            st.tabs
                .iter()
                .position(|t| holds(&t.layout, id))
                .map(|i| (i, st.tabs.get(i).map_or(0, |t| t.win)))
        };
        let Some((i, win)) = found else { return };
        // `pick_tab` brings only the other windows forward. This one may be in the tray.
        if win == 0 && self.win.get() != 0 {
            self.show_main();
        }
        self.pick_tab(i);
        self.within(win, || self.pick_pane(id));
    }

    pub fn close_tab(self: &Rc<Self>, id: &str) {
        let Some(i) = self.tab_index(id) else { return };
        let panes = self.state.borrow().tabs.get(i).map(|t| t.layout.panes()).unwrap_or_default();
        self.ask_to_close(ToClose::new(What::Tab(id.into()), panes));
    }
    fn drop_tab(self: &Rc<Self>, id: &str) {
        let Some(i) = self.tab_index(id) else { return };
        let front;
        let t = {
            let mut st = self.state.borrow_mut();
            front = st.tabs.get(i).is_some_and(|t| st.at(t.win) == i);
            let t = st.tabs.remove(i);
            if i < st.tab {
                st.tab -= 1;
            }
            st.settle();
            t
        };
        let last = !self.state.borrow().tabs.iter().any(|x| x.win == t.win);
        if t.win != 0 && last {
            self.drop_window(t.win);
        }
        for p in t.layout.panes() {
            if !self.end_content(&p) {
                self.core.close_session(&p);
                self.state.borrow_mut().views.remove(&p);
                self.state.borrow_mut().highlight_sessions.remove(&p);
            }
        }
        self.after_move();
        // Show the tab beside the one that was closed.
        let page = self.app.global::<crate::Api>().get_page();
        if t.win != 0 {
            if front && !last {
                let next = self.state.borrow().at(t.win);
                self.within(t.win, || self.pick_tab(next));
            }
        } else if front && (page == "terminal" || t.blank && page == "hosts") {
            let next = self.state.borrow().at(0);
            self.pick_tab(next);
        }
        self.within(0, || self.refresh_live());
    }
    pub fn ask_rename_tab(&self) {
        let found = {
            let st = self.state.borrow();
            st.tabs.get(st.at(self.win.get())).map(|t| (t.id.clone(), t.title.clone()))
        };
        let Some((id, title)) = found else { return };
        let word = self.say("rename", "", "");
        self.prompt(
            &word,
            "",
            Some(&title),
            &word,
            false,
            Box::new(move |ui, yes, text| {
                if yes && !text.trim().is_empty() {
                    let mut st = ui.state.borrow_mut();
                    if let Some(t) = st.tabs.iter_mut().find(|t| t.id == id) {
                        t.title = text.trim().into();
                        t.renamed = true;
                    }
                    drop(st);
                    ui.refresh_tabs();
                }
            }),
        );
    }

    // ---- panes ----

    /// The pane that has the keyboard.
    pub fn active(&self) -> Option<Id> {
        let st = self.state.borrow();
        st.tabs.get(st.at(self.win.get())).map(|t| t.active.clone())
    }
    /// Whether the tab in front is a new one, which shows the hosts until one is chosen.
    pub fn new_tab_in_front(&self) -> bool {
        let st = self.state.borrow();
        st.tabs.get(st.at(self.win.get())).is_some_and(|t| t.blank)
    }
    /// How many panes the tab in front has.
    pub fn active_panes(&self) -> usize {
        let st = self.state.borrow();
        st.tabs.get(st.at(self.win.get())).map_or(0, |t| t.layout.panes().len())
    }
    /// Lay the tab's panes out again.
    pub fn refresh_panes(&self) {
        // Full screen is for what has the way back out of it: anything else in front ends it.
        if self.api().get_fullscreen() && !self.may_fill_screen() {
            self.set_fullscreen(false);
        }
        let whole = self.api().get_fullscreen();
        let (list, dividers, focus) = {
            let st = self.state.borrow();
            match st.tabs.get(st.at(self.win.get())) {
                None => (Vec::new(), Vec::new(), false),
                Some(t) if t.focus_mode || whole => {
                    (vec![(t.active.clone(), WHOLE)], Vec::new(), t.focus_mode)
                }
                Some(t) => {
                    let (p, d) = t.layout.layout();
                    (p, d, false)
                }
            }
        };
        let a = self.api();
        a.set_laid(a.get_laid().wrapping_add(1));
        let rows: Vec<PaneRow> = list.iter().filter_map(|(id, a)| self.pane_row(id, *a)).collect();
        a.set_focus_mode(focus);
        a.set_panes(model(rows));
        let d = dividers
            .iter()
            .map(|d| DividerRow {
                path: d.path.iter().map(|b| char::from(b'0' + b)).collect::<String>().into(),
                columns: d.dir == Split::Columns,
                x: d.area.x,
                y: d.area.y,
                w: d.area.w,
                h: d.area.h,
                at: d.at,
            })
            .collect();
        a.set_dividers(model(d));
        self.note_back();
        for (id, _) in &list {
            if let Some(s) = self.core.session(id) {
                s.with(|t| t.mark_all_changed());
            }
            self.paint(id);
        }
        // Lines of terminals nobody sees are compacted first (ADR 0059).
        for s in self.core.sessions() {
            s.on_screen(self.visible(&s.id));
        }
        self.refresh_meters();
    }
    /// The row of a pane that isn't a terminal: what every pane has, then what its kind adds.
    fn content_row(&self, c: &dyn Content, a: Area) -> PaneRow {
        let state = c.state();
        let text = match &state {
            LiveState::Connecting(_) => self.say("connecting", "", ""),
            LiveState::Retrying(n) => self.say("retrying", &n.to_string(), ""),
            LiveState::Ended(why) if why.is_empty() => self.say("ended-session-closed", "", ""),
            LiveState::Ended(why) => self.why(why),
            LiveState::Ready => String::new(),
        };
        let active = {
            let st = self.state.borrow();
            st.tabs.get(st.at(self.win.get())).is_some_and(|t| t.active == c.id())
        };
        let mut row = PaneRow {
            laid: self.api().get_laid(),
            kind: c.kind().into(),
            id: c.id().into(),
            title: c.title(self).into(),
            x: a.x,
            y: a.y,
            w: a.w,
            h: a.h,
            state: number(&state),
            state_text: text.into(),
            active,
            can_retry: c.can_retry(),
            ..PaneRow::default()
        };
        c.fill(self, &mut row);
        row
    }
    fn pane_row(&self, id: &str, a: Area) -> Option<PaneRow> {
        if let Some(c) = self.content(id) {
            return Some(self.content_row(&*c, a));
        }
        let s = self.core.session(id)?;
        let st = self.state.borrow();
        let v = st.views.get(id)?;
        let state = s.state();
        let (offset, history, lines, cut) =
            s.with(|t| (t.offset(), t.history(), t.size().rows, t.shows_cut()));
        let bg = v.renderer.theme().background;
        let text = match &state {
            LiveState::Connecting(_) if !v.note.is_empty() => v.note.clone(),
            LiveState::Connecting(_) => self.say("connecting", "", ""),
            LiveState::Retrying(n) => self.say("retrying", &n.to_string(), ""),
            LiveState::Ended(why) => self.why(why),
            LiveState::Ready => String::new(),
        };
        let ai = self.ai_bar(&s, v.kept.0);
        Some(PaneRow {
            laid: self.api().get_laid(),
            kind: "".into(),
            desk: crate::DeskData::default(),
            doc: crate::DocData::default(),
            id: id.into(),
            title: self.pane_title(&s).into(),
            x: a.x,
            y: a.y,
            w: a.w,
            h: a.h,
            rows: ModelRc::from(v.rows.clone()),
            cell_h: v.renderer.cell().1 as i32,
            state: number(&state),
            state_text: text.into(),
            active: st.tabs.get(st.at(self.win.get())).is_some_and(|t| t.active == id),
            // Typing into several panes never reaches one an AI program holds, so it isn't shown as chosen.
            chosen: v.chosen && !ai.on,
            offset: offset as i32,
            history: history as i32,
            cut,
            lines: lines as i32,
            read_only: s.read_only.load(std::sync::atomic::Ordering::Relaxed),
            recording: s.recording(),
            ground: slint::Color::from_rgb_u8(bg.0, bg.1, bg.2),
            can_retry: s.host.is_some() && matches!(state, LiveState::Ended(_)),
            cell_w: v.renderer.cell().0 as i32,
            ghost: v.assist.ghost.clone(),
            ghost_col: v.assist.view.ghost.as_ref().map_or(0, |g| g.col as i32),
            ghost_row: v.assist.view.ghost.as_ref().map_or(0, |g| g.row as i32),
            ghost_on: v.assist.view.ghost.is_some(),
            remark: v.assist.remark.clone(),
            remark_row: v.assist.view.remark.as_ref().map_or(0, |r| r.row as i32),
            remark_level: v.assist.level(),
            remark_on: v.assist.view.remark.is_some(),
            assist_text: v.assist.view.description().into(),
            ai,
        })
    }
    /// Bring one pane's row up to date without touching the others.
    pub fn touch_pane(&self, id: &str) {
        self.within(self.win_of(id), || self.touch_here(id));
    }
    fn touch_here(&self, id: &str) {
        let panes = self.api().get_panes();
        for i in 0..panes.row_count() {
            let Some(old) = panes.row_data(i) else { continue };
            if old.id == id {
                let a = Area { x: old.x, y: old.y, w: old.w, h: old.h };
                if let Some(new) = self.pane_row(id, a) {
                    let same = new.state == old.state
                        && new.kind == old.kind
                        && new.desk == old.desk
                        && new.doc == old.doc
                        && new.can_retry == old.can_retry
                        && new.state_text == old.state_text
                        && new.offset == old.offset
                        && new.cut == old.cut
                        && new.history == old.history
                        && new.title == old.title
                        && new.active == old.active
                        && new.chosen == old.chosen
                        && new.lines == old.lines
                        && new.cell_h == old.cell_h
                        && new.ground == old.ground
                        && new.recording == old.recording
                        && new.cell_w == old.cell_w
                        && new.ghost_on == old.ghost_on
                        && new.ghost == old.ghost
                        && new.ghost_col == old.ghost_col
                        && new.ghost_row == old.ghost_row
                        && new.remark_on == old.remark_on
                        && new.remark == old.remark
                        && new.remark_row == old.remark_row
                        && new.remark_level == old.remark_level
                        && new.assist_text == old.assist_text
                        && new.ai == old.ai;
                    if !same {
                        panes.set_row_data(i, new);
                    }
                }
            }
        }
        self.note_back();
    }
    /// Offer "Back to now" in the bar for the pane with the keyboard, while it shows earlier output.
    fn note_back(&self) {
        let a = self.api();
        let back = a.get_panes().iter().find(|p| p.active && p.offset > 0).map(|p| p.id).unwrap_or_default();
        if a.get_back_pane() != back {
            a.set_back_pane(back);
        }
        // The tools above the panes are those of what is in front.
        let kind = self.active().and_then(|id| self.content(&id)).map_or("", |c| c.kind());
        if a.get_pane_kind() != kind {
            a.set_pane_kind(kind.into());
        }
    }

    /// Whether a pane can be seen now: in front in its window, which isn't put away, and not behind the lock.
    pub fn pane_shows(&self, id: &str) -> bool {
        !self.is_locked() && self.within(self.win_of(id), || self.visible_here(id) && !self.put_away())
    }
    /// The window being worked in is minimised.
    fn put_away(&self) -> bool {
        match self.wins.borrow().get(&self.win.get()) {
            Some(w) => w.window().is_minimized(),
            None => self.app.window().is_minimized(),
        }
    }

    // ---- full screen, and the keyboard given back ----

    /// Whether what is in front may fill the screen. A terminal has no way back out of that.
    fn may_fill_screen(&self) -> bool {
        self.active().and_then(|id| self.content(&id)).is_some_and(|c| c.fills_screen())
    }
    /// What is in front fills the screen, or stops filling it.
    pub fn toggle_fullscreen(&self) {
        let on = !self.api().get_fullscreen();
        if on && !self.may_fill_screen() {
            return;
        }
        self.set_fullscreen(on);
        self.refresh_panes();
    }
    pub fn set_fullscreen(&self, on: bool) {
        match self.wins.borrow().get(&self.win.get()) {
            Some(w) => w.window().set_fullscreen(on),
            None => self.app.window().set_fullscreen(on),
        }
        self.api().set_fullscreen(on);
    }
    /// The keyboard leaves the content that was keeping every key: the app's shortcuts work again.
    pub fn release_content_keys(&self) {
        let a = self.api();
        a.set_desk_release(a.get_desk_release().wrapping_add(1));
    }
    /// A pane in the window says how big it is. When the panes are laid out anew, those from before are still there
    /// for a moment, and longer the one a key was pressed in: they measure themselves among the new ones, which is
    /// the size of none.
    pub fn pane_measured(&self, id: &str, laid: i32, w: f32, h: f32) {
        if laid == self.api().get_laid() {
            self.pane_resized(id, w, h);
        }
    }
    pub fn pane_resized(&self, id: &str, w: f32, h: f32) {
        // The window it has left may still be closing its pane.
        if w < 20.0 || h < 20.0 || self.win.get() != self.win_of(id) {
            return;
        }
        // What changes the size of a pane in front changes those behind it.
        self.fit_waiting();
        let k = self.scale();
        if let Some(c) = self.content(id) {
            c.resized(self, w, h, k);
            return self.paint(id);
        }
        let fit = {
            let mut st = self.state.borrow_mut();
            let Some(v) = st.views.get_mut(id) else { return };
            v.size = (w, h);
            v.renderer.fit(w * k, h * k)
        };
        if let Some(s) = self.core.session(id) {
            s.resize(fit.0, fit.1);
            self.paint(id);
        }
    }

    /// Draw what changed in a pane.
    pub fn paint(&self, id: &str) {
        self.within(self.win_of(id), || self.paint_here(id));
    }
    fn paint_here(&self, id: &str) {
        if let Some(c) = self.content(id) {
            // What can't be seen isn't drawn, and nothing is drawn behind the lock.
            if !self.is_locked() && self.visible_here(id) && !self.put_away() {
                c.paint(self);
            }
            return self.touch_here(id);
        }
        let Some(s) = self.core.session(id) else { return };
        let on = Overlay {
            focused: self.focused_win.get() == Some(self.win.get()) && self.active().as_deref() == Some(id),
            cursor_on: !self.core.settings.bool("terminal.cursor_blink") || self.blink.get(),
            bold_is_bright: self.core.settings.bool("terminal.bold_is_bright"),
        };
        // Assist's suggestion and remark are placed on the terminal the rows are drawn from, in the same hold of
        // it: output arriving between the two would put them a row off from the line they are about.
        let assist = self.core.assist_overlay(id);
        {
            let mut st = self.state.borrow_mut();
            let Some(v) = st.views.get_mut(id) else { return };
            v.queued = false;
            v.last_paint = Instant::now();
            s.painting();
            let (n, rows, view) = s.with(|t| (t.size().rows, v.renderer.paint(t, on), assist.place(t)));
            v.assist.update(view, &mut v.renderer);
            let images = rows.into_iter().map(|r| {
                let b = SharedPixelBuffer::<Rgb8Pixel>::clone_from_slice(&r.rgb, r.width, r.height);
                (r.row, Image::from_rgb8(b))
            });
            if v.rows.row_count() == n {
                for (i, img) in images {
                    v.rows.set_row_data(i, img);
                }
            } else {
                let mut all: Vec<Image> = v.rows.iter().collect();
                all.resize(n, Image::default());
                for (i, img) in images {
                    if let Some(x) = all.get_mut(i) {
                        *x = img;
                    }
                }
                v.rows.set_vec(all);
            }
        }
        // Already in its window.
        self.touch_here(id);
    }
    fn visible(&self, id: &str) -> bool {
        self.within(self.win_of(id), || self.visible_here(id))
    }
    fn visible_here(&self, id: &str) -> bool {
        self.api().get_page() == "terminal" && self.laid_out(id)
    }
    /// Whether this pane is one the window worked in has in front, be it with another page over it: then it says its
    /// size itself.
    fn laid_out(&self, id: &str) -> bool {
        let st = self.state.borrow();
        st.tabs
            .get(st.at(self.win.get()))
            .is_some_and(|t| if t.focus_mode { t.active == id } else { holds(&t.layout, id) })
    }
    /// Paint soon: at once when quiet, at most once a frame during a flood.
    fn paint_soon(self: &Rc<Self>, id: &str) {
        let wait = {
            let mut st = self.state.borrow_mut();
            let Some(v) = st.views.get_mut(id) else { return };
            if v.queued {
                return;
            }
            let since = v.last_paint.elapsed();
            let frame = Duration::from_micros(8300);
            if since >= frame {
                None
            } else {
                v.queued = true;
                Some(frame - since)
            }
        };
        match wait {
            None => self.paint(id),
            Some(d) => {
                let id = id.to_string();
                slint::Timer::single_shot(d, move || with_ui(|ui| ui.paint(&id)));
            }
        }
    }

    pub fn session_event(self: &Rc<Self>, id: &str, n: Notice) {
        self.within(self.win_of(id), || self.session_event_here(id, n));
    }
    fn session_event_here(self: &Rc<Self>, id: &str, n: Notice) {
        if let Some(c) = self.content(id) {
            return c.notice(self, n);
        }
        match n {
            // Only a remote desktop says this, and that is never a terminal.
            Notice::Clipboard => {}
            Notice::UsedByAi => self.refresh_tabs(),
            // Who the terminal listens to changed: its tab says so, and its strip comes or goes.
            Notice::Hands => self.hands_changed(id),
            // A person typed into one an AI program holds. The core sent nothing and kept nothing.
            Notice::Kept => self.show_kept(id),
            Notice::RecordingFailed => {
                self.touch_pane(id);
                self.toast(&self.say("log-failed", "", ""), 1);
            }
            // A suggestion or remark came or went, or Assist's settings changed.
            Notice::Assist => {
                if self.visible(id) {
                    self.paint(id);
                }
                if self.active().as_deref() == Some(id) {
                    self.refresh_assist();
                }
            }
            Notice::Output => {
                if self.visible(id) {
                    self.paint_soon(id);
                } else {
                    let changed = {
                        let mut st = self.state.borrow_mut();
                        let t = st.tabs.iter_mut().find(|t| holds(&t.layout, id));
                        t.is_some_and(|t| !std::mem::replace(&mut t.unseen, true))
                    };
                    if changed && self.core.settings.bool("terminal.activity_marker") {
                        self.refresh_tabs();
                    }
                }
            }
            Notice::State(s) => {
                // One that connects again behind may have another size by now than when it was last drawn.
                if matches!(s, LiveState::Connecting(_)) && !self.laid_out(id) {
                    self.fit_tab(id);
                }
                if s == LiveState::Ready
                    && let Some(v) = self.state.borrow_mut().views.get_mut(id)
                {
                    v.note.clear();
                }
                self.refresh_tabs();
                self.touch_pane(id);
                self.within(0, || self.refresh_live());
                self.show_question();
                // The files beside it come with the connection, and go with it.
                self.dock_session_changed(id, s == LiveState::Ready);
            }
            // A program far away writing this computer's clipboard is always said out loud.
            Notice::Term(TermEvent::Copy(t)) => {
                crate::outside::set_clipboard(&t);
                let name = self.core.session(id).map(|s| self.name_of(&s)).unwrap_or_default();
                self.toast(&self.say("osc-copied", &name, ""), 0);
            }
            Notice::Term(TermEvent::CopyRefused) => {
                let name = self.core.session(id).map(|s| self.name_of(&s)).unwrap_or_default();
                self.toast(&self.say("osc-refused", &name, ""), 1);
            }
            Notice::Term(TermEvent::Title(_)) => {
                let title = self.core.session(id).map(|s| s.title()).unwrap_or_default();
                {
                    let mut st = self.state.borrow_mut();
                    if let Some(t) = st.tabs.iter_mut().find(|t| t.active == id && !t.renamed)
                        && self.core.session(id).is_some_and(|s| s.host.is_none())
                    {
                        t.title = title;
                    }
                }
                self.refresh_tabs();
                self.touch_pane(id);
            }
            // What a shell of this computer says is checked first, off this thread.
            Notice::Term(TermEvent::Folder(_)) if self.core.session(id).is_some_and(|s| s.is_here()) => {
                self.poll_folder();
            }
            Notice::Term(TermEvent::Folder(f)) => self.follow_folder(id, &f),
            Notice::Term(TermEvent::CommandDone(code)) if !self.visible(id) => {
                let title = self.core.session(id).map(|s| s.title()).unwrap_or_default();
                let mark = if code.unwrap_or(0) == 0 { "✓" } else { "✕" };
                self.toast(&format!("{mark} {title}"), i32::from(code.unwrap_or(0) != 0));
            }
            Notice::Term(_) => {}
        }
    }
    /// Why a session ended, in the person's language where the kind is known.
    pub fn why(&self, text: &str) -> String {
        use shellglow_core::session::ended;
        for (whole, id) in [
            (ended::SIGNED_OUT, "ended-signed-out"),
            (ended::SERVER_CLOSED, "ended-server-closed"),
            (ended::SESSION_CLOSED, "ended-session-closed"),
            (ended::TIMED_OUT, "ended-timed-out"),
            (ended::LOST, "ended-lost"),
            ("the program ended", "ended-program"),
        ] {
            if text == whole {
                return self.say(id, "", "");
            }
        }
        for (start, id) in [
            (ended::WITH_CODE, "ended-code"),
            (ended::STOPPED, "ended-stopped"),
            (ended::SERVER_SAID, "ended-server-said"),
            ("could not connect: ", "fail-connect"),
            ("sign-in failed: ", "fail-auth"),
            ("not allowed: ", "fail-denied"),
            ("the server's identity is not trusted: ", "fail-key"),
        ] {
            if let Some(rest) = text.strip_prefix(start) {
                if id == "fail-auth" {
                    return self.sign_in_words(rest);
                }
                let rest = if id == "fail-connect" { self.connect_words(rest) } else { rest.to_string() };
                return self.say(id, &rest, "");
            }
        }
        self.say("ended", text, "")
    }
    pub fn connection_log(&self, id: &str, line: &str) {
        let first = line.lines().next().unwrap_or("").to_string();
        if let Some(v) = self.state.borrow_mut().views.get_mut(id) {
            v.note = first;
        }
        self.touch_pane(id);
    }
    /// The blinking cursor, and other things that happen by themselves.
    pub fn beat(&self) {
        self.blink.set(!self.blink.get());
        self.beats.set(self.beats.get().wrapping_add(1));
        // A program that froze its screen and never let go.
        for s in self.core.sessions() {
            if s.with(|t| t.end_held_update()) {
                self.paint(&s.id);
            }
        }
        if self.beats.get().is_multiple_of(4) {
            crate::ui::with_ui(|ui| ui.poll_folder());
        }
        // What isn't a terminal and can be seen is brought up to date: a window brought back up shows what
        // changed meanwhile, and a clock in a toolbar moves on.
        for c in self.contents_open() {
            if self.pane_shows(c.id()) {
                self.paint(c.id());
            }
        }
        if self.core.settings.bool("terminal.cursor_blink") {
            let wins: Vec<u32> = std::iter::once(0).chain(self.wins.borrow().keys().copied()).collect();
            for w in wins {
                self.within(w, || {
                    if let Some(id) = self.active()
                        && self.visible(&id)
                    {
                        self.paint(&id);
                    }
                });
            }
        }
    }

    // ---- splitting ----

    pub fn split(self: &Rc<Self>, columns: bool) {
        self.split_for(columns, |layout| layout);
    }
    /// The same, when the tab's layout, in which the new pane is `""`, is then to be changed like this: the terminal
    /// is opened with the size it has there.
    fn split_for(self: &Rc<Self>, columns: bool, then: impl FnOnce(Node) -> Node) {
        let Some(id) = self.active() else { return self.new_tab() };
        if let Some(c) = self.content(&id) {
            // Another of the same beside it, when its kind can be two.
            let Some(new) = c.duplicate(self) else { return };
            let new_id = new.id().to_string();
            self.hold_content(new);
            let ok = {
                let mut st = self.state.borrow_mut();
                let i = st.at(self.win.get());
                let dir = if columns { Split::Columns } else { Split::Rows };
                st.tabs.get_mut(i).is_some_and(|t| {
                    t.focus_mode = false;
                    let ok = t.layout.split(&id, &new_id, dir);
                    if ok {
                        t.active = new_id.clone();
                    }
                    ok
                })
            };
            if !ok {
                self.end_content(&new_id);
            }
            self.refresh_tabs();
            return self.refresh_panes();
        }
        let Some(s) = self.core.session(&id) else { return };
        let dir = if columns { Split::Columns } else { Split::Rows };
        // Where the new one will be.
        let at = {
            let st = self.state.borrow();
            st.tabs.get(st.at(self.win.get())).map_or(WHOLE, |t| {
                let mut layout = t.layout.clone();
                layout.split(&id, "", dir);
                place_of(&then(layout), None, "")
            })
        };
        let new = match &s.host {
            Some(h) => self.core.open_host(h, self.host_size(h, at)),
            None => {
                let pane = self.core.saved_terminal(&id);
                self.core.open_shell(
                    pane.as_ref().and_then(|p| p.shell.as_deref()).unwrap_or(""),
                    None,
                    self.shell_size(at),
                )
            }
        };
        let new = match new {
            Ok(n) => n,
            Err(e) => return self.toast_error(&e),
        };
        let Some(v) = self.view_for(&new) else {
            self.core.close_session(&new.id);
            return;
        };
        let ok = {
            let mut st = self.state.borrow_mut();
            st.views.insert(new.id.clone(), v);
            let i = st.at(self.win.get());
            st.tabs.get_mut(i).is_some_and(|t| {
                t.focus_mode = false;
                let ok = t.layout.split(&id, &new.id, dir);
                if ok {
                    t.active = new.id.clone();
                }
                ok
            })
        };
        if !ok {
            self.core.close_session(&new.id);
            self.state.borrow_mut().views.remove(&new.id);
        }
        self.refresh_tabs();
        self.refresh_panes();
    }
    /// Four panes: fill the tab up to four terminals.
    pub fn split_grid(self: &Rc<Self>) {
        for _ in 0..3 {
            let n = {
                let st = self.state.borrow();
                st.tabs.get(st.at(self.win.get())).map_or(0, |t| t.layout.panes().len())
            };
            if (1..4).contains(&n) {
                self.split_for(true, four);
            }
        }
        {
            let mut st = self.state.borrow_mut();
            let i = st.at(self.win.get());
            if let Some(t) = st.tabs.get_mut(i)
                && let Some(g) = grid(&t.layout.panes())
            {
                t.layout = g;
            }
        }
        self.refresh_panes();
    }
    pub fn close_pane(self: &Rc<Self>, id: &str) {
        // Its session has ended already (an AI program closed it, for one): nothing is left to ask about, and
        // the pane goes now, also while the person is asked whether to close it.
        if self.core.session(id).is_none() && self.content(id).is_none() {
            let Some(win) = self.pane_win(id) else { return };
            return self.within(win, || self.close_pane_now(id));
        }
        self.ask_to_close(ToClose::new(What::Pane(id.into()), vec![id.into()]));
    }
    /// Close a pane without asking: the question was answered, or there is none.
    pub fn close_pane_now(self: &Rc<Self>, id: &str) {
        let tab = {
            let st = self.state.borrow();
            st.tabs.iter().position(|t| holds(&t.layout, id))
        };
        let Some(i) = tab else { return };
        let single = self.state.borrow().tabs.get(i).is_some_and(|t| t.layout.panes().len() == 1);
        if single {
            let tid = self.state.borrow().tabs.get(i).map(|t| t.id.clone()).unwrap_or_default();
            return self.drop_tab(&tid);
        }
        if !self.end_content(id) {
            self.core.close_session(id);
        }
        {
            let mut st = self.state.borrow_mut();
            st.views.remove(id);
            st.highlight_sessions.remove(id);
            if let Some(t) = st.tabs.get_mut(i) {
                if let Some(n) = t.layout.clone().remove(id) {
                    t.layout = n;
                }
                if t.active == id {
                    t.active = t.layout.panes().into_iter().next().unwrap_or_default();
                }
                t.focus_mode = false;
            }
        }
        self.refresh_tabs();
        self.refresh_panes();
    }
    pub fn pick_pane(&self, id: &str) {
        let whole = self.api().get_fullscreen();
        let picked = {
            let mut st = self.state.borrow_mut();
            let i = st.at(self.win.get());
            match st.tabs.get_mut(i) {
                Some(t) if t.active != id => {
                    Some((std::mem::replace(&mut t.active, id.into()), t.focus_mode || whole))
                }
                _ => None,
            }
        };
        let Some((old, alone)) = picked else { return };
        self.refresh_tabs();
        if alone {
            // It takes the place of the one that was shown, or ends full screen.
            return self.refresh_panes();
        }
        self.paint(&old);
        self.paint(id);
        self.refresh_meters();
    }
    pub fn move_focus(&self, to: Toward) {
        let next = {
            let st = self.state.borrow();
            st.tabs.get(st.at(self.win.get())).and_then(|t| t.layout.neighbour(&t.active, to))
        };
        if let Some(n) = next {
            // As when another tab is picked: the bar looks in the pane that is left, and would keep the keyboard.
            self.find_close();
            self.pick_pane(&n);
        }
    }
    pub fn drag_divider(&self, path: &str, at: f32) {
        let p = divider_path(path);
        {
            let mut st = self.state.borrow_mut();
            let i = st.at(self.win.get());
            if let Some(t) = st.tabs.get_mut(i) {
                t.layout.set_ratio(&p, at);
            }
        }
        self.place_panes();
    }
    /// Change the sizes of the tab's panes from the keys or a menu. False when the tab has one pane: the
    /// keys are the program's then.
    fn size_panes(&self, change: impl FnOnce(&mut Node, &str)) -> bool {
        let whole = self.api().get_fullscreen();
        let hidden = {
            let mut st = self.state.borrow_mut();
            let i = st.at(self.win.get());
            let Some(t) = st.tabs.get_mut(i) else { return false };
            if t.layout.panes().len() < 2 {
                return false;
            }
            let hidden = t.focus_mode || whole;
            if !hidden {
                change(&mut t.layout, &t.active);
            }
            hidden
        };
        if hidden {
            self.toast(&self.say("resize-hidden", "", ""), 0);
        } else {
            self.place_panes();
        }
        true
    }
    pub fn resize_pane(&self, to: Toward) -> bool {
        self.size_panes(|layout, pane| {
            layout.resize(pane, to, RESIZE_STEP);
        })
    }
    /// Make the pane with the keyboard bigger (1) or smaller (-1).
    pub fn grow_pane(&self, way: f32) -> bool {
        self.size_panes(|layout, pane| {
            layout.grow(pane, way * RESIZE_STEP);
        })
    }
    pub fn even_panes(&self) -> bool {
        self.size_panes(|layout, _| {
            layout.even();
        })
    }
    /// Move a divider that has the keyboard one step, to the right or down (1), or back (-1).
    pub fn nudge_divider(&self, path: &str, way: f32) {
        let path = divider_path(path);
        self.size_panes(|layout, _| {
            layout.nudge(&path, way * RESIZE_STEP);
        });
    }
    /// Move what is there to where the layout now puts it. The panes aren't made again, so a drag goes on
    /// and the keyboard stays where it was.
    fn place_panes(&self) {
        let (list, dividers) = {
            let st = self.state.borrow();
            match st.tabs.get(st.at(self.win.get())) {
                Some(t) => t.layout.layout(),
                None => return,
            }
        };
        let rows = self.api().get_panes();
        for i in 0..rows.row_count() {
            if let Some(mut r) = rows.row_data(i)
                && let Some((_, a)) = list.iter().find(|(id, _)| *id == r.id.as_str())
            {
                (r.x, r.y, r.w, r.h) = (a.x, a.y, a.w, a.h);
                rows.set_row_data(i, r);
            }
        }
        let ds = self.api().get_dividers();
        for (i, d) in dividers.iter().enumerate() {
            if let Some(mut r) = ds.row_data(i) {
                (r.x, r.y, r.w, r.h, r.at) = (d.area.x, d.area.y, d.area.w, d.area.h, d.at);
                ds.set_row_data(i, r);
            }
        }
    }
    pub fn toggle_focus_mode(&self) {
        {
            let mut st = self.state.borrow_mut();
            let i = st.at(self.win.get());
            if let Some(t) = st.tabs.get_mut(i)
                && t.layout.panes().len() > 1
            {
                t.focus_mode = !t.focus_mode;
            }
        }
        self.refresh_panes();
    }
    pub fn toggle_broadcast(&self) {
        let a = self.api();
        let on = !a.get_broadcast();
        // Never switched on from a terminal an AI program holds: nothing typed there would go anywhere.
        if on && let Some(id) = self.active().filter(|id| self.is_held(id)) {
            return self.show_kept(&id);
        }
        a.set_broadcast(on);
        // What Assist would type would go to one pane only: it keeps quiet while typing goes to several.
        self.core.assist_broadcasting(on);
    }
    pub fn toggle_pane(&self, id: &str) {
        // A terminal an AI program holds is never one of those typed into together.
        if self.is_held(id) {
            return self.show_kept(id);
        }
        if let Some(v) = self.state.borrow_mut().views.get_mut(id) {
            v.chosen = !v.chosen;
        }
        self.touch_pane(id);
    }

    // ---- typing ----

    /// Where typed bytes go: one pane, or every chosen one.
    fn type_into(&self, id: &str, bytes: Vec<u8>) {
        self.core.broadcast(&self.typed_into(id), &bytes);
    }
    /// The panes that get what is typed into one.
    pub(crate) fn typed_into(&self, id: &str) -> Vec<Id> {
        if !self.api().get_broadcast() {
            return vec![id.into()];
        }
        let st = self.state.borrow();
        let all = st.tabs.get(st.at(self.win.get())).map(|t| t.layout.panes()).unwrap_or_default();
        // The others it goes to are the person's own: one an AI program holds is passed by.
        all.into_iter()
            .filter(|p| p == id || (st.views.get(p).is_some_and(|v| v.chosen) && !self.is_held(p)))
            .collect()
    }

    /// A key typed into a terminal pane. `ctrl` is the terminal's Ctrl; `command` is Command on a Mac, which is the
    /// app's and never reaches the session (`keys::terminal_mods`).
    pub fn key(
        self: &Rc<Self>,
        id: &str,
        text: &str,
        ctrl: bool,
        alt: bool,
        shift: bool,
        command: bool,
    ) -> bool {
        self.typed_at.set(Some(std::time::Instant::now()));
        // Locked (perhaps by this very key, after a long time away): nothing reaches a session under the cover.
        if self.is_locked() {
            return true;
        }
        use slint::platform::Key as K;
        let is = |k: K| text.chars().eq(std::iter::once(char::from(k)));
        // Keys that only mean something together with another key.
        for k in
            [K::Shift, K::ShiftR, K::Control, K::ControlR, K::Alt, K::AltGr, K::Meta, K::MetaR, K::CapsLock]
        {
            if is(k) {
                return false;
            }
        }
        let Some(s) = self.core.session(id) else { return false };
        let a = self.api();
        // A question is in front: nothing typed goes to what is behind it.
        if a.get_prompt_open()
            || a.get_asking()
            || a.get_paste_open()
            || a.get_picker_open()
            || a.get_import_step() > 0
            || a.get_share_open()
            || a.get_raise_open()
            || a.get_ai_full_open()
        {
            return true;
        }
        if a.get_suggestions().row_count() > 0 {
            let n = a.get_suggestions().row_count() as i32;
            if is(K::DownArrow) {
                a.set_suggestion((a.get_suggestion() + 1) % n);
                return true;
            }
            if is(K::UpArrow) {
                a.set_suggestion((a.get_suggestion() + n - 1) % n);
                return true;
            }
            if is(K::Tab) || is(K::Return) {
                if let Some(t) = a.get_suggestions().row_data(a.get_suggestion().max(0) as usize) {
                    self.take_suggestion(&t);
                }
                return true;
            }
            a.set_suggestions(strings(Vec::<String>::new()));
            if is(K::Escape) {
                return true;
            }
        }
        // The terminal's own shortcuts (ADR 0033): copy, paste, suggestions, scrolling. On a Mac they are Command
        // ones, as the app's are; elsewhere Ctrl ones. Control on a Mac is the terminal's, so a key with it is none
        // of them: Control-Shift-PageUp goes to the program, not to scrolling as Shift-PageUp would.
        let keys = self.core.shortcuts();
        let shortcut_ctrl = if crate::keys::MAC { command } else { ctrl };
        if let Some(act) = crate::keys::chord_of(text, shortcut_ctrl, alt, shift, false)
            .filter(|_| !(crate::keys::MAC && ctrl))
            .and_then(|c| crate::keys::terminal_action(&keys, c))
        {
            match act.id {
                "terminal.copy" => self.term_action("copy"),
                "terminal.paste" | "terminal.paste_other" => self.term_action("paste"),
                // Nothing is offered for a line that isn't the person's to type on.
                "terminal.suggest" if s.held().is_some() => self.show_kept(id),
                "terminal.suggest" => {
                    let list = self.core.suggest(id, 7);
                    a.set_suggestion(0);
                    a.set_suggestions(strings(list));
                }
                "terminal.page_up" | "terminal.page_down" => {
                    let up = act.id == "terminal.page_up";
                    s.with(|t| {
                        let n = t.size().rows as i32 - 1;
                        t.scroll(if up { n } else { -n });
                    });
                    self.paint(id);
                }
                _ => {}
            }
            return true;
        }
        // Command on a Mac: Command+C copies and Command+V pastes, as everywhere there, while copying and pasting
        // keep the keys they start with (a person who changed or removed them, or an organisation that chose or
        // suggested others, gets what was chosen). Any other Command key is the app's or Assist's, and nothing of it
        // is typed into the session.
        let as_shipped = |id: &str| !keys.changed(id) && !keys.managed(id) && !keys.recommended(id);
        if command && !ctrl && !alt && !shift {
            // With Caps Lock on, the key says "C".
            match text.to_ascii_lowercase().as_str() {
                "c" if as_shipped("terminal.copy") => {
                    self.term_action("copy");
                    return true;
                }
                "v" if as_shipped("terminal.paste") => {
                    self.term_action("paste");
                    return true;
                }
                _ => {}
            }
        }
        if matches!(s.state(), LiveState::Ended(_)) {
            if command {
                return false;
            }
            if is(K::Return) && s.host.is_some() {
                self.reconnect(id);
            }
            return true;
        }
        let fkeys = [K::F1, K::F2, K::F3, K::F4, K::F5, K::F6, K::F7, K::F8, K::F9, K::F10, K::F11, K::F12];
        let key = if let Some(n) = fkeys.into_iter().position(is) {
            Key::F(n as u8 + 1)
        } else if is(K::Return) {
            Key::Enter
        } else if is(K::Tab) || is(K::Backtab) {
            Key::Tab
        } else if is(K::Backspace) {
            Key::Backspace
        } else if is(K::Escape) {
            Key::Escape
        } else if is(K::UpArrow) {
            Key::Up
        } else if is(K::DownArrow) {
            Key::Down
        } else if is(K::LeftArrow) {
            Key::Left
        } else if is(K::RightArrow) {
            Key::Right
        } else if is(K::Home) {
            Key::Home
        } else if is(K::End) {
            Key::End
        } else if is(K::PageUp) {
            Key::PageUp
        } else if is(K::PageDown) {
            Key::PageDown
        } else if is(K::Insert) {
            Key::Insert
        } else if is(K::Delete) {
            Key::Delete
        } else if text.is_empty() || text.chars().any(|c| ('\u{f700}'..='\u{f8ff}').contains(&c)) {
            return false;
        } else {
            Key::Text(text.into())
        };
        // AltGr arrives as Ctrl+Alt with the finished character. A Mac has no AltGr: there Control+Option is what
        // it says.
        let altgr = !crate::keys::MAC
            && ctrl
            && alt
            && matches!(&key, Key::Text(t) if !t.chars().all(|c| c.is_ascii_alphanumeric() || c.is_control()));
        let shift = shift || is(K::Backtab);
        // Option on a Mac types what the keyboard layout gives it (é, @, |), as Terminal does unless told to use it
        // as Meta; with the other keys (arrows, Delete), and with Control (Control-Option-A sends Esc and ^A), it
        // still goes along as Alt, as it does with Command for Assist's keys.
        let option_types = crate::keys::MAC && !ctrl && !command && matches!(&key, Key::Text(_));
        let mods = Mods { shift, alt: alt && !altgr && !option_types, ctrl: ctrl && !altgr };
        // An AI program types here, or this only shows what one runs: a key that would have been typed goes
        // nowhere. It isn't kept for later, Assist never sees it, and the view stays where it was scrolled to.
        if !command && s.held().is_some() {
            // Tab isn't typed there either, so it does what it does everywhere else: it goes on to the strip,
            // whose buttons hold the program back or give the terminal back.
            if key == Key::Tab && !ctrl && !alt {
                return false;
            }
            self.show_kept(id);
            return true;
        }
        // Assist takes only its own keys, and only while a suggestion or remark shows; the rest pass untouched. On a
        // Mac its keys are Command ones, as the app's are and as the shortcuts page writes them (⌘→). A Command key
        // that isn't Assist's goes nowhere, so the suggestion stays; Control goes to the terminal, never to Assist.
        use shellglow_core::assist::KeyOutcome;
        let taken = match (crate::keys::MAC, command, ctrl) {
            (true, true, false) => self.core.assist_shortcut(id, &key, Mods { ctrl: true, ..mods }),
            (true, true, true) => KeyOutcome::Pass,
            (true, false, true) => {
                self.core.assist_typed(id, &key, mods);
                KeyOutcome::Pass
            }
            _ => self.core.assist_key(id, &key, mods),
        } == KeyOutcome::Taken;
        if taken {
            self.blink.set(true);
            self.paint(id);
            return true;
        }
        if command {
            return false;
        }
        if key == Key::Enter && !ctrl && !alt {
            self.core.remember_command(id);
        }
        let o = self.options_of(&s);
        let opt = KeyOptions {
            backspace_is_ctrl_h: o.and_then(|o| o.backspace_is_ctrl_h).unwrap_or(false),
            newline: false,
        };
        let (bytes, scrolled) = s.with(|t| {
            let was = t.offset() > 0;
            t.scroll_to_bottom();
            t.select_clear();
            (encode_key(&key, mods, t.mode(), opt), was)
        });
        if bytes.is_empty() {
            return false;
        }
        self.core.secrets.touch();
        self.blink.set(true);
        self.type_into(id, bytes);
        if scrolled {
            self.paint(id);
        }
        true
    }

    pub fn take_suggestion(&self, text: &str) {
        self.api().set_suggestions(strings(Vec::<String>::new()));
        if let Some(id) = self.active() {
            self.core.accept(&id, text);
        }
    }

    // ---- mouse ----

    fn cell_at(&self, id: &str, x: f32, y: f32) -> Option<(usize, usize, bool)> {
        let st = self.state.borrow();
        let v = st.views.get(id)?;
        let k = self.scale();
        let (cw, ch) = v.renderer.cell();
        let (px, py) = ((x * k).max(0.0), (y * k).max(0.0));
        let col = (px / cw as f32) as usize;
        Some((col, (py / ch as f32) as usize, px - (col * cw) as f32 > cw as f32 / 2.0))
    }
    // The window's message has exactly these parts.
    #[allow(clippy::too_many_arguments)]
    pub fn mouse(
        self: &Rc<Self>,
        id: &str,
        kind: i32,
        button: i32,
        x: f32,
        y: f32,
        ctrl: bool,
        alt: bool,
        shift: bool,
    ) {
        let Some(s) = self.core.session(id) else { return };
        let Some((col, row, right)) = self.cell_at(id, x, y) else { return };
        // A click on a remark closes it, and goes no further.
        if kind == 0 && self.assist_clicked(id, row) {
            return;
        }
        let mods = Mods { shift, alt, ctrl };
        // A program that asked for the mouse gets it; Shift keeps it for the window. In a terminal an AI program
        // holds the mouse is always the window's: it selects and scrolls, and sends nothing.
        let by_ai = s.held();
        if !shift && by_ai.is_none() && s.with(|t| t.wants_mouse()) {
            let held = self.state.borrow().views.get(id).is_some_and(|v| v.dragging);
            let m = match kind {
                0 => Mouse::Press(button.clamp(0, 2) as u8),
                1 => Mouse::Release(button.clamp(0, 2) as u8),
                _ => Mouse::Move(if held { 0 } else { 3 }),
            };
            if kind < 2
                && let Some(v) = self.state.borrow_mut().views.get_mut(id)
            {
                v.dragging = kind == 0;
            }
            let b = s.with(|t| t.mouse(m, col, row, mods));
            s.send(b);
            return;
        }
        match (kind, button) {
            (0, 0) => {
                if ctrl && !alt {
                    let link = s.with(|t| t.link_at(col, row));
                    if let Some(l) = link {
                        return self.open_link(&l.target, l.disguised);
                    }
                }
                let n = {
                    let mut st = self.state.borrow_mut();
                    let Some(v) = st.views.get_mut(id) else { return };
                    let again = v.clicks.0.elapsed() < Duration::from_millis(400)
                        && (v.clicks.2, v.clicks.3) == (col, row);
                    let n = if again { v.clicks.1 % 3 + 1 } else { 1 };
                    v.clicks = (Instant::now(), n, col, row);
                    v.dragging = true;
                    n
                };
                let kind = match (n, ctrl && alt) {
                    (_, true) => SelectKind::Block,
                    (2, _) => SelectKind::Word,
                    (3, _) => SelectKind::Line,
                    _ => SelectKind::Character,
                };
                s.with(|t| {
                    if shift {
                        t.select_update(col, row, right);
                    } else {
                        t.select_start(col, row, right, kind);
                    }
                });
                self.paint(id);
            }
            (2, _) => {
                let dragging = self.state.borrow().views.get(id).is_some_and(|v| v.dragging);
                if dragging {
                    // Past the edge: scroll, so a selection can be longer than the screen.
                    let h = self.state.borrow().views.get(id).map_or(0.0, |v| v.size.1);
                    s.with(|t| {
                        if y < 0.0 {
                            t.scroll(1);
                        } else if y > h {
                            t.scroll(-1);
                        }
                        t.select_update(col, row, right);
                    });
                    self.paint(id);
                }
            }
            (1, 0) => {
                if let Some(v) = self.state.borrow_mut().views.get_mut(id) {
                    v.dragging = false;
                }
                if self.core.settings.bool("terminal.copy_on_select")
                    && let Some(t) = s.with(|t| t.selected_text())
                {
                    crate::outside::set_clipboard(&t);
                }
            }
            (1, 1) => self.term_action("paste"),
            (1, 2) => {
                if self.core.settings.bool("terminal.right_click_paste") && !ctrl {
                    self.term_action("paste");
                } else {
                    // Each with its keys as they are now (ADR 0033).
                    let k = |action: &str| self.keys_of(action);
                    let hints = [
                        ("copy", "copy", k("terminal.copy")),
                        ("paste", "file", k("terminal.paste")),
                        ("select-all", "check", String::new()),
                        ("find", "search", k("terminal.find")),
                        ("split-right", "splitv", k("panes.split_right")),
                        ("split-down", "splith", k("panes.split_down")),
                        ("files-here", "files", k("files.open")),
                        ("highlighting", "edit", String::new()),
                        ("read-only", "lock", String::new()),
                        ("clear", "trash", String::new()),
                        ("reset", "refresh", String::new()),
                        ("save-text", "save", String::new()),
                    ];
                    let decided = self.highlight_decided();
                    let no_files = s.host.as_deref().is_some_and(|h| self.files_refused(h));
                    // The pane's size, when there are others to share the room with.
                    let split = self.active_panes() > 1;
                    let sizes = [
                        ("panes.bigger", "plus", k("panes.bigger")),
                        ("panes.smaller", "focus", k("panes.smaller")),
                        ("panes.even", "grid", k("panes.even")),
                    ];
                    let items: Vec<(&str, &str, &str, bool)> = hints
                        .iter()
                        .take(6)
                        .chain(sizes.iter().filter(|_| split))
                        .chain(hints.iter().skip(6))
                        // Nothing to choose when the organisation chose.
                        .filter(|(id, ..)| !decided || *id != "highlighting")
                        .filter(|(id, ..)| !no_files || *id != "files-here")
                        // Nothing is pasted where an AI program types, and a view is nobody's to type into.
                        .filter(|(id, ..)| by_ai.is_none() || *id != "paste")
                        .filter(|(id, ..)| !s.is_view() || *id != "read-only")
                        .map(|(id, icon, keys)| (*id, *icon, keys.as_str(), false))
                        .collect();
                    self.menu("term:", &items);
                }
            }
            _ => {}
        }
    }
    pub fn open_link(&self, target: &str, disguised: bool) {
        if !self.core.settings.bool("terminal.hyperlinks") {
            return;
        }
        if !disguised {
            if let Err(e) = crate::outside::open_link(target) {
                self.toast_error(&e);
            }
            return;
        }
        let t = target.to_string();
        let (a, b, c) =
            (self.say("link-title", "", ""), self.say("link-text", target, ""), self.say("open", "", ""));
        self.prompt(
            &a,
            &b,
            None,
            &c,
            true,
            Box::new(move |ui, yes, _| {
                if yes && let Err(e) = crate::outside::open_link(&t) {
                    ui.toast_error(&e);
                }
            }),
        );
    }
    pub fn wheel(&self, id: &str, dy: f32, x: f32, y: f32, ctrl: bool, shift: bool) {
        let Some(s) = self.core.session(id) else { return };
        if ctrl {
            return self.zoom(if dy > 0.0 { 1 } else { -1 });
        }
        let up = dy > 0.0;
        // Where an AI program types, the wheel only looks: it never sends the program's mouse or its arrows.
        if s.held().is_some() {
            let n = ((dy.abs() / 20.0).round() as i32).clamp(1, 12);
            s.with(|t| t.scroll(if up { n } else { -n }));
            return self.paint(id);
        }
        if !shift && s.with(|t| t.wants_mouse()) {
            if let Some((col, row, _)) = self.cell_at(id, x, y) {
                let m = if up { Mouse::WheelUp } else { Mouse::WheelDown };
                let b = s.with(|t| t.mouse(m, col, row, Mods::default()));
                s.send(b);
            }
            return;
        }
        let n = ((dy.abs() / 20.0).round() as i32).clamp(1, 12);
        if s.with(|t| t.alt_screen()) {
            // A full-screen program has no scrollback: send arrows instead.
            let key = if up { Key::Up } else { Key::Down };
            let b = s.with(|t| encode_key(&key, Mods::default(), t.mode(), KeyOptions::default()));
            s.send(b.repeat(n as usize));
            return;
        }
        s.with(|t| t.scroll(if up { n } else { -n }));
        self.paint(id);
    }
    pub fn scroll_to(&self, id: &str, part: f32) {
        if let Some(s) = self.core.session(id) {
            s.with(|t| t.scroll_to_offset((part.clamp(0.0, 1.0) * t.history() as f32).round() as usize));
            self.paint(id);
        }
    }
    pub fn zoom(&self, by: i64) {
        let n = (self.core.settings.int("terminal.font_size") + by).clamp(7, 40);
        // A turn of the wheel brings several steps: the panes are made again once they stop.
        if self.core.settings.set("terminal.font_size", shellglow_policy::Value::Int(n)).is_ok()
            && !self.redress_soon.replace(true)
        {
            slint::Timer::single_shot(Duration::from_millis(80), || {
                with_ui(|ui| {
                    ui.redress_soon.set(false);
                    ui.redress_panes();
                });
            });
        }
    }
    /// Make every pane's renderer again, after a change of font or colours.
    pub fn redress_panes(&self) {
        for s in self.core.sessions() {
            self.redress(&s);
        }
        self.refresh_every_window();
    }
    /// Make one session's renderer again.
    fn redress(&self, s: &Live) {
        let win = self.win_of(&s.id);
        let Some(mut v) = self.within(win, || self.view_for(s)) else { return };
        let size = {
            let mut st = self.state.borrow_mut();
            let Some(old) = st.views.remove(&s.id) else { return };
            v.size = old.size;
            v.chosen = old.chosen;
            v.rows = old.rows;
            let size = v.size;
            st.views.insert(s.id.clone(), v);
            size
        };
        s.with(|t| t.mark_all_changed());
        self.within(win, || self.pane_resized(&s.id, size.0, size.1));
    }
    /// Open terminals follow their host when it, or a folder it is in, was saved with another text size, theme
    /// or highlighting profile. A profile chosen for the session itself stays.
    pub fn follow_hosts(&self) {
        // In the middle of something else: the next change of the hosts catches up.
        if self.state.try_borrow_mut().is_err() {
            return;
        }
        let (mut recolour, mut redressed) = (Vec::new(), false);
        for s in self.core.sessions() {
            // One without a saved host, or whose host was removed, stays as it is.
            let Some(now) = self.options_of(&s).map(|o| HostLook::of(&o)) else { continue };
            let was = match self.state.borrow_mut().views.get_mut(&s.id) {
                Some(v) if v.look != now => std::mem::replace(&mut v.look, now.clone()),
                _ => continue,
            };
            if (was.font_size, &was.theme) == (now.font_size, &now.theme) {
                recolour.push(s);
            } else {
                self.redress(&s);
                redressed = true;
            }
        }
        if !recolour.is_empty() {
            self.rehighlight_these(recolour);
        }
        if redressed {
            self.refresh_every_window();
        }
    }
    fn refresh_every_window(&self) {
        let wins: Vec<u32> = std::iter::once(0).chain(self.wins.borrow().keys().copied()).collect();
        for w in wins {
            self.within(w, || self.refresh_panes());
        }
    }

    // ---- actions in a terminal ----

    pub fn term_action(self: &Rc<Self>, what: &str) {
        // What is named as a shortcut's action is done as its keys would.
        if what.starts_with("panes.") {
            self.run_action(what);
            return;
        }
        let Some(id) = self.active() else { return };
        if let Some(c) = self.content(&id) {
            // What every pane can do, asked of what isn't a terminal.
            match what {
                "copy" => {
                    if let Some(t) = c.copy(self) {
                        crate::outside::set_clipboard(&t);
                    }
                }
                "paste" if c.clipboard().paste && !self.is_locked() => {
                    if let Some(t) = crate::outside::clipboard() {
                        c.paste(self, t);
                    }
                }
                "split-right" => self.split(true),
                "split-down" => self.split(false),
                "workspace" => self.ask_workspace_name(),
                _ => {}
            }
            return;
        }
        let Some(s) = self.core.session(&id) else { return };
        match what {
            "copy" => {
                if let Some(t) = s.with(|t| t.selected_text()) {
                    crate::outside::set_clipboard(&t);
                    s.with(|t| t.select_clear());
                    self.paint(&id);
                }
            }
            "paste" => {
                if let Some(t) = crate::outside::clipboard() {
                    self.paste(&id, t);
                }
            }
            "select-all" => {
                s.with(|t| t.select_all());
                self.paint(&id);
            }
            "find" => self.find_open(),
            "clear" => {
                s.with(|t| t.clear_scrollback());
                self.paint(&id);
            }
            "reset" => {
                s.with(|t| t.reset());
                self.paint(&id);
            }
            // A view is never typed into, whatever this says: it isn't switched there.
            "read-only" if s.is_view() => self.show_kept(&id),
            "read-only" => {
                let was = s.read_only.fetch_xor(true, std::sync::atomic::Ordering::Relaxed);
                self.toast(&self.say("read-only", "", ""), i32::from(!was));
            }
            "highlighting" => self.highlight_menu(&id),
            "split-right" => self.split(true),
            "split-down" => self.split(false),
            "files" | "files-here" => match &s.host {
                Some(h) if !s.is_here() => self.open_files(h),
                _ => self.go("files"),
            },
            "save-text" => {
                let text = s.with(|t| t.all_text());
                let save = async move {
                    let p = crate::outside::pick_save("terminal.txt")
                        .await
                        .ok_or(shellglow_core::Error::Cancelled)?;
                    tokio::fs::write(&p, text).await?;
                    Ok(p)
                };
                self.attempt(save, |ui, p| ui.toast(&ui.say("exported", &p.to_string_lossy(), ""), 0));
            }
            "workspace" => self.ask_workspace_name(),
            _ => {}
        }
    }
    fn ask_workspace_name(&self) {
        let (t, n, y) =
            (self.say("save-space", "", ""), self.say("space-name", "", ""), self.say("ok", "", ""));
        self.prompt(
            &t,
            &n,
            Some(""),
            &y,
            false,
            Box::new(|ui, yes, name| {
                if yes && !name.trim().is_empty() {
                    ui.workspace_save(name.trim());
                }
            }),
        );
    }
    /// Paste, after a second look when the text deserves one.
    pub fn paste(self: &Rc<Self>, id: &str, text: String) {
        if self.is_locked() {
            return;
        }
        // Pasted, dropped or middle-clicked into a terminal an AI program holds: it goes nowhere, and no
        // question is asked about a text that won't be sent.
        if self.is_held(id) {
            return self.show_kept(id);
        }
        let set = &self.core.settings;
        let checks = Checks {
            many_lines: set.bool("terminal.warn_multiline_paste"),
            dangerous: set.bool("terminal.detect_dangerous_paste"),
            bracketed: set.bool("terminal.bracketed_paste")
                && self.core.session(id).is_some_and(|s| s.with(|t| t.bracketed_paste())),
        };
        let concerns = paste::inspect(&text, checks);
        if concerns.is_empty() {
            return self.paste_now(id, &text);
        }
        let why: Vec<String> = concerns
            .iter()
            .map(|c| match c {
                Concern::ManyLines(n) => self.say("paste-lines", &n.to_string(), ""),
                Concern::RunsAtOnce => self.say("paste-once", "", ""),
                Concern::PipeToShell => self.say("paste-pipe", "", ""),
                Concern::ChangesProfile => self.say("paste-profile", "", ""),
                Concern::UnpacksToRoot => self.say("paste-root", "", ""),
                Concern::Invisible => self.say("paste-hidden", "", ""),
                Concern::LookAlike(w) => self.say("paste-fake", w, ""),
                Concern::Control => self.say("paste-control", "", ""),
                Concern::Destructive => self.say("paste-destroy", "", ""),
            })
            .collect();
        let danger = concerns.iter().any(|c| !matches!(c, Concern::ManyLines(_) | Concern::RunsAtOnce));
        // Too much to edit by hand: only ask.
        if text.len() > 100_000 || text.lines().count() > 1500 {
            let id = id.to_string();
            let (t, y) = (self.say("paste-title", "", ""), self.say("paste", "", ""));
            return self.prompt(
                &t,
                &why.join("\n"),
                None,
                &y,
                danger,
                Box::new(move |ui, yes, _| {
                    if yes {
                        ui.paste_now(&id, &text);
                    }
                }),
            );
        }
        let a = self.api();
        a.set_paste_note(why.join("\n").into());
        a.set_paste_text(paste::clean(&text).trim_end_matches('\n').into());
        // A last line end runs the last line: it is put back.
        let end = text.ends_with(['\n', '\r']);
        self.state.borrow_mut().paste_to.insert(self.win.get(), (id.into(), end));
        self.paste_look();
        a.set_paste_open(true);
    }
    /// Point out what is risky in the text as it is now.
    pub fn paste_look(&self) {
        let a = self.api();
        let text = a.get_paste_text().to_string();
        let on = self.core.settings.bool("terminal.detect_dangerous_paste");
        let marks = if on { paste::marks(&text) } else { Vec::new() };
        let has = |c: paste::Care| marks.iter().any(|m| m.care == c);
        a.set_paste_lines(text.split('\n').count() as i32);
        a.set_paste_wide(text.lines().map(|l| l.chars().count()).max().unwrap_or(0) as i32);
        a.set_paste_gone(has(paste::Care::Destructive));
        a.set_paste_care(has(paste::Care::Caution));
        let rows = marks
            .iter()
            .map(|m| crate::MarkRow {
                line: m.line as i32,
                start: m.start as i32,
                len: m.len as i32,
                gone: m.care == paste::Care::Destructive,
            })
            .collect();
        a.set_paste_marks(model(rows));
    }
    pub fn paste_done(&self, yes: bool) {
        let a = self.api();
        let text = a.get_paste_text().to_string();
        a.set_paste_open(false);
        a.set_paste_text("".into());
        // A question held back while it was open.
        self.show_question();
        let to = self.state.borrow_mut().paste_to.remove(&self.win.get());
        let Some((id, end)) = to else { return };
        if yes && !text.is_empty() {
            self.paste_now(&id, &if end { format!("{text}\n") } else { text });
        }
    }
    fn paste_now(&self, id: &str, text: &str) {
        let Some(s) = self.core.session(id) else { return };
        let own = self.core.settings.bool("terminal.bracketed_paste");
        let bracketed = own && s.with(|t| t.bracketed_paste());
        let own = self.options_of(&s).and_then(|o| o.paste_delay_ms);
        let delay = self.core.decided_number(own, "terminal.paste_delay_ms");
        if delay == 0 || bracketed {
            return self.type_into(id, paste::encode(text, bracketed));
        }
        // Slow devices: a pause after each line.
        let lines: Vec<String> = text.split_inclusive('\n').map(str::to_string).collect();
        let (core, ids) = (self.core.clone(), self.typed_into(id));
        self.core.runtime.spawn(async move {
            for l in lines {
                core.broadcast(&ids, &paste::encode(&l, false));
                tokio::time::sleep(Duration::from_millis(u64::from(delay))).await;
            }
        });
    }
    pub fn reconnect(self: &Rc<Self>, id: &str) {
        if let Some(c) = self.content(id) {
            return c.retry(self);
        }
        if let Err(e) = self.core.reconnect(id) {
            self.toast_error(&e);
        }
    }
    pub fn toggle_record(&self) {
        if !self.core.may_record() {
            return self.say_off("recording");
        }
        let Some(id) = self.active() else { return };
        let Some(s) = self.core.session(&id) else { return };
        let on = !s.recording();
        match self.core.record(&id, on) {
            Ok(()) => self.toast(&self.say(if on { "log-on" } else { "log-off" }, "", ""), 0),
            Err(e) => self.toast_error(&e),
        }
        self.touch_pane(&id);
    }
    pub fn toggle_macro(self: &Rc<Self>) {
        if !self.core.settings.bool("macros.enabled") {
            // One being recorded when it was turned off ends here, and isn't kept.
            if let Some(id) = self.active() {
                let _ = self.core.record_macro(&id, false);
            }
            self.api().set_macro_on(false);
            return self.say_off("macros");
        }
        let Some(id) = self.active() else { return };
        let on = !self.api().get_macro_on();
        match self.core.record_macro(&id, on) {
            Ok(None) => self.api().set_macro_on(on),
            Ok(Some(m)) => {
                self.api().set_macro_on(false);
                if m.steps.is_empty() {
                    return;
                }
                let label = m.label.clone();
                match self.core.store.put(&m) {
                    Ok(_) => self.toast(&self.say("macro-saved", &label, ""), 0),
                    Err(e) => self.toast_error(&e),
                }
            }
            Err(e) => self.toast_error(&e),
        }
    }

    // ---- find ----

    pub fn find(&self, text: &str) {
        let Some(id) = self.active() else { return };
        let Some(s) = self.core.session(&id) else { return };
        let n = s.with(|t| t.search(text, false, false)).unwrap_or(0);
        self.state.borrow_mut().find_total.insert(self.win.get(), n);
        let at = s.with(|t| t.search_step(true));
        self.api().set_find_count(
            if text.is_empty() { String::new() } else { format!("{}/{n}", at.unwrap_or(0)) }.into(),
        );
        self.paint(&id);
    }
    pub fn find_step(&self, back: bool) {
        let Some(id) = self.active() else { return };
        let Some(s) = self.core.session(&id) else { return };
        let n = self.state.borrow().find_total.get(&self.win.get()).copied().unwrap_or(0);
        if let Some(at) = s.with(|t| t.search_step(back)) {
            self.api().set_find_count(format!("{at}/{n}").into());
            self.paint(&id);
        }
    }
    pub fn find_open(&self) {
        let a = self.api();
        a.set_find_open(true);
        a.set_find_turn(a.get_find_turn().wrapping_add(1));
    }
    pub fn find_close(&self) {
        if !self.api().get_find_open() {
            return;
        }
        self.api().set_find_open(false);
        self.api().set_find_text("".into());
        self.api().set_find_count("".into());
        if let Some(id) = self.active()
            && let Some(s) = self.core.session(&id)
        {
            s.with(|t| t.search_clear());
            self.paint(&id);
        }
    }

    // ---- server load ----

    pub fn refresh_meters(&self) {
        // Whatever changed the terminal in front changed the files beside it.
        crate::ui::with_ui(|ui| ui.refresh_dock());
        self.refresh_load();
    }
    /// Whether a terminal with these options has a strip with its server's load under it.
    fn shows_load(&self, o: &Options, protocol: Protocol) -> bool {
        protocol == Protocol::Ssh && o.monitoring.unwrap_or_else(|| self.core.settings.bool("ssh.monitoring"))
    }
    /// Whether that strip is there while this terminal has the keyboard.
    fn has_load(&self, s: &Live) -> bool {
        let o = self.options_of(s).unwrap_or_default();
        self.shows_load(&o, s.protocol) || !lock(&s.samples).is_empty()
    }
    /// The server's load beside the terminal in front: a new sample changes only this.
    pub fn refresh_load(&self) {
        let a = self.api();
        let s = self.active().and_then(|id| self.core.session(&id));
        let wanted = s.as_ref().is_some_and(|s| self.has_load(s));
        a.set_meters_shown(wanted);
        let Some(s) = s.filter(|_| wanted) else { return };
        let v = lock(&s.samples);
        let (Some((t1, now)), Some((t0, before))) = (v.last(), v.len().checked_sub(2).and_then(|i| v.get(i)))
        else {
            // Stand-by: nothing to show until two samples exist.
            a.set_meter_note(self.say("load-wait", "", "").into());
            a.set_meters(model(Vec::new()));
            return;
        };
        a.set_meter_note("".into());
        let (cpu, rx, tx) = monitor::rates(before, now, t1.duration_since(*t0).as_secs_f32());
        let lv = |p: f32| match monitor::level(p) {
            Level::Fine => 0,
            Level::High => 1,
            Level::Critical => 2,
        };
        let kb = |k: u64| monitor::human(k as f64 * 1024.0);
        let mem = now.mem_used_kb as f32 / now.mem_total_kb.max(1) as f32;
        let row = |text: String, level: i32, value: f32| MeterRow {
            text: text.into(),
            level,
            value,
            system: "".into(),
        };
        let mut rows = vec![
            MeterRow {
                system: if now.os.is_empty() { "linux" } else { &now.os }.into(),
                ..row(now.host.clone(), 0, -1.0)
            },
            row(self.say("cpu", &format!("{cpu:.0}"), ""), lv(cpu), cpu / 100.0),
            row(self.say("memory", &kb(now.mem_used_kb), &kb(now.mem_total_kb)), lv(mem * 100.0), mem),
            row(self.say("net", &monitor::human(f64::from(rx)), &monitor::human(f64::from(tx))), 0, -1.0),
            row(self.say("uptime", &monitor::duration(now.uptime_secs), ""), 0, -1.0),
        ];
        // Who is signed in, before the disks, so it stays in view.
        let who = monitor::signed_in(now);
        if !who.is_empty() {
            rows.push(row(who, 0, -1.0));
        }
        for (m, p) in now.disks.iter().take(3) {
            rows.push(row(self.say("disk", m, &p.to_string()), lv(f32::from(*p)), f32::from(*p) / 100.0));
        }
        a.set_meters(model(rows));
    }

    // ---- workspaces ----

    fn snapshot(&self, name: &str) -> (Workspace, Vec<String>) {
        let mut skipped = Vec::new();
        let open: Vec<SavedTab> = {
            let st = self.state.borrow();
            st.tabs
                .iter()
                .enumerate()
                .filter(|(_, t)| !t.blank)
                .map(|(index, t)| SavedTab {
                    selected: index == st.at(t.win),
                    window: t.win,
                    active: Some(t.active.clone()),
                    renamed: Some(t.renamed),
                    title: t.title.clone(),
                    color: t.color.clone(),
                    pinned: t.pinned,
                    layout: t.layout.clone(),
                    focus_mode: t.focus_mode,
                    panes: Vec::new(),
                })
                .collect()
        };
        let mut tabs = Vec::new();
        for mut t in open {
            for p in t.layout.panes() {
                let saved = match self.content(&p) {
                    // What isn't a terminal says what is kept of it, if anything is.
                    Some(c) => c.save(self),
                    None => self.core.saved_terminal(&p),
                };
                match saved {
                    Some(s) => t.panes.push(s),
                    // Not kept: the others take its room.
                    None => {
                        skipped.push(t.title.clone());
                        if let Some(rest) = t.layout.clone().remove(&p) {
                            t.layout = rest;
                        }
                    }
                }
            }
            if !t.panes.is_empty() {
                tabs.push(t);
            }
        }
        (Workspace { id: String::new(), name: name.into(), tabs }, skipped)
    }
    pub fn workspace_save(&self, name: &str) {
        let (w, skipped) = self.snapshot(name);
        match self.core.store.put(&w) {
            Ok(_) if skipped.is_empty() => self.toast(&self.say("saved", name, ""), 0),
            Ok(_) => self.toast(&self.say("workspace-skipped", &skipped.join(", "), ""), 1),
            Err(e) => self.toast_error(&e),
        }
        self.refresh_workspaces();
    }
    /// Remember what is open, so it can come back next time.
    /// Keep what is open, for next time. Written only when it changed since it was last kept.
    pub fn remember_open(&self) {
        let (mut w, _) = self.snapshot("");
        w.id = "last".into();
        if self.kept_open.borrow().as_ref() == Some(&w) {
            return;
        }
        if self.core.store.put(&w).is_ok() {
            *self.kept_open.borrow_mut() = Some(w);
        }
    }
    pub fn refresh_workspaces(&self) {
        let all = self.core.store.all::<Workspace>().unwrap_or_default();
        let rows = all
            .iter()
            .filter(|w| !w.name.is_empty())
            .map(|w| PlainRow {
                id: w.id.as_str().into(),
                title: w.name.as_str().into(),
                ..PlainRow::default()
            })
            .collect();
        self.api().set_workspaces(model(rows));
    }
    pub fn check_restore(&self) {
        match self.core.store.prepare_restore() {
            Ok(ready) => self.api().set_can_restore(ready),
            Err(e) => {
                self.api().set_can_restore(false);
                self.toast_error(&e);
            }
        }
    }
    pub fn workspace_open(self: &Rc<Self>, id: &str) {
        let w = match self.core.store.get::<Workspace>(id) {
            Ok(Some(w)) => w,
            Ok(None) => return,
            Err(e) => return self.toast_error(&e),
        };
        let mut skipped = Vec::new();
        let mut selected = std::collections::BTreeMap::new();
        let mut windows = std::collections::BTreeMap::new();
        for t in w.tabs {
            let mut active_pane = None;
            let alone = t.active.as_deref().filter(|_| t.focus_mode);
            let layout = t.layout.reopen(&mut |pane| {
                let restored = t
                    .panes
                    .iter()
                    .find(|p| p.id == pane)
                    .ok_or_else(|| shellglow_core::Error::NotFound(pane.into()))
                    .and_then(|p| self.reopen_workspace_pane(p, place_of(&t.layout, alone, pane)));
                match restored {
                    Ok(id) => {
                        if t.active.as_deref() == Some(pane) {
                            active_pane = Some(id.clone());
                        }
                        Some(id)
                    }
                    Err(e) => {
                        skipped.push(format!("{} ({})", t.title, shellglow_core::words::error(&e)));
                        None
                    }
                }
            });
            if let Some(layout) = layout {
                let Some(active) = active_pane.or_else(|| layout.panes().into_iter().next()) else {
                    continue;
                };
                let renamed = t.renamed.unwrap_or(true);
                let title = if renamed {
                    t.title
                } else {
                    self.content(&active)
                        .map(|c| c.title(self))
                        .or_else(|| self.core.session(&active).map(|s| self.name_of(&s)))
                        .unwrap_or(t.title)
                };
                let mut st = self.state.borrow_mut();
                st.tabs.push(Tab {
                    id: active.clone(),
                    title,
                    color: t.color,
                    pinned: t.pinned,
                    layout,
                    active,
                    focus_mode: t.focus_mode,
                    unseen: false,
                    renamed,
                    blank: false,
                    win: 0,
                });
                let tab = st.tabs.last().map(|t| t.id.clone()).unwrap_or_default();
                drop(st);
                let mut win = 0;
                if t.window != 0 {
                    if let Some(&known) = windows.get(&t.window) {
                        self.dock(&tab, known, i32::MAX);
                        win = known;
                    } else {
                        self.detach_tab(&tab, None);
                        win = self.win_of(&tab);
                        windows.insert(t.window, win);
                    }
                }
                // In a window of its own, or with a pane of it left out, its panes aren't the size they were opened
                // with.
                self.fit_tab(&tab);
                if t.selected || !selected.contains_key(&win) {
                    selected.insert(win, tab);
                }
            }
        }
        for (win, tab) in selected.into_iter().rev() {
            if let Some(index) = self.tab_index(&tab) {
                self.within(win, || self.pick_tab(index));
            }
        }
        if !skipped.is_empty() {
            self.toast(&self.say("workspace-skipped", &skipped.join(", "), ""), 1);
        }
        self.api().set_can_restore(false);
        if !self.state.borrow().tabs.is_empty() {
            self.api().set_page("terminal".into());
        }
        self.refresh_tabs();
        self.refresh_panes();
    }
    fn reopen_workspace_pane(self: &Rc<Self>, p: &SavedPane, at: Area) -> shellglow_core::Result<Id> {
        if let Some(host) = &p.host
            && self.core.workspace_host(host).is_none()
        {
            return Err(shellglow_core::Error::NotFound(host.clone()));
        }
        if !p.kind.is_empty() {
            return self
                .restore_content(p)
                .map(|c| c.id().into())
                .ok_or_else(|| shellglow_core::Error::Unsupported(p.kind.clone()));
        }
        let session = match (&p.host, &p.shell) {
            (Some(h), None) => self.core.open_host(h, self.host_size(h, at))?,
            (None, Some(choice)) if choice != "local" => {
                self.core.open_shell(choice, p.folder.as_deref(), self.shell_size(at))?
            }
            _ => return Err(shellglow_core::Error::Invalid(self.say("workspace-shell-unknown", "", ""))),
        };
        if let Some(view) = self.view_for(&session) {
            self.state.borrow_mut().views.insert(session.id.clone(), view);
        }
        self.restore_pane(&session, p.clone());
        Ok(session.id.clone())
    }
    /// Put a pane back in its folder once it is connected.
    fn restore_pane(&self, s: &std::sync::Arc<Live>, p: SavedPane) {
        if p.host.is_none() {
            return;
        }
        let s = s.clone();
        self.core.runtime.spawn(async move {
            for _ in 0..600 {
                if s.state() == LiveState::Ready {
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    for c in shellglow_core::workspace::restore_commands(&p) {
                        s.send(format!("{c}\r").into_bytes());
                    }
                    return;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        });
    }
}

/// Whether a tab's layout holds a pane, without listing them all (asked on every frame drawn).
/// How far one key press moves a divider, as a share of the tab.
const RESIZE_STEP: f32 = 0.05;

/// A divider's path as the window names it (`"01"`).
fn divider_path(path: &str) -> Vec<u8> {
    path.bytes().map(|b| b.saturating_sub(b'0')).collect()
}

/// Where a pane is in its tab; `alone` is the one that is shown by itself.
fn place_of(layout: &Node, alone: Option<&str>, id: &str) -> Area {
    if alone == Some(id) {
        return WHOLE;
    }
    layout.layout().0.into_iter().find(|(p, _)| p == id).map_or(WHOLE, |(_, at)| at)
}

/// Four panes, with those still missing after the new one (`""`): each is split off from the one before.
fn four(layout: Node) -> Node {
    let mut panes = layout.panes();
    let next = panes.iter().position(|p| p.is_empty()).map_or(panes.len(), |new| new + 1);
    while panes.len() < 4 {
        panes.insert(next, Id::new());
    }
    grid(&panes).unwrap_or(layout)
}

fn holds(node: &shellglow_core::workspace::Node, id: &str) -> bool {
    use shellglow_core::workspace::Node;
    match node {
        Node::Pane { id: p } => p == id,
        Node::Split { a, b, .. } => holds(a, id) || holds(b, id),
    }
}
