// SPDX-License-Identifier: GPL-3.0-only
//! What the editor can do, by name: the standard actions, the ones an embedding application adds (Run script,
//! Validate, Upload…), their keys, icons and groups, and when each is available.
//!
//! Keys are written as ADR 0033 writes them (`Ctrl+Shift+K`), so the application's own shortcut registry can
//! take the editor's actions over. The keys that move the cursor (arrows, Home, End, Page Up and Down) are not
//! actions, as in every program.

use crate::editor::Editor;
use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

/// Ids of the standard actions.
pub mod ids {
    pub const NEW: &str = "editor.new";
    pub const OPEN: &str = "editor.open";
    pub const SAVE: &str = "editor.save";
    pub const SAVE_AS: &str = "editor.save_as";
    pub const RELOAD: &str = "editor.reload";
    pub const CLOSE: &str = "editor.close";
    pub const UNDO: &str = "editor.undo";
    pub const REDO: &str = "editor.redo";
    pub const CUT: &str = "editor.cut";
    pub const COPY: &str = "editor.copy";
    pub const PASTE: &str = "editor.paste";
    pub const SELECT_ALL: &str = "editor.select_all";
    pub const SELECT_LINE: &str = "editor.select_line";
    pub const SELECT_WORD: &str = "editor.select_word";
    pub const SELECT_NEXT: &str = "editor.select_next_occurrence";
    pub const SELECT_ALL_OCCURRENCES: &str = "editor.select_all_occurrences";
    pub const CURSOR_ABOVE: &str = "editor.add_cursor_above";
    pub const CURSOR_BELOW: &str = "editor.add_cursor_below";
    pub const DUPLICATE_LINE: &str = "editor.duplicate_line";
    pub const DELETE_LINE: &str = "editor.delete_line";
    pub const MOVE_LINE_UP: &str = "editor.move_line_up";
    pub const MOVE_LINE_DOWN: &str = "editor.move_line_down";
    pub const TOGGLE_COMMENT: &str = "editor.toggle_comment";
    pub const COMMENT: &str = "editor.comment";
    pub const UNCOMMENT: &str = "editor.uncomment";
    pub const INDENT: &str = "editor.indent";
    pub const OUTDENT: &str = "editor.outdent";
    pub const INDENT_TO_SPACES: &str = "editor.indent_to_spaces";
    pub const INDENT_TO_TABS: &str = "editor.indent_to_tabs";
    pub const TRIM_WHITESPACE: &str = "editor.trim_trailing_whitespace";
    pub const JUMP_BRACKET: &str = "editor.jump_to_bracket";
    pub const FIND: &str = "editor.find";
    pub const FIND_NEXT: &str = "editor.find_next";
    pub const FIND_PREV: &str = "editor.find_previous";
    pub const REPLACE: &str = "editor.replace";
    pub const GO_TO_LINE: &str = "editor.go_to_line";
    pub const WORD_WRAP: &str = "editor.word_wrap";
    pub const WHITESPACE: &str = "editor.show_whitespace";
    pub const FOLD: &str = "editor.fold";
    pub const UNFOLD: &str = "editor.unfold";
    pub const FOLD_ALL: &str = "editor.fold_all";
    pub const UNFOLD_ALL: &str = "editor.unfold_all";
    pub const COMPLETE: &str = "editor.complete";
    pub const SIGNATURE: &str = "editor.signature_help";
    pub const FORMAT: &str = "editor.format";
    pub const NEXT_PROBLEM: &str = "editor.next_problem";
    pub const PREV_PROBLEM: &str = "editor.previous_problem";
    pub const ZOOM_IN: &str = "editor.zoom_in";
    pub const ZOOM_OUT: &str = "editor.zoom_out";
    pub const ZOOM_RESET: &str = "editor.zoom_reset";
    pub const LANGUAGE: &str = "editor.language";
    pub const ENCODING: &str = "editor.encoding";
    pub const LINE_ENDING: &str = "editor.line_ending";
    pub const TOGGLE_PANEL: &str = "editor.toggle_panel";
    pub const HOVER: &str = "editor.hover";
    pub const DEFINITION: &str = "editor.go_to_definition";
    pub const TAB_FOCUS: &str = "editor.tab_moves_focus";
    /// Show the stored document beside this one. Not a standard action: an application that can do it
    /// registers it, and then a save that was refused offers it too. It comes as
    /// `SessionEvent::Action`, and changes nothing.
    pub const COMPARE: &str = "editor.compare";
}

