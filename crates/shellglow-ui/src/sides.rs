// SPDX-License-Identifier: GPL-3.0-only
//! The file page: two sides and the list of transfers.

use crate::doc::{FileRef, Open};
use crate::ui::{Side, Ui, model, strings};
use crate::{EditConflictData, EditRow, FileRow, JobRow, SideData};
use shellglow_core::fs::{EntryKind, FileSystem, join, parent};
use shellglow_core::model::{Host, Id, Protocol};
use shellglow_core::monitor::human;
use shellglow_core::transfer::document::ConflictDetection;
use shellglow_core::transfer::policy::Operation;
use shellglow_core::transfer::queue::{
    Asked, ConflictAnswer, ConflictPolicy, EditConflictKind, EditInfo, EditManagerEvent, EditResolution,
    EditState, JobChanges, JobState, JobStatus, ResumeProblem, TransferEvent, TransferRequest,
};
use shellglow_core::words::plain;
use slint::Model;
use std::rc::Rc;
use std::sync::Arc;

impl Ui {
    fn side<T>(&self, which: i32, f: impl FnOnce(&mut Side) -> T) -> Option<T> {
        let mut st = self.state.borrow_mut();
        let new = || Side { hidden: self.core.settings.bool("sftp.show_hidden"), ..Side::default() };
        (which >= 0).then(|| f(st.sides.entry(which).or_insert_with(new)))
    }

    // ---- places ----

    /// Whether a host's files go over SFTP while that is turned off.
    pub fn files_refused(&self, host: &str) -> bool {
        self.sftp_off()
            && self.core.host(host).is_some_and(|h| matches!(h.protocol, Protocol::Ssh | Protocol::Sftp))
    }

    /// Whether a host is one whose files can be opened, when nothing is turned off.
    pub fn keeps_files(h: &Host) -> bool {
        use Protocol as P;
        matches!(h.protocol, P::Ssh | P::Sftp | P::Ftp | P::S3 | P::WebDav | P::AzureBlob | P::Gcs)
    }
    pub fn refresh_places(self: &Rc<Self>) {
        let mut ids: Vec<Option<Id>> = vec![None];
        let mut names = vec![self.say("local", "", "")];
        // SSH hosts are left out while SFTP is turned off; the page says why.
        let off = self.sftp_off();
        for h in self.core.hosts() {
            if Self::keeps_files(&h) && !(off && matches!(h.protocol, Protocol::Ssh | Protocol::Sftp)) {
                ids.push(Some(h.id.clone()));
                names.push(h.label);
            }
        }
        // A quick-connect host is a place too, while it is open.
        for s in self.state.borrow().sides.values().filter(|s| s.session.is_none()) {
            if let Some(h) = &s.host
                && !ids.contains(&Some(h.clone()))
            {
                names.push(self.core.host(h).map(|h| h.label).unwrap_or_default());
                ids.push(Some(h.clone()));
            }
        }
        self.state.borrow_mut().place_ids = ids;
        self.api().set_places(strings(names));
        for which in [0, 1] {
            let fresh =
                self.side(which, |s| s.fs.is_none() && s.host.is_none() && s.path.is_empty()) == Some(true);
            if fresh {
                self.file_place(which, 0);
            } else {
                self.show_side(which);
            }
        }
    }
    pub fn file_place(self: &Rc<Self>, which: i32, i: i32) {
        let id = self.state.borrow().place_ids.get(i.max(0) as usize).cloned().flatten();
        self.open_place(which, id);
    }
    /// A new look at something: what an older one still brings is left out.
    fn turn(&self, which: i32) -> i32 {
        let n = {
            let mut st = self.state.borrow_mut();
            st.next += 1;
            st.next
        };
        self.side(which, |s| s.turn = n);
        n
    }
    fn is_turn(&self, which: i32, n: i32) -> bool {
        self.state.borrow().sides.get(&which).is_some_and(|s| s.turn == n)
    }
    /// Shows a made-up place on one side, for pictures of the window: what it was showing is let go of.
    pub fn demo_side(self: &Rc<Self>, which: i32, host: Option<Id>, fs: Arc<dyn FileSystem>) {
        self.side(which, |s| *s = Side { host, fs: Some(fs), hidden: s.hidden, ..Side::default() });
    }
    fn open_place(self: &Rc<Self>, which: i32, host: Option<Id>) {
        self.side(which, |s| {
            *s = Side {
                host: host.clone(),
                hidden: s.hidden,
                busy: true,
                session: s.session.clone(),
                // What was dropped is for the place it was dropped on.
                pending: if s.host == host { std::mem::take(&mut s.pending) } else { Vec::new() },
                ..Side::default()
            };
        });
        let turn = self.turn(which);
        self.show_side(which);
        if let Some(session) = self.side(which, |s| s.session.clone()).flatten() {
            let core = self.core.clone();
            return self.spawn(
                async move {
                    let fs = core.session_files(&session).await?;
                    let here = core.session(&session).is_some_and(|s| s.is_here());
                    let start = if here || core.settings.bool("sftp.follow_terminal") {
                        core.session_folder(&session).await
                    } else {
                        None
                    };
                    let home = match start {
                        Some(_) => None,
                        None => Some(fs.home().await?),
                    };
                    Ok::<_, shellglow_core::Error>((fs, start, home))
                },
                move |ui, r| match r {
                    _ if !ui.is_turn(which, turn) => {}
                    Ok((fs, followed, home)) => {
                        let start = home.or_else(|| followed.clone()).unwrap_or_default();
                        // Already where the terminal is: only its next folder moves the pane.
                        ui.side(which, |s| {
                            s.fs = Some(fs);
                            s.followed = followed;
                        });
                        ui.file_go(which, &start);
                    }
                    Err(e) => ui.side_problem(which, &plain(&e)),
                },
            );
        }
        let Some(h) = host else {
            let fs = self.core.local_files();
            return self.begin(which, fs, turn);
        };
        let core = self.core.clone();
        self.spawn(async move { core.files(&h).await }, move |ui, r| {
            // The person may have moved on meanwhile.
            if !ui.is_turn(which, turn) {
                return;
            }
            match r {
                Ok(fs) => ui.begin(which, fs, turn),
                Err(e) => ui.side_problem(which, &plain(&e)),
            }
        });
    }
    fn begin(self: &Rc<Self>, which: i32, fs: Arc<dyn FileSystem>, turn: i32) {
        self.side(which, |s| s.fs = Some(fs.clone()));
        let start = self
            .side(which, |s| s.host.clone())
            .flatten()
            .and_then(|h| self.core.host(&h))
            .and_then(|h| shellglow_core::hosts::effective(&h, &self.core.groups()).remote_folder)
            .filter(|f| !f.is_empty());
        self.spawn(
            async move {
                match start {
                    Some(f) => Ok(f),
                    None => fs.home().await,
                }
            },
            move |ui, r| match r {
                _ if !ui.is_turn(which, turn) => {}
                Ok(p) => ui.file_go(which, &p),
                Err(e) => ui.side_problem(which, &plain(&e)),
            },
        );
    }
    fn side_problem(&self, which: i32, text: &str) {
        self.side(which, |s| {
            s.busy = false;
            s.problem = text.into();
            s.pending.clear();
            // The terminal may have connected again since: trying again starts afresh.
            if s.session.is_some() {
                s.fs = None;
            }
        });
        self.show_side(which);
    }
    /// Open a host's files on the right, this computer on the which.
    pub fn open_files(self: &Rc<Self>, host: &str) {
        if self.files_refused(host) {
            return self.say_off("sftp");
        }
        // The file page is the main window's.
        self.in_main(|| {
            self.api().set_page("files".into());
            self.side(1, |s| s.host = Some(host.into()));
            self.refresh_places();
            self.open_place(1, Some(host.into()));
        });
    }

    // ---- reading folders ----

    pub fn file_go(self: &Rc<Self>, which: i32, path: &str) {
        let Some(Some(fs)) = self.side(which, |s| {
            s.busy = true;
            s.problem.clear();
            s.fs.clone()
        }) else {
            return;
        };
        let turn = self.turn(which);
        let path = if path.is_empty() { "/".to_string() } else { path.replace('\\', "/") };
        let p2 = path.clone();
        self.spawn(
            async move { tokio::time::timeout(std::time::Duration::from_secs(30), fs.list(&p2)).await },
            move |ui, r| match r {
                _ if !ui.is_turn(which, turn) => {}
                Ok(Ok(files)) => {
                    ui.side(which, |s| {
                        s.path = path;
                        s.files = files;
                        s.chosen.clear();
                        s.cursor = None;
                        s.busy = false;
                        s.problem.clear();
                    });
                    ui.show_side(which);
                    ui.send_pending(which);
                }
                Ok(Err(e)) => ui.side_problem(which, &plain(&e)),
                Err(_) => ui.side_problem(which, &ui.say("fail-connect", "", "")),
            },
        );
    }
    pub fn file_refresh(self: &Rc<Self>, which: i32) {
        let (path, has) = self.side(which, |s| (s.path.clone(), s.fs.is_some())).unwrap_or_default();
        if has {
            self.file_go(which, &path);
        } else {
            let h = self.side(which, |s| s.host.clone()).flatten();
            self.open_place(which, h);
        }
    }
    pub fn file_up(self: &Rc<Self>, which: i32) {
        let p = self.side(which, |s| parent(&s.path)).unwrap_or_default();
        self.file_go(which, &p);
    }
    /// The terminal changed folder: what shows its files follows, when wanted.
    pub fn follow_folder(self: &Rc<Self>, session: &str, folder: &str) {
        let live = self.core.session(session);
        let here = live.as_ref().is_some_and(|s| s.is_here());
        let host = live.and_then(|s| s.host.clone());
        let own = host
            .as_deref()
            .and_then(|h| self.core.host(h))
            .map(|h| shellglow_core::hosts::effective(&h, &self.core.groups()))
            .and_then(|o| o.follow_folder);
        if (host.is_none() && !here) || !self.core.decided(own, "sftp.follow_terminal") {
            return;
        }
        self.follow_to(session, host.as_ref(), folder);
    }
    /// Only a new folder in the terminal moves a pane: shells tell theirs at every prompt, and a folder
    /// opened by hand stays until the terminal goes somewhere else.
    pub(crate) fn follow_to(self: &Rc<Self>, session: &str, host: Option<&Id>, folder: &str) {
        let same = |a: &str, b: &str| a.trim_end_matches('/') == b.trim_end_matches('/');
        let moved: Vec<i32> = self
            .state
            .borrow_mut()
            .sides
            .iter_mut()
            .filter(|(_, s)| s.fs.is_some() && !s.busy)
            .filter(|(_, s)| match &s.session {
                Some(x) => x == session,
                // Without a host it is this computer: its lists on the Files page are nobody's terminal.
                None => host.is_some() && s.host.as_ref() == host,
            })
            .filter(|(_, s)| !s.followed.as_deref().is_some_and(|f| same(f, folder)))
            .filter_map(|(w, s)| {
                s.followed = Some(folder.to_string());
                (!same(&s.path, folder)).then_some(*w)
            })
            .collect();
        for which in moved {
            self.file_go(which, folder);
        }
    }

    // ---- comparing ----

