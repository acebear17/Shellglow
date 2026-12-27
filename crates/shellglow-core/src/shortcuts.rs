// SPDX-License-Identifier: GPL-3.0-only
//! Keyboard shortcuts (ADR 0033): every action a key can start, defined once with its default keys on each
//! system, and the person's changes to them.
//!
//! Only the changes are kept, so a default changed in a later version still reaches everyone who left that
//! action alone. A kept change for an action that no longer exists, or keys that can't be read, is skipped and
//! logged, never fatal. Keys that programs in a terminal rely on reach the terminal unless the person (or their
//! organisation) bound them to an action themselves.

use crate::settings::Settings;
use crate::terminal::input::{Key as TermKey, Mods};
use shellglow_policy::{Origin, Platform, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;

/// The setting that keeps the person's changes, each as `action=keys` (`action=` for none).
pub const SETTING: &str = "keyboard.shortcuts";

/// A key, without the keys held with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Key {
    /// A letter (always upper case), digit or sign.
    Char(char),
    /// F1 to F24.
    F(u8),
    Enter,
    Tab,
    Space,
    Backspace,
    Escape,
    Insert,
    Delete,
    Home,
    End,
    PageUp,
    PageDown,
    Up,
    Down,
    Left,
    Right,
    PrintScreen,
}

/// Named keys: as kept, and as a person reads them.
const NAMED: &[(Key, &str, &str)] = &[
    (Key::Enter, "Enter", "Enter"),
    (Key::Tab, "Tab", "Tab"),
    (Key::Space, "Space", "Space"),
    (Key::Backspace, "Backspace", "Backspace"),
    (Key::Escape, "Esc", "Esc"),
    (Key::Insert, "Insert", "Insert"),
    (Key::Delete, "Delete", "Delete"),
    (Key::Home, "Home", "Home"),
    (Key::End, "End", "End"),
    (Key::PageUp, "PageUp", "Page Up"),
    (Key::PageDown, "PageDown", "Page Down"),
    (Key::Up, "Up", "Up Arrow"),
    (Key::Down, "Down", "Down Arrow"),
    (Key::Left, "Left", "Left Arrow"),
    (Key::Right, "Right", "Right Arrow"),
    (Key::PrintScreen, "PrintScreen", "Print Screen"),
];

/// Other names a kept value may use for a key.
const ALIASES: &[(&str, Key)] = &[
    ("escape", Key::Escape),
    ("return", Key::Enter),
    ("pgup", Key::PageUp),
    ("pgdn", Key::PageDown),
    ("pagedn", Key::PageDown),
    ("ins", Key::Insert),
    ("del", Key::Delete),
    ("uparrow", Key::Up),
    ("downarrow", Key::Down),
    ("leftarrow", Key::Left),
    ("rightarrow", Key::Right),
    ("print", Key::PrintScreen),
    ("prtsc", Key::PrintScreen),
    ("spacebar", Key::Space),
    ("plus", Key::Char('+')),
];

impl Key {
    fn parse(text: &str) -> Option<Self> {
        let squeezed: String = text.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_lowercase();
        if let Some((k, _, _)) = NAMED.iter().find(|(_, kept, _)| kept.to_lowercase() == squeezed) {
            return Some(*k);
        }
        if let Some((_, k)) = ALIASES.iter().find(|(name, _)| *name == squeezed) {
            return Some(*k);
        }
        if let Some(n) = squeezed.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()) {
            return (1..=24).contains(&n).then_some(Self::F(n));
        }
        let mut chars = text.trim().chars();
        match (chars.next(), chars.next()) {
            (Some(c), None) if !c.is_control() => Some(Self::Char(c.to_ascii_uppercase())),
            _ => None,
        }
    }
    fn kept(self) -> String {
        match self {
            Self::Char('+') => "Plus".into(),
            Self::Char(c) => c.to_string(),
            Self::F(n) => format!("F{n}"),
            named => NAMED
                .iter()
                .find(|(k, _, _)| *k == named)
                .map(|(_, kept, _)| (*kept).into())
                .unwrap_or_default(),
        }
    }
    /// The key's name as a person reads it, in English; the window translates the words.
    #[must_use]
    pub fn shown(self) -> String {
        match self {
            Self::Char('+') => "Plus".into(),
            Self::Char(c) => c.to_string(),
            Self::F(n) => format!("F{n}"),
            named => NAMED
                .iter()
                .find(|(k, _, _)| *k == named)
                .map(|(_, _, shown)| (*shown).into())
                .unwrap_or_default(),
        }
    }
    /// A key that types something when pressed alone or with Shift.
    fn types(self) -> bool {
        matches!(self, Self::Char(_) | Self::Space | Self::Enter | Self::Tab | Self::Backspace)
    }
}

/// A key with the keys held with it: what a shortcut is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Chord {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// The Windows key on Windows, Super on Linux.
    pub meta: bool,
    pub key: Key,
}

impl Chord {
    #[must_use]
    pub const fn plain(key: Key) -> Self {
        Self { ctrl: false, alt: false, shift: false, meta: false, key }
    }