/// A key with the modifiers held.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Chord {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub meta: bool,
    /// Upper case for letters (`K`), a name for the rest (`Enter`, `F3`, `Up`), as ADR 0033 names them.
    pub key: String,
}

impl Chord {
    pub fn new(key: &str) -> Self {
        Self { ctrl: false, alt: false, shift: false, meta: false, key: normalize_key(key) }
    }

    /// Parses `Ctrl+Shift+K`. `Super`, `Meta` and `Cmd` are the system key.
    pub fn parse(s: &str) -> Option<Self> {
        let mut c = Chord { ctrl: false, alt: false, shift: false, meta: false, key: String::new() };
        // A trailing `+` is the plus key itself.
        let (mods, key) = match s.trim().strip_suffix("++") {
            Some(m) => (m, "+"),
            None => match s.trim().rsplit_once('+') {
                Some((m, k)) => (m, k),
                None => ("", s.trim()),
            },
        };
        for m in mods.split('+').filter(|m| !m.trim().is_empty()) {
            match m.trim().to_ascii_lowercase().as_str() {
                "ctrl" | "control" => c.ctrl = true,
                "alt" | "option" => c.alt = true,
                "shift" => c.shift = true,
                "super" | "meta" | "cmd" | "win" => c.meta = true,
                _ => return None,
            }
        }
        c.key = normalize_key(key);
        if c.key.is_empty() { None } else { Some(c) }
    }
}

fn normalize_key(k: &str) -> String {
    let k = k.trim();
    let mut chars = k.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => c.to_uppercase().to_string(),
        _ => match k.to_ascii_lowercase().as_str() {
            "escape" => "Esc".into(),
            "return" => "Enter".into(),
            "pgup" | "pageup" => "PageUp".into(),
            "pgdn" | "pagedn" | "pagedown" => "PageDown".into(),
            "del" => "Delete".into(),
            "ins" => "Insert".into(),
            "spacebar" => "Space".into(),
            "plus" => "+".into(),
            lower => {
                let mut c = lower.chars();
                match c.next() {
                    Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                    None => String::new(),
                }
            }
        },
    }
}

impl fmt::Display for Chord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.ctrl {
            f.write_str("Ctrl+")?;
        }
        if self.alt {
            f.write_str("Alt+")?;
        }
        if self.shift {
            f.write_str("Shift+")?;
        }
        if self.meta {
            f.write_str("Super+")?;
        }
        f.write_str(&self.key)
    }
}

/// What an action can look at to decide whether it is available.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActionState {
    pub dirty: bool,
    pub read_only: bool,
    pub untitled: bool,
    pub has_selection: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub language: String,
    /// Flags the embedding application sets (`script-running`, `connected`…), read by its own actions.
    pub flags: Vec<String>,
}

impl ActionState {
    pub fn of(editor: &Editor, language: &str, flags: &[String]) -> Self {
        let d = editor.document();
        Self {
            dirty: d.is_dirty(),
            read_only: d.read_only().is_some(),
            untitled: d.is_untitled(),
            has_selection: !editor.selection().is_empty(),
            can_undo: d.can_undo(),
            can_redo: d.can_redo(),
            language: language.to_string(),
            flags: flags.to_vec(),
        }
    }

    pub fn flag(&self, name: &str) -> bool {
        self.flags.iter().any(|f| f == name)
    }
}

type Condition = Arc<dyn Fn(&ActionState) -> bool + Send + Sync>;

