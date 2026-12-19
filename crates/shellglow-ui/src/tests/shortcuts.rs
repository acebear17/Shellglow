// SPDX-License-Identifier: GPL-3.0-only
//! Settings' menu and the Keyboard shortcuts page, driven the way a keyboard and a screen reader drive them
//! (ADR 0033). The rules themselves (defaults, conflicts, what is kept) are tested in the core.

use super::{World, labelled, press, world};
use crate::Keys;
use crate::ui::Ui;
use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use shellglow_core::shortcuts::{Chord, SETTING};
use slint::platform::{Key, WindowEvent as E};
use slint::{ComponentHandle, Model};
use std::rc::Rc;

/// Settings, at one of its pages, by its English name.
fn settings_at(ui: &Rc<Ui>, label: &str) {
    ui.go("settings");
    let at = crate::nav::pages().position(|p| p.label == label).unwrap();
    ui.api().set_setting_group(at as i32);
    ui.refresh_settings();
}

/// Keys pressed together, as a keyboard sends them: the modifiers first, let go of last.
fn keys(ui: &Ui, held: &[Key], key: &str) {
    let win = ui.app.window();
    for m in held {
        win.dispatch_event(E::KeyPressed { text: (*m).into() });
    }
    win.dispatch_event(E::KeyPressed { text: key.into() });
    win.dispatch_event(E::KeyReleased { text: key.into() });
    for m in held.iter().rev() {
        win.dispatch_event(E::KeyReleased { text: (*m).into() });
    }
}

fn esc() -> slint::SharedString {
    Key::Escape.into()
}

fn now(ui: &Ui, id: &str) -> Option<String> {
    ui.core.shortcuts().keys(id).map(|c| c.to_string())
}

/// What is kept in the settings: only the changes.
fn kept(ui: &Ui) -> Option<String> {
    match ui.core.settings.own(SETTING)? {
        shellglow_policy::Value::List(l) => Some(l.join(
            "
",
        )),
        other => Some(format!("{other:?}")),
    }
}

/// Keys as the page writes them on this system: `Ctrl+T`, or `⌘T` on a Mac.
fn written(ui: &Ui, keys: &str) -> String {
    ui.keys_text(Chord::parse(keys))
}

fn row(ui: &Ui, id: &str) -> crate::ShortcutRow {
    ui.api().get_shortcut_rows().iter().find(|r| r.id == id).unwrap()
}

/// Only the rows that hold these words, as typed in the page's search: a row far down the list is drawn once
/// it is in view.
fn find(ui: &Ui, words: &str) {
    ui.api().set_shortcut_filter(words.into());
    ui.show_shortcuts();
}

/// The Keyboard shortcuts page, its recorder waiting for keys for one action.
fn recording(w: &World, title: &str, id: &str) {
    let ui = &w.ui;
    press(ui, &format!("{title}: Change"));
    assert_eq!(ui.api().get_recording(), id);
    assert!(ui.api().get_record_listening());
    // The card is up and says it is waiting.
    assert!(!labelled(ui, "Waiting for keys…").is_empty());
}