    /// Where one of the two things to compare is.
    pub fn compare_place(&self, n: i32, place: i32) {
        let id = self.state.borrow().place_ids.get(place.max(0) as usize).cloned().flatten();
        let n = usize::from(n == 1);
        if let Some(p) = self.state.borrow_mut().compare.get_mut(n) {
            *p = id;
        }
        if n == 0 {
            self.api().set_compare_left(place);
        } else {
            self.api().set_compare_right(place);
        }
        self.compare_put(n, "");
    }
    fn compare_put(&self, n: usize, path: &str) {
        if n == 0 { self.api().set_compare_a(path.into()) } else { self.api().set_compare_b(path.into()) }
    }
    /// Pick a file or folder: with the system's own window here, with our own on a server.
    pub fn compare_pick(self: &Rc<Self>, n: i32, folders: bool) {
        let n = usize::from(n == 1);
        let place = self.state.borrow().compare.get(n).cloned().flatten();
        let Some(host) = place else {
            let pick = async move {
                if folders { crate::outside::pick_folder().await } else { crate::outside::pick_file().await }
            };
            return self.spawn(pick, move |ui, p| {
                if let Some(p) = p {
                    ui.compare_put(n, &p.to_string_lossy());
                }
            });
        };
        self.state.borrow_mut().comparing = n;
        self.api().set_compare_folders(folders);
        self.api().set_picker_open(true);
        self.open_place(3, Some(host));
    }
    /// Pick the folder a file tool looks in, with the system's own window.
    pub fn tool_folder_pick(self: &Rc<Self>) {
        self.spawn(crate::outside::pick_folder(), |ui, p| {
            if let Some(p) = p {
                ui.api().set_tool_folder(p.to_string_lossy().as_ref().into());
            }
        });
    }
    pub fn compare_chosen(&self, path: &str) {
        let n = self.state.borrow().comparing;
        self.compare_put(n, path);
        self.api().set_picker_open(false);
    }
    /// The button of the picking window: the chosen file, or the folder that is open.
    pub fn compare_choose(&self) {
        let path = if self.api().get_compare_folders() {
            let inside = self.chosen(3).into_iter().find(|c| c.2).map(|c| c.0);
            inside.or_else(|| self.side(3, |s| s.path.clone()))
        } else {
            self.chosen(3).into_iter().find(|c| !c.2).map(|c| c.0)
        };
        match path {
            Some(p) if !p.is_empty() => self.compare_chosen(&p),
            _ => self.toast(&self.say("nothing-chosen", "", ""), 1),
        }
    }

    // ---- the pane beside a terminal ----