    /// Reads keys as kept (`Ctrl+Shift+K`), forgiving case, spaces and other names (Control, Win, Meta, Super,
    /// Escape, PgUp...). None when it isn't a shortcut.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        // A plus as the key itself: "Ctrl++".
        let (mods, key) = if let Some(mods) = text.strip_suffix("++") {
            (mods, "+")
        } else if text == "+" {
            ("", "+")
        } else {
            text.rsplit_once('+').unwrap_or(("", text))
        };
        let mut chord = Self::plain(Key::parse(key)?);
        for m in mods.split('+').filter(|m| !m.trim().is_empty()) {
            match m.trim().to_lowercase().as_str() {
                "ctrl" | "control" => chord.ctrl = true,
                "alt" => chord.alt = true,
                "shift" => chord.shift = true,
                "super" | "win" | "windows" | "meta" | "cmd" | "logo" => chord.meta = true,
                _ => return None,
            }
        }
        Some(chord)
    }

    /// The words that name it on a system, in order (`["Ctrl", "Shift", "Page Up"]`), in English.
    #[must_use]
    pub fn parts(&self, os: Platform) -> Vec<String> {
        let mut parts = Vec::with_capacity(5);
        if self.ctrl {
            parts.push("Ctrl".to_string());
        }
        if self.alt {
            parts.push("Alt".to_string());
        }
        if self.shift {
            parts.push("Shift".to_string());
        }
        if self.meta {
            parts.push(match os {
                Platform::Windows => "Win".to_string(),
                Platform::Linux => "Super".to_string(),
            });
        }
        parts.push(self.key.shown());
        parts
    }

    /// How it reads on a system, in English (`Ctrl+Shift+Page Up`).
    #[must_use]
    pub fn shown(&self, os: Platform) -> String {
        self.parts(os).join("+")
    }

    /// A key a terminal turns into bytes, as a shortcut. None for keys shortcuts never use.
    #[must_use]
    pub fn from_terminal(key: &TermKey, mods: Mods) -> Option<Self> {
        let key = match key {
            TermKey::Text(t) if t == " " => Key::Space,
            TermKey::Text(t) => {
                let mut chars = t.chars();
                match (chars.next(), chars.next()) {
                    (Some(c), None) => Key::Char(c.to_ascii_uppercase()),
                    _ => return None,
                }
            }
            TermKey::Enter => Key::Enter,
            TermKey::Tab => Key::Tab,
            TermKey::Backspace => Key::Backspace,
            TermKey::Escape => Key::Escape,
            TermKey::Up => Key::Up,
            TermKey::Down => Key::Down,
            TermKey::Left => Key::Left,
            TermKey::Right => Key::Right,
            TermKey::Home => Key::Home,
            TermKey::End => Key::End,
            TermKey::PageUp => Key::PageUp,
            TermKey::PageDown => Key::PageDown,
            TermKey::Insert => Key::Insert,
            TermKey::Delete => Key::Delete,
            TermKey::F(n) => Key::F(*n),
        };
        Some(Self { ctrl: mods.ctrl, alt: mods.alt, shift: mods.shift, meta: false, key })
    }

    fn only_ctrl(&self) -> bool {
        self.ctrl && !self.alt && !self.shift && !self.meta
    }
    fn only_alt(&self) -> bool {
        self.alt && !self.ctrl && !self.shift && !self.meta
    }
    fn alone(&self) -> bool {
        !self.ctrl && !self.alt && !self.shift && !self.meta
    }
    /// A key that types, with no modifier but Shift: it can't be a shortcut.
    fn types_alone(&self) -> bool {
        !self.ctrl && !self.alt && !self.meta && self.key.types()
    }

    /// Whether programs in a terminal rely on it (shells' line editing in emacs and vi modes, readline, job
    /// control, flow control, full-screen programs' keys): bound to an action, it no longer reaches them.
    /// The list is ADR 0033 §5. On a Mac, Ctrl here is Command (the toolkit gives Command as Ctrl and Control as
    /// Meta), and no program in a terminal gets Command keys: those are always the app's (ADR 0067).
    #[must_use]
    pub fn reaches_programs(&self) -> bool {
        if cfg!(target_os = "macos") && self.ctrl {
            return false;
        }
        match self.key {
            // Ctrl+T (transpose) and Ctrl+Space (set mark) are left out: Shellglow uses them for a new tab and
            // for suggestions, as it always has. Ctrl+I, J and M are Tab and Enter.
            Key::Char(c) if self.only_ctrl() => "ABCDEFGHKLNOPQRSUVWXYZ\\]_/[".contains(c),
            Key::Char(c) if self.only_alt() => "BFDULCTY.".contains(c),
            Key::Backspace if self.only_alt() => true,
            Key::Left | Key::Right if self.only_ctrl() => true,
            Key::Tab if self.shift && !self.ctrl && !self.alt && !self.meta => true,
            Key::Enter
            | Key::Tab
            | Key::Escape
            | Key::Backspace
            | Key::Delete
            | Key::Insert
            | Key::Home
            | Key::End
            | Key::PageUp
            | Key::PageDown
            | Key::Up
            | Key::Down
            | Key::Left
            | Key::Right => self.alone(),
            // F1 stays Shellglow's help (ADR 0026).
            Key::F(n) => self.alone() && (2..=12).contains(&n),
            _ => false,
        }
    }

    /// Why the system or the desktop takes these keys before Shellglow sees them, so a shortcut on them could
    /// never fire. None when they can be used. The list is ADR 0033 §6.
    #[must_use]
    pub fn reserved(&self, os: Platform) -> Option<Reserved> {
        let k = self.key;
        let (c, a, s, m) = (self.ctrl, self.alt, self.shift, self.meta);
        if m {
            return Some(Reserved::SystemKey);
        }
        if c && a && k == Key::Delete {
            return Some(Reserved::SecureAttention);
        }
        if k == Key::PrintScreen {
            return Some(Reserved::Screenshot);
        }
        // Switching and closing windows, and the window menu, are the window manager's everywhere.
        let window = (a && !c && matches!(k, Key::Tab | Key::F(4) | Key::Space))
            || (a && !c && !s && k == Key::Escape);
        if window {
            return Some(Reserved::Windows);
        }
        match os {
            Platform::Windows => {
                // The Start menu and the Task Manager.
                (c && !a && k == Key::Escape).then_some(Reserved::Windows)
            }
            Platform::Linux => {
                if c && a && matches!(k, Key::F(1..=12)) {
                    return Some(Reserved::ConsoleSwitch);
                }
                let desktop = (c && a && !s && matches!(k, Key::Backspace | Key::Char('L' | 'T')))
                    || (c && a && matches!(k, Key::Left | Key::Right | Key::Up | Key::Down))
                    || (a && !c && !s && matches!(k, Key::F(1 | 2 | 7 | 8 | 10)));
                desktop.then_some(Reserved::Desktop)
            }
        }
    }
}

