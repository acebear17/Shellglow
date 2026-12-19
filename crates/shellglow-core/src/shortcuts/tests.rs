// SPDX-License-Identifier: GPL-3.0-only
//! The keyboard shortcuts' rules (ADR 0033).

use super::*;
use crate::store::Store;
use shellglow_policy::{Layer, Policy, RawValue, Source};

const BOTH: [Platform; 2] = [Platform::Windows, Platform::Linux];

fn keys(text: &str) -> Chord {
    Chord::parse(text).unwrap()
}

// (f) Every action has a unique id and a default for each system, and the defaults can fire.
#[test]
fn f_every_action_is_defined_once_with_a_default_for_each_system() {
    let mut ids = std::collections::HashSet::new();
    for a in ACTIONS {
        assert!(ids.insert(a.id), "{} is defined twice", a.id);
        assert!(a.id.contains('.') && !a.id.contains('='), "{}", a.id);
        assert!(!a.label.is_empty() && !a.description.is_empty(), "{}", a.id);
        for (os, text) in [(Platform::Windows, a.windows), (Platform::Linux, a.linux)] {
            // None is a default too ("none"): but what is written must be keys, and keys that can fire.
            if let Some(text) = text {
                let c = Chord::parse(text).unwrap_or_else(|| panic!("{}: {text} on {os:?}", a.id));
                assert_eq!(c.reserved(os), None, "{}: {text} is the system's on {os:?}", a.id);
                assert_eq!(Chord::parse(&c.to_string()), Some(c), "{} round-trips", a.id);
            }
        }
    }
    // No two actions share default keys on a system.
    for os in BOTH {
        let s = Shortcuts::new(os);
        for a in ACTIONS {
            if let Some(c) = a.default_on(os) {
                assert_eq!(s.action_for(c).map(|x| x.id), Some(a.id), "{} on {os:?}", c.shown(os));
            }
        }
    }
    // The command palette is one of them, on Ctrl+K.
    assert_eq!(Shortcuts::new(Platform::Windows).keys("app.palette"), Some(keys("Ctrl+K")));
    assert!(ACTIONS.len() > 30);
}

#[test]
fn keys_are_read_forgivingly_and_kept_one_way() {
    assert_eq!(keys("control + shift + k"), keys("Ctrl+Shift+K"));
    assert_eq!(keys("Win+L"), keys("Super+L"));
    assert_eq!(keys("Meta+L").to_string(), "Super+L");
    assert_eq!(keys("Ctrl++").key, Key::Char('+'));
    assert_eq!(keys("Ctrl++").to_string(), "Ctrl+Plus");
    assert_eq!(keys("Ctrl+Plus"), keys("Ctrl++"));
    assert_eq!(keys("pgup"), Chord::plain(Key::PageUp));
    assert_eq!(keys("Escape"), Chord::plain(Key::Escape));
    assert_eq!(keys("f12"), Chord::plain(Key::F(12)));
    assert_eq!(keys("Shift+Alt+Ctrl+x").to_string(), "Ctrl+Alt+Shift+X");
    for bad in ["", "Ctrl+", "Hyper+K", "F25", "Ctrl+KK"] {
        assert_eq!(Chord::parse(bad), None, "{bad}");
    }
    // Shown with each system's name for the system key.
    assert_eq!(keys("Super+Shift+PageUp").shown(Platform::Windows), "Shift+Win+Page Up");
    assert_eq!(keys("Super+Shift+PageUp").shown(Platform::Linux), "Shift+Super+Page Up");
}