    /// Whether a terminal is a shell of this computer, with this computer's files beside it.
    fn shell_here(&self, session: &str) -> bool {
        self.core.session(session).is_some_and(|s| s.is_here())
    }
    /// Whether the terminal in front is one.
    fn front_here(&self) -> bool {
        self.active().is_some_and(|id| self.shell_here(&id))
    }
    /// Whether a side is the pane beside a shell of this computer.
    fn beside_here(&self, which: i32) -> bool {
        self.side(which, |s| s.session.clone()).flatten().is_some_and(|id| self.shell_here(&id))
    }
    /// The number of the side the window's current terminal has; none when it is neither on SSH nor a shell of
    /// this computer.
    fn dock_id(&self) -> Option<i32> {
        let id = self.active()?;
        let s = self.core.session(&id)?;
        if s.protocol != Protocol::Ssh && !s.is_here() {
            return None;
        }
        let mut st = self.state.borrow_mut();
        let next = 10 + st.docks.values().max().map_or(0, |n| n - 9);
        let which = *st.docks.entry(id.clone()).or_insert(next);
        st.sides.entry(which).or_default().session = Some(id);
        Some(which)
    }
    /// From what a window says (0 left, 1 right, 2 beside the terminal) to a side.
    pub fn which(&self, n: i32) -> i32 {
        if n == 2 { self.dock_id().unwrap_or(-1) } else { n }
    }
    pub fn toggle_dock(self: &Rc<Self>) {
        let on = !self.api().get_dock_open();
        if on && self.sftp_off() && !self.front_here() {
            return self.say_off("sftp");
        }
        self.api().set_dock_open(on);
        if let Err(e) = self.core.store.set_setting("window.dock", &on) {
            self.toast_error(&e);
        }
        self.refresh_dock();
    }
    /// Show the files of the current terminal's server, or this computer's beside one of its own shells.
    pub fn refresh_dock(self: &Rc<Self>) {
        let a = self.api();
        a.set_follow(self.core.settings.bool("sftp.follow_terminal"));
        let here = self.front_here();
        a.set_dock_here(here);
        if !a.get_dock_open() {
            return;
        }
        {
            // Sessions that are gone take their files with them.
            let mut st = self.state.borrow_mut();
            let gone: Vec<(Id, i32)> = st
                .docks
                .iter()
                .filter(|(id, _)| self.core.session(id).is_none())
                .map(|(id, w)| (id.clone(), *w))
                .collect();
            for (id, w) in gone {
                st.docks.remove(&id);
                st.sides.remove(&w);
            }
        }
        let ssh = self.active().and_then(|id| self.core.session(&id)).filter(|s| s.protocol == Protocol::Ssh);
        // This computer's files need no connection: they are there before the shell starts and after it ends.
        let empty = if here {
            ""
        } else if self.sftp_off() {
            "off"
        } else {
            dock_empty(ssh.as_ref().map(|s| (s.state(), s.host.is_some())))
        };
        let ready = empty.is_empty();
        a.set_dock_ready(ready);
        if a.get_dock_empty() != empty {
            a.set_dock_empty(empty.into());
        }
        a.set_dock_for(ssh.map(|s| s.id.clone()).unwrap_or_default().into());
        let Some(which) = self.dock_id().filter(|_| ready) else { return };
        if self.side(which, |s| s.fs.is_none() && !s.busy && s.problem.is_empty()) == Some(true) {
            self.open_place(which, None);
        } else {
            self.show_side(which);
        }
    }
    /// A terminal's connection changed. What the pane beside it showed came over the connection that was: once
    /// that is lost it is let go of, so nothing of it is taken for the server's files now, and the pane fills again
    /// by itself when the terminal is back. The pane follows at once when it is beside that terminal.
    pub fn dock_session_changed(self: &Rc<Self>, id: &str, ready: bool) {
        if !ready && !self.shell_here(id) {
            let which = self.state.borrow().docks.get(id).copied();
            if let Some(which) = which {
                self.side(which, |s| {
                    *s = Side { session: s.session.clone(), hidden: s.hidden, ..Side::default() };
                });
            }
        }
        if self.active().as_deref() == Some(id) {
            self.refresh_dock();
        }
    }
    pub fn set_follow(self: &Rc<Self>, on: bool) {
        if let Err(e) = self.core.settings.set("sftp.follow_terminal", shellglow_policy::Value::Bool(on)) {
            self.toast_error(&e);
        }
        self.refresh_dock();
        self.poll_folder();
    }
    /// Look where the terminals are, for the panes that follow.
    pub fn poll_folder(self: &Rc<Self>) {
        let wins: Vec<u32> = std::iter::once(0).chain(self.wins.borrow().keys().copied()).collect();
        for w in wins {
            self.within(w, || {
                let a = self.api();
                if !a.get_dock_open() || !a.get_dock_ready() || !a.get_follow() || a.get_page() != "terminal"
                {
                    return;
                }
                let (Some(id), Some(which)) = (self.active(), self.dock_id()) else { return };
                // One question at a time.
                if self.side(which, |s| s.fs.is_none() || s.busy || std::mem::replace(&mut s.asking, true))
                    != Some(false)
                {
                    return;
                }
                let core = self.core.clone();
                let session = id.clone();
                self.spawn(async move { core.session_folder(&session).await }, move |ui, f| {
                    ui.side(which, |s| s.asking = false);
                    if let Some(f) = f {
                        ui.follow_folder(&id, &f);
                    }
                });
            });
        }
    }
    /// A file or folder was dropped on the window.
    pub fn dropped(self: &Rc<Self>, path: std::path::PathBuf) {
        let a = self.api();
        a.set_dropping(false);
        let page = a.get_page();
        let which = if page == "terminal" {
            // Where in the window it was dropped isn't known, so beside a shell of this computer it is always
            // the terminal that gets it.
            match self.dock_id().filter(|_| !self.front_here()) {
                Some(w) => w,
                None => {
                    // A terminal of this computer gets the name, as others do.
                    let here = self.active().and_then(|id| self.core.session(&id));
                    if let Some(s) = here.filter(|s| s.host.is_none() && s.protocol == Protocol::Shell) {
                        let name = shellglow_core::snippets::dropped_name(&path.to_string_lossy());
                        match name {
                            Some(name) => self.paste(&s.id, name),
                            None => self.toast(&self.say("fail", &path.to_string_lossy(), ""), 1),
                        }
                    }
                    return;
                }
            }
        } else if page == "files" {
            if let Err(no) = self.core.transfers.policy().check(Operation::ExternalDrag) {
                return self.toast_error(&no.into());
            }
            // The system tells each dropped file on its own, one after the other: they are gathered, and go
            // together to the side the pointer was over, or the person is asked once which side.
            let first = {
                let mut st = self.state.borrow_mut();
                st.drop_batch.push(path);
                st.drop_batch.len() == 1
            };
            if first {
                let side = self.drop_point().and_then(|(x, _)| self.side_at(x));
                self.state.borrow_mut().drop_side = side;
                slint::Timer::single_shot(std::time::Duration::from_millis(40), || {
                    crate::ui::with_ui(|ui| ui.drop_done());
                });
            }
            return;
        } else {
            return;
        };
        if let Err(no) = self.core.transfers.policy().check(Operation::ExternalDrag) {
            return self.toast_error(&no.into());
        }
        self.side(which, |s| s.pending.push(path));
        if page == "terminal" && !a.get_dock_open() {
            return self.toggle_dock();
        }
        self.send_pending(which);
    }
    /// Where the pointer is in the main window, in its own units, when the system says (see
    /// [`shellglow_osbind::pointer_on_screen`]): only the main window has the Files page.
    pub(crate) fn drop_point(&self) -> Option<(f32, f32)> {
        if self.win.get() != 0 {
            return None;
        }
        let (x, y) = shellglow_osbind::pointer_on_screen()?;
        let w = slint::ComponentHandle::window(&self.app);
        let corner = slint::winit_030::WinitWindowAccessor::with_winit_window(w, |n| n.inner_position().ok())
            .flatten()?;
        let scale = f64::from(w.scale_factor()).max(0.1);
        let at = |p: i32, c: i32| (f64::from(p.saturating_sub(c)) / scale) as f32;
        Some((at(x, corner.x), at(y, corner.y)))
    }
    /// The side of the Files page at `x` in the window: the right one from where it starts.
    pub(crate) fn side_at(&self, x: f32) -> Option<i32> {
        let split = self.api().get_files_split();
        (split > 0.0).then_some(if x >= split { 1 } else { 0 })
    }
    /// Files from another program are held over the window: on the Files page, the side they would go to is lit
    /// while the system says where the pointer is.
    pub fn drag_over(self: &Rc<Self>) {
        self.api().set_dropping(true);
        let follow = || {
            crate::ui::with_ui(|ui| {
                let side = (ui.api().get_dropping() && ui.api().get_page() == "files")
                    .then(|| ui.drop_point().and_then(|(x, _)| ui.side_at(x)))
                    .flatten();
                if ui.api().get_drop_side() != side.unwrap_or(-1) {
                    ui.api().set_drop_side(side.unwrap_or(-1));
                }
                if !ui.api().get_dropping() {
                    ui.drag_watch.stop();
                }
            });
        };
        follow();
        if self.drop_point().is_some() {
            self.drag_watch.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(80), follow);
        }
    }
    /// Nothing is held over the window any more.
    pub fn drag_left(&self) {
        self.drag_watch.stop();
        self.api().set_dropping(false);
        self.api().set_drop_side(-1);
    }
    /// Where files dropped on a side of the Files page would go now: its place and the folder it shows, taken
    /// at once so that nothing that happens later sends them elsewhere. The words that say why not otherwise.
    fn drop_target(&self, which: i32) -> Result<DropTarget, String> {
        let found = self.side(which, |s| {
            let label = self.place_label(&s.fs.as_ref().map(|f| f.label()).unwrap_or_default());
            if s.busy {
                return Err(self.say("drop-not-ready", &label, ""));
            }
            match s.fs.clone() {
                Some(fs) if !s.path.is_empty() && s.problem.is_empty() => {
                    Ok(DropTarget { which, host: s.host.clone(), fs, folder: s.path.clone(), label })
                }
                _ => Err(self.say("drop-no-side", "", "")),
            }
        });
        found.unwrap_or_else(|| Err(self.say("drop-no-side", "", "")))
    }
    /// Whether a side still shows what a drop was meant for: the same place, reached the same way, and the same
    /// folder.
    fn still_there(&self, t: &DropTarget) -> bool {
        self.side(t.which, |s| {
            s.host == t.host
                && s.path == t.folder
                && s.fs.as_ref().is_some_and(|f| Arc::ptr_eq(f, &t.fs) || f.identity() == t.fs.identity())
        }) == Some(true)
    }
    /// The files of one drop on the Files page are all there: they go to the side the pointer was over, or the
    /// person picks the side when the system didn't say where that was.
    pub(crate) fn drop_done(self: &Rc<Self>) {
        let (paths, side) = {
            let mut st = self.state.borrow_mut();
            (std::mem::take(&mut st.drop_batch), st.drop_side.take())
        };
        self.drag_left();
        if paths.is_empty() {
            return;
        }
        if let Some(which) = side {
            return match self.drop_target(which) {
                Ok(t) => self.send_dropped(&t, paths),
                Err(why) => self.toast(&why, 1),
            };
        }
        let targets: Vec<DropTarget> = [0, 1].into_iter().filter_map(|w| self.drop_target(w).ok()).collect();
        if targets.is_empty() {
            return self.toast(&self.drop_target(1).err().unwrap_or_default(), 1);
        }
        let rows = targets
            .iter()
            .map(|t| crate::PlainRow {
                id: t.which.to_string().into(),
                title: self
                    .say(if t.which == 0 { "drop-to-left" } else { "drop-to-right" }, &t.label, "")
                    .into(),
                detail: t.folder.as_str().into(),
                on: false,
                icon: "folder".into(),
            })
            .collect();
        self.state.borrow_mut().drop_offer = Some(DropOffer { paths, targets });
        self.menu_rows("drop:", rows);
    }
    /// The person picked the side of a drop whose side wasn't known.
    pub(crate) fn drop_to(&self, which: i32) {
        let Some(offer) = self.state.borrow_mut().drop_offer.take() else { return };
        let Some(t) = offer.targets.into_iter().find(|t| t.which == which) else { return };
        if !self.still_there(&t) {
            return self.toast(&self.say("drop-changed", "", ""), 1);
        }
        self.send_dropped(&t, offer.paths);
    }
    /// Copies dropped files into the folder a drop was meant for, and nowhere else. Core's drop planning makes the
    /// transfers: each path is looked at once, and a folder dropped into itself is refused before anything starts.
    fn send_dropped(&self, t: &DropTarget, paths: Vec<std::path::PathBuf>) {
        use shellglow_core::transfer::dnd;
        // Looked at again: the rules may have changed while the person chose.
        if let Err(no) = self.core.transfers.policy().check(Operation::ExternalDrag) {
            return self.toast_error(&no.into());
        }
        let options = dnd::DropOptions {
            policy: if self.core.settings.bool("sftp.confirm_overwrite") {
                ConflictPolicy::Ask
            } else {
                ConflictPolicy::Overwrite
            },
            preserve_dates: self.core.settings.bool("sftp.preserve_dates"),
            allow_external: true,
            mode: dnd::DropMode::Copy,
        };
        let target = dnd::DropTarget { place: t.fs.clone(), folder: t.folder.clone() };
        let q = self.core.transfers.clone();
        self.spawn(
            async move {
                let payload = dnd::DragPayload::from_local_paths(paths).await?;
                let plan = dnd::prepare_drop(&payload, &target, options)?;
                for r in plan.requests {
                    q.add(r);
                }
                Ok::<_, shellglow_core::Error>(())
            },
            |ui, r| {
                if let Err(e) = r {
                    ui.toast_error(&e);
                }
                ui.refresh_jobs();
            },
        );
    }
    /// Copy what was dropped, once there is a folder to copy to.
    pub(crate) fn send_pending(&self, which: i32) {
        let found = self.side(which, |s| {
            let fs = s.fs.clone().filter(|_| !s.path.is_empty() && !s.busy)?;
            Some((fs, s.path.clone(), std::mem::take(&mut s.pending)))
        });
        let Some(Some((to, folder, list))) = found else { return };
        if list.is_empty() {
            return;
        }
        // Looked at again: this may have waited for its side to open while the rules changed.
        if let Err(no) = self.core.transfers.policy().check(Operation::ExternalDrag) {
            return self.toast_error(&no.into());
        }
        let ask = self.core.settings.bool("sftp.confirm_overwrite");
        for p in list {
            let Some(name) = p.file_name().map(|n| n.to_string_lossy().into_owned()) else { continue };
            self.core.transfers.add(TransferRequest {
                from: self.core.local_files(),
                from_path: p.to_string_lossy().replace('\\', "/"),
                to: to.clone(),
                to_path: join(&folder, &name),
                policy: if ask { ConflictPolicy::Ask } else { ConflictPolicy::Overwrite },
                preserve_dates: self.core.settings.bool("sftp.preserve_dates"),
            });
        }
        self.refresh_jobs();
    }

    pub fn show_side(&self, which: i32) {
        let place = {
            let st = self.state.borrow();
            let host = st.sides.get(&which).and_then(|s| s.host.clone());
            st.place_ids.iter().position(|p| *p == host).unwrap_or(0) as i32
        };
        let Some(d) = self.side(which, |s| {
            let want = s.filter.to_lowercase();
            let mut v: Vec<usize> = (0..s.files.len())
                .filter(|i| {
                    s.files.get(*i).is_some_and(|f| {
                        f.name != "."
                            && f.name != ".."
                            && (s.hidden || !f.name.starts_with('.'))
                            && (want.is_empty() || f.name.to_lowercase().contains(&want))
                    })
                })
                .collect();
            // Folders stay on top whichever way the rest is sorted; each name is lowered once, not per comparison.
            {
                use std::cmp::Reverse;
                let files = &s.files;
                let folder = |i: &usize| files.get(*i).is_none_or(|f| f.kind != EntryKind::Folder);
                match (s.sort, s.down) {
                    (1, false) => v.sort_by_key(|i| (folder(i), files.get(*i).and_then(|f| f.modified))),
                    (1, true) => {
                        v.sort_by_key(|i| (folder(i), Reverse(files.get(*i).and_then(|f| f.modified))))
                    }
                    (2, false) => v.sort_by_key(|i| (folder(i), files.get(*i).map(|f| f.size))),
                    (2, true) => v.sort_by_key(|i| (folder(i), Reverse(files.get(*i).map(|f| f.size)))),
                    (_, down) => {
                        let lower =
                            |i: &usize| files.get(*i).map(|f| f.name.to_lowercase()).unwrap_or_default();
                        if down {
                            v.sort_by_cached_key(|i| (folder(i), Reverse(lower(i))));
                        } else {
                            v.sort_by_cached_key(|i| (folder(i), lower(i)));
                        }
                    }
                }
            }
            let files = v
                .iter()
                .filter_map(|i| s.files.get(*i).map(|f| (i, f)))
                .map(|(i, f)| FileRow {
                    name: f.name.as_str().into(),
                    kind: match f.kind {
                        EntryKind::Folder => 0,
                        EntryKind::File => 1,
                        EntryKind::Link => 2,
                    },
                    size: if f.kind == EntryKind::Folder { String::new() } else { human(f.size as f64) }
                        .into(),
                    date: f.modified.map(date).unwrap_or_default().into(),
                    mode: f.mode.map(mode_text).unwrap_or_default().into(),
                    chosen: s.chosen.contains(i),
                    hidden: f.name.starts_with('.'),
                })
                .collect();
            s.shown = v;
            let cursor = s.cursor.and_then(|c| s.shown.iter().position(|i| *i == c)).unwrap_or(0);
            let can_edit = s.chosen.len() == 1
                && s.chosen
                    .iter()
                    .next()
                    .and_then(|i| s.files.get(*i))
                    .is_some_and(|f| f.kind != EntryKind::Folder);
            SideData {
                cursor: i32::try_from(cursor).unwrap_or(0),
                host: s.host.clone().unwrap_or_default().into(),
                path: s.path.as_str().into(),
                files: model(files),
                busy: s.busy,
                problem: s.problem.as_str().into(),
                chosen: s.chosen.len() as i32,
                can_edit,
                filter: s.filter.as_str().into(),
                hidden: s.hidden,
                sort: s.sort,
                down: s.down,
                place,
                modes: s.fs.as_deref().is_some_and(has_modes),
            }
        }) else {
            return;
        };
        match which {
            0 => self.api().set_left(d),
            1 => self.api().set_right(d),
            3 => self.api().set_picker(d),
            _ => {
                let session = self.side(which, |s| s.session.clone()).flatten().unwrap_or_default();
                self.within(self.win_of(&session), || {
                    if self.active().as_deref() == Some(session.as_str()) {
                        self.api().set_dock(d);
                    }
                });
            }
        }
    }

    // ---- choosing ----

    pub fn file_pick(&self, which: i32, i: i32, ctrl: bool, shift: bool) {
        self.side(which, |s| {
            let i = i.max(0) as usize;
            let Some(real) = s.shown.get(i).copied() else { return };
            if shift {
                let (a, b) = (s.last.min(i), s.last.max(i));
                let range: Vec<usize> = s.shown.get(a..=b).unwrap_or_default().to_vec();
                s.chosen.extend(range);
            } else if ctrl {
                if !s.chosen.remove(&real) {
                    s.chosen.insert(real);
                }
                s.last = i;
            } else {
                s.chosen = [real].into();
                s.last = i;
            }
            s.cursor = Some(real);
        });
        self.show_chosen(which);
    }
    /// The keys moved to a row. Plain, it is the one chosen; with Shift, the run from where the choosing started;
    /// with Ctrl, nothing changes but where the keys are.
    pub fn file_cursor(&self, which: i32, i: i32, ctrl: bool, shift: bool) {
        self.side(which, |s| {
            let i = (i.max(0) as usize).min(s.shown.len().saturating_sub(1));
            let Some(real) = s.shown.get(i).copied() else { return };
            if shift {
                let from = s.last.min(s.shown.len().saturating_sub(1));
                s.chosen =
                    s.shown.get(from.min(i)..=from.max(i)).unwrap_or_default().iter().copied().collect();
            } else if !ctrl {
                s.chosen = [real].into();
                s.last = i;
            }
            s.cursor = Some(real);
        });
        self.show_chosen(which);
    }
    /// Only which rows are chosen changed: those rows are touched, the list stays as it is.
    /// A new list would also lose the row under the pointer between the two clicks of a double click.
    fn show_chosen(&self, which: i32) {
        if matches!(which, 0 | 1 | 3) {
            return self.touch_chosen(which);
        }
        let session = self.side(which, |s| s.session.clone()).flatten().unwrap_or_default();
        self.within(self.win_of(&session), || {
            if self.active().as_deref() == Some(session.as_str()) {
                self.touch_chosen(which);
            }
        });
    }
    fn touch_chosen(&self, which: i32) {
        let a = self.api();
        let mut d = match which {
            0 => a.get_left(),
            1 => a.get_right(),
            3 => a.get_picker(),
            _ => a.get_dock(),
        };
        let Some((flags, count, can_edit, cursor)) = self.side(which, |s| {
            let flags: Vec<bool> = s.shown.iter().map(|r| s.chosen.contains(r)).collect();
            let cursor = s.cursor.and_then(|c| s.shown.iter().position(|i| *i == c)).unwrap_or(0);
            let can_edit = s.chosen.len() == 1
                && s.chosen
                    .iter()
                    .next()
                    .and_then(|i| s.files.get(*i))
                    .is_some_and(|f| f.kind != EntryKind::Folder);
            (flags, s.chosen.len(), can_edit, cursor)
        }) else {
            return;
        };
        if flags.len() != d.files.row_count() {
            return self.show_side(which);
        }
        for (i, on) in flags.into_iter().enumerate() {
            if let Some(mut row) = d.files.row_data(i)
                && row.chosen != on
            {
                row.chosen = on;
                d.files.set_row_data(i, row);
            }
        }
        d.chosen = i32::try_from(count).unwrap_or(i32::MAX);
        d.can_edit = can_edit;
        d.cursor = i32::try_from(cursor).unwrap_or(0);
        match which {
            0 => a.set_left(d),
            1 => a.set_right(d),
            3 => a.set_picker(d),
            _ => a.set_dock(d),
        }
    }
    pub fn file_open(self: &Rc<Self>, which: i32, i: i32) {
        let Some(Some((path, kind))) = self.side(which, |s| {
            let f = s.shown.get(i.max(0) as usize).and_then(|r| s.files.get(*r))?;
            Some((join(&s.path, &f.name), f.kind))
        }) else {
            return;
        };
        if kind == EntryKind::Link {
            return self.follow_link(which, path);
        }
        self.open_entry(which, &path, kind == EntryKind::Folder);
    }
    /// A link opens as what it leads to.
    fn follow_link(self: &Rc<Self>, which: i32, path: String) {
        let Some(fs) = self.side(which, |s| s.fs.clone()).flatten() else { return };
        let turn = self.turn(which);
        let asked = path.clone();
        self.attempt(async move { fs.stat(&asked).await }, move |ui, e| {
            if ui.is_turn(which, turn) {
                ui.open_entry(which, &path, e.kind == EntryKind::Folder);
            }
        });
    }
    fn open_entry(self: &Rc<Self>, which: i32, path: &str, folder: bool) {
        if folder {
            self.file_go(which, path);
        } else if which == 3 {
            if !self.api().get_compare_folders() {
                self.compare_chosen(path);
            }
        } else if self.core.settings.bool("editor.open_files") {
            if let Some(file) = self.file_ref(which, path) {
                self.open_document(file, Open::Edit);
            }
        } else {
            self.file_edit(which);
        }
    }
    /// A file of a side as documents open it: whose it is, and where.
    fn file_ref(&self, which: i32, path: &str) -> Option<FileRef> {
        let files = self.side(which, |s| s.fs.clone()).flatten()?;
        if files.is_this_computer() {
            // As the system names it, so a share of another computer (//server/share/file) stays one.
            return match shellglow_core::transfer::local::native(path) {
                Ok(native) => native.map(|p| FileRef::here(&p)),
                Err(e) => {
                    self.toast_error(&e);
                    None
                }
            };
        }
        let (host, session) = self.side(which, |s| (s.host.clone(), s.session.clone()))?;
        // Beside a terminal the files are its host's.
        let host =
            host.or_else(|| session.and_then(|id| self.core.session(&id)).and_then(|s| s.host.clone()));
        let label = host
            .as_deref()
            .and_then(|id| self.core.host(id))
            .map_or_else(|| files.label().to_string(), |h| h.label);
        Some(FileRef::there(host, files, &label, path))
    }
    /// The one chosen file of a side, when one file is chosen and nothing else.
    fn chosen_file(&self, which: i32) -> Option<FileRef> {
        let list = self.chosen(which);
        let [(path, _, false)] = list.as_slice() else { return None };
        self.file_ref(which, path)
    }
    /// Open the chosen file in a tab: its text to change or only to read, or its bytes.
    pub fn file_show(self: &Rc<Self>, which: i32, how: Open) {
        if let Some(file) = self.chosen_file(which) {
            self.open_document(file, how);
        }
    }
    /// Tools, Compare files: the two files side by side in a tab.
    pub fn compare_sides(self: &Rc<Self>, a: &str, b: &str) {
        let places = self.state.borrow().compare.clone();
        let file = |place: &Option<Id>, path: &str| {
            // What was typed or pasted often ends in a blank that is no part of the name.
            let typed = path;
            let path = path.trim();
            if path.is_empty() {
                return None;
            }
            Some(match place {
                Some(host) => FileRef {
                    host: Some(host.clone()),
                    files: None,
                    label: self.core.host(host).map(|h| h.label).unwrap_or_default(),
                    path: path.into(),
                    native: None,
                },
                // Unless a file of this computer has exactly that name, blanks and all.
                None if typed != path && std::path::Path::new(typed).is_file() => {
                    FileRef::here(std::path::Path::new(typed))
                }
                None => FileRef::here(std::path::Path::new(path)),
            })
        };
        let [x, y] = &places;
        match (file(x, a), file(y, b)) {
            (Some(old), Some(new)) => self.compare_files(old, new),
            _ => self.toast(&self.say("nothing-chosen", "", ""), 1),
        }
    }
    pub fn file_filter(&self, which: i32, t: &str) {
        self.side(which, |s| s.filter = t.into());
        self.show_side(which);
    }
    pub fn file_hidden(&self, which: i32) {
        self.side(which, |s| s.hidden = !s.hidden);
        self.show_side(which);
    }
    pub fn file_sort(&self, which: i32, by: i32) {
        self.side(which, |s| {
            s.down = s.sort == by && !s.down;
            s.sort = by;
        });
        self.show_side(which);
    }
    /// The chosen entries: full path, name and whether it is a folder.
    fn chosen(&self, which: i32) -> Vec<(String, String, bool)> {
        self.side(which, |s| {
            s.chosen
                .iter()
                .filter_map(|i| s.files.get(*i))
                .map(|f| (join(&s.path, &f.name), f.name.clone(), f.kind == EntryKind::Folder))
                .collect()
        })
        .unwrap_or_default()
    }

    // ---- doing ----

    pub fn file_copy(&self, which: i32) {
        if self.beside_here(which) {
            // Already on this computer: nothing to download.
            return;
        }
        let from = self.side(which, |s| s.fs.clone()).flatten();
        let to = if which > 1 {
            // Beside a terminal, copying means downloading.
            let folder = dirs::download_dir().or_else(dirs::home_dir).unwrap_or_default();
            Some((self.core.local_files(), folder.to_string_lossy().replace('\\', "/")))
        } else {
            self.side(1 - which, |s| s.fs.clone().map(|f| (f, s.path.clone()))).flatten()
        };
        let (Some(from), Some((to, folder))) = (from, to) else { return };
        let ask = self.core.settings.bool("sftp.confirm_overwrite");
        for (path, name, _) in self.chosen(which) {
            self.core.transfers.add(TransferRequest {
                from: from.clone(),
                from_path: path,
                to: to.clone(),
                to_path: join(&folder, &name),
                policy: if ask { ConflictPolicy::Ask } else { ConflictPolicy::Overwrite },
                preserve_dates: self.core.settings.bool("sftp.preserve_dates"),
            });
        }
        self.side(which, |s| s.chosen.clear());
        self.show_side(which);
        self.refresh_jobs();
    }
    pub fn file_remove(self: &Rc<Self>, which: i32) {
        let list = self.chosen(which);
        let Some(fs) = self.side(which, |s| s.fs.clone()).flatten() else { return };
        if list.is_empty() {
            return self.toast(&self.say("nothing-chosen", "", ""), 1);
        }
        let what = match list.as_slice() {
            [(_, name, _)] => name.clone(),
            many => many.len().to_string(),
        };
        let (t, n, y) = (
            self.say("remove-files", &what, ""),
            self.say("remove-note", "", ""),
            self.say("delete", "", ""),
        );
        self.prompt(
            &t,
            &n,
            None,
            &y,
            true,
            Box::new(move |ui, yes, _| {
                if !yes {
                    return;
                }
                ui.spawn(
                    async move {
                        for (p, _, folder) in list {
                            fs.remove(&p, folder).await?;
                        }
                        Ok::<_, shellglow_core::Error>(())
                    },
                    move |ui, r| {
                        if let Err(e) = r {
                            ui.toast_error(&e);
                        }
                        ui.file_refresh(which);
                    },
                );
            }),
        );
    }
    pub fn ask_folder(&self, which: i32) {
        let t = self.say("new-folder", "", "");
        let y = self.say("ok", "", "");
        self.prompt(
            &t,
            "",
            Some(""),
            &y,
            false,
            Box::new(move |ui, yes, name| {
                let name = name.trim().to_string();
                if yes && name.contains(['/', '\\']) {
                    ui.toast(&name_refused(), 2);
                } else if yes && !name.is_empty() {
                    ui.file_folder(which, &name);
                }
            }),
        );
    }
    pub fn file_folder(&self, which: i32, name: &str) {
        let Some((Some(fs), path)) = self.side(which, |s| (s.fs.clone(), join(&s.path, name))) else {
            return;
        };
        self.spawn(async move { fs.mkdir(&path).await }, move |ui, r| {
            if let Err(e) = r {
                ui.toast_error(&e);
            }
            ui.file_refresh(which);
        });
    }
    pub fn file_menu(&self, which: i32) {
        let chosen = self.chosen(which);
        let can_edit = matches!(chosen.as_slice(), [(_, _, false)]);
        let two_files = matches!(chosen.as_slice(), [(_, _, false), (_, _, false)]);
        // The file chosen for comparing, by its name, while another than it is chosen here.
        let kept = self.compare_kept().filter(|_| can_edit).map(|f| f.title());
        let mut items = vec![
            ("open", "folder", "", false),
            (if which > 1 { "download" } else { "copy" }, "copy", "", false),
            ("rename", "file", "", false),
            ("mode", "lock", "", false),
            ("new-folder", "plus", "", false),
            ("delete", "trash", "", true),
        ];
        if can_edit {
            // In Shellglow first; the program the system has for the file stays one line away.
            let mut own = vec![
                ("edit", "edit", "", false),
                ("show-text", "file", "", false),
                ("show-bytes", "grid", "", false),
                ("edit-outside", "link", "", false),
                ("compare-choose", "splitv", "", false),
            ];
            if let Some(name) = kept.as_deref() {
                own.push(("compare-with", "splitv", name, false));
            }
            items.splice(1..1, own);
        }
        if two_files {
            items.insert(1, ("compare-two", "splitv", "", false));
        }
        // One folder, beside the terminal it can take there (ADR 0068).
        if self.cd_folder(which).is_some() && self.cd_terminal(which).is_some() {
            items.insert(1, ("cd-here", "terminal", "", false));
        }
        if self.beside_here(which) {
            items.retain(|i| i.0 != "download");
        }
        // Only where the place has permissions: S3, WebDAV and Windows folders have none to change.
        if !self.side(which, |s| s.fs.as_deref().is_some_and(has_modes)).unwrap_or(false) {
            items.retain(|i| i.0 != "mode");
        }
        self.menu(&format!("side:{which}"), &items);
    }
    pub fn side_action(self: &Rc<Self>, which: i32, what: &str) {
        match what {
            "open" => {
                let first = self.side(which, |s| s.shown.iter().position(|i| s.chosen.contains(i))).flatten();
                if let Some(i) = first {
                    self.file_open(which, i as i32);
                }
            }
            "cd-here" => self.change_dir_here(which),
            "edit" => self.file_show(which, Open::Edit),
            "show-text" => self.file_show(which, Open::Read),
            "show-bytes" => self.file_show(which, Open::Bytes),
            "edit-outside" => self.file_edit(which),
            "compare-choose" => {
                if let Some(file) = self.chosen_file(which) {
                    self.compare_keep(file);
                }
            }
            "compare-with" => {
                if let (Some(old), Some(new)) = (self.compare_kept(), self.chosen_file(which)) {
                    self.compare_files(old, new);
                }
            }
            "compare-two" => {
                let list = self.chosen(which);
                let [(a, _, false), (b, _, false)] = list.as_slice() else { return };
                if let (Some(old), Some(new)) = (self.file_ref(which, a), self.file_ref(which, b)) {
                    self.compare_files(old, new);
                }
            }
            "copy" | "download" => self.file_copy(which),
            "delete" => self.file_remove(which),
            "new-folder" => self.ask_folder(which),
            "mode" => self.ask_mode(which),
            "rename" => {
                let list = self.chosen(which);
                let [(path, name, _)] = list.as_slice() else { return };
                let (path, name) = (path.clone(), name.clone());
                let title = self.say(what, "", "");
                let yes_word = self.say("ok", "", "");
                self.prompt(
                    &title,
                    "",
                    Some(&name),
                    &yes_word,
                    false,
                    Box::new(move |ui, yes, text| {
                        if yes {
                            ui.rename_or_mode(which, vec![path.clone()], text.trim().to_string(), false);
                        }
                    }),
                );
            }
            _ => {}
        }
    }

    // ---- Change Directory Here (ADR 0068) ----

    /// The one folder chosen on a side, or link (which is looked at once chosen): its full path. None for a file or
    /// for more than one.
    fn cd_folder(&self, which: i32) -> Option<String> {
        self.side(which, |s| {
            let mut chosen = s.chosen.iter();
            let (Some(i), None) = (chosen.next(), chosen.next()) else { return None };
            let f = s.files.get(*i).filter(|f| f.kind != EntryKind::File)?;
            Some(join(&s.path, &f.name))
        })
        .flatten()
    }
    /// The terminal a side is beside, when a folder change can be typed into it: over SSH or a shell of this
    /// computer, connected, and not one that only shows. Only the pane beside a terminal has one: the Files page's
    /// lists are nobody's terminal's.
    pub(crate) fn cd_terminal(&self, which: i32) -> Option<Id> {
        if which <= 3 {
            return None;
        }
        let id = self.side(which, |s| s.session.clone()).flatten()?;
        let s = self.core.session(&id)?;
        let fits = (s.is_here() || s.protocol == Protocol::Ssh)
            && s.state() == shellglow_core::live::State::Ready
            && !s.read_only.load(std::sync::atomic::Ordering::Relaxed)
            && !s.is_view();
        fits.then_some(id)
    }
    /// Change Directory Here, from the menu of the folder chosen beside a terminal.
    pub fn change_dir_here(self: &Rc<Self>, which: i32) {
        if self.cd_folder(which).is_none() {
            return;
        }
        match self.cd_offer(which) {
            Some(offer) => self.cd_send(offer),
            None => self.toast(&self.say("cd-not-connected", "", ""), 1),
        }
    }
    /// What changing to the folder chosen on a side would do: for which terminal, in which files, to which folder.
    pub(crate) fn cd_offer(&self, which: i32) -> Option<CdOffer> {
        let folder = self.cd_folder(which)?;
        let fs = self.side(which, |s| s.fs.clone()).flatten()?;
        let session = self.cd_terminal(which)?;
        Some(CdOffer { session, fs, folder, line: String::new(), type_only: false })
    }
    /// Types the line for a folder into the terminal it is for, and no other: never to the panes typed into
    /// together, whatever is chosen there.
    fn cd_send(self: &Rc<Self>, offer: CdOffer) {
        use shellglow_core::session::cd::How;
        if self.is_locked() {
            return;
        }
        let how = if offer.type_only { How::Type } else { How::Run };
        let (core, session, fs, folder) =
            (self.core.clone(), offer.session.clone(), offer.fs.clone(), offer.folder.clone());
        self.attempt(
            async move { core.change_folder(&session, fs, &folder, how).await },
            move |ui, outcome| {
                ui.cd_done(offer, outcome);
            },
        );
    }
    /// What became of it: the keyboard back to the terminal, or why nothing was typed and what to do instead.
    pub(crate) fn cd_done(&self, offer: CdOffer, outcome: shellglow_core::session::cd::Outcome) {
        use shellglow_core::session::cd::{Outcome, Refused, Unwritable, Wait};
        let why = match outcome {
            Outcome::Done => {
                // The keyboard goes to that terminal, if it is still the one in front of its window.
                return self.within(self.win_of(&offer.session), || {
                    if self.active().as_deref() == Some(offer.session.as_str()) {
                        let a = self.api();
                        a.set_back_to_pane(a.get_back_to_pane().wrapping_add(1));
                    }
                });
            }
            Outcome::Refused(r) => {
                let words = match r {
                    Refused::NotFolder => "cd-not-folder",
                    Refused::Unwritable(Unwritable::WindowsServer) => "cd-windows-server",
                    Refused::Unwritable(_) => "cd-unwritable",
                    Refused::Unsupported => "cd-unsupported",
                };
                let name =
                    offer.folder.trim_end_matches('/').rsplit('/').next().unwrap_or_default().to_string();
                return self.toast(&self.say(words, &name, ""), 1);
            }
            Outcome::Waits { why, line } => (why, line),
        };
        let (why, line) = why;
        if why == Wait::Held {
            return self.show_kept(&offer.session);
        }
        let words = self.say(
            match why {
                Wait::Typed => "cd-typed",
                Wait::Busy => "cd-busy",
                Wait::FullScreen => "cd-full-screen",
                Wait::Secret => "cd-secret",
                Wait::Unsure { .. } => "cd-unsure",
                Wait::ReadOnly => "cd-read-only",
                Wait::Held | Wait::NotConnected => "cd-not-connected",
            },
            "",
            "",
        );
        // What the person can do instead: have it typed, for them to look at and send, where the line looks like
        // an empty prompt; else copy it, for wherever they choose.
        let Some(line) = line.filter(|_| !matches!(why, Wait::ReadOnly | Wait::NotConnected)) else {
            return self.toast(&words, 1);
        };
        let type_only = matches!(why, Wait::Unsure { looks: true }) && !offer.type_only;
        let action = self.say(if type_only { "cd-type" } else { "cd-copy" }, "", "");
        let n = self.toast_with(&words, 1, &action, "cd:");
        self.state.borrow_mut().cd_offers.insert(n, CdOffer { line, type_only, ..offer });
    }
    /// The person took what a message offered instead.
    pub(crate) fn cd_offer_taken(self: &Rc<Self>, offer: CdOffer) {
        if offer.type_only {
            self.cd_send(offer);
        } else {
            self.copy(&offer.line);
        }
    }

    /// Asks for the permissions of the chosen files and folders, starting from what they have now. Only where the
    /// place has permissions, and policy lets them be changed; nothing changes until the person says OK.
    pub fn ask_mode(&self, which: i32) {
        let Some(Some((fs, list))) = self.side(which, |s| {
            let fs = s.fs.clone()?;
            let list: Vec<(String, Option<u32>)> = s
                .chosen
                .iter()
                .filter_map(|i| s.files.get(*i))
                .map(|f| (join(&s.path, &f.name), f.mode))
                .collect();
            Some((fs, list))
        }) else {
            return;
        };
        if list.is_empty() {
            return self.toast(&self.say("nothing-chosen", "", ""), 1);
        }
        if !has_modes(fs.as_ref()) {
            return self
                .toast_error(&fs.unavailable(shellglow_core::transfer::capability::Capability::Permissions));
        }
        if let Err(no) = self.core.transfers.policy().check_change(fs.as_ref(), Operation::ChangePermissions)
        {
            return self.toast_error(&no.into());
        }
        let modes: Vec<Option<u32>> = list.iter().map(|(_, m)| *m).collect();
        let title = match list.as_slice() {
            [_] => self.say("mode", "", ""),
            many => self.say("mode-many", &many.len().to_string(), ""),
        };
        // The example of what to type belongs in the dialog, not in the menu's word.
        let note = self.say("mode-hint", "", "");
        let yes_word = self.say("ok", "", "");
        let paths: Vec<String> = list.into_iter().map(|(p, _)| p).collect();
        self.prompt(
            &title,
            &note,
            Some(&mode_start(&modes)),
            &yes_word,
            false,
            Box::new(move |ui, yes, text| {
                if yes {
                    ui.rename_or_mode(which, paths.clone(), text.trim().to_string(), true);
                }
            }),
        );
    }
    fn rename_or_mode(&self, which: i32, paths: Vec<String>, text: String, is_mode: bool) {
        let Some(fs) = self.side(which, |s| s.fs.clone()).flatten() else { return };
        let mode = if is_mode { parse_mode(&text) } else { None };
        if (is_mode && mode.is_none()) || (!is_mode && (text.is_empty() || text.contains(['/', '\\']))) {
            let hint = if is_mode { self.say("mode-bad", "", "") } else { name_refused() };
            return self.toast(&hint, 2);
        }
        self.spawn(
            async move {
                // One after the other; the first that is refused stops the rest, and what was changed stays.
                for path in &paths {
                    match mode {
                        Some(m) => fs.chmod(path, m).await?,
                        None => fs.rename(path, &join(&parent(path), &text)).await?,
                    }
                }
                Ok::<_, shellglow_core::Error>(())
            },
            move |ui, r| {
                if let Err(e) = r {
                    ui.toast_error(&e);
                }
                ui.file_refresh(which);
            },
        );
    }

    /// Open a file in the system's editor and send changes back through the transfer queue as they are saved.
    pub fn file_edit(&self, which: i32) {
        let list = self.chosen(which);
        let [(path, _name, false)] = list.as_slice() else { return };
        let path = path.clone();
        let Some(fs) = self.side(which, |s| s.fs.clone()).flatten() else { return };
        if self.beside_here(which)
            || self.side(which, |s| s.host.is_none() && s.session.is_none()) == Some(true)
        {
            // Use LocalFs::native so Windows UNC network shares (//server/share/file) are preserved.
            match shellglow_core::transfer::local::native(&path) {
                Ok(Some(native)) => self.open_file(&native),
                Ok(None) => {}
                Err(e) => self.toast_error(&e),
            }
            return;
        }
        let host_label = self
            .side(which, |s| {
                if let Some(id) = s.host.as_deref() {
                    self.core.host(id).map(|h| h.label).unwrap_or_else(|| fs.label().to_string())
                } else {
                    fs.label().to_string()
                }
            })
            .unwrap_or_else(|| fs.label().to_string());
        let allowed = self.core.may_download();
        let manager = self.core.edit_manager.clone();
        self.attempt(
            async move {
                allowed?;
                manager.open(fs, &path, &host_label, None, &shellglow_core::tools::Cancel::new()).await
            },
            move |ui, info| {
                ui.open_file(&info.local_path);
                ui.refresh_edits();
            },
        );
    }

    pub fn edit_event(&self, e: &EditManagerEvent) {
        self.refresh_edits();
        match e {
            EditManagerEvent::Changed(info) => {
                match &info.state {
                    EditState::Synced => {
                        self.toast(&self.say("edited", &info.file_name, ""), 0);
                    }
                    EditState::Conflict(_) => {
                        // Refresh conflict dialog if already open for this session; otherwise toast with action.
                        let open_id = self.api().get_edit_conflict().id;
                        if self.api().get_edit_conflict().open && open_id.as_str() == info.id {
                            self.open_edit_conflict(info);
                        } else {
                            self.toast(&self.say("edit-changed", &info.file_name, ""), 2);
                        }
                    }
                    EditState::Failed { message, .. } => {
                        self.toast(&self.say("fail", message, ""), 2);
                    }
                    _ => {}
                }
            }
            EditManagerEvent::Removed(id) => {
                if self.api().get_edit_conflict().open && self.api().get_edit_conflict().id.as_str() == id {
                    self.close_edit_conflict();
                }
            }
        }
    }

    pub fn refresh_edits(&self) {
        let rows: Vec<EditRow> =
            self.core.edit_manager.list().iter().map(|info| self.format_edit_row(info)).collect();
        self.edit_rows.set_vec(rows);
    }

    fn format_edit_row(&self, info: &EditInfo) -> EditRow {
        let (state, status, can_retry, can_resolve) = match &info.state {
            EditState::Preparing => (0, self.say("edit-preparing", "", ""), false, false),
            EditState::Watching | EditState::Synced => (1, self.say("edit-watching", "", ""), false, false),
            EditState::LocalChanges => (2, self.say("edit-local", "", ""), true, false),
            EditState::UploadQueued { .. } => (2, self.say("edit-queued", "", ""), false, false),
            EditState::Uploading { .. } => (2, self.say("edit-uploading", "", ""), false, false),
            EditState::Conflict(c) => {
                let key = match c.kind {
                    EditConflictKind::DeletedOnServer => "edit-deleted",
                    EditConflictKind::Unverifiable => "edit-unverifiable",
                    EditConflictKind::ChangedDuringResolution => "edit-changed-again",
                    EditConflictKind::ModifiedOnServer => "edit-conflict",
                };
                (3, self.say(key, "", ""), false, true)
            }
            EditState::Failed { message, recoverable, .. } => (4, message.clone(), *recoverable, false),
            EditState::Recovered => (5, self.say("edit-recovered", "", ""), info.endpoint.is_some(), false),
            EditState::Closed => (1, String::new(), false, false),
        };
        EditRow {
            id: info.id.as_str().into(),
            name: info.file_name.as_str().into(),
            place: self.place_label(&info.host_label).into(),
            folder: info.remote_dir.as_str().into(),
            state,
            status: status.into(),
            unsent: info.has_unsent_changes,
            can_open: !matches!(info.state, EditState::Preparing | EditState::Closed),
            can_retry,
            can_resolve,
            can_save_copy: !matches!(info.state, EditState::Preparing | EditState::Closed),
        }
    }

    pub fn open_edit_conflict(&self, info: &EditInfo) {
        let EditState::Conflict(ref c) = info.state else { return };
        let fmt_meta = |size: u64, modified: Option<i64>| match modified {
            Some(ts) => format!("{}  ·  {}", human(size as f64), date(ts)),
            None => human(size as f64),
        };
        let local_info = self.say("edit-local-info", &fmt_meta(c.local_size, c.local_modified), "");
        let remote_info = match c.remote_size {
            Some(sz) => self.say("edit-remote-info", &fmt_meta(sz, c.remote_modified), ""),
            None => String::new(),
        };
        let limited_note = match c.detection {
            ConflictDetection::Limited { .. } => self.say("edit-limited", "", ""),
            _ => String::new(),
        };
        let data = EditConflictData {
            open: true,
            id: info.id.as_str().into(),
            name: info.file_name.as_str().into(),
            place: self.place_label(&info.host_label).into(),
            remote_path: info.remote_path.as_str().into(),
            deleted: c.kind == EditConflictKind::DeletedOnServer,
            changed_again: c.kind == EditConflictKind::ChangedDuringResolution,
            limited_note: limited_note.into(),
            local_info: local_info.into(),
            remote_info: remote_info.into(),
            local_changed_again: c.local_changed_since_conflict,
        };
        self.each_window(|a| a.set_edit_conflict(data.clone()));
    }

    pub fn close_edit_conflict(&self) {
        let closed = EditConflictData::default();
        self.each_window(|a| a.set_edit_conflict(closed.clone()));
    }

    pub fn edit_action(self: &Rc<Self>, id: &str, what: &str) {
        let Some(info) = self.core.edit_manager.get(id) else {
            self.refresh_edits();
            return;
        };
        match what {
            "open" => self.open_file(&info.local_path),
            "resolve" => self.open_edit_conflict(&info),
            "retry" => {
                let manager = self.core.edit_manager.clone();
                let id = id.to_string();
                self.attempt(async move { manager.retry(&id).await }, |ui, info| {
                    ui.refresh_edits();
                    if matches!(info.state, EditState::Conflict(_)) {
                        ui.open_edit_conflict(&info);
                    }
                });
            }
            "save-copy" => {
                let manager = self.core.edit_manager.clone();
                let id = id.to_string();
                let name = info.file_name.clone();
                self.spawn(
                    async move {
                        let Some(dest) = crate::outside::pick_save(&name).await else {
                            return Ok::<Option<String>, shellglow_core::Error>(None);
                        };
                        manager.resolve(&id, EditResolution::SaveCopyLocal(dest)).await?;
                        Ok(Some(name))
                    },
                    |ui, r| match r {
                        Ok(Some(name)) => ui.toast(&ui.say("edit-saved-copy", &name, ""), 0),
                        Ok(None) => {}
                        Err(e) => ui.toast_error(&e),
                    },
                );
            }
            "cancel" => {
                let manager = self.core.edit_manager.clone();
                let id = id.to_string();
                self.attempt(async move { manager.cancel_upload(&id).await }, |ui, _| {
                    ui.refresh_edits();
                });
            }
            "finish" => {
                let manager = self.core.edit_manager.clone();
                let id_owned = id.to_string();
                if info.has_unsent_changes {
                    let title = self.say("edit-discard-title", "", "");
                    let note = self.say("edit-discard-note", &info.file_name, "");
                    let yes = self.say("edit-discard-yes", "", "");
                    self.prompt(
                        &title,
                        &note,
                        None,
                        &yes,
                        true,
                        Box::new(move |ui, confirmed, _| {
                            if !confirmed {
                                return;
                            }
                            let m = manager.clone();
                            let id = id_owned.clone();
                            ui.attempt(async move { m.finish(&id, true).await }, |ui, _| {
                                ui.refresh_edits();
                            });
                        }),
                    );
                } else {
                    self.attempt(async move { manager.finish(&id_owned, false).await }, |ui, _| {
                        ui.refresh_edits();
                    });
                }
            }
            _ => {}
        }
    }

    pub fn edit_resolve(self: &Rc<Self>, id: &str, how: &str) {
        if how == "cancel" {
            self.close_edit_conflict();
            return;
        }
        if how == "save-copy" {
            self.edit_action(id, "save-copy");
            return;
        }
        let resolution = match how {
            "overwrite" => EditResolution::OverwriteRemote,
            "reload" => EditResolution::KeepRemoteReload,
            "keep-both" => EditResolution::SaveCopyRemote,
            _ => return,
        };
        let is_reload = how == "reload";
        let manager = self.core.edit_manager.clone();
        let id = id.to_string();
        self.close_edit_conflict();
        self.attempt(async move { manager.resolve(&id, resolution).await }, move |ui, info| {
            ui.refresh_edits();
            if matches!(info.state, EditState::Conflict(_)) {
                // Remote changed again while resolving: reopen conflict dialog with updated details!
                ui.open_edit_conflict(&info);
            } else if is_reload {
                ui.toast(&ui.say("edit-reloaded", &info.file_name, ""), 0);
            }
        });
    }

    // ---- transfers ----

    pub fn transfer_event(self: &Rc<Self>, e: &TransferEvent) {
        // Coalesce both progress and settled state updates to at most ten refreshes a second.
        if !self.jobs_soon.replace(true) {
            slint::Timer::single_shot(std::time::Duration::from_millis(100), || {
                crate::ui::with_ui(|ui| {
                    ui.jobs_soon.set(false);
                    ui.refresh_jobs();
                });
            });
        }
        if let TransferEvent::Changed(s) = e {
            self.tell_failure(s);
        }
        if let TransferEvent::Changed(s) = e
            && s.state == JobState::Completed
        {
            let all: Vec<i32> = self.state.borrow().sides.keys().copied().collect();
            for which in all {
                let here =
                    self.side(which, |x| x.fs.is_some() && parent(&s.to) == x.path.trim_end_matches('/'));
                if here == Some(true) || self.side(which, |x| parent(&s.to) == x.path) == Some(true) {
                    self.file_refresh(which);
                }
            }
        }
        // Waiting to close until the transfers are done.
        self.check_quit_wait();
    }
    /// A transfer that failed is told once, when the Files page, where its row is red, isn't the one on screen.
    fn tell_failure(&self, s: &JobStatus) {
        if s.state != JobState::Failed {
            self.state.borrow_mut().told_failed.remove(&s.id);
            return;
        }
        if !self.state.borrow_mut().told_failed.insert(s.id) || self.main_api().get_page() == "files" {
            return;
        }
        let why = s.error.clone().unwrap_or_default();
        self.toast_with(
            &self.say("transfer-failed", &file_name(&s.from), &why),
            2,
            &self.say("show-transfers", "", ""),
            "transfers:show",
        );
    }
    pub fn refresh_jobs(&self) {
        self.refresh_job_rows();
        let count = |f: fn(i32) -> bool| {
            i32::try_from(self.job_rows.iter().filter(|r| f(r.state)).count()).unwrap_or(i32::MAX)
        };
        let (done, going, paused, failed) =
            (count(|s| s == 1 || s == 5), count(|s| s == 0 || s == 4), count(|s| s == 3), count(|s| s == 2));
        self.each_window(|a| {
            if a.get_jobs_done() != done {
                a.set_jobs_done(done);
            }
            if a.get_jobs_going() != going {
                a.set_jobs_going(going);
            }
            if a.get_jobs_paused() != paused {
                a.set_jobs_paused(paused);
            }
            if a.get_jobs_failed() != failed {
                a.set_jobs_failed(failed);
            }
        });
    }
    /// What "Clear completed" would take away: the rows that finished well, or had nothing to copy.
    pub fn jobs_done(&self) -> i32 {
        i32::try_from(self.job_rows.iter().filter(|r| r.state == 1 || r.state == 5).count())
            .unwrap_or(i32::MAX)
    }
    fn refresh_job_rows(&self) {
        match self.core.transfers.changes_since(self.jobs_rev.get()) {
            JobChanges::Full { rev, jobs } => {
                self.jobs_rev.set(rev);
                self.state.borrow_mut().job_asks =
                    jobs.iter().filter_map(|j| Some((j.id, j.question?))).collect();
                let mut new_ids = Vec::with_capacity(jobs.len());
                let mut rows = Vec::with_capacity(jobs.len());
                for j in jobs.into_iter().rev() {
                    new_ids.push(j.id);
                    rows.push(self.job_row(&j));
                }
                let mut ids = self.job_ids.borrow_mut();
                if *ids == new_ids {
                    for (i, row) in rows.into_iter().enumerate() {
                        if self.job_rows.row_data(i).is_some_and(|old| old != row) {
                            self.job_rows.set_row_data(i, row);
                        }
                    }
                } else {
                    *ids = new_ids;
                    self.job_rows.set_vec(rows);
                }
            }
            JobChanges::Delta { rev, changed, removed } => {
                self.jobs_rev.set(rev);
                if changed.is_empty() && removed.is_empty() {
                    return;
                }
                let mut st = self.state.borrow_mut();
                let mut ids = self.job_ids.borrow_mut();
                for id in removed {
                    st.job_asks.remove(&id);
                    if let Ok(idx) = ids.binary_search_by(|elem| id.cmp(elem)) {
                        ids.remove(idx);
                        self.job_rows.remove(idx);
                    }
                }
                for j in changed {
                    match j.question {
                        Some(q) => {
                            st.job_asks.insert(j.id, q);
                        }
                        None => {
                            st.job_asks.remove(&j.id);
                        }
                    }
                    let row = self.job_row(&j);
                    match ids.binary_search_by(|elem| j.id.cmp(elem)) {
                        Ok(idx) => {
                            if self.job_rows.row_data(idx).is_some_and(|old| old != row) {
                                self.job_rows.set_row_data(idx, row);
                            }
                        }
                        Err(idx) => {
                            ids.insert(idx, j.id);
                            self.job_rows.insert(idx, row);
                        }
                    }
                }
            }
        }
    }
    pub fn job(self: &Rc<Self>, id: i32, what: &str) {
        let q = &self.core.transfers;
        // The list's own button, for no row in particular: failed and stopped transfers stay.
        if what == "clear-done" {
            q.clear_done();
            return self.refresh_jobs();
        }
        let Some(id) = crate::ui::big(id) else { return };
        // The same buttons answer a file in the way and a half-copied one that can't go on, but only the question
        // that is on screen: when it was answered already, the list shows what is asked now.
        let asked = self.state.borrow().job_asks.get(&id).copied();
        let answer = |policy, for_all| match asked {
            Some(question) => q.reply(id, question, ConflictAnswer { policy, for_all }).map(|_| ()),
            None => Ok(()),
        };
        let r = match what {
            "pause" => q.pause(id),
            "resume" => q.resume(id),
            "retry" => q.retry(id),
            // Waiting its turn: it goes before every other one that waits.
            "first" => q.move_to(id, 0),
            "anyway" => return self.ask_anyway(id),
            // Put back after a restart: what it left half-written is dealt with first.
            "cancel" if q.is_restored(id) => return self.stop_restored(id),
            "overwrite" => answer(ConflictPolicy::Overwrite, false),
            "overwrite-all" => answer(ConflictPolicy::Overwrite, true),
            "keep-both" => answer(ConflictPolicy::Rename, false),
            "keep-both-all" => answer(ConflictPolicy::Rename, true),
            "skip" => answer(ConflictPolicy::Skip, false),
            "skip-all" => answer(ConflictPolicy::Skip, true),
            // Only this row. Gone already (a second click), or tried again meanwhile: the list shows how it is now.
            "remove" => match q.remove(id) {
                Err(shellglow_core::Error::NotFound(_) | shellglow_core::Error::Invalid(_)) => Ok(()),
                r => r,
            },
            // A row that was going on when it was pressed, and has ended since, stays to be looked at.
            _ => q.cancel(id),
        };
        if let Err(e) = r {
            self.toast_error(&e);
        }
        self.refresh_jobs();
    }

    /// What every transfer is asked at once, from the buttons over the list.
    pub fn jobs_all(self: &Rc<Self>, what: &str) {
        let q = self.core.transfers.clone();
        match what {
            "pause-all" => q.pause_all(),
            "resume-all" => q.resume_all(),
            "retry-failed" => {
                // Those that failed and those that were stopped: each row of either has the same button.
                let over: Vec<_> = q
                    .jobs()
                    .into_iter()
                    .filter(|j| matches!(j.state, JobState::Failed | JobState::Cancelled))
                    .map(|j| j.id)
                    .collect();
                q.retry_selected(&over);
            }
            "stop-all" => {
                let (t, n, y) = (
                    self.say("stop-all-title", "", ""),
                    self.say("stop-all-note", "", ""),
                    self.say("stop-all", "", ""),
                );
                return self.prompt(
                    &t,
                    &n,
                    None,
                    &y,
                    true,
                    Box::new(|ui, yes, _| {
                        if !yes {
                            return;
                        }
                        let q = ui.core.transfers.clone();
                        for j in q.jobs().into_iter().filter(|j| !j.state.is_over()) {
                            if q.is_restored(j.id) {
                                ui.stop_restored(j.id);
                            } else {
                                // One that ended meanwhile is no problem.
                                let _ = q.cancel(j.id);
                            }
                        }
                        ui.refresh_jobs();
                    }),
                );
            }
            _ => return,
        }
        self.refresh_jobs();
    }

    /// Stops a transfer put back after a restart. Its places are opened to remove what it left half-written, only
    /// what can be shown to be its own; when that can't be done the person is asked before the file is left behind.
    fn stop_restored(self: &Rc<Self>, id: shellglow_core::transfer::queue::JobId) {
        let q = self.core.transfers.clone();
        self.spawn(async move { q.remove_restored_partials(id).await }, move |ui, r| match r {
            Ok(removed) => {
                let _ = ui.core.transfers.cancel(id);
                if removed > 0 {
                    ui.toast(&ui.say("half-removed", &removed.to_string(), ""), 0);
                }
                ui.refresh_jobs();
            }
            // Gone meanwhile: nothing left to stop.
            Err(shellglow_core::Error::NotFound(_)) => ui.refresh_jobs(),
            Err(e) => {
                let why = ui.explain(&e);
                let (t, n, y) = (
                    ui.say("half-left-title", "", ""),
                    ui.say("half-left-note", why.trim_end_matches('.'), ""),
                    ui.say("half-left", "", ""),
                );
                ui.prompt(
                    &t,
                    &n,
                    None,
                    &y,
                    true,
                    Box::new(move |ui, yes, _| {
                        if yes {
                            if let Err(e) = ui.core.transfers.cancel(id) {
                                ui.toast_error(&e);
                            }
                            ui.refresh_jobs();
                        }
                    }),
                );
            }
        });
    }

    /// A transfer put back after a restart whose server or account is not the same any more goes on only when the
    /// person says so, knowing which one changed.
    fn ask_anyway(&self, id: shellglow_core::transfer::queue::JobId) {
        let q = &self.core.transfers;
        if !q.place_changed(id) {
            return;
        }
        let why = q.status(id).ok().and_then(|s| s.error).unwrap_or_default();
        let (t, n, y) = (
            self.say("anyway-title", "", ""),
            self.say("anyway-note", why.trim_end_matches('.'), ""),
            self.say("anyway", "", ""),
        );
        self.prompt(
            &t,
            &n,
            None,
            &y,
            true,
            Box::new(move |ui, yes, _| {
                if yes {
                    if let Err(e) = ui.core.transfers.resume_anyway(id) {
                        ui.toast_error(&e);
                    }
                    ui.refresh_jobs();
                }
            }),
        );
    }

    // ---- transfer history ----

    pub fn history_show(&self, open: bool) {
        self.api().set_transfer_history_open(open);
        if open {
            self.history_load();
        }
    }
    pub fn history_find(&self, text: &str) {
        self.state.borrow_mut().history_find = text.to_string();
        self.history_load();
    }
    /// Reads the finished transfers kept on this computer, away from the window's thread: the file may be busy.
    pub fn history_load(&self) {
        let q = self.core.transfers.clone();
        let text = self.state.borrow().history_find.clone();
        let kept = q.has_store();
        let days = q.policy().history_days;
        self.spawn(
            async move {
                let read = tokio::task::spawn_blocking(move || q.history(&text, 500)).await;
                read.map_err(|e| shellglow_core::Error::Invalid(e.to_string())).and_then(|r| r)
            },
            move |ui, r| {
                let found = match r {
                    Ok(found) => found,
                    Err(e) => return ui.toast_error(&e),
                };
                let filtered = !ui.state.borrow().history_find.is_empty();
                let note = match () {
                    _ if !kept => ui.say("history-unkept", "", ""),
                    _ if days == 0 => ui.say("history-off", "", ""),
                    _ if found.is_empty() && filtered => ui.say("history-none", "", ""),
                    _ if found.is_empty() => ui.say("history-empty", "", ""),
                    _ => String::new(),
                };
                let rows: Vec<crate::HistoryRow> = found.iter().map(|h| ui.history_row(h)).collect();
                let a = ui.main_api();
                a.set_transfer_history_note(note.into());
                a.set_transfer_history(model(rows));
            },
        );
    }
    fn history_row(&self, h: &shellglow_core::transfer::queue::HistoryEntry) -> crate::HistoryRow {
        let (state, word) = match h.state.as_str() {
            "completed" => (1, "job-done"),
            "skipped" => (5, "job-skipped"),
            "cancelled" => (2, "job-cancelled"),
            _ => (2, "job-failed"),
        };
        let mut parts = vec![self.say(word, "", ""), human(h.bytes as f64)];
        if h.files > 1 {
            parts.push(self.say("job-files", &h.files.to_string(), &(h.files + h.failed).to_string()));
        }
        parts.push(date(h.finished));
        if let Some(e) = h.error.as_deref().filter(|e| !e.is_empty()) {
            parts.push(e.to_string());
        }
        crate::HistoryRow {
            title: route(
                &file_name(&h.from),
                &self.place_label(&h.from_label),
                &self.place_label(&h.to_label),
            )
            .into(),
            detail: parts.join("  ·  ").into(),
            state,
        }
    }
    /// Asks, then forgets the finished transfers kept on this computer, and nothing else.
    pub fn history_clear(&self) {
        let (t, n, y) = (
            self.say("transfer-history-title", "", ""),
            self.say("transfer-history-note", "", ""),
            self.say("history-clear", "", ""),
        );
        self.prompt(
            &t,
            &n,
            None,
            &y,
            true,
            Box::new(|ui, yes, _| {
                if !yes {
                    return;
                }
                let q = ui.core.transfers.clone();
                ui.spawn(
                    async move {
                        tokio::task::spawn_blocking(move || q.clear_history())
                            .await
                            .map_err(|e| shellglow_core::Error::Invalid(e.to_string()))
                            .and_then(|r| r)
                    },
                    |ui, r| {
                        match r {
                            Ok(()) => ui.toast(&ui.say("transfer-history-cleared", "", ""), 0),
                            Err(e) => ui.toast_error(&e),
                        }
                        ui.history_load();
                    },
                );
            }),
        );
    }
}