impl fmt::Display for Chord {
    /// As kept: the same on every system.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (on, name) in
            [(self.ctrl, "Ctrl+"), (self.alt, "Alt+"), (self.shift, "Shift+"), (self.meta, "Super+")]
        {
            if on {
                f.write_str(name)?;
            }
        }
        f.write_str(&self.key.kept())
    }
}

/// Why keys can't be a shortcut: something takes them first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reserved {
    /// The Windows key or Super: the system and the desktop keep their combinations.
    SystemKey,
    /// Ctrl+Alt+Delete.
    SecureAttention,
    /// Print Screen.
    Screenshot,
    /// Switching and closing windows, the window menu, the Start menu.
    Windows,
    /// Ctrl+Alt+F1 to F12 switch to a text console on Linux.
    ConsoleSwitch,
    /// Keys Linux desktops keep (locking the screen, opening a terminal, workspaces, the run dialog).
    Desktop,
}

impl Reserved {
    /// Why, in English; the window translates it.
    #[must_use]
    pub const fn why(self) -> &'static str {
        match self {
            Self::SystemKey => "The system keeps combinations with the Windows or Super key for itself.",
            Self::SecureAttention => "Ctrl+Alt+Delete always goes to the system.",
            Self::Screenshot => "Print Screen belongs to the system's screenshots.",
            Self::Windows => "The system uses these keys to switch, close or open windows.",
            Self::ConsoleSwitch => "On Linux these keys switch to a text console.",
            Self::Desktop => "Linux desktops use these keys themselves.",
        }
    }
}

/// Where an action's keys work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// Anywhere in a main window.
    Window,
    /// On the Terminals page.
    Terminals,
    /// While a terminal has the keyboard.
    Terminal,
    /// Only while what it acts on shows (an Assist suggestion or remark); otherwise the key goes on as usual.
    WhileShown,
    /// In the help window.
    Help,
    /// While a remote desktop has the keyboard. Every other key goes to the remote computer then.
    Desktop,
    /// While a document has the keyboard. The keys that move through its text and change it are the editor's
    /// own and aren't listed here.
    Document,
}

/// The areas the Keyboard shortcuts page groups actions by, in its order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Area {
    App,
    Hosts,
    Tabs,
    Panes,
    Terminal,
    Files,
    Assist,
    Desktop,
    Editor,
    Help,
}

impl Area {
    pub const ALL: [Self; 10] = [
        Self::App,
        Self::Hosts,
        Self::Tabs,
        Self::Panes,
        Self::Terminal,
        Self::Files,
        Self::Assist,
        Self::Desktop,
        Self::Editor,
        Self::Help,
    ];
    /// Its name, in English; the window translates it.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::App => "App",
            Self::Hosts => "Hosts",
            Self::Tabs => "Tabs",
            Self::Panes => "Panes",
            Self::Terminal => "Terminal",
            Self::Files => "Files",
            Self::Assist => "AI Assist",
            Self::Desktop => "Remote desktops",
            Self::Editor => "Documents",
            Self::Help => "Help window",
        }
    }
}

/// Something a key can do.
#[derive(Debug, PartialEq, Eq)]
pub struct Action {
    /// Never changes: it is what the kept changes name.
    pub id: &'static str,
    pub area: Area,
    /// Its name and what it does, in English; the window translates them.
    pub label: &'static str,
    pub description: &'static str,
    /// The default keys on each system; None for none (it can still be given some).
    pub windows: Option<&'static str>,
    pub linux: Option<&'static str>,
    pub scope: Scope,
}

impl Action {
    /// Its default keys on a system.
    #[must_use]
    pub fn default_on(&self, os: Platform) -> Option<Chord> {
        match os {
            Platform::Windows => self.windows,
            Platform::Linux => self.linux,
        }
        .and_then(Chord::parse)
    }
}

/// The same default keys on both systems.
macro_rules! act {
    ($id:literal, $area:ident, $scope:ident, $keys:expr, $label:literal, $description:literal) => {
        Action {
            id: $id,
            area: Area::$area,
            label: $label,
            description: $description,
            windows: $keys,
            linux: $keys,
            scope: Scope::$scope,
        }
    };
}

