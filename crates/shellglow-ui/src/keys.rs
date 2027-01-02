// SPDX-License-Identifier: GPL-3.0-only
//! Keys (ADR 0033): what keys pressed in a window start, read from the one list of actions in
//! `shellglow_core::shortcuts`, and the Keyboard shortcuts page of Settings where they are changed. No other place
//! decides what a key does; the keys that move round a list or a dialog (arrows, Tab, Enter, Esc) are the
//! system's conventions, not shortcuts.

use crate::ShortcutRow;
use crate::ui::{Ui, model};
use shellglow_core::engine::ShortcutChange;
use shellglow_core::shortcuts::{
    self, ACTIONS, Action, Area, Chord, Heard, Key, Problem, Recorder, Scope, Shortcuts,
};
use shellglow_core::workspace::Toward;
use slint::ComponentHandle;
use std::rc::Rc;

/// Whether keys follow the Mac: Command is the app's modifier and Control the terminal's.
pub const MAC: bool = cfg!(target_os = "macos");

/// Whether the windows give the system's app menu (About, Settings, Quit): on a Mac, where macOS draws it in its
/// own menu bar. The windows' tests run without it: their stand-in for a screen would draw it inside the window.
pub const APP_MENU: bool = MAC && !cfg!(test);

/// What the modifiers of a key typed into a terminal mean there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TermMods {
    /// The terminal's own Ctrl, which makes control characters (Ctrl+C).
    pub ctrl: bool,
    /// Command on a Mac: the app's (copy, paste, shortcuts), never typed into the session.
    pub command: bool,
}

/// The toolkit gives Command as Ctrl and Control as Meta on a Mac, as Qt does, so that the app's shortcuts are
/// Command ones there. A terminal wants the key marked Control as its Ctrl, and Command for the app; elsewhere Ctrl
/// is Ctrl, and Meta (the Windows or Super key) is the system's.
#[must_use]
pub const fn terminal_mods(mac: bool, ctrl: bool, meta: bool) -> TermMods {
    if mac { TermMods { ctrl: meta, command: ctrl } } else { TermMods { ctrl, command: false } }
}

/// Keys as macOS writes them: its symbols for Control, Option, Shift and Command, in that order, then the key,
/// with nothing between (`⇧⌘K`). The toolkit's Ctrl is Command there and its Meta is Control. `key` is the key's
/// word, already in the person's language; empty while only modifiers are held.
#[must_use]
pub fn mac_written(chord: &Chord, key: &str) -> String {
    let mut out = String::new();
    for (held, symbol) in [(chord.meta, '⌃'), (chord.alt, '⌥'), (chord.shift, '⇧'), (chord.ctrl, '⌘')]
    {
        if held {
            out.push(symbol);
        }
    }
    out.push_str(key);
    out
}

/// What a window says was pressed, as keys. None for a key that only goes with others (Shift, Ctrl, the system
/// key...) or one shortcuts never use.
pub fn chord_of(text: &str, ctrl: bool, alt: bool, shift: bool, meta: bool) -> Option<Chord> {
    use slint::platform::Key as K;
    let mut chars = text.chars();
    let c = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    let mut shift = shift;
    let fkeys = [
        K::F1,
        K::F2,
        K::F3,
        K::F4,
        K::F5,
        K::F6,
        K::F7,
        K::F8,
        K::F9,
        K::F10,
        K::F11,
        K::F12,
        K::F13,
        K::F14,
        K::F15,
        K::F16,
        K::F17,
        K::F18,
        K::F19,
        K::F20,
        K::F21,
        K::F22,
        K::F23,
        K::F24,
    ];
    let named = [
        (K::Return, Key::Enter),
        (K::Tab, Key::Tab),
        (K::Space, Key::Space),
        (K::Backspace, Key::Backspace),
        (K::Escape, Key::Escape),
        (K::Insert, Key::Insert),
        (K::Delete, Key::Delete),
        (K::Home, Key::Home),
        (K::End, Key::End),
        (K::PageUp, Key::PageUp),
        (K::PageDown, Key::PageDown),
        (K::UpArrow, Key::Up),
        (K::DownArrow, Key::Down),
        (K::LeftArrow, Key::Left),
        (K::RightArrow, Key::Right),
        (K::SysReq, Key::PrintScreen),
    ];
    let key = if c == char::from(K::Backtab) {
        // Shift+Tab, as some systems say it.
        shift = true;
        Key::Tab
    } else if let Some(n) = fkeys.iter().position(|k| char::from(*k) == c) {
        Key::F(u8::try_from(n + 1).ok()?)
    } else if let Some((_, k)) = named.iter().find(|(k, _)| char::from(*k) == c) {
        *k
    } else if c.is_control() || ('\u{F700}'..='\u{F8FF}').contains(&c) {
        // Shift, Ctrl, Alt, the system key, Caps Lock, Menu, Pause...
        return None;
    } else {
        Key::Char(c.to_ascii_uppercase())
    };
    Some(Chord { ctrl, alt, shift, meta, key })
}