/// Where a drop on a side of the Files page goes: that side's place, as it was reached, and the folder it showed
/// when the files were let go.
#[derive(Clone)]
pub struct DropTarget {
    which: i32,
    host: Option<Id>,
    fs: Arc<dyn FileSystem>,
    folder: String,
    label: String,
}

/// Files dropped where the side wasn't known, and where each side would copy them.
pub struct DropOffer {
    paths: Vec<std::path::PathBuf>,
    targets: Vec<DropTarget>,
}

/// A folder change for one terminal, by its id: the files the folder was chosen in, the folder, and, once nothing
/// was typed, the line the person can use instead and whether that is to be typed for them or copied.
pub struct CdOffer {
    session: Id,
    fs: Arc<dyn FileSystem>,
    folder: String,
    line: String,
    type_only: bool,
}

/// Whether a place has Unix permissions that can be changed, as far as is known: one that only trying tells is
/// offered, and says so if it refuses.
pub(crate) fn has_modes(fs: &dyn FileSystem) -> bool {
    use shellglow_core::transfer::capability::{Capability, Support};
    fs.capabilities().support(Capability::Permissions) != Support::No
}

/// Permissions as typed: three or four octal digits, such as 644 or 0755.
pub(crate) fn parse_mode(text: &str) -> Option<u32> {
    let t = text.trim();
    ((3..=4).contains(&t.len()) && t.bytes().all(|b| (b'0'..=b'7').contains(&b)))
        .then(|| u32::from_str_radix(t, 8).ok())
        .flatten()
        .filter(|m| *m <= 0o7777)
}