/// Every action a key can start, in the order the Keyboard shortcuts page shows them within their areas.
pub static ACTIONS: &[Action] = &[
    act!(
        "app.palette",
        App,
        Window,
        Some("Ctrl+K"),
        "Command palette",
        "Opens or closes the palette that finds hosts, pages and actions."
    ),
    act!("app.help", App, Window, Some("F1"), "Help", "Opens the help at the page about where you are."),
    act!("app.settings", App, Window, Some("Ctrl+,"), "Settings", "Opens Settings."),
    act!("app.hosts", App, Window, Some("Ctrl+Shift+H"), "Go to Hosts", "Opens the Hosts page."),
    act!("app.lock", App, Window, None, "Lock Shellglow", "Locks the vault and covers the windows."),
    act!("hosts.new", Hosts, Window, None, "New host", "Opens the editor for a new host."),
    act!(
        "hosts.import",
        Hosts,
        Window,
        None,
        "Import hosts",
        "Imports hosts from another program or a file."
    ),
    act!(
        "tabs.new",
        Tabs,
        Window,
        Some("Ctrl+T"),
        "New tab",
        "Opens a new tab that shows the hosts to connect to."
    ),
    act!(
        "tabs.local",
        Tabs,
        Window,
        Some("Ctrl+Shift+T"),
        "New local terminal",
        "Opens a terminal on this computer with your usual shell."
    ),
    act!("tabs.next", Tabs, Window, Some("Ctrl+Tab"), "Next tab", "Goes to the tab on the right."),
    act!(
        "tabs.previous",
        Tabs,
        Window,
        Some("Ctrl+Shift+Tab"),
        "Previous tab",
        "Goes to the tab on the left."
    ),
    act!("tabs.go_1", Tabs, Window, Some("Alt+1"), "Go to tab 1", "Goes to the first tab."),
    act!("tabs.go_2", Tabs, Window, Some("Alt+2"), "Go to tab 2", "Goes to the second tab."),
    act!("tabs.go_3", Tabs, Window, Some("Alt+3"), "Go to tab 3", "Goes to the third tab."),
    act!("tabs.go_4", Tabs, Window, Some("Alt+4"), "Go to tab 4", "Goes to the fourth tab."),
    act!("tabs.go_5", Tabs, Window, Some("Alt+5"), "Go to tab 5", "Goes to the fifth tab."),
    act!("tabs.go_6", Tabs, Window, Some("Alt+6"), "Go to tab 6", "Goes to the sixth tab."),
    act!("tabs.go_7", Tabs, Window, Some("Alt+7"), "Go to tab 7", "Goes to the seventh tab."),
    act!("tabs.go_8", Tabs, Window, Some("Alt+8"), "Go to tab 8", "Goes to the eighth tab."),
    act!("tabs.go_9", Tabs, Window, Some("Alt+9"), "Go to tab 9", "Goes to the ninth tab."),
    // What the tab's menu has, for the keys a terminal would otherwise take: no default.
    act!("tabs.rename", Tabs, Window, None, "Rename tab", "Gives the tab in front a new name."),
    act!("tabs.menu", Tabs, Window, None, "Tab menu", "Opens the menu of the tab in front."),
    act!(
        "tabs.save_workspace",
        Tabs,
        Terminals,
        None,
        "Save workspace",
        "Saves the open tabs and panes as a workspace."
    ),
    // In a new tab too, which shows the hosts: the window sees to that.
    act!("panes.close", Panes, Terminals, Some("Ctrl+Shift+W"), "Close pane", "Closes the pane you are in."),
    act!(
        "panes.split_right",
        Panes,
        Terminals,
        Some("Ctrl+Shift+D"),
        "Split right",
        "Splits the pane, with the new one on the right."
    ),
    act!(
        "panes.split_down",
        Panes,
        Terminals,
        Some("Ctrl+Shift+E"),
        "Split down",
        "Splits the pane, with the new one below."
    ),
    act!(
        "panes.left",
        Panes,
        Terminals,
        Some("Alt+Shift+Left"),
        "Pane on the left",
        "Moves to the pane on the left."
    ),
    act!(
        "panes.right",
        Panes,
        Terminals,
        Some("Alt+Shift+Right"),
        "Pane on the right",
        "Moves to the pane on the right."
    ),
    act!("panes.up", Panes, Terminals, Some("Alt+Shift+Up"), "Pane above", "Moves to the pane above."),
    act!("panes.down", Panes, Terminals, Some("Alt+Shift+Down"), "Pane below", "Moves to the pane below."),
    // Moving a pane's edge. Linux desktops keep Ctrl+Alt with the arrows, and Windows shells select words
    // with Ctrl+Shift and the arrows, so the two systems differ.
    Action {
        id: "panes.resize_left",
        area: Area::Panes,
        label: "Resize pane to the left",
        description: "Moves the pane's edge to the left.",
        windows: Some("Ctrl+Alt+Shift+Left"),
        linux: Some("Ctrl+Shift+Left"),
        scope: Scope::Terminals,
    },
    Action {
        id: "panes.resize_right",
        area: Area::Panes,
        label: "Resize pane to the right",
        description: "Moves the pane's edge to the right.",
        windows: Some("Ctrl+Alt+Shift+Right"),
        linux: Some("Ctrl+Shift+Right"),
        scope: Scope::Terminals,
    },
    Action {
        id: "panes.resize_up",
        area: Area::Panes,
        label: "Resize pane upwards",
        description: "Moves the pane's edge up.",
        windows: Some("Ctrl+Alt+Shift+Up"),
        linux: Some("Ctrl+Shift+Up"),
        scope: Scope::Terminals,
    },
    Action {
        id: "panes.resize_down",
        area: Area::Panes,
        label: "Resize pane downwards",
        description: "Moves the pane's edge down.",
        windows: Some("Ctrl+Alt+Shift+Down"),
        linux: Some("Ctrl+Shift+Down"),
        scope: Scope::Terminals,
    },
    act!("panes.bigger", Panes, Terminals, None, "Bigger pane", "Gives the pane you are in more room."),
    act!("panes.smaller", Panes, Terminals, None, "Smaller pane", "Gives the panes beside it more room."),
    act!("panes.even", Panes, Terminals, None, "Even out panes", "Gives the panes equal room again."),
    act!(
        "terminal.copy",
        Terminal,
        Terminal,
        Some("Ctrl+Shift+C"),
        "Copy",
        "Copies the text selected in the terminal."
    ),
    act!("terminal.paste", Terminal, Terminal, Some("Ctrl+Shift+V"), "Paste", "Pastes into the terminal."),
    act!(
        "terminal.paste_other",
        Terminal,
        Terminal,
        Some("Shift+Insert"),
        "Paste (second shortcut)",
        "Pastes into the terminal too, for those used to it."
    ),
    act!("terminal.find", Terminal, Terminals, Some("Ctrl+Shift+F"), "Find", "Finds text in this terminal."),
    act!(
        "terminal.suggest",
        Terminal,
        Terminal,
        Some("Ctrl+Space"),
        "Suggest earlier commands",
        "Lists commands you used before on this host."
    ),
    act!(
        "terminal.page_up",
        Terminal,
        Terminal,
        Some("Shift+PageUp"),
        "Scroll back",
        "Scrolls back by a screen."
    ),
    act!(
        "terminal.page_down",
        Terminal,
        Terminal,
        Some("Shift+PageDown"),
        "Scroll forward",
        "Scrolls forward by a screen."
    ),
    act!("terminal.bigger", Terminal, Window, Some("Ctrl+="), "Bigger text", "Makes terminal text bigger."),
    act!(
        "terminal.smaller",
        Terminal,
        Terminals,
        Some("Ctrl+-"),
        "Smaller text",
        "Makes terminal text smaller."
    ),
    act!(
        "files.open",
        Files,
        Terminals,
        None,
        "Files on this host",
        "Opens the files of the host of the terminal you are in."
    ),
    act!(
        "assist.toggle",
        Assist,
        Terminals,
        Some("Ctrl+Shift+I"),
        "Turn AI Assist on or off",
        "The same as the robot button in the terminal's toolbar."
    ),
    act!(
        "assist.accept",
        Assist,
        WhileShown,
        Some("Right"),
        "Take a suggestion",
        "Takes the whole suggestion while one shows. Otherwise the key goes to the terminal as usual."
    ),
    act!(
        "assist.accept_word",
        Assist,
        WhileShown,
        Some("Ctrl+Right"),
        "Take one word",
        "Takes the next word of a suggestion while one shows."
    ),
    act!(
        "assist.dismiss",
        Assist,
        WhileShown,
        Some("Esc"),
        "Close a remark",
        "Closes a remark while one shows. A click, or changing the line, closes it too."
    ),
    act!(
        "desktop.release_input",
        Desktop,
        Desktop,
        Some("Ctrl+Alt+Home"),
        "Give the keyboard back",
        "Takes the keyboard away from a remote desktop, so keys work in Shellglow again. A click on the desktop gives it back."
    ),
    act!(
        "desktop.fullscreen",
        Desktop,
        Desktop,
        Some("Ctrl+Alt+Enter"),
        "Full screen",
        "Shows the remote desktop over the whole screen, or brings the window back."
    ),
    act!(
        "desktop.ctrl_alt_del",
        Desktop,
        Desktop,
        Some("Ctrl+Alt+End"),
        "Send Ctrl+Alt+Del",
        "Sends Ctrl+Alt+Del to the remote computer. This computer never sees it."
    ),
    // A document in a tab. The ids are the editor's own, so its toolbar and these keys name one thing.
    act!("editor.save", Editor, Document, Some("Ctrl+S"), "Save", "Saves the document where its file is."),
    act!(
        "editor.save_as",
        Editor,
        Document,
        Some("Ctrl+Shift+S"),
        "Save as",
        "Saves the document under another name."
    ),
    act!(
        "editor.reload",
        Editor,
        Document,
        None,
        "Read again",
        "Reads the document's file again, as it is saved now."
    ),
    act!(
        "editor.find",
        Editor,
        Document,
        Some("Ctrl+F"),
        "Find in the document",
        "Finds text in the document."
    ),
    act!(
        "editor.replace",
        Editor,
        Document,
        Some("Ctrl+H"),
        "Replace",
        "Finds text in the document and replaces it."
    ),
    act!(
        "editor.go_to_line",
        Editor,
        Document,
        Some("Ctrl+G"),
        "Go to line",
        "Goes to a line of the document by its number."
    ),
    act!(
        "editor.word_wrap",
        Editor,
        Document,
        Some("Alt+Z"),
        "Word wrap",
        "Wraps lines that are wider than the pane, or stops wrapping them."
    ),
    act!(
        "editor.compare",
        Editor,
        Document,
        None,
        "Compare with what is saved",
        "Shows your changes beside the file as it is saved."
    ),
    act!(
        "editor.close",
        Editor,
        Document,
        Some("Ctrl+W"),
        "Close document",
        "Closes the document. It asks first when changes aren't saved."
    ),
    // A Lua script in a tab (ADR 0056). In any other document these do nothing.
    act!(
        "script.run",
        Editor,
        Document,
        Some("F5"),
        "Run script",
        "Runs the script in the tab, as the editor has it now."
    ),
    act!(
        "script.stop",
        Editor,
        Document,
        Some("Shift+F5"),
        "Stop script",
        "Stops the script that runs in the tab."
    ),
    act!("help.back", Help, Help, Some("Alt+Left"), "Back", "Goes back to the help page you saw before."),
    act!(
        "help.forward",
        Help,
        Help,
        Some("Alt+Right"),
        "Forward",
        "Goes forward again through the help pages."
    ),
];