// (g) Conflicts say which action has the keys; replacing leaves that one with none.
#[test]
fn g_a_conflict_names_its_owner_and_replace_unbinds_it() {
    let mut s = Shortcuts::new(Platform::Linux);
    let taken = keys("Ctrl+Shift+F");
    let c = s.check("app.lock", taken).unwrap();
    assert_eq!(c.taken_by.map(|a| a.id), Some("terminal.find"));
    assert_eq!(s.set("app.lock", taken, false), Err(Problem::Taken(action("terminal.find").unwrap())));
    // Nothing changed.
    assert_eq!(s.keys("app.lock"), None);
    assert_eq!(s.keys("terminal.find"), Some(taken));
    assert!(s.kept().is_empty());
    s.set("app.lock", taken, true).unwrap();
    assert_eq!(s.keys("app.lock"), Some(taken));
    assert_eq!(s.keys("terminal.find"), None);
    assert_eq!(s.action_for(taken).map(|a| a.id), Some("app.lock"));
    // An action's own keys are no conflict.
    assert_eq!(s.check("app.lock", taken).unwrap().taken_by, None);
}

// (h) Changes go through the settings and back, and only the changes are written.
#[test]
fn h_changes_round_trip_and_only_changes_are_kept() {
    let store = Store::memory().unwrap();
    let settings = Settings::load(&store, Policy::default()).unwrap();
    let mut s = from_settings(&settings, Platform::Windows);
    s.set("app.palette", keys("Ctrl+Shift+P"), false).unwrap();
    s.unbind("tabs.go_9").unwrap();
    // Set to its own default: no change to keep.
    s.set("app.settings", keys("Ctrl+,"), false).unwrap();
    save(&settings, &s).unwrap();
    let written: Vec<String> = store.setting(SETTING).unwrap().unwrap();
    assert_eq!(written, ["app.palette=Ctrl+Shift+P", "tabs.go_9="]);
    let again = from_settings(&Settings::load(&store, Policy::default()).unwrap(), Platform::Windows);
    assert_eq!(again.keys("app.palette"), Some(keys("Ctrl+Shift+P")));
    assert_eq!(again.keys("tabs.go_9"), None);
    assert_eq!(again.keys("tabs.new"), Some(keys("Ctrl+T")));
    assert_eq!(again.kept(), written);
    // No changes left: nothing is kept at all.
    let mut none = again.clone();
    none.reset_all();
    save(&settings, &none).unwrap();
    assert_eq!(store.setting::<Vec<String>>(SETTING).unwrap(), None);
}

#[test]
fn changes_are_kept_the_same_whichever_system_wrote_them() {
    let mut w = Shortcuts::new(Platform::Windows);
    w.set("app.lock", keys("Ctrl+Alt+K"), false).unwrap();
    let (l, skipped) = Shortcuts::with_kept(Platform::Linux, &w.kept());
    assert!(skipped.is_empty());
    assert_eq!(l.keys("app.lock"), w.keys("app.lock"));
}

// (i) Unknown actions, and keys that can't be read, are skipped and said, never fatal.
#[test]
fn i_unknown_actions_in_the_kept_changes_are_ignored() {
    let kept = [
        "no.such.action=Ctrl+J".to_string(),
        "app.palette=Ctrl+Alt+P".to_string(),
        "not an entry".to_string(),
        "app.help=Hyper+Q".to_string(),
        "app.lock=Super+L".to_string(),
    ];
    let (s, skipped) = Shortcuts::with_kept(Platform::Windows, &kept);
    assert_eq!(s.keys("app.palette"), Some(keys("Ctrl+Alt+P")));
    assert_eq!(s.keys("app.help"), Some(keys("F1")));
    assert_eq!(s.keys("app.lock"), None);
    assert_eq!(skipped.len(), 4, "{skipped:?}");
    assert!(skipped.iter().any(|l| l.contains("no.such.action")));
    assert_eq!(s.kept(), ["app.palette=Ctrl+Alt+P"]);
    // Read from the settings too, where it is logged.
    let store = Store::memory().unwrap();
    store.set_setting(SETTING, &kept).unwrap();
    let from = from_settings(&Settings::load(&store, Policy::default()).unwrap(), Platform::Windows);
    assert_eq!(from.keys("app.palette"), Some(keys("Ctrl+Alt+P")));
}

