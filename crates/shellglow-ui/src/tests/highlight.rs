// SPDX-License-Identifier: GPL-3.0-only
//! Settings › Highlighting, and the profile each terminal gets (ADR 0054), driven as a person would. What
//! profiles and rules are is tested in the core.

use super::{World, ask_before_closing, labelled, press, world, world_with};
use crate::ui::Ui;
use crate::{Highlight, HlForm, HlRule};
use shellglow_core::engine::Event;
use shellglow_core::live::Live;
use shellglow_core::terminal::highlight::profiles::{self, Entry, Origin, Profile, find};
use shellglow_core::terminal::highlight::{Colour, Rule};
use shellglow_policy::{Layer, Policy, RawValue, Source};
use slint::{ComponentHandle, Image, Model};
use std::rc::Rc;
use std::sync::Arc;

fn page(ui: &Ui) -> Highlight<'_> {
    ui.app.global::<Highlight>()
}
fn open(ui: &Rc<Ui>) {
    let at = crate::nav::pages().position(|p| p.id == crate::nav::HIGHLIGHTING).unwrap();
    ui.api().set_setting_group(at as i32);
    ui.go("settings");
    assert!(page(ui).get_shown());
}
fn names(ui: &Ui) -> Vec<String> {
    page(ui).get_names().iter().map(Into::into).collect()
}
fn pick(ui: &Ui, name: &str) {
    let at = names(ui).iter().position(|n| n == name).unwrap_or_else(|| panic!("no profile {name}"));
    page(ui).invoke_pick(at as i32);
}
fn shown(ui: &Ui) -> String {
    names(ui)[page(ui).get_at() as usize].clone()
}
fn rules(ui: &Ui) -> Vec<HlRule> {
    page(ui).get_rules().iter().collect()
}
fn rule_names(ui: &Ui) -> Vec<String> {
    rules(ui).iter().map(|r| r.name.to_string()).collect()
}
/// A profile as kept, by its name.
fn kept(ui: &Ui, name: &str) -> Entry {
    ui.core.highlight_profiles().into_iter().find(|e| e.profile.name == name).unwrap()
}
/// Answer the question for a name.
fn name_it(ui: &Rc<Ui>, name: &str) {
    assert!(ui.api().get_prompt_open() && ui.api().get_prompt_field());
    ui.api().set_prompt_text(name.into());
    ui.prompt_done(true);
}
/// Change the open rule as typing in its fields does, and let it settle.
fn fill(ui: &Ui, change: impl FnOnce(&mut HlForm)) {
    let mut f = page(ui).get_form();
    change(&mut f);
    page(ui).set_form(f);
    page(ui).invoke_form_changed();
}
fn last_toast(ui: &Ui) -> crate::ToastRow {
    ui.api().get_toasts().iter().last().unwrap()
}
/// Whether a picture has a pixel of exactly this colour: a background is drawn flat.
fn has(image: &Image, c: (u8, u8, u8)) -> bool {
    image.to_rgb8().unwrap().as_slice().iter().any(|p| (p.r, p.g, p.b) == c)
}