/// An action by its id.
#[must_use]
pub fn action(id: &str) -> Option<&'static Action> {
    ACTIONS.iter().find(|a| a.id == id)
}

/// Why keys can't be given to an action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The system or the desktop takes them first.
    Reserved(Reserved),
    /// A key that types, pressed without Ctrl, Alt or the system key.
    Types,
}

impl Refusal {
    /// Why, in English; the window translates it.
    #[must_use]
    pub const fn why(self) -> &'static str {
        match self {
            Self::Reserved(r) => r.why(),
            Self::Types => "A key that types needs Ctrl or Alt with it.",
        }
    }
}

/// What giving keys to an action would mean, when it can be done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Check {
    /// The action that has these keys now.
    pub taken_by: Option<&'static Action>,
    /// Programs in a terminal rely on these keys: they would no longer reach them.
    pub from_terminal: bool,
}

/// Why a change wasn't made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// No action has that id.
    Unknown,
    /// The organisation decided this action's keys.
    Managed,
    Refused(Refusal),
    /// Another action has these keys, and replacing it wasn't asked for.
    Taken(&'static Action),
}

/// Every action's keys: the defaults of this system, with the person's changes and the organisation's.
#[derive(Clone, Debug)]
pub struct Shortcuts {
    os: Platform,
    /// By the action's place in [`ACTIONS`].
    defaults: Vec<Option<Chord>>,
    /// The person's changes; None takes an action's keys away.
    changes: BTreeMap<usize, Option<Chord>>,
    /// What the organisation decided: it wins, and can't be changed here.
    managed: BTreeMap<usize, Option<Chord>>,
    /// The actions whose default is the organisation's suggestion.
    recommended: BTreeSet<usize>,
    /// Which action each key now starts.
    by_chord: HashMap<Chord, usize>,
}