// A kept change (or the organisation's list) that binds a key that types, with no modifier, is skipped as the
// Keyboard shortcuts page would refuse it: typing that letter must never start an action.
#[test]
fn kept_keys_that_type_without_a_modifier_are_ignored() {
    let kept = [
        "app.lock=Q".to_string(),
        "app.palette=Shift+K".to_string(),
        "tabs.new=Space".to_string(),
        "app.help=F7".to_string(),
    ];
    let (s, skipped) = Shortcuts::with_kept(Platform::Linux, &kept);
    assert_eq!(skipped.len(), 3, "{skipped:?}");
    assert_eq!(s.keys("app.lock"), s.default_keys("app.lock"));
    assert_eq!(s.keys("app.palette"), s.default_keys("app.palette"));
    assert_eq!(s.keys("tabs.new"), s.default_keys("tabs.new"));
    assert_eq!(s.keys("app.help"), Some(keys("F7")));
    assert_eq!(s.action_for(keys("Q")), None);
}

// (j) Reset one, and reset all.
#[test]
fn j_reset_single_and_reset_all_restore_defaults() {
    let mut s = Shortcuts::new(Platform::Windows);
    s.set("app.palette", keys("Ctrl+Shift+P"), false).unwrap();
    s.set("tabs.new", keys("Ctrl+Alt+N"), false).unwrap();
    s.unbind("app.help").unwrap();
    s.reset("app.palette", false).unwrap();
    assert_eq!(s.keys("app.palette"), Some(keys("Ctrl+K")));
    assert!(!s.changed("app.palette"));
    assert_eq!(s.keys("tabs.new"), Some(keys("Ctrl+Alt+N")));
    s.reset_all();
    assert_eq!(s.keys("tabs.new"), Some(keys("Ctrl+T")));
    assert_eq!(s.keys("app.help"), Some(keys("F1")));
    assert!(s.kept().is_empty());
    // A default another action took meanwhile: not taken back without asking.
    s.set("app.lock", keys("Ctrl+T"), true).unwrap();
    assert_eq!(s.reset("tabs.new", false), Err(Problem::Taken(action("app.lock").unwrap())));
    s.reset("tabs.new", true).unwrap();
    assert_eq!(s.keys("tabs.new"), Some(keys("Ctrl+T")));
    assert_eq!(s.keys("app.lock"), None);
}

// (k) Keys programs in a terminal rely on are warned about, and by default they go on to the terminal.
#[test]
fn k_the_warning_comes_for_keys_terminal_programs_use() {
    let s = Shortcuts::new(Platform::Linux);
    for text in [
        "Ctrl+C",
        "Ctrl+D",
        "Ctrl+Z",
        "Ctrl+R",
        "Ctrl+A",
        "Ctrl+E",
        "Ctrl+W",
        "Ctrl+U",
        "Ctrl+K",
        "Ctrl+L",
        "Ctrl+P",
        "Ctrl+N",
        "Ctrl+B",
        "Ctrl+F",
        "Alt+B",
        "Alt+F",
        "Ctrl+\\",
        "Ctrl+S",
        "Ctrl+Q",
        "Ctrl+Left",
    ] {
        let c = s.check("app.lock", keys(text)).unwrap();
        // On a Mac, Ctrl is Command, which programs never get.
        let mac_command = cfg!(target_os = "macos") && text.starts_with("Ctrl");
        assert_eq!(c.from_terminal, !mac_command, "{text}");
    }
    for text in ["Ctrl+Shift+C", "Ctrl+Alt+K", "Ctrl+T", "F1", "Alt+1"] {
        assert!(!s.check("app.lock", keys(text)).unwrap().from_terminal, "{text}");
    }
    // Assist's keys act only while a suggestion shows: no warning for them.
    assert!(!s.check("assist.accept", keys("End")).unwrap().from_terminal);
    // By default the palette's Ctrl+K goes on to a terminal; given on purpose, it is the palette's. On a Mac it is
    // Command-K, which is always the palette's.
    let palette = action("app.palette").unwrap();
    assert_eq!(s.leaves_to_terminal(palette, keys("Ctrl+K")), !cfg!(target_os = "macos"));
    let mut chosen = s.clone();
    chosen.set("app.palette", keys("Ctrl+K"), false).unwrap();
    assert!(!chosen.leaves_to_terminal(palette, keys("Ctrl+K")));
    // On a Mac, Command-K was the palette's all along: nothing to keep.
    let kept: &[&str] = if cfg!(target_os = "macos") { &[] } else { &["app.palette=Ctrl+K"] };
    assert_eq!(chosen.kept(), kept, "kept, as given on purpose");
    assert!(!s.leaves_to_terminal(action("tabs.new").unwrap(), keys("Ctrl+T")));
}