#[test]
fn a_b_c_the_settings_menu_has_its_groups_and_pages_in_order() {
    let w = world();
    let ui = &w.ui;
    ui.go("settings");
    let nav: Vec<(bool, String)> =
        ui.api().get_setting_nav().iter().map(|n| (n.heading, n.label.to_string())).collect();
    let want = [
        (true, "General"),
        (false, "Interface"),
        (false, "Terminal"),
        (false, "Keyboard shortcuts"),
        (false, "Highlighting"),
        (false, "Documents"),
        (true, "Connections"),
        (false, "Hosts"),
        (false, "SSH"),
        (false, "Remote desktops"),
        (false, "File transfer"),
        (false, "Port forwarding"),
        (true, "Tools"),
        (false, "Network tools"),
        (false, "Local servers"),
        (false, "Scripts"),
        (true, "Data"),
        (false, "History"),
        (false, "Session logs"),
        (true, "Security"),
        (false, "Vault"),
        (false, "Password managers"),
        (false, "AI access"),
        (false, "AI Assist"),
        (true, "App"),
        (false, "Updates"),
        (false, "About"),
    ];
    assert_eq!(nav, want.map(|(h, l)| (h, l.to_string())));
    // (b) Each page once, in one group, and its line picks that page.
    let pages: Vec<String> = ui.api().get_setting_groups().iter().map(|g| g.to_string()).collect();
    let lines: Vec<String> = nav.iter().filter(|(h, _)| !h).map(|(_, l)| l.clone()).collect();
    assert_eq!(pages, lines);
    for n in ui.api().get_setting_nav().iter().filter(|n| !n.heading) {
        assert_eq!(pages.get(n.page as usize).map(String::as_str), Some(n.label.as_str()));
    }
    for (i, p) in pages.iter().enumerate() {
        assert!(!pages[i + 1..].contains(p), "{p} twice");
    }
    // Every setting a person sees is on one of the pages.
    for s in shellglow_policy::Schema::embedded().settings().iter().filter(|s| s.show) {
        assert!(crate::nav::page(&s.category).is_some(), "{} is on no page ({})", s.key, s.category);
    }
    // (c) Keyboard shortcuts comes right after Terminal.
    let at = |l: &str| pages.iter().position(|p| p == l).unwrap();
    assert_eq!(at("Keyboard shortcuts"), at("Terminal") + 1);
    // Picked, it shows the shortcuts.
    settings_at(ui, "Keyboard shortcuts");
    assert!(ui.api().get_shortcuts_shown());
    assert!(ui.api().get_shortcut_rows().row_count() > 0);
}

#[test]
fn d_the_menu_s_headings_are_only_words_and_tab_skips_them() {
    let w = world();
    let ui = &w.ui;
    // The whole menu fits a window this tall at the smallest text size; in a shorter one it scrolls.
    ui.app.window().set_size(slint::PhysicalSize::new(1280, 960));
    ui.set_setting("ui.text_scale_percent", "100");
    settings_at(ui, "Interface");
    for heading in ["General", "Connections", "Tools", "Data", "Security", "App"] {
        let found: Vec<ElementHandle> = labelled(ui, heading)
            .into_iter()
            .filter(|e| e.accessible_role() == Some(AccessibleRole::Text))
            .collect();
        assert_eq!(found.len(), 1, "{heading}");
        assert!(
            labelled(ui, heading).iter().all(|e| e.accessible_role() != Some(AccessibleRole::Button)),
            "{heading} is a button"
        );
    }
    let place = |label: &str| {
        let b = labelled(ui, label)
            .into_iter()
            .find(|e| e.accessible_role() == Some(AccessibleRole::Button))
            .unwrap_or_else(|| panic!("no {label} button"));
        (b.absolute_position().y, b.size().height)
    };
    // Where Tab takes the keyboard, stop after stop.
    let win = ui.app.window();
    let mut stops = Vec::new();
    for _ in 0..240 {
        win.dispatch_event(E::KeyPressed { text: Key::Tab.into() });
        win.dispatch_event(E::KeyReleased { text: Key::Tab.into() });
        let k = ui.app.global::<Keys>();
        stops.push((k.get_at(), k.get_tall()));
    }
    let close = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() < 0.5 && (a.1 - b.1).abs() < 0.5;
    let next_after = |label: &str| {
        let p = place(label);
        let i =
            stops.iter().position(|s| close(*s, p)).unwrap_or_else(|| panic!("Tab never reaches {label}"));
        *stops.get(i + 1).unwrap()
    };
    // Across a heading, the next stop is the next group's first page.
    for (before, after) in [
        ("Terminal", "Keyboard shortcuts"),
        ("Keyboard shortcuts", "Highlighting"),
        ("Highlighting", "Documents"),
        ("Documents", "Hosts"),
        ("Port forwarding", "Network tools"),
        ("Local servers", "Scripts"),
        ("Scripts", "History"),
        ("Session logs", "Vault"),
        ("AI Assist", "Updates"),
    ] {
        assert!(close(next_after(before), place(after)), "{before} → {after}");
    }
}