/// The modifier a key is, when it is one, as (ctrl, alt, shift, meta).
fn modifier_of(text: &str) -> (bool, bool, bool, bool) {
    use slint::platform::Key as K;
    let is = |keys: &[K]| keys.iter().any(|k| text.chars().eq(std::iter::once(char::from(*k))));
    (
        is(&[K::Control, K::ControlR]),
        is(&[K::Alt, K::AltGr]),
        is(&[K::Shift, K::ShiftR]),
        is(&[K::Meta, K::MetaR]),
    )
}

/// The action keys start where they were pressed, if any: on `page`, with a terminal having the keyboard or not.
/// Keys a terminal's programs rely on go on to it unless someone bound them on purpose (ADR 0033 §5).
pub fn action_here(keys: &Shortcuts, chord: Chord, page: &str, in_terminal: bool) -> Option<&'static Action> {
    let mut action = keys.action_for(chord);
    // Ctrl and the plus key is Ctrl+= on most keyboards, with or without Shift.
    if action.is_none() && chord.key == Key::Char('+') {
        action = keys.action_for(Chord { shift: false, key: Key::Char('='), ..chord });
    }
    let action = action?;
    let here = match action.scope {
        Scope::Window => true,
        Scope::Terminals => page == "terminal",
        // The terminal asks for its own, the help window for its own; Assist's only while something shows.
        // A remote desktop's and a document's too: asked of the pane that shows it.
        Scope::Terminal | Scope::WhileShown | Scope::Help | Scope::Desktop | Scope::Document => false,
    };
    (here && !(in_terminal && keys.leaves_to_terminal(action, chord))).then_some(action)
}

/// Keys that move through text or mark it: the arrows, Home, End and the page keys, alone or with Ctrl and
/// Shift. Where text is typed they are the text's, whatever else has them by default.
pub fn moves_in_text(chord: Chord) -> bool {
    !chord.alt
        && !chord.meta
        && matches!(
            chord.key,
            Key::Left | Key::Right | Key::Up | Key::Down | Key::Home | Key::End | Key::PageUp | Key::PageDown
        )
}

/// The terminal's own action for keys pressed in it, if any.
pub fn terminal_action(keys: &Shortcuts, chord: Chord) -> Option<&'static Action> {
    keys.action_for(chord).filter(|a| a.scope == Scope::Terminal)
}

/// The help window's own action for keys pressed in it, if any.
pub fn help_action(keys: &Shortcuts, chord: Chord) -> Option<&'static Action> {
    keys.action_for(chord).filter(|a| a.scope == Scope::Help)
}

/// Which of the help window's actions keys start: `help.back`, `help.forward` or nothing.
pub fn help_chord(
    keys: &Shortcuts,
    text: &str,
    ctrl: bool,
    alt: bool,
    shift: bool,
    meta: bool,
) -> &'static str {
    chord_of(text, ctrl, alt, shift, meta).and_then(|c| help_action(keys, c)).map_or("", |a| a.id)
}