#[test]
fn keys_the_system_keeps_are_refused_on_the_system_that_keeps_them() {
    let s = |os| Shortcuts::new(os);
    let refused = |os, text: &str| matches!(s(os).check("app.lock", keys(text)), Err(Refusal::Reserved(_)));
    for text in
        ["Alt+F4", "Super+L", "Ctrl+Alt+Delete", "Alt+Tab", "Ctrl+Esc", "Ctrl+Shift+Esc", "PrintScreen"]
    {
        assert!(refused(Platform::Windows, text), "{text} on Windows");
    }
    for text in ["Super+K", "Ctrl+Alt+F1", "Ctrl+Alt+F12", "Alt+F4", "Ctrl+Alt+Backspace", "Ctrl+Alt+L"] {
        assert!(refused(Platform::Linux, text), "{text} on Linux");
    }
    // The desktops' own: GNOME's window menu and resize, KDE's and Xfce's, maximise.
    for text in ["Alt+F7", "Alt+F8", "Alt+F10"] {
        assert!(refused(Platform::Linux, text), "{text} on Linux");
        assert!(!refused(Platform::Windows, text), "{text} on Windows");
    }
    assert!(!refused(Platform::Windows, "Ctrl+Alt+F1"));
    assert!(!refused(Platform::Linux, "Ctrl+Esc"));
    assert!(!refused(Platform::Linux, "Ctrl+Alt+K"));
    // A key that types needs a modifier.
    assert_eq!(s(Platform::Linux).check("app.lock", keys("Q")), Err(Refusal::Types));
    assert_eq!(s(Platform::Linux).check("app.lock", keys("Shift+Q")), Err(Refusal::Types));
    assert!(s(Platform::Linux).check("app.lock", keys("F7")).is_ok());
    let mut keep = s(Platform::Windows);
    assert_eq!(
        keep.set("app.lock", keys("Alt+F4"), true),
        Err(Problem::Refused(Refusal::Reserved(Reserved::Windows)))
    );
    assert!(keep.kept().is_empty());
}

// (l) Esc cancels recording, and nothing is saved.
#[test]
fn l_recording_is_cancelled_by_escape_and_saves_nothing() {
    let mut s = Shortcuts::new(Platform::Windows);
    let mut r = Recorder::start("app.palette").unwrap();
    assert_eq!(r.hear(None), Heard::Waiting);
    assert_eq!(r.hear(Some(keys("Ctrl+Shift+P"))), Heard::Keys(keys("Ctrl+Shift+P")));
    assert_eq!(r.heard, Some(keys("Ctrl+Shift+P")), "shown before it is saved");
    assert_eq!(s.keys("app.palette"), Some(keys("Ctrl+K")), "not saved yet");
    assert_eq!(r.hear(Some(keys("Esc"))), Heard::Cancelled);
    assert_eq!(r.heard, None);
    assert_eq!(r.save(&mut s, false), Err(Problem::Unknown));
    assert_eq!(s.keys("app.palette"), Some(keys("Ctrl+K")));
    assert!(s.kept().is_empty());
    // Heard and saved.
    let mut r = Recorder::start("app.palette").unwrap();
    r.hear(Some(keys("Ctrl+Shift+P")));
    r.save(&mut s, false).unwrap();
    assert_eq!(s.keys("app.palette"), Some(keys("Ctrl+Shift+P")));
    assert_eq!(Recorder::start("nothing"), None);
}