/// What the permissions box starts with for these entries: their permissions when they all have the same ones
/// (only the permission bits, never the kind of file), otherwise nothing.
pub(crate) fn mode_start(modes: &[Option<u32>]) -> String {
    let bits: Vec<Option<u32>> = modes.iter().map(|m| m.map(|m| m & 0o7777)).collect();
    match bits.first().copied().flatten() {
        Some(first) if bits.iter().all(|m| *m == Some(first)) => {
            if first > 0o777 {
                format!("{first:04o}")
            } else {
                format!("{first:03o}")
            }
        }
        _ => String::new(),
    }
}

/// What the pane beside the terminal says instead of files, given the SSH terminal in front (its state, and
/// whether it is a saved host's, which can be connected again): nothing while it is connected and the files show;
/// `none` without one, `waiting` while it connects, `retry` once its connection ended and it can be connected again,
/// `ended` when it can't.
pub fn dock_empty(ssh: Option<(shellglow_core::live::State, bool)>) -> &'static str {
    use shellglow_core::live::State;
    match ssh {
        None => "none",
        Some((State::Ready, _)) => "",
        Some((State::Connecting(_) | State::Retrying(_), _)) => "waiting",
        Some((State::Ended(_), true)) => "retry",
        Some((State::Ended(_), false)) => "ended",
    }
}