/// One action. Standard actions carry English labels that the window translates by id; an application's own
/// actions bring labels already in the person's language.
#[derive(Clone)]
pub struct Action {
    pub id: String,
    pub label: String,
    /// An icon name the window knows (`save`, `play`…).
    pub icon: Option<String>,
    pub tooltip: Option<String>,
    /// Actions with the same group sit together, with a gap between groups.
    pub group: String,
    /// Shown in the toolbar (others work by key or menu only).
    pub toolbar: bool,
    enabled: Condition,
    visible: Condition,
}

impl fmt::Debug for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Action")
            .field("id", &self.id)
            .field("group", &self.group)
            .field("toolbar", &self.toolbar)
            .finish()
    }
}

impl Action {
    pub fn new(id: impl Into<String>, label: impl Into<String>, group: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: None,
            tooltip: None,
            group: group.into(),
            toolbar: false,
            enabled: Arc::new(|_| true),
            visible: Arc::new(|_| true),
        }
    }

    pub fn icon(mut self, icon: &str) -> Self {
        self.icon = Some(icon.into());
        self
    }

    pub fn tooltip(mut self, t: impl Into<String>) -> Self {
        self.tooltip = Some(t.into());
        self
    }

    pub fn in_toolbar(mut self) -> Self {
        self.toolbar = true;
        self
    }

    pub fn enabled_when(mut self, f: impl Fn(&ActionState) -> bool + Send + Sync + 'static) -> Self {
        self.enabled = Arc::new(f);
        self
    }

    pub fn visible_when(mut self, f: impl Fn(&ActionState) -> bool + Send + Sync + 'static) -> Self {
        self.visible = Arc::new(f);
        self
    }
}

/// An action as the toolbar shows it now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolbarItem {
    pub id: String,
    pub label: String,
    pub icon: Option<String>,
    pub tooltip: Option<String>,
    pub shortcut: Option<String>,
    pub enabled: bool,
    /// The first item of its group, after another group.
    pub starts_group: bool,
}

/// Every action and its keys.
#[derive(Clone, Debug, Default)]
pub struct ActionRegistry {
    actions: Vec<Action>,
    keys: HashMap<Chord, String>,
    shown: HashMap<String, Chord>,
}