/// The organisation set Assist's toggle to Ctrl+Alt+I, and recommended End for taking a suggestion.
struct Assisted;
impl Source for Assisted {
    fn read(&self, layer: Layer) -> BTreeMap<String, RawValue> {
        match layer {
            Layer::MachineManaged => {
                [("ai_assist.toggle_shortcut".to_string(), RawValue::Str("ctrl_alt_i".into()))].into()
            }
            Layer::MachineRecommended => {
                [("ai_assist.accept_key".to_string(), RawValue::Str("end".into()))].into()
            }
            _ => BTreeMap::new(),
        }
    }
}

#[test]
fn the_older_assist_key_policies_still_apply() {
    let store = Store::memory().unwrap();
    let settings = Settings::load(&store, Policy::load(&Assisted)).unwrap();
    let mut s = from_settings(&settings, Platform::Windows);
    assert_eq!(s.keys("assist.toggle"), Some(keys("Ctrl+Alt+I")));
    assert!(s.managed("assist.toggle"));
    assert_eq!(s.set("assist.toggle", keys("Ctrl+Alt+J"), false), Err(Problem::Managed));
    assert_eq!(s.unbind("assist.toggle"), Err(Problem::Managed));
    // A recommendation only changes what the action starts with (ADR 0063): nothing is kept as the person's,
    // their own keys win, and giving those up goes back to it.
    assert_eq!(s.keys("assist.accept"), Some(keys("End")));
    assert!(!s.managed("assist.accept") && !s.changed("assist.accept"));
    assert!(s.recommended("assist.accept") && !s.recommended("assist.toggle"));
    assert!(s.kept().is_empty());
    s.set("assist.accept", keys("Alt+E"), false).unwrap();
    save(&settings, &s).unwrap();
    s = from_settings(&settings, Platform::Windows);
    assert_eq!(s.keys("assist.accept"), Some(keys("Alt+E")));
    // Shellglow's own default is a choice of its own there.
    s.set("assist.accept", keys("Right"), false).unwrap();
    save(&settings, &s).unwrap();
    s = from_settings(&settings, Platform::Windows);
    assert_eq!(s.keys("assist.accept"), Some(keys("Right")));
    s.reset("assist.accept", false).unwrap();
    assert_eq!(s.keys("assist.accept"), Some(keys("End")));
    // The rest stay the person's.
    s.set("assist.accept_word", keys("Alt+F"), false).unwrap();
    // Nobody takes the organisation's keys by replacing.
    assert_eq!(s.set("app.lock", keys("Ctrl+Alt+I"), true), Err(Problem::Managed));
    assert_eq!(s.keys("assist.toggle"), Some(keys("Ctrl+Alt+I")));
}

#[test]
fn a_person_s_older_assist_key_is_folded_into_the_changes() {
    let store = Store::memory().unwrap();
    let settings = Settings::load(&store, Policy::default()).unwrap();
    settings.set("ai_assist.accept_word_key", Value::Str("alt_f".into())).unwrap();
    let s = from_settings(&settings, Platform::Linux);
    assert_eq!(s.keys("assist.accept_word"), Some(keys("Alt+F")));
    save(&settings, &s).unwrap();
    assert_eq!(settings.own("ai_assist.accept_word_key"), None);
    assert_eq!(settings.list(SETTING), ["assist.accept_word=Alt+F"]);
    let again = from_settings(&settings, Platform::Linux);
    assert_eq!(again.keys("assist.accept_word"), Some(keys("Alt+F")));
}

#[test]
fn keys_from_a_terminal_are_the_same_keys() {
    use crate::terminal::input::{Key as T, Mods};
    let ctrl = Mods { ctrl: true, ..Mods::default() };
    assert_eq!(Chord::from_terminal(&T::Right, ctrl), Some(keys("Ctrl+Right")));
    assert_eq!(
        Chord::from_terminal(&T::Text("f".into()), Mods { alt: true, ..Mods::default() }),
        Some(keys("Alt+F"))
    );
    assert_eq!(Chord::from_terminal(&T::Escape, Mods::default()), Some(keys("Esc")));
    assert_eq!(Chord::from_terminal(&T::Text("ab".into()), ctrl), None);
}