impl Shortcuts {
    /// The defaults of a system, unchanged.
    #[must_use]
    pub fn new(os: Platform) -> Self {
        let defaults = ACTIONS.iter().map(|a| a.default_on(os)).collect();
        let mut s = Self {
            os,
            defaults,
            changes: BTreeMap::new(),
            managed: BTreeMap::new(),
            recommended: BTreeSet::new(),
            by_chord: HashMap::new(),
        };
        s.index();
        s
    }

    /// The defaults with kept changes (`action=keys`, `action=` for none). What can't be used is skipped and
    /// said in the list that comes back.
    #[must_use]
    pub fn with_kept(os: Platform, kept: &[String]) -> (Self, Vec<String>) {
        let mut s = Self::new(os);
        let skipped = s.take_kept(kept);
        (s, skipped)
    }

    /// Put kept changes over the defaults; what can't be used comes back in a list.
    fn take_kept(&mut self, kept: &[String]) -> Vec<String> {
        let os = self.os;
        let mut skipped = Vec::new();
        for entry in kept {
            let Some((id, keys)) = entry.split_once('=') else {
                skipped.push(format!("\"{entry}\" is not action=keys; ignored"));
                continue;
            };
            let Some(at) = place(id.trim()) else {
                skipped.push(format!("unknown action \"{}\"; ignored", id.trim()));
                continue;
            };
            let chord = if keys.trim().is_empty() {
                None
            } else {
                match Chord::parse(keys) {
                    Some(c) => match c.reserved(os) {
                        Some(r) => {
                            skipped.push(format!("{}: {} ({}); ignored", id.trim(), keys.trim(), r.why()));
                            continue;
                        }
                        // As `check` refuses it: typing that key must never start an action.
                        None if c.types_alone() => {
                            skipped.push(format!(
                                "{}: {} types without a modifier; ignored",
                                id.trim(),
                                keys.trim()
                            ));
                            continue;
                        }
                        None => Some(c),
                    },
                    None => {
                        skipped.push(format!("{}: \"{}\" are not keys; ignored", id.trim(), keys.trim()));
                        continue;
                    }
                }
            };
            self.keep(at, chord);
        }
        self.index();
        skipped
    }

    /// The system it is for.
    #[must_use]
    pub const fn os(&self) -> Platform {
        self.os
    }

    /// The changes to keep: only those, each `action=keys`, by action id.
    #[must_use]
    pub fn kept(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .changes
            .iter()
            .filter_map(|(at, c)| {
                let a = ACTIONS.get(*at)?;
                Some(format!("{}={}", a.id, c.map(|c| c.to_string()).unwrap_or_default()))
            })
            .collect();
        out.sort();
        out
    }

    /// An action's keys now.
    #[must_use]
    pub fn keys(&self, id: &str) -> Option<Chord> {
        place(id).and_then(|at| self.keys_at(at))
    }
    fn keys_at(&self, at: usize) -> Option<Chord> {
        if let Some(c) = self.managed.get(&at) {
            return *c;
        }
        if let Some(c) = self.changes.get(&at) {
            return *c;
        }
        self.defaults.get(at).copied().flatten()
    }

    /// An action's default keys on this system.
    #[must_use]
    pub fn default_keys(&self, id: &str) -> Option<Chord> {
        place(id).and_then(|at| self.defaults.get(at).copied().flatten())
    }