#[test]
fn e_no_page_but_keyboard_shortcuts_sets_keys() {
    let w = world();
    let ui = &w.ui;
    for page in crate::nav::pages() {
        settings_at(ui, page.label);
        for s in ui.api().get_settings().iter() {
            let key = s.key.to_string();
            assert!(!key.starts_with("keyboard.") && !key.ends_with("_key"), "{key} on {}", page.label);
        }
    }
    settings_at(ui, "Terminal");
    assert!(ui.api().get_about().contains("Keyboard shortcuts"), "the Terminal page says where keys are");
}

#[test]
fn l_escape_ends_a_recording_and_nothing_is_kept() {
    let w = world();
    let ui = &w.ui;
    settings_at(ui, "Keyboard shortcuts");
    recording(&w, "New tab", "tabs.new");
    // What is pressed shows at once and is said; nothing is kept yet.
    keys(ui, &[Key::Control], "j");
    assert_eq!(ui.api().get_recorded(), written(ui, "Ctrl+J"));
    assert_eq!(ui.api().get_record_state(), 1);
    assert!(ui.api().get_record_note().contains(&written(ui, "Ctrl+J")));
    let note = labelled(ui, ui.api().get_record_note().as_str());
    assert!(note.iter().any(|n| n.accessible_live_region().is_some()), "a screen reader hears it");
    assert_eq!(kept(ui), None);
    // Esc closes it: nothing saved, and the keyboard goes back to the action's row.
    keys(ui, &[], &esc());
    assert_eq!(ui.api().get_recording(), "");
    assert_eq!(now(ui, "tabs.new").as_deref(), Some("Ctrl+T"));
    assert_eq!(kept(ui), None);
    assert_eq!(ui.api().get_shortcut_focus(), "tabs.new");
    // Esc before any keys, too: it cancels rather than being recorded.
    recording(&w, "New tab", "tabs.new");
    keys(ui, &[], &esc());
    assert_eq!(ui.api().get_recording(), "");
    assert_eq!(kept(ui), None);
    // Ctrl alone is shown as held, and waits for the key.
    recording(&w, "New tab", "tabs.new");
    w.ui.app.window().dispatch_event(E::KeyPressed { text: Key::Control.into() });
    assert_eq!(ui.api().get_recorded(), if crate::keys::MAC { "⌘…" } else { "Ctrl+…" });
    assert!(ui.api().get_record_listening());
    w.ui.app.window().dispatch_event(E::KeyReleased { text: Key::Control.into() });
    keys(ui, &[], &esc());
    assert_eq!(ui.api().get_recording(), "");
    // Keys the system keeps are refused, and it goes on listening.
    recording(&w, "New tab", "tabs.new");
    keys(ui, &[Key::Alt], &slint::SharedString::from(Key::F4));
    assert_eq!(ui.api().get_record_state(), 3);
    assert!(ui.api().get_record_listening());
    keys(ui, &[], &esc());
    assert_eq!(kept(ui), None);
}

