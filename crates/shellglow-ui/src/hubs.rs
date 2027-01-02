// SPDX-License-Identifier: GPL-3.0-only
//! The editor's parts of each window (ADR 0055, docs/editor/embedding.md).
//!
//! A text editor, a comparison or a viewer of bytes is a session of `shellglow-editor-ui`. What a window shows
//! of them is kept by a hub made for that window's type. There are two types of window here, the main one and
//! those of tabs dragged out, so there are two kinds of hub; [`Sessions`] is what both can do, so nothing else
//! asks which kind of window a document is in.

use shellglow_editor_ui::diff_session::{DiffEvent, DiffSession};
use shellglow_editor_ui::hex_session::HexSession;
use shellglow_editor_ui::session::{EditorSession, SessionEvent};
use std::rc::Rc;

#[allow(
    clippy::all,
    clippy::pedantic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]
mod main_window {
    use crate::generated::*;
    shellglow_editor_ui::bind_editor!(App);
}

#[allow(
    clippy::all,
    clippy::pedantic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]
mod tab_window {
    use crate::generated::*;
    shellglow_editor_ui::bind_editor!(TabWindow);
}

/// What a session said, whichever window it is in.
pub enum Heard {
    Editor(SessionEvent),
    Diff(DiffEvent),
}

/// A session of one of the three kinds, while no window has it.
pub enum Session {
    Editor(Box<EditorSession>),
    Diff(Box<DiffSession>),
    Hex(Box<HexSession>),
}

/// The sessions one window shows. A session is in one window at a time: taken out of one, it can be put in
/// another, with everything it holds.
pub trait Sessions {
    fn put(&self, id: &str, session: Session);
    /// Takes the session out. None when this window has none by that id.
    fn take(&self, id: &str) -> Option<Session>;
    /// Uses the session, when it is of that kind and here. What came of it is drawn afterwards, and what it
    /// said is heard afterwards too: never inside `f`.
    fn editor(&self, id: &str, f: &mut dyn FnMut(&mut EditorSession));
    /// Reads the editor as it is at this moment: nothing is taken in, drawn or heard because of it.
    fn look(&self, id: &str, f: &mut dyn FnMut(&EditorSession));
    fn diff(&self, id: &str, f: &mut dyn FnMut(&mut DiffSession));
    fn hex(&self, id: &str, f: &mut dyn FnMut(&mut HexSession));
    /// Takes the theme's colours again.
    fn colour_again(&self);
    /// Takes in what finished elsewhere, and draws what changed. A hub does this by itself on a timer; this
    /// is for when there is no time to wait (and for tests, which have no timers of their own).
    fn take_in(&self);
}

macro_rules! sessions {
    ($window:ident) => {
        impl Sessions for Rc<$window::editor_hub::Hub> {
            fn put(&self, id: &str, session: Session) {
                match session {
                    Session::Editor(s) => self.add_editor(id, *s),
                    Session::Diff(s) => self.add_diff(id, *s),
                    Session::Hex(s) => self.add_hex(id, *s),
                }
            }
            fn take(&self, id: &str) -> Option<Session> {
                if let Some(s) = self.remove_editor(id) {
                    return Some(Session::Editor(Box::new(s)));
                }
                if let Some(s) = self.remove_diff(id) {
                    return Some(Session::Diff(Box::new(s)));
                }
                self.remove_hex(id).map(|s| Session::Hex(Box::new(s)))
            }
            fn editor(&self, id: &str, f: &mut dyn FnMut(&mut EditorSession)) {
                self.with_editor(id, |s| f(s));
            }
            fn look(&self, id: &str, f: &mut dyn FnMut(&EditorSession)) {
                self.look_at_editor(id, |s| f(s));
            }
            fn diff(&self, id: &str, f: &mut dyn FnMut(&mut DiffSession)) {
                self.with_diff(id, |s| f(s));
            }
            fn hex(&self, id: &str, f: &mut dyn FnMut(&mut HexSession)) {
                self.with_hex(id, |s| f(s));
            }
            fn colour_again(&self) {
                $window::editor_hub::Hub::recolour(self);
            }
            fn take_in(&self) {
                $window::editor_hub::Hub::refresh(self);
            }
        }

        impl From<$window::editor_hub::HubEvent> for Heard {
            fn from(e: $window::editor_hub::HubEvent) -> Self {
                match e {
                    $window::editor_hub::HubEvent::Editor(e) => Heard::Editor(e),
                    $window::editor_hub::HubEvent::Diff(e) => Heard::Diff(e),
                }
            }
        }
    };
}
sessions!(main_window);
sessions!(tab_window);

impl dyn Sessions {
    /// Uses an editor and gives back what `f` made of it. None when this window has no editor by that id.
    pub fn with_editor<R>(&self, id: &str, f: impl FnOnce(&mut EditorSession) -> R) -> Option<R> {
        let (mut f, mut made) = (Some(f), None);
        self.editor(id, &mut |s| {
            if let Some(f) = f.take() {
                made = Some(f(s));
            }
        });
        made
    }
    /// Reads an editor, with nothing happening because of it ([`Sessions::look`]).
    pub fn look_at_editor<R>(&self, id: &str, f: impl FnOnce(&EditorSession) -> R) -> Option<R> {
        let (mut f, mut made) = (Some(f), None);
        self.look(id, &mut |s| {
            if let Some(f) = f.take() {
                made = Some(f(s));
            }
        });
        made
    }
    pub fn with_diff<R>(&self, id: &str, f: impl FnOnce(&mut DiffSession) -> R) -> Option<R> {
        let (mut f, mut made) = (Some(f), None);
        self.diff(id, &mut |s| {
            if let Some(f) = f.take() {
                made = Some(f(s));
            }
        });
        made
    }
    pub fn with_hex<R>(&self, id: &str, f: impl FnOnce(&mut HexSession) -> R) -> Option<R> {
        let (mut f, mut made) = (Some(f), None);
        self.hex(id, &mut |s| {
            if let Some(f) = f.take() {
                made = Some(f(s));
            }
        });
        made
    }
}

/// What a session said goes to the window's adapter, which knows whose it is.
fn tell(id: &str, heard: Heard) {
    crate::ui::with_ui(|ui| ui.doc_heard(id, heard));
}

/// Connects the main window's editor parts.
pub fn of_main(app: &crate::App) -> Rc<dyn Sessions> {
    let hub = main_window::editor_hub::Hub::attach(app);
    hub.on_event(|_, id, e| tell(id, e.into()));
    Rc::new(hub)
}

/// Connects the editor parts of a window of tabs dragged out.
pub fn of_tabs(window: &crate::TabWindow) -> Rc<dyn Sessions> {
    let hub = tab_window::editor_hub::Hub::attach(window);
    hub.on_event(|_, id, e| tell(id, e.into()));
    Rc::new(hub)
}