impl ActionRegistry {
    /// The standard actions with their default keys.
    pub fn standard() -> Self {
        let mut r = Self::default();
        let editable = |s: &ActionState| !s.read_only;
        for (id, label, icon, group, toolbar) in [
            (ids::NEW, "New", "new", "file", true),
            (ids::OPEN, "Open", "open", "file", true),
            (ids::SAVE, "Save", "save", "file", true),
            (ids::SAVE_AS, "Save as", "save-as", "file", true),
            (ids::RELOAD, "Reload", "reload", "file", true),
            (ids::CLOSE, "Close", "close", "file", false),
            (ids::UNDO, "Undo", "undo", "edit", true),
            (ids::REDO, "Redo", "redo", "edit", true),
            (ids::FIND, "Find", "find", "find", true),
            (ids::REPLACE, "Replace", "replace", "find", true),
            (ids::GO_TO_LINE, "Go to line", "goto", "find", true),
            (ids::WORD_WRAP, "Word wrap", "wrap", "view", true),
            (ids::LANGUAGE, "Language", "", "view", false),
            (ids::ENCODING, "Encoding", "", "view", false),
            (ids::LINE_ENDING, "Line ending", "", "view", false),
            (ids::FORMAT, "Format document", "format", "code", false),
        ] {
            let mut a = Action::new(id, label, group);
            if !icon.is_empty() {
                a = a.icon(icon);
            }
            if toolbar {
                a = a.in_toolbar();
            }
            a = match id {
                // Never saved, it may be saved even while empty.
                ids::SAVE => a.enabled_when(|s| (s.dirty || s.untitled) && !s.read_only),
                ids::UNDO => a.enabled_when(|s| s.can_undo),
                ids::REDO => a.enabled_when(|s| s.can_redo),
                ids::RELOAD => a.enabled_when(|s| !s.untitled),
                ids::REPLACE | ids::FORMAT => a.enabled_when(editable),
                _ => a,
            };
            r.actions.push(a);
        }
        for (id, label) in [
            (ids::CUT, "Cut"),
            (ids::COPY, "Copy"),
            (ids::PASTE, "Paste"),
            (ids::SELECT_ALL, "Select all"),
            (ids::SELECT_LINE, "Select line"),
            (ids::SELECT_WORD, "Select word"),
            (ids::SELECT_NEXT, "Select next occurrence"),
            (ids::SELECT_ALL_OCCURRENCES, "Select all occurrences"),
            (ids::CURSOR_ABOVE, "Add cursor above"),
            (ids::CURSOR_BELOW, "Add cursor below"),
            (ids::DUPLICATE_LINE, "Duplicate line"),
            (ids::DELETE_LINE, "Delete line"),
            (ids::MOVE_LINE_UP, "Move line up"),
            (ids::MOVE_LINE_DOWN, "Move line down"),
            (ids::TOGGLE_COMMENT, "Toggle comment"),
            (ids::COMMENT, "Comment selection"),
            (ids::UNCOMMENT, "Uncomment selection"),
            (ids::INDENT, "Indent"),
            (ids::OUTDENT, "Outdent"),
            (ids::INDENT_TO_SPACES, "Convert indentation to spaces"),
            (ids::INDENT_TO_TABS, "Convert indentation to tabs"),
            (ids::TRIM_WHITESPACE, "Trim trailing whitespace"),
            (ids::JUMP_BRACKET, "Go to matching bracket"),
            (ids::FIND_NEXT, "Find next"),
            (ids::FIND_PREV, "Find previous"),
            (ids::WHITESPACE, "Show whitespace"),
            (ids::FOLD, "Fold"),
            (ids::UNFOLD, "Unfold"),
            (ids::FOLD_ALL, "Fold all"),
            (ids::UNFOLD_ALL, "Unfold all"),
            (ids::COMPLETE, "Show suggestions"),
            (ids::SIGNATURE, "Show parameters"),
            (ids::NEXT_PROBLEM, "Next problem"),
            (ids::PREV_PROBLEM, "Previous problem"),
            (ids::ZOOM_IN, "Zoom in"),
            (ids::ZOOM_OUT, "Zoom out"),
            (ids::ZOOM_RESET, "Reset zoom"),
            (ids::TOGGLE_PANEL, "Show or hide the panel"),
            (ids::HOVER, "Show information"),
            (ids::DEFINITION, "Go to definition"),
            (ids::TAB_FOCUS, "Tab moves between controls"),
        ] {
            r.actions.push(Action::new(id, label, "commands"));
        }
        for (keys, id) in DEFAULT_KEYS {
            if let Some(c) = Chord::parse(keys) {
                r.shown.entry((*id).to_string()).or_insert_with(|| c.clone());
                r.keys.insert(c, (*id).to_string());
            }
        }
        r
    }

    /// Adds an action, or replaces the one with the same id.
    pub fn register(&mut self, action: Action, shortcut: Option<&str>) {
        let id = action.id.clone();
        match self.actions.iter_mut().find(|a| a.id == id) {
            Some(a) => *a = action,
            None => self.actions.push(action),
        }
        if let Some(k) = shortcut {
            self.set_shortcut(&id, Chord::parse(k));
        }
    }

    pub fn unregister(&mut self, id: &str) {
        self.actions.retain(|a| a.id != id);
        self.set_shortcut(id, None);
    }

    /// Gives an action a key (taking it from whichever action had it) or none.
    pub fn set_shortcut(&mut self, id: &str, chord: Option<Chord>) {
        self.keys.retain(|_, v| v != id);
        self.shown.remove(id);
        if let Some(c) = chord {
            if let Some(old) = self.keys.insert(c.clone(), id.to_string())
                && self.shown.get(&old) == Some(&c)
            {
                self.shown.remove(&old);
            }
            self.shown.insert(id.to_string(), c);
        }
    }