    /// Whether the person changed an action's keys.
    #[must_use]
    pub fn changed(&self, id: &str) -> bool {
        place(id).is_some_and(|at| self.changes.contains_key(&at))
    }

    /// Whether the organisation decided an action's keys.
    #[must_use]
    pub fn managed(&self, id: &str) -> bool {
        place(id).is_some_and(|at| self.managed.contains_key(&at))
    }

    /// Whether the organisation suggested what an action starts with.
    #[must_use]
    pub fn recommended(&self, id: &str) -> bool {
        place(id).is_some_and(|at| self.recommended.contains(&at))
    }

    /// The action keys start, if any.
    #[must_use]
    pub fn action_for(&self, chord: Chord) -> Option<&'static Action> {
        self.by_chord.get(&chord).and_then(|at| ACTIONS.get(*at))
    }

    /// Whether keys a terminal's program relies on go on to it rather than starting `action`: they do unless
    /// someone bound them to it on purpose (a change, or the organisation's choice), not by default.
    #[must_use]
    pub fn leaves_to_terminal(&self, action: &Action, chord: Chord) -> bool {
        chord.reaches_programs()
            && place(action.id).is_none_or(|at| {
                !self.changes.contains_key(&at)
                    && !self.managed.contains_key(&at)
                    && !self.recommended.contains(&at)
            })
    }

    /// What giving `chord` to `id` would mean, or why it can't be done.
    ///
    /// # Errors
    /// The keys are kept by the system, or type without a modifier.
    pub fn check(&self, id: &str, chord: Chord) -> Result<Check, Refusal> {
        if let Some(r) = chord.reserved(self.os) {
            return Err(Refusal::Reserved(r));
        }
        if chord.types_alone() {
            return Err(Refusal::Types);
        }
        let taken_by = self.action_for(chord).filter(|a| a.id != id);
        // Asked only of what shows or of a document: a terminal's programs keep these keys either way.
        let contextual = action(id).is_some_and(|a| matches!(a.scope, Scope::WhileShown | Scope::Document));
        Ok(Check { taken_by, from_terminal: chord.reaches_programs() && !contextual })
    }

    /// Give `chord` to `id`. With `replace`, the action that had it is left with none; without, that is a
    /// problem: nothing is ever overwritten silently.
    ///
    /// # Errors
    /// The action is unknown or the organisation's, the keys can't be used, or another action has them.
    pub fn set(&mut self, id: &str, chord: Chord, replace: bool) -> Result<(), Problem> {
        let at = self.changeable(id)?;
        let check = self.check(id, chord).map_err(Problem::Refused)?;
        if let Some(other) = check.taken_by {
            if !replace {
                return Err(Problem::Taken(other));
            }
            self.take_from(other)?;
        }
        self.keep(at, Some(chord));
        self.index();
        Ok(())
    }

    /// Take an action's keys away.
    ///
    /// # Errors
    /// The action is unknown or the organisation's.
    pub fn unbind(&mut self, id: &str) -> Result<(), Problem> {
        let at = self.changeable(id)?;
        self.keep(at, None);
        self.index();
        Ok(())
    }

    /// Back to an action's default keys. When another action has them by now, `replace` leaves it with none;
    /// without it, that is a problem.
    ///
    /// # Errors
    /// The action is unknown or the organisation's, or another action has its default keys.
    pub fn reset(&mut self, id: &str, replace: bool) -> Result<(), Problem> {
        let at = self.changeable(id)?;
        if let Some(chord) = self.defaults.get(at).copied().flatten()
            && let Some(other) = self.action_for(chord).filter(|a| a.id != id)
        {
            if !replace {
                return Err(Problem::Taken(other));
            }
            self.take_from(other)?;
        }
        self.changes.remove(&at);
        self.index();
        Ok(())
    }

    /// Every action back to its default keys (what the organisation decided stays).
    pub fn reset_all(&mut self) {
        self.changes.clear();
        self.index();
    }

    /// Make the organisation's choice for an action: it wins over the person's.
    pub fn manage(&mut self, id: &str, chord: Option<Chord>) {
        if let Some(at) = place(id) {
            self.managed.insert(at, chord);
            self.index();
        }
    }

    /// Make the organisation's suggestion what an action starts with: the person's change wins over it, and
    /// [`Shortcuts::reset`] goes back to it.
    pub fn recommend(&mut self, id: &str, chord: Option<Chord>) {
        if let Some(at) = place(id)
            && let Some(default) = self.defaults.get_mut(at)
        {
            *default = chord;
            self.recommended.insert(at);
            self.index();
        }
    }

    fn changeable(&self, id: &str) -> Result<usize, Problem> {
        let at = place(id).ok_or(Problem::Unknown)?;
        if self.managed.contains_key(&at) {
            return Err(Problem::Managed);
        }
        Ok(at)
    }

    fn take_from(&mut self, other: &Action) -> Result<(), Problem> {
        let at = self.changeable(other.id)?;
        self.keep(at, None);
        Ok(())
    }

    /// A change, kept only when it differs from the default. Keys programs rely on are kept even then: given
    /// on purpose, they are taken from the terminal.
    fn keep(&mut self, at: usize, chord: Option<Chord>) {
        let default = self.defaults.get(at).copied().flatten();
        // A document's keys are never taken from a terminal: its default is no change, whatever the keys.
        let from_terminal = chord.is_some_and(|c| c.reaches_programs())
            && ACTIONS.get(at).is_none_or(|a| a.scope != Scope::Document);
        if chord == default && !from_terminal {
            self.changes.remove(&at);
        } else {
            self.changes.insert(at, chord);
        }
    }

    fn index(&mut self) {
        let mut by = HashMap::with_capacity(ACTIONS.len());
        for at in 0..ACTIONS.len() {
            if let Some(c) = self.keys_at(at) {
                // The organisation's first, then the person's, then the defaults: the first one wins.
                let rank = if self.managed.contains_key(&at) {
                    0
                } else if self.changes.contains_key(&at) {
                    1
                } else {
                    2
                };
                match by.get(&c) {
                    Some((r, _)) if *r <= rank => {}
                    _ => {
                        by.insert(c, (rank, at));
                    }
                }
            }
        }
        self.by_chord = by.into_iter().map(|(c, (_, at))| (c, at)).collect();
    }
}