impl Ui {
    // ---- words ----

    /// A key's or an action's words in the person's language.
    pub(crate) fn key_word(&self, text: &str) -> String {
        self.app.global::<crate::KeyWords>().invoke_say(text.into()).into()
    }
    /// Keys as a person reads them (`Ctrl+Shift+C`), in their language; empty for none.
    pub fn keys_text(&self, chord: Option<Chord>) -> String {
        let os = self.core.shortcuts().os();
        chord
            .map(|c| {
                if MAC {
                    return mac_written(&c, &self.key_word(&c.key.shown()));
                }
                c.parts(os).iter().map(|p| self.key_word(p)).collect::<Vec<_>>().join("+")
            })
            .unwrap_or_default()
    }
    /// An action's keys now, as a person reads them; empty for none.
    pub fn keys_of(&self, id: &str) -> String {
        self.keys_text(self.core.shortcuts().keys(id))
    }
    /// The keys shown beside buttons and in tips, after the keys changed.
    pub fn show_key_hints(&self) {
        let (palette, help) = (self.keys_of("app.palette"), self.keys_of("app.help"));
        let release = self.keys_of("desktop.release_input");
        let put = |a: crate::Api<'_>| {
            a.set_palette_keys(palette.as_str().into());
            a.set_help_keys(help.as_str().into());
            a.set_desk_release_keys(release.as_str().into());
        };
        put(self.app.global::<crate::Api>());
        for w in self.wins.borrow().values() {
            put(w.global::<crate::Api>());
        }
        if let Some(v) = self.help.borrow().as_ref() {
            v.window.set_back_keys(self.keys_of("help.back").into());
            v.window.set_forward_keys(self.keys_of("help.forward").into());
        }
        // The documents that are open go by the new keys too, and say them in their toolbars.
        self.rebind_documents();
    }

    // ---- keys pressed ----

    /// A terminal pane took or lost the keyboard.
    pub fn typing_in(&self, id: &str, on: bool) {
        let mut st = self.state.borrow_mut();
        if on {
            st.typing_in = Some(id.to_string());
        } else if st.typing_in.as_deref() == Some(id) {
            st.typing_in = None;
        }
    }

    /// Keys pressed anywhere in a window, before what has the keyboard sees them. True when they started an action.
    pub fn shortcut(self: &Rc<Self>, text: &str, ctrl: bool, alt: bool, shift: bool, meta: bool) -> bool {
        let Some(chord) = chord_of(text, ctrl, alt, shift, meta) else { return false };
        let keys = self.core.shortcuts();
        // Help on what is in view, even on the lock screen: it is only words.
        if self.is_locked() {
            return keys.action_for(chord).is_some_and(|a| a.id == "app.help") && self.run_action("app.help");
        }
        // Keys being recorded are only that.
        if self.state.borrow().recorder.is_some() {
            return false;
        }
        // Over everything else: only what closes the palette, and what goes over it.
        if self.api().get_palette_open() {
            let over = |id: &str| matches!(id, "app.palette" | "app.help" | "app.lock");
            return keys.action_for(chord).is_some_and(|a| over(a.id) && self.run_action(a.id));
        }
        // What keeps every key while it has the keyboard (a remote desktop) leaves the app only the
        // shortcuts that are its own: the rest are typed there.
        let typing = self.content_typing();
        let own = |c: &Rc<dyn crate::content::Content>| {
            keys.action_for(chord).is_some_and(|a| {
                matches!(a.scope, Scope::Desktop | Scope::Document) && c.shortcut(self, a.id)
            })
        };
        if let Some(c) = typing.as_ref().filter(|c| c.captures_keys()) {
            return own(c);
        }
        let in_terminal = typing.is_none() && self.state.borrow().typing_in.is_some();
        let page = self.api().get_page();
        // What the keys are pressed in: the content with the keyboard, or the one in front on this page (its
        // own shortcuts work while it only shows, too).
        let here = typing.clone().or_else(|| {
            (page == "terminal").then(|| self.active().and_then(|id| self.content(&id))).flatten()
        });
        let start = action_here(&keys, chord, &page, in_terminal).or_else(|| {
            // A new tab shows the hosts. Closing it is all that works there of what the Terminals page has.
            (page == "hosts" && self.new_tab_in_front())
                .then(|| action_here(&keys, chord, "terminal", in_terminal))
                .flatten()
                .filter(|a| a.id == "panes.close")
        });
        match start {
            Some(a) => {
                if let Some(c) = &here {
                    // Where text is typed, the keys that move through it stay the text's, unless the person
                    // gave them to this action on purpose.
                    let on_purpose = keys.changed(a.id) || keys.managed(a.id);
                    if c.takes_text() && moves_in_text(chord) && !on_purpose {
                        return false;
                    }
                    // It is asked first: an action may mean something of its own there (finding, in a
                    // document, is finding in the document).
                    if c.shortcut(self, a.id) {
                        return true;
                    }
                }
                self.run_action(a.id)
            }
            None => here.is_some_and(|c| own(&c)),
        }
    }

    /// Do what an action does. False when there was nothing for it to do, so the keys go on.
    pub fn run_action(self: &Rc<Self>, id: &str) -> bool {
        match id {
            "app.palette" => self.in_main(|| {
                let a = self.api();
                let open = !a.get_palette_open();
                a.set_palette_open(open);
                if open {
                    self.palette_search("");
                }
            }),
            "app.help" => self.help_open(),
            "app.settings" => self.go("settings"),
            "app.hosts" => self.go("hosts"),
            "app.lock" => self.lock_app(),
            "hosts.new" => self.action("new-host"),
            "hosts.import" => self.action("import-hosts"),
            "tabs.new" => self.new_tab(),
            "tabs.local" => self.local_shell(),
            "tabs.next" => self.next_tab(1),
            "tabs.previous" => self.next_tab(-1),
            "tabs.save_workspace" => self.term_action("workspace"),
            "tabs.rename" => self.ask_rename_tab(),
            "tabs.menu" => self.front_tab_menu(),
            "panes.close" => {
                if let Some(id) = self.active() {
                    self.close_pane(&id);
                }
            }
            "panes.split_right" => self.split(true),
            "panes.split_down" => self.split(false),
            "panes.left" => self.move_focus(Toward::Left),
            "panes.right" => self.move_focus(Toward::Right),
            "panes.up" => self.move_focus(Toward::Up),
            "panes.down" => self.move_focus(Toward::Down),
            "panes.resize_left" => return self.resize_pane(Toward::Left),
            "panes.resize_right" => return self.resize_pane(Toward::Right),
            "panes.resize_up" => return self.resize_pane(Toward::Up),
            "panes.resize_down" => return self.resize_pane(Toward::Down),
            "panes.bigger" => return self.grow_pane(1.0),
            "panes.smaller" => return self.grow_pane(-1.0),
            "panes.even" => return self.even_panes(),
            "terminal.find" => self.find_open(),
            "terminal.bigger" => self.zoom(1),
            "terminal.smaller" => self.zoom(-1),
            "terminal.copy" => self.term_action("copy"),
            "terminal.paste" | "terminal.paste_other" => self.term_action("paste"),
            "files.open" => self.term_action("files-here"),
            "assist.toggle" => self.toggle_assist(),
            tab if tab.starts_with("tabs.go_") => {
                let Some(n) = tab.strip_prefix("tabs.go_").and_then(|n| n.parse::<usize>().ok()) else {
                    return false;
                };
                let at = {
                    let st = self.state.borrow();
                    st.tabs
                        .iter()
                        .enumerate()
                        .filter(|(_, t)| t.win == 0)
                        .map(|(i, _)| i)
                        .nth(n.saturating_sub(1))
                };
                let Some(i) = at else { return false };
                self.in_main(|| self.pick_tab(i));
            }
            _ => return false,
        }
        true
    }

    // ---- the Keyboard shortcuts page ----

    /// The page's rows: the actions whose name, description or keys hold what is searched for, under their areas.
    pub fn show_shortcuts(&self) {
        let a = self.api();
        let keys = self.core.shortcuts();
        let all_managed = self.core.shortcuts_managed();
        let find = a.get_shortcut_filter().to_lowercase();
        let find = find.trim();
        let mut rows = Vec::new();
        for area in Area::ALL {
            let mut these = Vec::new();
            for act in ACTIONS.iter().filter(|x| x.area == area) {
                let title = self.key_word(act.label);
                let detail = self.key_word(act.description);
                let now = self.keys_text(keys.keys(act.id));
                let managed = all_managed || keys.managed(act.id);
                let changed = keys.changed(act.id);
                let found = find.is_empty()
                    || [&title, &detail, &now, &act.label.to_string()]
                        .iter()
                        .any(|t| t.to_lowercase().contains(find));
                if !found {
                    continue;
                }
                let state = if managed {
                    self.say("managed", "", "")
                } else if changed {
                    match keys.default_keys(act.id) {
                        Some(d) => self.say("shortcut-changed", &self.keys_text(Some(d)), ""),
                        None => self.say("shortcut-changed-none", "", ""),
                    }
                } else {
                    String::new()
                };
                these.push(ShortcutRow {
                    id: act.id.into(),
                    heading: false,
                    title: title.into(),
                    detail: detail.into(),
                    keys: now.into(),
                    state: state.into(),
                    changed,
                    managed,
                });
            }
            if !these.is_empty() {
                rows.push(ShortcutRow {
                    heading: true,
                    title: self.key_word(area.label()).into(),
                    ..Default::default()
                });
                rows.extend(these);
            }
        }
        a.set_shortcuts_locked(all_managed);
        a.set_shortcuts_changed(!keys.kept().is_empty());
        a.set_shortcut_rows(model(rows));
    }

    /// Start recording new keys for an action.
    pub fn shortcut_record(&self, id: &str) {
        if self.core.shortcuts_managed() || self.core.shortcuts().managed(id) {
            return;
        }
        let Some(rec) = Recorder::start(id) else { return };
        let title = shortcuts::action(id).map(|x| self.key_word(x.label)).unwrap_or_default();
        self.state.borrow_mut().recorder = Some(rec);
        let a = self.api();
        a.set_recording(id.into());
        a.set_recording_title(title.clone().into());
        a.set_recorded(String::new().into());
        a.set_record_state(0);
        a.set_record_note(self.say("shortcut-press", &title, "").into());
        a.set_record_listening(true);
    }

    /// A key pressed while recording. True when the recording took it.
    pub fn shortcut_hear(&self, text: &str, ctrl: bool, alt: bool, shift: bool, meta: bool) -> bool {
        let a = self.api();
        if !a.get_record_listening() {
            return false;
        }
        let chord = chord_of(text, ctrl, alt, shift, meta);
        let heard = {
            let mut st = self.state.borrow_mut();
            let Some(rec) = st.recorder.as_mut() else { return false };
            rec.hear(chord)
        };
        match heard {
            Heard::Cancelled => self.shortcut_cancel(),
            Heard::Waiting => {
                // Only Ctrl, Alt, Shift or the system key so far: shown as they are held.
                let (c, al, s, m) = modifier_of(text);
                let held = Chord {
                    ctrl: ctrl || c,
                    alt: alt || al,
                    shift: shift || s,
                    meta: meta || m,
                    key: Key::Space,
                };
                if MAC {
                    let held = mac_written(&held, "");
                    a.set_recorded(if held.is_empty() { held } else { format!("{held}…") }.into());
                    return true;
                }
                let mut parts = held.parts(self.core.shortcuts().os());
                parts.pop();
                let parts: Vec<String> = parts.iter().map(|p| self.key_word(p)).collect();
                a.set_recorded(
                    if parts.is_empty() { String::new() } else { format!("{}+…", parts.join("+")) }.into(),
                );
            }
            Heard::Keys(chord) => self.shortcut_heard(chord),
        }
        true
    }

    /// Keys were heard: what giving them to the action would mean, said before anything is saved.
    fn shortcut_heard(&self, chord: Chord) {
        let a = self.api();
        let Some(id) = self.state.borrow().recorder.as_ref().map(|r| r.action) else { return };
        let keys = self.core.shortcuts();
        let shown = self.keys_text(Some(chord));
        a.set_recorded(shown.clone().into());
        let (state, note) = match keys.check(id, chord) {
            Err(why) => {
                // It goes on listening for other keys.
                (3, self.say("shortcut-refused", &shown, &self.key_word(why.why())))
            }
            Ok(_) if keys.keys(id) == Some(chord) => (1, self.say("shortcut-same", &shown, "")),
            Ok(check) => {
                let mut note = String::new();
                let mut state = 1;
                if let Some(other) = check.taken_by {
                    state = 2;
                    note = self.say("shortcut-taken", &shown, &self.key_word(other.label));
                }
                if check.from_terminal {
                    if !note.is_empty() {
                        note.push(' ');
                    }
                    note.push_str(&self.say("shortcut-terminal", "", ""));
                }
                if note.is_empty() {
                    note = self.say("shortcut-free", &shown, "");
                }
                (state, note)
            }
        };
        a.set_record_state(state);
        a.set_record_note(note.into());
        a.set_record_listening(state == 3);
    }

    /// Save the keys heard; with `replace`, the action that had them is left with none.
    pub fn shortcut_save(&self, replace: bool) {
        let Some(rec) = self.state.borrow().recorder.clone() else { return };
        if rec.heard.is_none() {
            return;
        }
        match self.core.change_shortcuts(|s| rec.save(s, replace)) {
            Ok(()) => self.shortcut_done(rec.action),
            Err(e) => self.shortcut_problem(&e),
        }
    }

    /// Stop recording: nothing is saved, and the keyboard goes back to the action's row.
    pub fn shortcut_cancel(&self) {
        let Some(rec) = self.state.borrow_mut().recorder.take() else { return };
        self.close_recorder(rec.action);
    }

    fn shortcut_done(&self, id: &str) {
        self.state.borrow_mut().recorder = None;
        self.shortcuts_changed();
        self.close_recorder(id);
    }

    fn close_recorder(&self, id: &str) {
        let a = self.api();
        a.set_record_listening(false);
        a.set_recording(String::new().into());
        a.set_recorded(String::new().into());
        a.set_record_note(String::new().into());
        a.set_record_state(0);
        self.focus_shortcut(id);
    }

    /// The keyboard back on an action's row.
    fn focus_shortcut(&self, id: &str) {
        let a = self.api();
        a.set_shortcut_focus(id.into());
        a.set_shortcut_focus_turn(a.get_shortcut_focus_turn().wrapping_add(1));
    }

    /// The keys changed: everything that shows them shows them anew.
    fn shortcuts_changed(&self) {
        self.show_shortcuts();
        self.show_key_hints();
    }

    fn shortcut_problem(&self, e: &ShortcutChange) {
        match e {
            ShortcutChange::NotKept(e) => self.toast_error(e),
            ShortcutChange::Refused(p) => {
                let words = match p {
                    Problem::Refused(r) => self.key_word(r.why()),
                    Problem::Taken(other) => {
                        self.say("shortcut-reset-note", &self.key_word(other.label), &self.keys_of(other.id))
                    }
                    Problem::Managed | Problem::Unknown => self.say("managed", "", ""),
                };
                self.toast(&words, 2);
            }
        }
    }

    /// An action back to its default keys. When another action has them by now, it asks before leaving that
    /// one with none.
    pub fn shortcut_reset(self: &Rc<Self>, id: &str) {
        match self.core.change_shortcuts(|s| s.reset(id, false)) {
            Ok(()) => {
                self.shortcuts_changed();
                self.focus_shortcut(id);
            }
            Err(ShortcutChange::Refused(Problem::Taken(other))) => {
                let this = shortcuts::action(id).map(|x| self.key_word(x.label)).unwrap_or_default();
                let keys = self.keys_text(self.core.shortcuts().default_keys(id));
                let id = id.to_string();
                self.prompt(
                    &self.say("shortcut-reset-title", &this, ""),
                    &self.say("shortcut-reset-note", &self.key_word(other.label), &keys),
                    None,
                    &self.say("shortcut-replace", "", ""),
                    false,
                    Box::new(move |ui, yes, _| {
                        if yes {
                            match ui.core.change_shortcuts(|s| s.reset(&id, true)) {
                                Ok(()) => ui.shortcuts_changed(),
                                Err(e) => ui.shortcut_problem(&e),
                            }
                        }
                        ui.focus_shortcut(&id);
                    }),
                );
            }
            Err(e) => self.shortcut_problem(&e),
        }
    }

    /// Take an action's keys away.
    pub fn shortcut_unbind(&self, id: &str) {
        match self.core.change_shortcuts(|s| s.unbind(id)) {
            Ok(()) => {
                self.shortcuts_changed();
                self.focus_shortcut(id);
            }
            Err(e) => self.shortcut_problem(&e),
        }
    }

    /// Every action back to its default keys, once the person said so.
    pub fn shortcut_reset_all(self: &Rc<Self>) {
        self.prompt(
            &self.say("shortcut-reset-all-title", "", ""),
            &self.say("shortcut-reset-all-note", "", ""),
            None,
            &self.say("shortcut-reset-all-yes", "", ""),
            true,
            Box::new(|ui, yes, _| {
                if !yes {
                    return;
                }
                match ui.core.change_shortcuts(|s| {
                    s.reset_all();
                    Ok(())
                }) {
                    Ok(()) => ui.shortcuts_changed(),
                    Err(e) => ui.shortcut_problem(&e),
                }
            }),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shellglow_policy::Platform;

    fn keys() -> Shortcuts {
        Shortcuts::new(Platform::Windows)
    }
    fn chord(text: &str) -> Chord {
        Chord::parse(text).unwrap()
    }

    #[test]
    fn on_a_mac_control_is_the_terminal_s_and_command_the_app_s() {
        // The toolkit's Ctrl is Command there and its Meta is Control.
        assert_eq!(terminal_mods(true, false, true), TermMods { ctrl: true, command: false }, "Control+C");
        assert_eq!(terminal_mods(true, true, false), TermMods { ctrl: false, command: true }, "Command+C");
        assert_eq!(terminal_mods(true, false, false), TermMods { ctrl: false, command: false });
        // Elsewhere Ctrl is Ctrl, and the Windows or Super key never reaches a session.
        assert_eq!(terminal_mods(false, true, false), TermMods { ctrl: true, command: false });
        assert_eq!(terminal_mods(false, false, true), TermMods { ctrl: false, command: false });
    }

    #[test]
    fn keys_are_written_with_the_mac_s_symbols_in_its_order() {
        assert_eq!(mac_written(&chord("Ctrl+K"), "K"), "⌘K");
        assert_eq!(mac_written(&chord("Ctrl+Shift+H"), "H"), "⇧⌘H");
        assert_eq!(mac_written(&chord("Ctrl+Alt+Shift+Super+PageUp"), "Page Up"), "⌃⌥⇧⌘Page Up");
        assert_eq!(mac_written(&chord("F1"), "F1"), "F1");
        assert_eq!(mac_written(&chord("Ctrl+Shift+F1"), ""), "⇧⌘", "only what is held so far");
    }

    #[test]
    fn what_a_window_says_was_pressed_is_read_as_keys() {
        use slint::platform::Key as K;
        let s = |k: K| slint::SharedString::from(k).to_string();
        assert_eq!(chord_of("k", true, false, false, false), Some(chord("Ctrl+K")));
        assert_eq!(chord_of("T", true, false, true, false), Some(chord("Ctrl+Shift+T")));
        assert_eq!(chord_of(&s(K::Backtab), true, false, false, false), Some(chord("Ctrl+Shift+Tab")));
        assert_eq!(chord_of(&s(K::F1), false, false, false, false), Some(chord("F1")));
        assert_eq!(chord_of(&s(K::PageUp), false, false, true, false), Some(chord("Shift+PageUp")));
        assert_eq!(chord_of(" ", true, false, false, false), Some(chord("Ctrl+Space")));
        assert_eq!(chord_of(&s(K::Meta), false, false, false, true), None);
        assert_eq!(chord_of(&s(K::Control), true, false, false, false), None);
        assert_eq!(chord_of("ab", true, false, false, false), None);
    }

    #[test]
    fn keys_start_their_action_only_where_it_works() {
        let k = keys();
        let at = |c: &str, page: &str, term: bool| action_here(&k, chord(c), page, term).map(|a| a.id);
        assert_eq!(at("Ctrl+T", "hosts", false), Some("tabs.new"));
        assert_eq!(at("Ctrl+Shift+D", "terminal", false), Some("panes.split_right"));
        assert_eq!(at("Ctrl+Shift+D", "hosts", false), None);
        assert_eq!(at("Ctrl+Shift+W", "terminal", true), Some("panes.close"));
        assert_eq!(at("Ctrl+Shift+W", "hosts", false), None);
        // The terminal and the help window ask for their own.
        assert_eq!(at("Ctrl+Shift+C", "terminal", true), None);
        assert_eq!(terminal_action(&k, chord("Ctrl+Shift+C")).map(|a| a.id), Some("terminal.copy"));
        assert_eq!(at("Alt+Left", "terminal", false), None);
        assert_eq!(
            help_chord(
                &k,
                &slint::SharedString::from(slint::platform::Key::LeftArrow),
                false,
                true,
                false,
                false
            ),
            "help.back"
        );
        // Ctrl and the plus key make text bigger as Ctrl+= does.
        assert_eq!(at("Ctrl+Shift+Plus", "hosts", false), Some("terminal.bigger"));
    }

    #[test]
    fn keys_terminal_programs_use_reach_them_unless_bound_on_purpose() {
        let mut k = keys();
        // Ctrl+K is the palette's by default, but kills a line in a shell: in a terminal, the shell has it. On a Mac
        // it is Command-K, which stays the palette's.
        assert_eq!(action_here(&k, chord("Ctrl+K"), "terminal", false).map(|a| a.id), Some("app.palette"));
        assert_eq!(
            action_here(&k, chord("Ctrl+K"), "terminal", true).map(|a| a.id),
            MAC.then_some("app.palette")
        );
        // Given to the palette on purpose, it is the palette's in a terminal too.
        k.set("app.palette", chord("Ctrl+K"), false).unwrap();
        assert_eq!(action_here(&k, chord("Ctrl+K"), "terminal", true).map(|a| a.id), Some("app.palette"));
    }

    #[test]
    fn the_settings_menu_gives_each_page_one_line_and_headings_are_only_words() {
        use crate::nav::{Line, MENU, lines, pages};
        let lines = lines();
        let headings = lines.iter().filter(|l| matches!(l, Line::Heading(_))).count();
        assert_eq!(headings, MENU.len());
        let numbered: Vec<usize> =
            lines.iter().filter_map(|l| if let Line::Page(n, _) = l { Some(*n) } else { None }).collect();
        assert_eq!(numbered, (0..pages().count()).collect::<Vec<_>>());
    }
}