    /// Takes a key away from whichever action has it: the application uses that key for something of its
    /// own. The action keeps its other keys, and the first of them in order is the one shown for it.
    pub fn release(&mut self, chord: &Chord) {
        let Some(id) = self.keys.remove(chord) else { return };
        if self.shown.get(&id) != Some(chord) {
            return;
        }
        let mut left: Vec<&Chord> = self.keys.iter().filter(|(_, v)| **v == id).map(|(c, _)| c).collect();
        left.sort_by_key(|c| c.to_string());
        match left.first() {
            Some(next) => {
                let next = (*next).clone();
                self.shown.insert(id, next);
            }
            None => {
                self.shown.remove(&id);
            }
        }
    }

    pub fn actions(&self) -> &[Action] {
        &self.actions
    }

    pub fn get(&self, id: &str) -> Option<&Action> {
        self.actions.iter().find(|a| a.id == id)
    }

    /// Shows or hides an action in the toolbar.
    pub fn set_in_toolbar(&mut self, id: &str, shown: bool) {
        if let Some(a) = self.actions.iter_mut().find(|a| a.id == id) {
            a.toolbar = shown;
        }
    }

    /// The action a key starts.
    pub fn action_for(&self, chord: &Chord) -> Option<&str> {
        self.keys.get(chord).map(String::as_str)
    }

    pub fn shortcut_of(&self, id: &str) -> Option<&Chord> {
        self.shown.get(id)
    }

    pub fn is_enabled(&self, id: &str, state: &ActionState) -> bool {
        self.get(id).is_none_or(|a| (a.visible)(state) && (a.enabled)(state))
    }

    /// The toolbar as it is now: visible actions, groups in the order they first appear.
    pub fn toolbar(&self, state: &ActionState) -> Vec<ToolbarItem> {
        let mut groups: Vec<&str> = Vec::new();
        for a in self.actions.iter().filter(|a| a.toolbar) {
            if !groups.contains(&a.group.as_str()) {
                groups.push(&a.group);
            }
        }
        let mut out: Vec<ToolbarItem> = Vec::new();
        for g in groups {
            let mut first = true;
            for a in self.actions.iter().filter(|a| a.toolbar && a.group == g && (a.visible)(state)) {
                out.push(ToolbarItem {
                    id: a.id.clone(),
                    label: a.label.clone(),
                    icon: a.icon.clone(),
                    tooltip: a.tooltip.clone(),
                    shortcut: self.shown.get(&a.id).map(Chord::to_string),
                    enabled: (a.enabled)(state),
                    starts_group: first && !out.is_empty(),
                });
                first = false;
            }
        }
        out
    }
}