#[test]
fn g_j_a_conflict_names_its_owner_replace_unbinds_it_and_resets_bring_defaults_back() {
    let w = world();
    let ui = &w.ui;
    settings_at(ui, "Keyboard shortcuts");
    // New host has no keys by default; given Ctrl+T, it says New tab has them.
    assert_eq!(row(ui, "hosts.new").keys, "");
    recording(&w, "New host", "hosts.new");
    keys(ui, &[Key::Control], "t");
    assert_eq!(ui.api().get_record_state(), 2);
    let note = ui.api().get_record_note().to_string();
    assert!(note.contains("New tab") && note.contains(&written(ui, "Ctrl+T")), "{note}");
    assert_eq!(kept(ui), None, "nothing until Replace");
    press(ui, "Replace");
    assert_eq!(ui.api().get_recording(), "");
    assert_eq!(now(ui, "hosts.new").as_deref(), Some("Ctrl+T"));
    assert_eq!(now(ui, "tabs.new"), None);
    // Only the two changes are kept.
    let saved = kept(ui).unwrap();
    assert!(saved.contains("hosts.new=Ctrl+T") && saved.contains("tabs.new="), "{saved}");
    assert!(!saved.contains("tabs.local"), "{saved}");
    // The rows say so, and the hints follow at once.
    assert_eq!(row(ui, "hosts.new").keys, written(ui, "Ctrl+T"));
    assert!(row(ui, "tabs.new").changed);
    assert!(row(ui, "tabs.new").state.contains(&written(ui, "Ctrl+T")), "says its default");
    // And the key does what it now belongs to.
    ui.go("hosts");
    assert!(ui.shortcut("t", true, false, false, false));
    assert!(ui.api().get_sheet_open(), "Ctrl+T opened a new host");
    ui.api().set_sheet_open(false);
    settings_at(ui, "Keyboard shortcuts");
    // (j) Reset New tab: New host has its keys by now, so it asks before leaving it with none.
    find(ui, "New tab");
    press(ui, "New tab: Reset");
    assert!(ui.api().get_prompt_open());
    assert!(ui.api().get_prompt_note().contains("New host"));
    ui.prompt_done(true);
    assert_eq!(now(ui, "tabs.new").as_deref(), Some("Ctrl+T"));
    assert_eq!(now(ui, "hosts.new"), None);
    assert_eq!(kept(ui), None, "back to the defaults, nothing is kept");
    // Remove, then Reset all, once confirmed.
    find(ui, "copy");
    press(ui, "Copy: Remove");
    assert_eq!(now(ui, "terminal.copy"), None);
    assert!(kept(ui).unwrap().contains("terminal.copy="));
    assert!(ui.api().get_shortcuts_changed());
    press(ui, "Reset all");
    assert!(ui.api().get_prompt_open());
    ui.prompt_done(false);
    assert_eq!(now(ui, "terminal.copy"), None, "not without a yes");
    press(ui, "Reset all");
    ui.prompt_done(true);
    assert_eq!(now(ui, "terminal.copy").as_deref(), Some("Ctrl+Shift+C"));
    assert_eq!(kept(ui), None);
    assert!(!ui.api().get_shortcuts_changed());
}

#[test]
fn k_keys_terminal_programs_use_are_warned_about_before_saving() {
    let w = world();
    let ui = &w.ui;
    settings_at(ui, "Keyboard shortcuts");
    find(ui, "find");
    recording(&w, "Find", "terminal.find");
    keys(ui, &[Key::Control], "r");
    assert_eq!(ui.api().get_record_state(), 1);
    // On a Mac this is Command-R, which programs in the terminal never get: no warning there.
    assert_eq!(
        ui.api().get_record_note().contains("Programs in the terminal use these keys"),
        !crate::keys::MAC
    );
    press(ui, "Save");
    assert_eq!(now(ui, "terminal.find").as_deref(), Some("Ctrl+R"));
    // Keys they don't use come without the warning.
    recording(&w, "Find", "terminal.find");
    keys(ui, &[Key::Control], "j");
    assert!(!ui.api().get_record_note().contains("Programs in the terminal"));
    ui.shortcut_cancel();
}

#[test]
fn the_page_finds_actions_by_their_words_or_keys_and_says_who_manages_them() {
    let w = world();
    let ui = &w.ui;
    settings_at(ui, "Keyboard shortcuts");
    let shown = |ui: &Ui| -> Vec<String> {
        ui.api().get_shortcut_rows().iter().filter(|r| !r.heading).map(|r| r.id.to_string()).collect()
    };
    // The keys as the page writes them, in small letters.
    ui.api().set_shortcut_filter(written(ui, "Ctrl+Shift+F").to_lowercase().into());
    ui.show_shortcuts();
    assert_eq!(shown(ui), ["terminal.find"]);
    ui.api().set_shortcut_filter("palette".into());
    ui.show_shortcuts();
    assert_eq!(shown(ui), ["app.palette"]);
    // Grouped by area, under headings that are only words.
    ui.api().set_shortcut_filter("".into());
    ui.show_shortcuts();
    let rows = ui.api().get_shortcut_rows();
    assert!(rows.row_data(0).unwrap().heading);
    assert_eq!(rows.row_data(0).unwrap().title, "App");
    // Ctrl+K is listed and can be changed.
    assert_eq!(row(ui, "app.palette").keys, written(ui, "Ctrl+K"));
    assert!(!row(ui, "app.palette").managed);
}

