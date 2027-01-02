// SPDX-License-Identifier: GPL-3.0-only
//! What a pane can show besides a terminal (docs/dev/workspace-content.md).
//!
//! Tabs, splits, dragging, focus, closing and workspaces know panes only by their ids. A terminal's pane is
//! a session of the engine, as it always was. Any other pane is a [`Content`]: something registered here
//! under the pane's id, which says what it is called, draws itself into its pane's row, takes the keys and
//! the pointer when it has them, and says how it closes and how it is opened again. Nothing in the tabs and
//! panes asks which kind it is.

use crate::PaneRow;
use crate::ui::Ui;
use shellglow_core::live::{Notice, State};
use shellglow_core::model::Id;
use shellglow_core::workspace::SavedPane;
use std::collections::BTreeMap;
use std::rc::Rc;

/// A key as the window reports it: going down or coming up, with what is held.
#[derive(Clone, Copy, Debug)]
pub struct KeyPress<'a> {
    /// The text the key makes, or the private character Slint has for a key that makes none.
    pub text: &'a str,
    pub down: bool,
    /// Held down long enough to repeat.
    pub repeat: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub meta: bool,
}

/// What the pointer did over the content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerKind {
    Down,
    Up,
    Moved,
}

/// The pointer over the content: where, as parts (0 to 1) of what it shows.
#[derive(Clone, Copy, Debug)]
pub struct PointerAt {
    pub kind: PointerKind,
    /// 0 left, 1 middle, 2 right; anything else is no button.
    pub button: i32,
    pub x: f32,
    pub y: f32,
}

/// What the clipboard can do with the content now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClipboardUse {
    /// It has something to copy.
    pub copy: bool,
    /// Text can be pasted into it.
    pub paste: bool,
}

/// What closing the content takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Closing {
    /// Nothing is lost: it closes at once.
    Free,
    /// The person is asked first, with this title and these words.
    Ask { title: String, text: String },
    /// It holds changes that were never saved. The person chooses, with this title and these words: save them
    /// ([`Content::save_then`]) and close, close without them, or stay. `name` is what it is called where
    /// several are asked about at once.
    Unsaved { name: String, title: String, text: String },
}

/// What closing a content ends, and the question to ask before it does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ending {
    pub title: String,
    pub text: String,
    /// Which connection or run that is: another number for the next one, as a yes is about this one only.
    pub which: u64,
    /// It is a connection, as a terminal has. Where several end, one question is about all of them.
    pub connected: bool,
}

impl From<Ending> for Closing {
    fn from(e: Ending) -> Self {
        Closing::Ask { title: e.title, text: e.text }
    }
}

/// What is done once a save has ended, told whether it went well ([`Content::save_then`]).
pub type AfterSave = Box<dyn FnOnce(&Rc<Ui>, bool)>;

/// A pane that holds changes never saved, with the question it has about them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unsaved {
    pub id: Id,
    pub name: String,
    pub title: String,
    pub text: String,
}

/// Something the content offers in the command palette, by its own name for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContentAction {
    /// What [`Content::act`] is given.
    pub id: &'static str,
    /// Its name, in the person's language.
    pub title: String,
    pub icon: &'static str,
}

/// One pane's content. Everything has a default except what every content must say: who it is, how it is
/// drawn and how it ends.
pub trait Content {
    // ---- identity ----

    /// The pane's id: the content's own, unlike any session's or other content's.
    fn id(&self) -> &str;
    /// The kind it was registered as, which is also the `kind` of its pane's row and of its saved pane.
    fn kind(&self) -> &'static str;
    /// What its tab and its pane's title say.
    fn title(&self, ui: &Ui) -> String;
    /// The name of its icon (see `Icons.named`).
    fn icon(&self) -> &'static str;
    /// The saved host it belongs to, if it belongs to one.
    fn host(&self) -> Option<Id> {
        None
    }

    // ---- state ----