fn place(id: &str) -> Option<usize> {
    ACTIONS.iter().position(|a| a.id == id)
}

/// The four Assist key settings of ADR 0032, kept so an organisation's policy for them still applies, with
/// the action each now stands for.
pub const ASSIST_KEYS: &[(&str, &str)] = &[
    ("ai_assist.accept_key", "assist.accept"),
    ("ai_assist.accept_word_key", "assist.accept_word"),
    ("ai_assist.dismiss_key", "assist.dismiss"),
    ("ai_assist.toggle_shortcut", "assist.toggle"),
];

/// The keys one of those settings' values names; the outer None when it names none Shellglow knows.
fn assist_keys(value: &str) -> Option<Option<Chord>> {
    let keys = match value {
        "none" => return Some(None),
        "right" => "Right",
        "end" => "End",
        "alt_right" => "Alt+Right",
        "ctrl_right" => "Ctrl+Right",
        "alt_f" => "Alt+F",
        "escape" => "Esc",
        "ctrl_shift_i" => "Ctrl+Shift+I",
        "ctrl_alt_i" => "Ctrl+Alt+I",
        _ => return None,
    };
    Chord::parse(keys).map(Some)
}

/// Every action's keys as the settings say: the kept changes, and what the organisation decided. What can't
/// be used is logged.
#[must_use]
pub fn from_settings(settings: &Settings, os: Platform) -> Shortcuts {
    let mut s = Shortcuts::new(os);
    // What is suggested comes first: a kept change is one from that, even when it is Shellglow's own default.
    for (key, id) in ASSIST_KEYS {
        let r = settings.get(key);
        if r.origin.is_recommended()
            && let Some(chord) = r.value.as_str().and_then(assist_keys)
        {
            s.recommend(id, chord);
        }
    }
    for line in s.take_kept(&settings.list(SETTING)) {
        crate::crash::note(&format!("{SETTING}: {line}"));
    }
    for (key, id) in ASSIST_KEYS {
        let r = settings.get(key);
        if r.origin == Origin::Default || r.origin.is_recommended() {
            continue;
        }
        let Some(chord) = r.value.as_str().and_then(assist_keys) else { continue };
        if r.locked {
            s.manage(id, chord);
        } else if !s.changed(id)
            && let Some(at) = place(id)
        {
            s.keep(at, chord);
            s.index();
        }
    }
    s
}

/// Keep `next` in the settings: only its changes. The older Assist key settings the person had are folded into
/// them, so they are dropped.
///
/// # Errors
/// The organisation manages the shortcuts, or the settings can't be written.
pub fn save(settings: &Settings, next: &Shortcuts) -> crate::Result<()> {
    if settings.get(SETTING).locked {
        return Err(crate::Error::Denied("your organisation manages this setting".into()));
    }
    let kept = next.kept();
    if kept.is_empty() {
        settings.reset(SETTING)?;
    } else {
        settings.set(SETTING, Value::List(kept))?;
    }
    for (key, _) in ASSIST_KEYS {
        if settings.own(key).is_some() {
            settings.reset(key)?;
        }
    }
    Ok(())
}

/// Recording new keys for an action: Esc cancels, a key alone with no other is waited past, anything else is
/// what was pressed, shown before it is saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recorder {
    pub action: &'static str,
    pub heard: Option<Chord>,
}

/// What a key pressed while recording did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heard {
    /// Esc: recording stops, nothing is saved.
    Cancelled,
    /// Only Ctrl, Alt, Shift or the system key so far.
    Waiting,
    Keys(Chord),
}

impl Recorder {
    /// Start recording for an action. None when there is no such action.
    #[must_use]
    pub fn start(id: &str) -> Option<Self> {
        action(id).map(|a| Self { action: a.id, heard: None })
    }
    /// A key pressed: None when it was only a modifier.
    pub fn hear(&mut self, chord: Option<Chord>) -> Heard {
        match chord {
            None => Heard::Waiting,
            Some(c) if c == Chord::plain(Key::Escape) => {
                self.heard = None;
                Heard::Cancelled
            }
            Some(c) => {
                self.heard = Some(c);
                Heard::Keys(c)
            }
        }
    }
    /// Save what was heard.
    ///
    /// # Errors
    /// Nothing was heard yet (`Problem::Unknown`), or as [`Shortcuts::set`].
    pub fn save(&self, shortcuts: &mut Shortcuts, replace: bool) -> Result<(), Problem> {
        let chord = self.heard.ok_or(Problem::Unknown)?;
        shortcuts.set(self.action, chord, replace)
    }
}

#[cfg(test)]
mod tests;