#[test]
fn every_word_of_the_shortcuts_and_the_menu_can_be_translated() {
    use shellglow_core::shortcuts::{ACTIONS, Area, Chord, Refusal, Reserved};
    use shellglow_policy::Platform;
    let key_words = include_str!("../../ui/key-words.slint");
    let nav_words = include_str!("../../ui/nav-words.slint");
    let has =
        |file: &str, w: &str| file.contains(&format!("if (text == \"{w}\") {{ return @tr(\"{w}\"); }}"));
    let mut words: Vec<String> = Vec::new();
    for a in ACTIONS {
        words.extend([a.label.to_string(), a.description.to_string()]);
    }
    words.extend(Area::ALL.map(|a| a.label().to_string()));
    for r in [
        Reserved::SystemKey,
        Reserved::SecureAttention,
        Reserved::Screenshot,
        Reserved::Windows,
        Reserved::ConsoleSwitch,
        Reserved::Desktop,
    ] {
        words.push(Refusal::Reserved(r).why().into());
    }
    words.push(Refusal::Types.why().into());
    for keys in [
        "Ctrl+Alt+Shift+Win+Enter",
        "Tab",
        "Space",
        "Backspace",
        "Esc",
        "Insert",
        "Delete",
        "Home",
        "End",
        "PageUp",
        "PageDown",
        "Up",
        "Down",
        "Left",
        "Right",
        "PrintScreen",
        "Ctrl++",
    ] {
        let chord = Chord::parse(keys).unwrap();
        for os in [Platform::Windows, Platform::Linux] {
            words.extend(chord.parts(os));
        }
    }
    for w in &words {
        assert!(has(key_words, w), "key-words.slint lacks {w:?}");
    }
    for g in crate::nav::MENU {
        assert!(has(nav_words, g.label), "nav-words.slint lacks {:?}", g.label);
        for p in g.pages {
            assert!(p.note.is_empty() || has(nav_words, p.note), "nav-words.slint lacks {:?}", p.note);
            // A page's name is its category's, which the schema's words translate, or one of the menu's own.
            let category = shellglow_policy::Schema::embedded().settings().iter().any(|s| s.category == p.id);
            assert!(
                has(nav_words, p.label) || (category && p.label == p.id),
                "{:?} isn't translated",
                p.label
            );
        }
    }
}

#[test]
fn shortcuts_the_organisation_sets_can_t_be_changed() {
    struct Managed;
    impl shellglow_policy::Source for Managed {
        fn read(
            &self,
            layer: shellglow_policy::Layer,
        ) -> std::collections::BTreeMap<String, shellglow_policy::RawValue> {
            if layer != shellglow_policy::Layer::MachineManaged {
                return Default::default();
            }
            let list = vec!["tabs.new=Ctrl+J".into()];
            [(SETTING.to_string(), shellglow_policy::RawValue::List(list))].into()
        }
    }
    let w = super::world_with(shellglow_policy::Policy::load(&Managed));
    let ui = &w.ui;
    settings_at(ui, "Keyboard shortcuts");
    assert!(ui.api().get_shortcuts_locked());
    assert!(row(ui, "tabs.new").managed);
    assert_eq!(now(ui, "tabs.new").as_deref(), Some("Ctrl+J"));
    ui.shortcut_record("tabs.new");
    assert_eq!(ui.api().get_recording(), "", "nothing to record");
    ui.shortcut_unbind("tabs.new");
    assert_eq!(now(ui, "tabs.new").as_deref(), Some("Ctrl+J"));
}