/// Default keys: what people expect from code editors, and the window's own text keys.
const DEFAULT_KEYS: &[(&str, &str)] = &[
    ("Ctrl+N", ids::NEW),
    ("Ctrl+O", ids::OPEN),
    ("Ctrl+S", ids::SAVE),
    ("Ctrl+Shift+S", ids::SAVE_AS),
    ("Ctrl+W", ids::CLOSE),
    ("Ctrl+Z", ids::UNDO),
    ("Ctrl+Y", ids::REDO),
    ("Ctrl+Shift+Z", ids::REDO),
    ("Ctrl+X", ids::CUT),
    ("Shift+Delete", ids::CUT),
    ("Ctrl+C", ids::COPY),
    ("Ctrl+Insert", ids::COPY),
    ("Ctrl+V", ids::PASTE),
    ("Shift+Insert", ids::PASTE),
    ("Ctrl+A", ids::SELECT_ALL),
    ("Ctrl+L", ids::SELECT_LINE),
    ("Ctrl+D", ids::SELECT_NEXT),
    ("Ctrl+Shift+L", ids::SELECT_ALL_OCCURRENCES),
    ("Ctrl+Alt+Up", ids::CURSOR_ABOVE),
    ("Ctrl+Alt+Down", ids::CURSOR_BELOW),
    ("Alt+Shift+Down", ids::DUPLICATE_LINE),
    ("Ctrl+Shift+K", ids::DELETE_LINE),
    ("Alt+Up", ids::MOVE_LINE_UP),
    ("Alt+Down", ids::MOVE_LINE_DOWN),
    ("Ctrl+/", ids::TOGGLE_COMMENT),
    ("Ctrl+]", ids::INDENT),
    ("Ctrl+[", ids::OUTDENT),
    ("Ctrl+Shift+\\", ids::JUMP_BRACKET),
    ("Ctrl+F", ids::FIND),
    ("F3", ids::FIND_NEXT),
    ("Shift+F3", ids::FIND_PREV),
    ("Ctrl+H", ids::REPLACE),
    ("Ctrl+G", ids::GO_TO_LINE),
    ("Alt+Z", ids::WORD_WRAP),
    ("Ctrl+Shift+[", ids::FOLD),
    ("Ctrl+Shift+]", ids::UNFOLD),
    ("Ctrl+Space", ids::COMPLETE),
    ("Ctrl+Shift+Space", ids::SIGNATURE),
    ("Alt+Shift+F", ids::FORMAT),
    ("F8", ids::NEXT_PROBLEM),
    ("Shift+F8", ids::PREV_PROBLEM),
    ("Ctrl++", ids::ZOOM_IN),
    ("Ctrl+=", ids::ZOOM_IN),
    ("Ctrl+-", ids::ZOOM_OUT),
    ("Ctrl+0", ids::ZOOM_RESET),
    ("Ctrl+J", ids::TOGGLE_PANEL),
    ("Ctrl+Shift+I", ids::HOVER),
    ("F12", ids::DEFINITION),
    ("Ctrl+M", ids::TAB_FOCUS),
];