    /// A document is always ready; something connected says how its connection is.
    fn state(&self) -> State {
        State::Ready
    }
    /// It can be connected again after it ended.
    fn can_retry(&self) -> bool {
        false
    }
    fn retry(&self, _ui: &Rc<Ui>) {}
    /// It holds changes that closing would lose.
    fn dirty(&self) -> bool {
        false
    }
    /// Which state of what it holds this is: another number once anything in it was changed, and never again one
    /// it had before. An answer about losing its changes holds for one state, and not for a later one.
    fn revision(&self, _ui: &Ui) -> u64 {
        0
    }

    // ---- drawing ----

    /// Fill in what its kind shows. The row already has the pane's id, kind, title, place, state and whether
    /// it has the keyboard.
    fn fill(&self, ui: &Ui, row: &mut PaneRow);
    /// Its pane has this size now, in the window's own units, at this many dots to a unit.
    fn resized(&self, _ui: &Ui, _width: f32, _height: f32, _scale: f32) {}
    /// It may fill the screen: its own toolbar has the way back out of that.
    fn fills_screen(&self) -> bool {
        false
    }
    /// Bring what it shows up to date. Only asked while it can be seen and the app isn't locked.
    fn paint(&self, _ui: &Ui) {}
    /// Something the engine said about it (only content that is a session of the engine is told anything).
    fn notice(&self, _ui: &Rc<Ui>, _notice: Notice) {}

    // ---- keyboard and pointer ----

    /// Its pane got or lost the keyboard.
    fn focus(&self, _ui: &Ui, _has: bool) {}
    /// While it has the keyboard, keys are its own: the app's shortcuts don't run, except those it names in
    /// [`Content::shortcut`]. A text editor says no and keeps the app's shortcuts.
    fn captures_keys(&self) -> bool {
        false
    }
    /// Text is typed and marked in it. While it has the keyboard, the keys that move through text and mark
    /// it are its own, unless the person gave them to something else on purpose.
    fn takes_text(&self) -> bool {
        false
    }
    /// An app shortcut pressed while it has the keyboard: true when it was its own. What captures keys is
    /// asked about the shortcuts made for it; what doesn't is asked first about every shortcut, and the app
    /// does what it leaves.
    fn shortcut(&self, _ui: &Rc<Ui>, _action: &str) -> bool {
        false
    }
    /// A key, while it has the keyboard. True when it used it.
    fn key(&self, _ui: &Rc<Ui>, _key: &KeyPress<'_>) -> bool {
        false
    }
    fn pointer(&self, _ui: &Rc<Ui>, _at: &PointerAt) {}
    /// The wheel, in the window's own units: down and right are negative, as Slint reports them.
    fn wheel(&self, _ui: &Rc<Ui>, _dx: f32, _dy: f32, _x: f32, _y: f32) {}

    // ---- clipboard ----

    fn clipboard(&self) -> ClipboardUse {
        ClipboardUse::default()
    }
    /// What Copy puts on the clipboard.
    fn copy(&self, _ui: &Ui) -> Option<String> {
        None
    }
    fn paste(&self, _ui: &Rc<Ui>, _text: String) {}

    // ---- ending ----

    /// What closing takes, asked before [`Content::close`]. Not asked while the app is locked. Say
    /// [`Closing::Unsaved`] here while it holds changes never saved, and otherwise what [`Content::ends`] gives,
    /// as this default does: the question before a pane, a tab or a window closes comes from there. A
    /// [`Closing::Ask`] made here alone is only counted when Shellglow closes.
    fn closing(&self, ui: &Ui) -> Closing {
        self.ends(ui).map_or(Closing::Free, Closing::from)
    }
    /// What closing it ends that isn't a change never saved, such as a connection. [`Content::closing`] says it
    /// too, once nothing is unsaved.
    fn ends(&self, _ui: &Ui) -> Option<Ending> {
        None
    }
    /// Save what it holds, then say whether that went well. Asked of what answers [`Closing::Unsaved`], when
    /// the person chose to save before closing. `false` keeps everything open: the save failed, or the
    /// person thought better of it. What has nothing to save says `true` at once.
    fn save_then(&self, ui: &Rc<Ui>, then: AfterSave) {
        then(ui, true);
    }
    /// End it and let go of everything it holds: its connection, its pictures, what it kept in memory. It
    /// has already been taken out of its tab, and is never asked anything again.
    fn close(&self, ui: &Ui);
    /// The app was locked or unlocked. Locked: nothing of it is drawn and nothing reaches it until unlocked.
    fn locked(&self, _ui: &Ui, _locked: bool) {}