/// 33188 & co: `rwxr-xr-x`.
fn mode_text(m: u32) -> String {
    let mut s = String::with_capacity(9);
    for shift in [6, 3, 0] {
        let b = m >> shift;
        s.push(if b & 4 != 0 { 'r' } else { '-' });
        s.push(if b & 2 != 0 { 'w' } else { '-' });
        s.push(if b & 1 != 0 { 'x' } else { '-' });
    }
    s
}
/// The local time's distance from UTC, read once while the program has one thread: on Linux it can't be read
/// safely later, and the answer would be UTC.
static OFFSET: std::sync::OnceLock<time::UtcOffset> = std::sync::OnceLock::new();
pub fn read_offset() {
    let _ = OFFSET.set(time::UtcOffset::current_local_offset().unwrap_or(time::UtcOffset::UTC));
}
fn offset() -> time::UtcOffset {
    OFFSET.get().copied().unwrap_or(time::UtcOffset::UTC)
}
/// The time of day, to the second.
pub fn clock(secs: i64) -> String {
    let off = offset();
    match time::OffsetDateTime::from_unix_timestamp(secs) {
        Ok(t) => {
            let t = t.to_offset(off);
            format!("{:02}:{:02}:{:02}", t.hour(), t.minute(), t.second())
        }
        Err(_) => String::new(),
    }
}
fn name_refused() -> String {
    plain(&shellglow_core::Error::Invalid("that name isn't allowed".into()))
}
impl Ui {
    /// The window the Files page is in.
    fn main_api(&self) -> crate::Api<'_> {
        slint::ComponentHandle::global::<crate::Api>(&self.app)
    }
    /// The question a transfer waits with, in words, and which answers it has (see `JobRow`). A file in the way is
    /// named with the folder it is in, and both versions are described, so neither is replaced blind.
    fn question(&self, j: &JobStatus) -> Option<(String, i32)> {
        let name = |path: &str| path.trim_end_matches('/').rsplit('/').next().unwrap_or_default().to_string();
        Some(match j.asks.as_deref()? {
            Asked::Conflict(c) => {
                let folder = Some(name(&parent(&c.to))).filter(|f| !f.is_empty());
                let folder = folder.unwrap_or_else(|| self.place_label(&j.to_label));
                let (id, asks) = match (c.new.kind, c.existing.kind) {
                    (_, EntryKind::Folder) => ("clash-for-file", 3),
                    (EntryKind::Folder, _) => ("clash-for-folder", 2),
                    _ => ("clash-file", 1),
                };
                let versions = self.say("clash-versions", &self.version(&c.new), &self.version(&c.existing));
                (format!("{}\n{versions}", self.say(id, &folder, &name(&c.to))), asks)
            }
            Asked::Resume(q) => {
                let id = match q.problem {
                    ResumeProblem::SourceChanged => "half-changed",
                    ResumeProblem::PartialDiffers => "half-differs",
                    ResumeProblem::NotSupported => "half-not-here",
                };
                (self.say(id, &name(&q.from), ""), 4)
            }
        })
    }
    /// A place's name, in the person's language when it is this computer.
    fn place_label(&self, label: &str) -> String {
        if label == "This computer" { self.say("local", "", "") } else { label.into() }
    }
    /// One version of a file in the way: its size and when it changed, or that it is a folder.
    fn version(&self, e: &shellglow_core::fs::Entry) -> String {
        if e.kind == EntryKind::Folder {
            return self.say("clash-a-folder", "", "");
        }
        match e.modified {
            Some(t) => format!("{}, {}", human(e.size as f64), date(t)),
            None => human(e.size as f64),
        }
    }
    /// The state of a transfer in a word or two, never only as a colour.
    fn job_status(&self, j: &JobStatus) -> String {
        let id = match j.state {
            JobState::Queued => "job-queued",
            JobState::Preparing => "job-preparing",
            JobState::Running => "job-running",
            JobState::Verifying => "job-verifying",
            JobState::Finalising => "job-finalising",
            JobState::Paused => "job-paused",
            JobState::Interrupted => "job-interrupted",
            JobState::AwaitingAuthentication => "job-sign-in",
            JobState::AwaitingConflictResolution => "job-asks",
            JobState::AwaitingPolicyApproval => "job-held",
            JobState::Completed => "job-done",
            JobState::Skipped => "job-skipped",
            JobState::Failed => "job-failed",
            JobState::Cancelled => "job-cancelled",
        };
        self.say(id, "", "")
    }
    /// How far it got: bytes of how many (when that is known), how fast, how long still, and how many files.
    fn job_progress(&self, j: &JobStatus, moving: bool) -> String {
        let mut parts = Vec::new();
        if j.total_bytes > 0 {
            parts.push(format!("{} / {}", human(j.bytes as f64), human(j.total_bytes as f64)));
        } else if j.bytes > 0 {
            parts.push(human(j.bytes as f64));
        }
        if moving && j.speed > 0 {
            parts.push(format!("{}/s", human(j.speed as f64)));
            if let Some(eta) = j.eta.filter(|_| j.total_bytes > 0) {
                parts.push(self.say("job-left", &span(eta), ""));
            }
        }
        if j.files_total > 1 {
            parts.push(self.say("job-files", &j.files_done.to_string(), &j.files_total.to_string()));
        }
        parts.join("  ·  ")
    }
    /// How the copies were checked, when they were: a failed check is never hidden behind a success.
    fn job_checks(&self, j: &JobStatus) -> Vec<String> {
        let v = &j.verification;
        let mut out = Vec::new();
        if v.failed > 0 {
            out.push(self.say("job-check-failed", &v.failed.to_string(), ""));
        }
        if v.unsupported + v.inconclusive > 0 {
            out.push(self.say("job-not-checked", &(v.unsupported + v.inconclusive).to_string(), ""));
        }
        if v.verified > 0 && v.failed == 0 {
            out.push(self.say("job-checked", "", ""));
        } else if v.size_only > 0 && v.failed == 0 {
            out.push(self.say("job-size-checked", "", ""));
        }
        out
    }
    pub(crate) fn job_row(&self, j: &JobStatus) -> JobRow {
        let q = &self.core.transfers;
        let state = row_state(j.state);
        let anyway = j.state == JobState::Interrupted && q.place_changed(j.id);
        let error = j.error.clone().filter(|e| !e.is_empty());
        let (detail, asks) = if let Some((words, asks)) = self.question(j) {
            (words, asks)
        } else {
            let detail = match j.state {
                JobState::Queued => match (&error, j.next_try) {
                    (Some(why), Some(wait)) => {
                        self.say("trying-again-in", why.trim_end_matches('.'), &span(wait))
                    }
                    (Some(why), None) => why.clone(),
                    _ => self.job_progress(j, false),
                },
                JobState::Preparing | JobState::Running | JobState::Verifying | JobState::Finalising => {
                    self.job_progress(j, true)
                }
                JobState::Paused => self.job_progress(j, false),
                JobState::Interrupted if anyway => {
                    format!("{} {}", error.clone().unwrap_or_default(), self.say("job-changed-place", "", ""))
                }
                JobState::Interrupted => error.clone().unwrap_or_else(|| self.say("job-go-on", "", "")),
                JobState::Completed => {
                    let mut parts = vec![human(j.total_bytes as f64)];
                    if j.files_total > 1 || j.files_skipped > 0 {
                        parts.push(self.say(
                            "job-files",
                            &j.files_done.to_string(),
                            &j.files_total.to_string(),
                        ));
                    }
                    parts.extend(self.job_checks(j));
                    parts.join("  ·  ")
                }
                JobState::Failed => {
                    let mut parts: Vec<String> = error.clone().into_iter().collect();
                    parts.extend(self.job_checks(j).into_iter().filter(|_| j.verification.failed > 0));
                    parts.join("  ·  ")
                }
                _ => error.clone().unwrap_or_default(),
            };
            (detail, 0)
        };
        let part = match j.state {
            JobState::Completed => 1.0,
            // Nothing was copied: an empty bar, not a full green one.
            JobState::Skipped => 0.0,
            _ if j.total_bytes == 0 => 0.0,
            _ => (j.bytes as f64 / j.total_bytes as f64).clamp(0.0, 1.0) as f32,
        };
        JobRow {
            id: crate::ui::small(j.id).unwrap_or(-1),
            title: route(
                &file_name(&j.from),
                &self.place_label(&j.from_label),
                &self.place_label(&j.to_label),
            )
            .into(),
            status: self.job_status(j).into(),
            detail: detail.into(),
            part,
            state,
            asks,
            many: j.files_total > 1,
            waiting: j.state == JobState::Queued && j.next_try.is_none(),
            anyway,
        }
    }
}