/// Runs an editing action on the engine. `None` when the action isn't an editing one (saving, finding,
/// opening: the window does those); otherwise whether it did anything.
pub fn run_editing(e: &mut Editor, id: &str) -> Option<bool> {
    use crate::config::ShowWhitespace;
    use crate::editor::Movement;
    Some(match id {
        ids::UNDO => e.undo(),
        ids::REDO => e.redo(),
        ids::SELECT_ALL => {
            e.select_all();
            true
        }
        ids::SELECT_LINE => {
            e.select_line();
            true
        }
        ids::SELECT_WORD => {
            e.select_word();
            true
        }
        ids::SELECT_NEXT => {
            e.select_next_occurrence();
            true
        }
        ids::SELECT_ALL_OCCURRENCES => {
            e.select_all_occurrences(10_000);
            true
        }
        ids::CURSOR_ABOVE => {
            e.add_cursor_vertical(false);
            true
        }
        ids::CURSOR_BELOW => {
            e.add_cursor_vertical(true);
            true
        }
        ids::DUPLICATE_LINE => e.duplicate_lines(),
        ids::DELETE_LINE => e.delete_lines(),
        ids::MOVE_LINE_UP => e.move_lines(false),
        ids::MOVE_LINE_DOWN => e.move_lines(true),
        ids::TOGGLE_COMMENT => e.toggle_comment(),
        ids::COMMENT => e.set_line_comments(true),
        ids::UNCOMMENT => e.set_line_comments(false),
        ids::INDENT => e.indent(),
        ids::OUTDENT => e.outdent(),
        ids::INDENT_TO_SPACES => e.convert_indentation(true),
        ids::INDENT_TO_TABS => e.convert_indentation(false),
        ids::TRIM_WHITESPACE => e.trim_trailing_whitespace(),
        ids::JUMP_BRACKET => {
            e.move_cursors(Movement::Bracket, false);
            true
        }
        ids::WORD_WRAP => {
            e.config.word_wrap = !e.config.word_wrap;
            true
        }
        ids::WHITESPACE => {
            e.config.show_whitespace = match e.config.show_whitespace {
                ShowWhitespace::All => ShowWhitespace::None,
                _ => ShowWhitespace::All,
            };
            true
        }
        ids::FOLD | ids::UNFOLD => {
            let line = e.text().line_of(e.selection().primary().head);
            let folded = e.folds().is_folded(line);
            (folded == (id == ids::UNFOLD)) && e.toggle_fold(line)
        }
        ids::FOLD_ALL => {
            e.fold_all();
            true
        }
        ids::UNFOLD_ALL => {
            e.unfold_all();
            true
        }
        ids::ZOOM_IN => {
            e.config.zoom_in();
            true
        }
        ids::ZOOM_OUT => {
            e.config.zoom_out();
            true
        }
        ids::ZOOM_RESET => {
            e.config.zoom = 1.0;
            true
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::EditorConfig;
    use crate::document::Document;

    #[test]
    fn chords_round_trip() {
        for s in ["Ctrl+Shift+K", "F3", "Alt+Up", "Ctrl++", "Super+Enter", "Shift+PageUp", "PageDown"] {
            assert_eq!(Chord::parse(s).expect(s).to_string(), s);
        }
        assert_eq!(Chord::parse("ctrl+pgdn").expect("pgdn").key, "PageDown");
        assert!(Chord::parse("Hyper+K").is_none());
    }

    #[test]
    fn default_keys_have_actions() {
        let r = ActionRegistry::standard();
        for (k, id) in DEFAULT_KEYS {
            let c = Chord::parse(k).expect(k);
            assert_eq!(r.action_for(&c), Some(*id));
            assert!(r.get(id).is_some(), "{id} is registered");
        }
        assert_eq!(r.shortcut_of(ids::REDO).map(|c| c.to_string()).as_deref(), Some("Ctrl+Y"));
    }

    #[test]
    fn embedding_apps_add_actions() {
        let mut r = ActionRegistry::standard();
        let run = Action::new("app.run", "Run script", "script")
            .icon("play")
            .in_toolbar()
            .visible_when(|s| s.language == "lua")
            .enabled_when(|s| !s.flag("running"));
        r.register(run, Some("F5"));
        // A key the application keeps for itself goes from the action that had it, and only that key.
        let (y, z) = (Chord::parse("Ctrl+Y"), Chord::parse("Ctrl+Shift+Z"));
        if let (Some(y), Some(z)) = (y, z) {
            r.release(&y);
            assert_eq!(r.action_for(&y), None);
            assert_eq!(r.action_for(&z), Some(ids::REDO));
            assert_eq!(r.shortcut_of(ids::REDO), Some(&z), "the key it has left is the one shown");
            r.release(&z);
            assert_eq!(r.shortcut_of(ids::REDO), None);
            r.release(&z);
        }
        let e = Editor::new(Document::from_text("a.lua", "x"), EditorConfig::default());
        let st = ActionState::of(&e, "lua", &[]);
        let bar = r.toolbar(&st);
        let item = bar.iter().find(|i| i.id == "app.run").expect("shown");
        assert!(item.enabled && item.starts_group);
        assert_eq!(item.shortcut.as_deref(), Some("F5"));
        let running = ActionState::of(&e, "lua", &["running".into()]);
        assert!(!r.toolbar(&running).iter().any(|i| i.id == "app.run" && i.enabled));
        assert!(r.toolbar(&ActionState::of(&e, "json", &[])).iter().all(|i| i.id != "app.run"));
    }

    #[test]
    fn editing_actions_run() {
        let mut e = Editor::new(Document::from_text("a", "x\ny"), EditorConfig::default());
        assert_eq!(run_editing(&mut e, ids::DUPLICATE_LINE), Some(true));
        assert_eq!(e.text().to_string(), "x\nx\ny");
        assert_eq!(run_editing(&mut e, ids::SAVE), None);
    }
}