    // ---- workspaces ----

    /// What a workspace keeps to open it again: its kind and whatever that kind needs, never a secret. None:
    /// it isn't kept, and its pane is left out of the saved layout.
    fn save(&self, _ui: &Ui) -> Option<SavedPane> {
        None
    }
    /// Another of the same, for a split of its pane. None: it can't be split.
    fn duplicate(&self, _ui: &Rc<Ui>) -> Option<Rc<dyn Content>> {
        None
    }

    // ---- its own tools ----

    /// What it offers in the command palette while it has the keyboard.
    fn actions(&self, _ui: &Ui) -> Vec<ContentAction> {
        Vec::new()
    }
    /// Do one of its own actions: from its toolbar, a menu or the palette.
    fn act(&self, _ui: &Rc<Ui>, _what: &str) {}
}

/// Opens a kind of content again from what a workspace kept. None when it can't be (its host is gone).
pub type Restore = fn(&Rc<Ui>, &SavedPane) -> Option<Rc<dyn Content>>;

/// The content that is open, and the kinds that can be opened again.
#[derive(Default)]
pub struct Contents {
    open: BTreeMap<Id, Rc<dyn Content>>,
    kinds: BTreeMap<&'static str, Restore>,
}

impl Ui {
    /// Make a kind of content known, so workspaces can open it again. Once, when the window starts.
    pub fn register_content(&self, kind: &'static str, restore: Restore) {
        self.contents.borrow_mut().kinds.insert(kind, restore);
    }
    /// A pane's content, when it isn't a terminal.
    pub fn content(&self, id: &str) -> Option<Rc<dyn Content>> {
        self.contents.borrow().open.get(id).cloned()
    }
    /// Every content that is open.
    pub fn contents_open(&self) -> Vec<Rc<dyn Content>> {
        self.contents.borrow().open.values().cloned().collect()
    }
    /// Keep a content under its id, before its pane is put in a tab.
    pub fn hold_content(&self, c: Rc<dyn Content>) {
        self.contents.borrow_mut().open.insert(c.id().to_string(), c);
    }
    /// A pane is gone: its content ends, if it had one. False when it was a terminal's.
    pub fn end_content(&self, id: &str) -> bool {
        let found = self.contents.borrow_mut().open.remove(id);
        match found {
            Some(c) => {
                c.close(self);
                true
            }
            None => false,
        }
    }
    /// Open what a workspace kept of a pane that isn't a terminal's.
    pub fn restore_content(self: &Rc<Self>, saved: &SavedPane) -> Option<Rc<dyn Content>> {
        let restore = self.contents.borrow().kinds.get(saved.kind.as_str()).copied()?;
        let c = restore(self, saved)?;
        self.hold_content(c.clone());
        Some(c)
    }
    /// The panes among these that hold changes never saved, each with the question it has about them.
    pub fn unsaved_in(&self, panes: &[Id]) -> Vec<Unsaved> {
        panes
            .iter()
            .filter_map(|p| self.content(p))
            .filter_map(|c| match c.closing(self) {
                Closing::Unsaved { name, title, text } => {
                    Some(Unsaved { id: c.id().to_string(), name, title, text })
                }
                Closing::Ask { .. } | Closing::Free => None,
            })
            .collect()
    }
    /// The content that has the keyboard in the window being worked in, if content has it.
    pub fn content_typing(&self) -> Option<Rc<dyn Content>> {
        let id = self.state.borrow().typing_in.clone()?;
        self.content(&id)
    }
}