/// The row of a transfer's state, as `JobRow` says.
fn row_state(s: JobState) -> i32 {
    match s {
        JobState::Queued
        | JobState::Preparing
        | JobState::Running
        | JobState::Verifying
        | JobState::Finalising
        | JobState::AwaitingPolicyApproval => 0,
        JobState::Completed => 1,
        JobState::Skipped => 5,
        JobState::Failed | JobState::Cancelled => 2,
        JobState::Paused | JobState::Interrupted | JobState::AwaitingAuthentication => 3,
        JobState::AwaitingConflictResolution => 4,
    }
}

/// The last part of a path.
fn file_name(path: &str) -> String {
    path.trim_end_matches('/').rsplit('/').next().unwrap_or_default().to_string()
}

/// What a transfer copies, from where to where.
fn route(name: &str, from: &str, to: &str) -> String {
    format!("{name}   {from}  →  {to}")
}

/// A time to wait, as people say it: seconds under a minute, minutes under an hour, then hours and minutes.
pub(crate) fn span(d: std::time::Duration) -> String {
    let s = d.as_secs();
    match s {
        0..60 => format!("{} s", s.max(1)),
        60..3600 => format!("{} min", (s + 30) / 60),
        3600..360_000 => format!("{} h {:02} min", s / 3600, (s % 3600) / 60),
        _ => "> 99 h".into(),
    }
}

pub fn date(secs: i64) -> String {
    let off = offset();
    match time::OffsetDateTime::from_unix_timestamp(secs) {
        Ok(t) => {
            let t = t.to_offset(off);
            format!(
                "{:04}-{:02}-{:02} {:02}:{:02}",
                t.year(),
                u8::from(t.month()),
                t.day(),
                t.hour(),
                t.minute()
            )
        }
        Err(_) => String::new(),
    }
}