/// A session that shows some text, in a tab.
fn session(w: &World, text: &str) -> Arc<Live> {
    let _in = w._rt.enter();
    let link = shellglow_core::session::replay(vec![(0, text.into()), (9_000_000, Vec::new())]);
    let s = w.ui.core.open_link("t", link, (60, 5));
    w.ui.show_session(&s);
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while s.with(|t| t.row_text(0).trim().is_empty()) {
        assert!(std::time::Instant::now() < until, "the text never came");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    s
}
/// The first row of a session as drawn now.
fn drawn(ui: &Ui, s: &Live) -> Image {
    ui.paint(&s.id);
    let pane = ui.api().get_panes().iter().find(|p| p.id == s.id.as_str()).unwrap();
    pane.rows.row_data(0).unwrap()
}
/// A profile with one rule that puts an exact colour behind a word, kept.
fn marks(ui: &Ui, name: &str, word: &str, c: (u8, u8, u8)) -> String {
    let mut r = Rule::new("mark", word, 1);
    r.background = Some(Colour::Rgb(c.0, c.1, c.2));
    let p = Profile { name: name.into(), rules: vec![r], ..Default::default() };
    profiles::save(&ui.core.store, &ui.core.settings, p).unwrap()
}

struct Org(Vec<(&'static str, RawValue)>);
impl Source for Org {
    fn read(&self, layer: Layer) -> std::collections::BTreeMap<String, RawValue> {
        if layer != Layer::MachineManaged {
            return Default::default();
        }
        self.0.iter().map(|(k, v)| ((*k).to_string(), v.clone())).collect()
    }
}

const PINK: (u8, u8, u8) = (255, 0, 170);
const LIME: (u8, u8, u8) = (170, 255, 0);

#[test]
fn a_profile_is_made_renamed_deleted_and_brought_back() {
    let w = world();
    let ui = &w.ui;
    open(ui);
    assert_eq!(shown(ui), "Standard");
    assert!(!page(ui).get_can_remove() && !page(ui).get_can_restore());
    press(ui, "New profile");
    name_it(ui, "Tickets");
    assert_eq!(shown(ui), "Tickets");
    assert!(rules(ui).is_empty());
    let id = kept(ui, "Tickets").profile.id;
    press(ui, "Rename");
    name_it(ui, "standard");
    // A name that is taken gets a number; the id, which hosts use, stays.
    assert_eq!(shown(ui), "standard (2)");
    assert_eq!(kept(ui, "standard (2)").profile.id, id);
    press(ui, "Delete");
    assert!(!names(ui).contains(&"standard (2)".to_string()));
    assert_eq!(shown(ui), "Standard");
    ui.toast_action(last_toast(ui).id);
    ui.event(Event::Saved);
    assert!(names(ui).contains(&"standard (2)".to_string()));
}

#[test]
fn a_copy_of_a_built_in_profile_can_go_back_to_its_rules() {
    let w = world();
    let ui = &w.ui;
    open(ui);
    let before = rule_names(ui);
    press(ui, "Duplicate");
    assert_eq!(ui.api().get_prompt_text(), "Standard (2)");
    name_it(ui, "Mine");
    assert_eq!(rule_names(ui), before);
    page(ui).invoke_rule_remove(0);
    assert_eq!(rule_names(ui), before[1..]);
    assert_eq!(kept(ui, "Mine").profile.rules.len(), before.len() - 1);
    press(ui, "Restore defaults");
    ui.prompt_done(true);
    assert_eq!(rule_names(ui), before);
    // The built-in one was never touched.
    assert_eq!(kept(ui, "Standard").origin, Origin::BuiltIn);
}

#[test]
fn changing_a_built_in_profile_keeps_its_id_and_can_be_restored() {
    let w = world();
    let ui = &w.ui;
    open(ui);
    page(ui).invoke_rule_turn(0, false);
    let e = kept(ui, "Standard");
    assert_eq!((e.profile.id.as_str(), e.origin), ("standard", Origin::Changed));
    assert!(!e.profile.rules[0].enabled);
    assert!(page(ui).get_can_restore() && !page(ui).get_can_remove());
    press(ui, "Restore defaults");
    ui.prompt_done(true);
    assert_eq!(kept(ui, "Standard").origin, Origin::BuiltIn);
    assert!(rules(ui)[0].on);
    // None has nothing to change.
    pick(ui, "None");
    assert!(!page(ui).get_can_edit() && !page(ui).get_can_export());
}

#[test]
fn rules_are_added_edited_moved_and_shown_by_the_terminal_s_own_renderer() {
    let w = world();
    let ui = &w.ui;
    // Tall enough to have the whole page in view.
    ui.app.window().set_size(slint::PhysicalSize::new(1280, 1900));
    open(ui);
    press(ui, "New profile");
    name_it(ui, "Tickets");
    page(ui).invoke_room(700.0);
    press(ui, "Add rule");
    // New, it is open and says what it lacks.
    assert_eq!(page(ui).get_rule(), 0);
    assert_eq!(rules(ui)[0].problem, "Type what to look for.");
    assert!(!labelled(ui, "Look for").is_empty());
    page(ui).set_sample("ticket ABC-42 closed".into());
    page(ui).invoke_sample_changed();
    assert!(!has(&page(ui).get_preview(), PINK));
    fill(ui, |f| {
        f.name = "ticket".into();
        f.pattern = r"ticket ([A-Z]+-\d+)".into();
        f.group = "1".into();
        f.bg = "#ff00aa".into();
        f.underline = true;
    });
    assert_eq!(page(ui).get_problem(), "");
    assert!(has(&page(ui).get_preview(), PINK), "drawn at once, before it is kept");
    page(ui).invoke_rule_add();
    fill(ui, |f| {
        f.name = "closed".into();
        f.pattern = "closed".into();
        f.mode = 1;
        f.whole = true;
    });
    page(ui).invoke_rule_move(1, -1);
    assert_eq!(rule_names(ui), ["closed", "ticket"]);
    assert_eq!(page(ui).get_rule(), 0, "the rule being edited goes with its fields");
    let rules = kept(ui, "Tickets").profile.rules;
    assert_eq!(rules[1].group, 1);
    assert_eq!(rules[1].background, Some(Colour::Rgb(255, 0, 170)));
    assert!(rules[1].underline && rules[0].whole_word);
}

#[test]
fn a_pattern_that_can_t_be_used_is_said_and_the_other_rules_still_work() {
    let w = world();
    let ui = &w.ui;
    marks(ui, "Two", "good", PINK);
    open(ui);
    pick(ui, "Two");
    page(ui).invoke_room(700.0);
    page(ui).set_sample("a good line".into());
    page(ui).invoke_sample_changed();
    page(ui).invoke_rule_add();
    for (pattern, why) in [
        ("(", "The pattern can't be read: unclosed group"),
        ("a*", "The pattern also matches empty text, so it can't be used."),
        (
            "(?=x)",
            "The pattern can't be read: look-around, including look-ahead and look-behind, is not supported",
        ),
    ] {
        fill(ui, |f| f.pattern = pattern.into());
        assert_eq!(page(ui).get_problem(), why);
        assert_eq!(rules(ui)[1].problem, why);
        assert!(has(&page(ui).get_preview(), PINK));
    }
    fill(ui, |f| {
        f.pattern = "x".into();
        f.group = "3".into();
    });
    assert_eq!(page(ui).get_problem(), "The pattern has no group 3.");
    fill(ui, |f| f.group = "many".into());
    assert_eq!(page(ui).get_problem(), "A group is a number from 0 to 255.");
    // Half a colour is said; the rule keeps the one it had.
    fill(ui, |f| {
        f.group = "".into();
        f.fg = "#12".into();
    });
    assert_eq!(page(ui).get_colour_problem(), "A colour is a number from 0 to 255, or #rrggbb.");
    ui.highlight_keep();
    let kept = kept(ui, "Two").profile.rules;
    assert_eq!((kept.len(), kept[1].color), (2, Some(Colour::Palette(3))));
}

#[test]
fn a_session_takes_its_own_profile_then_its_host_s_then_the_default() {
    let w = world();
    let ui = &w.ui;
    let pink = marks(ui, "Pink", "word", PINK);
    let lime = marks(ui, "Lime", "word", LIME);
    let s = session(&w, "a word here");
    assert!(!has(&drawn(ui, &s), PINK));
    // The default, from the page.
    open(ui);
    let at = names(ui).iter().position(|n| n == "Pink").unwrap();
    page(ui).invoke_pick_default(at as i32);
    assert_eq!(ui.core.settings.text(profiles::DEFAULT), pink);
    assert!(has(&drawn(ui, &s), PINK));
    // This session only, from its menu.
    ui.go("terminal");
    ui.term_action("highlighting");
    let menu: Vec<_> = ui.api().get_menu().iter().collect();
    assert_eq!((menu[0].title.as_str(), menu[0].icon.as_str()), ("As set for the host", "check"));
    assert!(menu.iter().any(|m| m.id == lime.as_str() && m.title == "Lime"));
    ui.menu_pick(&lime);
    assert!(has(&drawn(ui, &s), LIME) && !has(&drawn(ui, &s), PINK));
    assert_eq!(ui.core.settings.text(profiles::DEFAULT), pink, "nothing is kept for later");
    // What it shows is all that changed.
    assert_eq!(s.with(|t| t.row_text(0)).trim_end(), "a word here");
    s.with(|t| t.select_all());
    assert_eq!(s.with(|t| t.selected_text()).unwrap().trim_end(), "a word here");
    s.with(|t| t.select_clear());
    // A deleted profile gives way to the next.
    profiles::remove(&ui.core.store, &ui.core.settings, &lime).unwrap();
    ui.event(Event::Saved);
    assert!(has(&drawn(ui, &s), PINK));
    // Off, the default isn't used; a choice of the session's own still is.
    ui.highlight_turn(false);
    assert!(!has(&drawn(ui, &s), PINK));
    ui.highlight_session(&s.id, &pink);
    assert!(has(&drawn(ui, &s), PINK));
    // It goes with the session. Closing isn't what this is about, so it asks nothing.
    ask_before_closing(ui, false);
    ui.close_pane(&s.id);
    assert!(ui.state.borrow().highlight_sessions.is_empty());
}

#[test]
fn the_host_editor_offers_every_profile_and_keeps_one_that_is_gone() {
    let w = world();
    let ui = &w.ui;
    let id = marks(ui, "Pink", "word", PINK);
    let host = shellglow_core::model::Host {
        label: "web".into(),
        address: "web.example".into(),
        ..Default::default()
    };
    let h = ui.core.store.put(&host).unwrap();
    let choose = |name: &str| {
        ui.edit_host(&h);
        let mut f = ui.api().get_form();
        let names: Vec<String> = ui.api().get_highlight_names().iter().map(Into::into).collect();
        f.highlight = names.iter().position(|n| n == name).unwrap() as i32;
        ui.api().set_form(f);
        ui.save_form();
        // The tests have no event loop, which is what says a save is done.
        ui.state.borrow_mut().saving = false;
    };
    let has = || ui.core.host(&h).unwrap().options.highlight;
    let wait = |want: Option<&str>| {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while has().as_deref() != want {
            assert!(std::time::Instant::now() < until, "{:?} is not {want:?}", has());
            slint::platform::update_timers_and_animations();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    choose("Cisco IOS");
    wait(Some("cisco_ios"));
    choose("Pink");
    wait(Some(&id));
    profiles::remove(&ui.core.store, &ui.core.settings, &id).unwrap();
    ui.edit_host(&h);
    let names: Vec<String> = ui.api().get_highlight_names().iter().map(Into::into).collect();
    assert_eq!(names[ui.api().get_form().highlight as usize], "Deleted profile");
    choose("Default");
    wait(None);
}

#[test]
fn a_file_is_looked_over_before_anything_changes() {
    let w = world();
    let ui = &w.ui;
    let id = marks(ui, "Pink", "word", PINK);
    let text = profiles::export(&ui.core.settings, &[kept(ui, "Pink").profile]).unwrap();
    let mut found = profiles::parse(text.as_bytes()).unwrap();
    found[0].rules.clear();
    found.push(Profile { id: "standard".into(), name: "Theirs".into(), ..Default::default() });
    found.push(Profile { id: "fresh".into(), name: "Fresh".into(), ..Default::default() });
    open(ui);
    let before = names(ui);
    ui.highlight_look_over(found.clone());
    let rows: Vec<_> = page(ui).get_imports().iter().collect();
    assert_eq!(rows[0].conflict, "There is a profile Pink already.");
    assert_eq!(rows[1].conflict, "There is a profile Standard already.");
    assert_eq!((rows[2].conflict.as_str(), rows[2].can_replace), ("", false));
    assert_eq!(
        (rows[0].how, rows[0].detail.as_str()),
        (1, "Rules: 0"),
        "kept beside the other, unless picked"
    );
    // Cancelled: nothing changed.
    press(ui, "Cancel");
    assert_eq!(page(ui).get_imports().row_count(), 0);
    assert_eq!(names(ui), before);
    // Replace the first, skip the second, take the third.
    ui.highlight_look_over(found);
    page(ui).invoke_import_how(0, 0);
    page(ui).invoke_import_how(1, 2);
    page(ui).invoke_import_done(true);
    assert_eq!(names(ui).len(), before.len() + 1);
    let all = ui.core.highlight_profiles();
    assert!(find(&all, &id).unwrap().profile.rules.is_empty());
    assert_eq!(find(&all, "standard").unwrap().origin, Origin::BuiltIn);
    // One step back.
    ui.toast_action(last_toast(ui).id);
    ui.event(Event::Saved);
    assert_eq!(names(ui), before);
    assert_eq!(kept(ui, "Pink").profile.rules.len(), 1);
}

#[test]
fn what_the_organisation_decides_can_t_be_changed_here() {
    let org = Org(vec![
        (profiles::DEFAULT, RawValue::Str("log".into())),
        (profiles::CUSTOM, RawValue::Bool(false)),
        (profiles::EXPORT, RawValue::Bool(false)),
    ]);
    let w = world_with(Policy::load(&org));
    let ui = &w.ui;
    let s = session(&w, "ERROR word");
    open(ui);
    let p = page(ui);
    assert!(p.get_default_locked());
    assert_eq!(names(ui)[p.get_default() as usize], "Logs");
    assert!(!p.get_can_edit() && !p.get_can_add() && !p.get_can_import() && !p.get_can_export());
    // Asked all the same, nothing happens.
    let before = ui.core.highlight_profiles();
    p.invoke_rule_remove(0);
    p.invoke_rule_add();
    p.invoke_pick_default(0);
    assert_eq!(ui.core.highlight_profiles(), before);
    assert_eq!(ui.core.settings.text(profiles::DEFAULT), "log");
    // Nor does a session's or a host's choice count.
    let was = drawn(ui, &s).to_rgb8().unwrap();
    ui.highlight_session(&s.id, "none");
    assert_eq!(drawn(ui, &s).to_rgb8().unwrap().as_bytes(), was.as_bytes());
    press(ui, "Hosts");
    press(ui, "New host");
    assert!(ui.api().get_highlight_decided());
}

#[test]
fn a_rule_typed_just_before_leaving_the_page_is_kept() {
    let w = world();
    let ui = &w.ui;
    marks(ui, "Pink", "word", PINK);
    open(ui);
    pick(ui, "Pink");
    page(ui).invoke_rule_pick(0);
    fill(ui, |f| f.pattern = "other".into());
    ui.go("hosts");
    assert_eq!(kept(ui, "Pink").profile.rules[0].pattern, "other");
    assert!(!page(ui).get_shown());
}

#[test]
fn every_built_in_profile_and_reason_is_in_the_window_s_words() {
    // Looked for in the page's words: a new profile must be added there, to be translated.
    let words = include_str!("../../ui/highlight.slint");
    for e in profiles::catalogue(&[], &[], true) {
        let d = &e.profile.description;
        assert!(words.contains(&format!("if (id == \"{d}\") {{ return @tr(\"{d}\"); }}")), "{d}");
    }
    let w = world();
    let mut r = Rule::new("big", r"[\w\W]{900}{900}", 1);
    let say = |r: &Rule| {
        let p = Profile { name: "X".into(), rules: vec![r.clone()], ..Default::default() };
        profiles::save(&w.ui.core.store, &w.ui.core.settings, p).unwrap();
        open(&w.ui);
        pick(&w.ui, "X");
        rules(&w.ui)[0].problem.to_string()
    };
    assert_eq!(say(&r), "The pattern is too large to use.");
    r.pattern = String::new();
    assert_eq!(r.check().unwrap_err(), "the pattern is empty");
}

#[test]
fn a_recording_keeps_what_came_not_how_it_was_coloured() {
    let w = world();
    let ui = &w.ui;
    let pink = marks(ui, "Pink", "word", PINK);
    let _in = w._rt.enter();
    let (l, end) = shellglow_core::session::link();
    let s = ui.core.open_link("t", l, (40, 5));
    ui.show_session(&s);
    ui.highlight_session(&s.id, &pink);
    ui.core.settings.set("terminal.log_timestamps", shellglow_policy::Value::Bool(false)).unwrap();
    ui.core.record(&s.id, true).unwrap();
    let came = "a word, \x1b[32mgreen\x1b[0m, 日本 word\r\n";
    let data = shellglow_core::session::FromRemote::Data(came.into());
    w._rt.block_on(end.tx.send(data)).unwrap();
    super::wait_for("the text", &|| s.with(|t| t.row_text(0)).contains("green"));
    assert!(has(&drawn(ui, &s), PINK));
    ui.core.record(&s.id, false).unwrap();
    let log = ui.core.store.logs().unwrap().remove(0);
    let file = std::fs::read(&log.path).unwrap();
    assert_eq!(String::from_utf8_lossy(&file), came);
}

/// Profiles from a file, with one that replaces a profile that is there, taken as they come.
fn replace_by_import(ui: &Ui, name: &str, word: &str) {
    let mut theirs = kept(ui, name).profile;
    theirs.rules[0].pattern = word.into();
    ui.highlight_look_over(vec![theirs]);
    page(ui).invoke_import_how(0, 0);
    page(ui).invoke_import_done(true);
    assert_eq!(kept(ui, name).profile.rules[0].pattern, word);
}

#[test]
fn an_undo_is_not_undone_by_what_was_being_typed() {
    let w = world();
    let ui = &w.ui;
    marks(ui, "Pink", "word", PINK);
    open(ui);
    replace_by_import(ui, "Pink", "theirs");
    page(ui).invoke_rule_pick(0);
    fill(ui, |f| f.pattern = "half typed".into());
    ui.toast_action(last_toast(ui).id);
    // Whether the engine's word of it comes first or the typing settles first.
    for event_first in [true, false] {
        if event_first {
            ui.event(Event::Saved);
        }
        ui.highlight_keep();
        assert_eq!(kept(ui, "Pink").profile.rules[0].pattern, "word");
        assert_eq!(rules(ui)[0].pattern, "word");
        assert!(last_toast(ui).text.contains("changed meanwhile"));
        replace_by_import(ui, "Pink", "theirs");
        page(ui).invoke_rule_pick(0);
        fill(ui, |f| f.pattern = "half typed".into());
        ui.toast_action(last_toast(ui).id);
    }
    // A change that was kept isn't taken away by undoing what came before it: that is no longer offered.
    ui.highlight_keep();
    replace_by_import(ui, "Pink", "theirs");
    let offered = last_toast(ui).id;
    page(ui).invoke_rule_turn(0, false);
    assert!(ui.api().get_toasts().iter().all(|t| t.id != offered));
}

/// Nor by renaming a profile or restoring its rules, and an older offer goes with the newer one.
#[test]
fn an_undo_never_takes_a_later_rename_or_restore_with_it() {
    let w = world();
    let ui = &w.ui;
    marks(ui, "Pink", "word", PINK);
    open(ui);
    let offers = || ui.api().get_toasts().iter().filter(|t| t.action == "Undo").count();
    replace_by_import(ui, "Pink", "one");
    replace_by_import(ui, "Pink", "two");
    assert_eq!(offers(), 2);
    press(ui, "Rename");
    name_it(ui, "Rose");
    assert_eq!(offers(), 0);
    pick(ui, "Standard");
    press(ui, "Duplicate");
    name_it(ui, "Copy");
    replace_by_import(ui, "Copy", "(three)");
    assert_eq!(offers(), 1);
    press(ui, "Restore defaults");
    ui.prompt_done(true);
    assert_eq!(offers(), 0);
}

#[test]
fn renaming_keeps_the_rules_as_they_are_when_the_name_is_given() {
    let w = world();
    let ui = &w.ui;
    marks(ui, "Pink", "word", PINK);
    open(ui);
    replace_by_import(ui, "Pink", "theirs");
    let undo = last_toast(ui).id;
    press(ui, "Rename");
    ui.toast_action(undo);
    ui.event(Event::Saved);
    name_it(ui, "Rose");
    assert_eq!(kept(ui, "Rose").profile.rules[0].pattern, "word");
}

#[test]
fn terminals_follow_a_change_the_page_saw_first() {
    let w = world();
    let ui = &w.ui;
    let pink = marks(ui, "Pink", "other", PINK);
    let s = session(&w, "a word here");
    ui.highlight_session(&s.id, &pink);
    assert!(!has(&drawn(ui, &s), PINK));
    // Changed in the engine; the page opens before the engine's word of it comes.
    let mut p = kept(ui, "Pink").profile;
    p.rules[0].pattern = "word".into();
    ui.core.store.put(&p).unwrap();
    open(ui);
    ui.event(Event::Highlighting);
    assert!(has(&drawn(ui, &s), PINK));
}

#[test]
fn a_pattern_too_long_is_said_and_not_cut() {
    let w = world();
    let ui = &w.ui;
    marks(ui, "Pink", "word", PINK);
    open(ui);
    pick(ui, "Pink");
    page(ui).invoke_rule_pick(0);
    fill(ui, |f| {
        f.pattern = format!("{}b", "a".repeat(1000)).into();
        f.bold = true;
    });
    assert_eq!(page(ui).get_problem(), "The pattern is longer than 1000 characters.");
    ui.highlight_keep();
    let r = kept(ui, "Pink").profile.rules.remove(0);
    assert_eq!((r.pattern.as_str(), r.bold), ("word", true));
}

#[test]
fn a_file_read_after_the_page_was_left_is_let_go() {
    let w = world();
    let ui = &w.ui;
    open(ui);
    let now = ui.state.borrow().highlight.reading;
    let found = || vec![Profile { id: "x".into(), name: "X".into(), ..Default::default() }];
    ui.go("hosts");
    ui.highlight_read(now, found());
    open(ui);
    assert_eq!(page(ui).get_imports().row_count(), 0);
    let now = ui.state.borrow().highlight.reading;
    ui.highlight_read(now, found());
    assert_eq!(page(ui).get_imports().row_count(), 1);
}

#[test]
fn a_full_profile_takes_no_more_rules() {
    let w = world();
    let ui = &w.ui;
    let rules = (1..profiles::MAX_RULES).map(|i| Rule::new(&format!("r{i}"), "x", 1)).collect();
    let p = Profile { name: "Many".into(), rules, ..Default::default() };
    profiles::save(&ui.core.store, &ui.core.settings, p).unwrap();
    open(ui);
    pick(ui, "Many");
    assert!(!page(ui).get_rules_full());
    page(ui).invoke_rule_add();
    assert!(page(ui).get_rules_full());
    page(ui).invoke_rule_remove(0);
    assert!(!page(ui).get_rules_full());
}

#[test]
fn the_preview_is_as_tall_as_its_text_wraps() {
    let w = world();
    let ui = &w.ui;
    marks(ui, "Pink", "終", PINK);
    open(ui);
    pick(ui, "Pink");
    // The narrowest there is, 20 columns: wide characters fill ten to a row.
    page(ui).invoke_room(10.0);
    page(ui).set_sample("日本日本日本日本日本終".into());
    page(ui).invoke_sample_changed();
    let tall = page(ui).get_preview().size().height;
    assert!(has(&page(ui).get_preview(), PINK), "the last one, on the second row");
    page(ui).set_sample("one".into());
    page(ui).invoke_sample_changed();
    assert_eq!(page(ui).get_preview().size().height * 2, tall);
}

#[test]
fn a_host_s_profile_comes_before_the_default_and_after_the_session_s() {
    const BLUE: (u8, u8, u8) = (0, 85, 255);
    let w = world();
    let ui = &w.ui;
    let pink = marks(ui, "Pink", "word", PINK);
    let lime = marks(ui, "Lime", "word", LIME);
    let blue = marks(ui, "Blue", "word", BLUE);
    ui.core.settings.set(profiles::DEFAULT, shellglow_policy::Value::Str(pink)).unwrap();
    let mut host = shellglow_core::model::Host {
        label: "web".into(),
        address: "127.0.0.1".into(),
        ..Default::default()
    };
    host.options.highlight = Some(lime);
    host.options.port = Some(1);
    let h = ui.core.store.put(&host).unwrap();
    ui.refresh_hosts();
    let _in = w._rt.enter();
    ui.connect_host(&h);
    let s = ui.core.sessions().into_iter().find(|s| s.host.as_deref() == Some(h.as_str())).unwrap();
    s.with(|t| t.feed(b"\x1b[2J\x1b[Ha word here"));
    let seen = || {
        let image = drawn(ui, &s);
        [PINK, LIME, BLUE].map(|c| has(&image, c))
    };
    ui.rehighlight();
    assert_eq!(seen(), [false, true, false]);
    ui.highlight_session(&s.id, &blue);
    assert_eq!(seen(), [false, false, true]);
    ui.highlight_session(&s.id, "");
    assert_eq!(seen(), [false, true, false]);
}

/// Save a host's or folder's editor, and show it as the window does once it is saved. No event loop runs here.
fn save_look(ui: &Rc<Ui>, change: impl FnOnce(&mut crate::HostForm), done: impl Fn() -> bool) {
    let a = ui.api();
    let mut form = a.get_form();
    change(&mut form);
    a.set_form(form);
    ui.save_form();
    for _ in 0..500 {
        if done() {
            ui.state.borrow_mut().saving = false;
            return ui.refresh_hosts();
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("it wasn't saved: {}", a.get_form_problem());
}

#[test]
fn open_terminals_follow_a_host_or_folder_saved_with_another_look() {
    use shellglow_core::model::{Group, Host, Options};
    let w = world();
    let ui = &w.ui;
    let pink = marks(ui, "Pink", "word", PINK);
    let lime = marks(ui, "Lime", "word", LIME);
    let folder = Group { id: "g1".into(), name: "site".into(), ..Group::default() };
    ui.core.store.put_all(&[folder], "test").unwrap();
    for (id, group) in [("h1", Some("g1")), ("h2", Some("g1")), ("h3", None)] {
        let options = Options { port: Some(1), ..Options::default() };
        let (address, group) = ("127.0.0.1".to_string(), group.map(String::from));
        let host = Host { id: id.into(), label: id.into(), address, group, options, ..Host::default() };
        ui.core.store.put_all(&[host], "test").unwrap();
    }
    ui.refresh_hosts();
    let _in = w._rt.enter();
    let open = |id: &str| {
        ui.connect_host(id);
        let s = ui.core.sessions().into_iter().find(|s| s.host.as_deref() == Some(id)).unwrap();
        s.with(|t| t.feed(b"\x1b[2J\x1b[Ha word here"));
        s
    };
    let sessions = ["h1", "h2", "h3"].map(open);
    let seen = || {
        sessions.each_ref().map(|s| {
            let tab = ui.state.borrow().tabs.iter().position(|t| t.active == s.id).unwrap();
            ui.pick_tab(tab);
            let image = drawn(ui, s);
            [PINK, LIME].map(|c| has(&image, c))
        })
    };
    let (plain, is_pink, is_lime) = ([false; 2], [true, false], [false, true]);
    ui.rehighlight();
    assert_eq!(seen(), [plain; 3]);
    // Where a profile is in the editor's list.
    let at = |id: &str| {
        ui.state.borrow().form_highlights.iter().position(|p| p.as_deref() == Some(id)).unwrap() as i32
    };
    let of_host = |id: &str| ui.core.host(id).unwrap().options;
    let of_folder = || ui.core.groups().into_iter().find(|g| g.id == "g1").unwrap().options;

    ui.edit_host("h1");
    save_look(ui, |f| f.highlight = at(&pink), || of_host("h1").highlight.as_ref() == Some(&pink));
    assert_eq!(seen(), [is_pink, plain, plain]);
    // A folder's reaches the hosts in it that have none of their own.
    ui.edit_group("g1");
    save_look(ui, |f| f.highlight = at(&lime), || of_folder().highlight.as_ref() == Some(&lime));
    assert_eq!(seen(), [is_pink, is_lime, plain]);
    // One chosen for the session stays, whatever its host says.
    ui.highlight_session(&sessions[1].id, &pink);
    ui.edit_host("h2");
    save_look(ui, |f| f.highlight = at(&lime), || of_host("h2").highlight.as_ref() == Some(&lime));
    assert_eq!(seen(), [is_pink, is_pink, plain]);
    ui.highlight_session(&sessions[1].id, "");
    assert_eq!(seen(), [is_pink, is_lime, plain]);

    // The text size too, for that host alone.
    let cells = || sessions.each_ref().map(|s| ui.state.borrow().views[&s.id].renderer.cell());
    let before = cells();
    ui.edit_host("h3");
    save_look(ui, |f| f.font_size = "30".into(), || of_host("h3").font_size == Some(30));
    let after = cells();
    assert_eq!((before[0], before[1]), (after[0], after[1]));
    assert!(after[2].1 > before[2].1);
}
