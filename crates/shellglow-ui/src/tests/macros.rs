// SPDX-License-Identifier: GPL-3.0-only
//! Renaming a macro and changing its steps, as the Snippets page offers it.

use super::{FeaturesOff, World, controls, labelled, press, world, world_with};
use crate::MacroStepRow;
use shellglow_core::model::{Macro, MacroStep};
use shellglow_policy::Policy;
use slint::{ComponentHandle, Model};
use std::time::Duration;

fn typed(text: &str) -> MacroStep {
    MacroStep::Type { text: text.into() }
}
fn recorded(id: &str, label: &str, steps: Vec<MacroStep>) -> Macro {
    Macro { id: id.into(), label: label.into(), folder: "work".into(), delay_ms: 25, steps }
}
/// The Snippets page with these macros, in a window tall enough for an open editor.
fn page(w: &World, macros: &[Macro]) {
    w.ui.core.store.put_all(macros, "test").unwrap();
    w.ui.app.window().set_size(slint::LogicalSize::new(1200.0, 1600.0));
    w.ui.go("snippets");
    w.ui.refresh_snippets();
    settle();
}
fn settle() {
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
}
fn stored(w: &World, id: &str) -> Macro {
    w.ui.core.store.get::<Macro>(id).unwrap().unwrap()
}
fn set_step(w: &World, at: usize, change: impl FnOnce(&mut MacroStepRow)) {
    let steps = w.ui.api().get_macro_steps();
    let mut row = steps.row_data(at).unwrap();
    change(&mut row);
    steps.set_row_data(at, row);
}
fn rename(w: &World, label: &str) {
    let a = w.ui.api();
    let mut form = a.get_macro_form();
    form.label = label.into();
    a.set_macro_form(form);
}

#[test]
fn a_macro_is_renamed_and_edited_without_being_played() {
    let w = world();
    let a = w.ui.api();
    let wait = MacroStep::Wait { ms: 2100 };
    let ready = MacroStep::Expect { text: "ready".into(), timeout_ms: 5000 };
    let before =
        recorded("m1", "df", vec![typed("df -h\r"), wait.clone(), ready.clone(), typed("\u{1b}[A\r")]);
    page(&w, std::slice::from_ref(&before));
    // The line itself opens it: only Play plays.
    press(&w.ui, "df");
    settle();
    assert!(a.get_macro_open());
    assert_eq!(a.get_page(), "snippets");
    let shown: Vec<_> = a.get_macro_steps().iter().map(|s| (s.kind, s.text, s.seconds)).collect();
    assert_eq!(
        shown,
        [
            (0, "df -h<Enter>".into(), "".into()),
            (1, "".into(), "2.1".into()),
            (2, "ready".into(), "5".into()),
            (0, "<Up><Enter>".into(), "".into()),
        ]
    );
    // Through the fields themselves.
    labelled(&w.ui, "Name").first().unwrap().set_accessible_value("Disk space");
    controls(&w.ui, "What to type").first().unwrap().set_accessible_value("df -h /srv<Enter>");
    press(&w.ui, "Add step");
    settle();
    controls(&w.ui, "What to type").last().unwrap().set_accessible_value("exit<Enter>");
    press(&w.ui, "Save");
    settle();
    assert!(!a.get_macro_open(), "{}", a.get_macro_problem());
    assert_eq!(
        stored(&w, "m1"),
        Macro {
            label: "Disk space".into(),
            steps: vec![typed("df -h /srv\r"), wait, ready, typed("\u{1b}[A\r"), typed("exit\r")],
            ..before
        }
    );
    assert_eq!(a.get_macros().row_data(0).unwrap().title, "Disk space");
    // Steps change places and go.
    w.ui.macro_edit("m1");
    settle();
    controls(&w.ui, "Move down").first().unwrap().invoke_accessible_default_action();
    settle();
    // The row's own button, not the one of the list behind.
    w.ui.macro_step_remove(4);
    w.ui.macro_step_move(0, -1);
    w.ui.macro_step_move(3, 1);
    press(&w.ui, "Save");
    let steps = stored(&w, "m1").steps;
    assert_eq!(
        (steps.len(), &steps[0], &steps[1]),
        (4, &MacroStep::Wait { ms: 2100 }, &typed("df -h /srv\r"))
    );
}

#[test]
fn what_is_wrong_with_a_macro_is_said_and_nothing_is_saved() {
    let w = world();
    let a = w.ui.api();
    let first = recorded("m1", "one", vec![typed("a\r"), MacroStep::Wait { ms: 1000 }]);
    let second = recorded("m2", "two", vec![MacroStep::Run { macro_id: "m1".into() }]);
    let twin = recorded("m3", "one", vec![typed("b\r")]);
    page(&w, &[first.clone(), second, twin]);
    let refused = |said: &str| {
        w.ui.macro_save();
        assert!(a.get_macro_open());
        assert_eq!(a.get_macro_problem(), said);
        assert_eq!(stored(&w, "m1"), first);
    };
    w.ui.macro_edit("m1");
    rename(&w, "  ");
    refused("Give it a name.");
    assert_eq!(a.get_macro_name_problem(), "Give it a name.");
    rename(&w, " two ");
    refused("Another macro has this name.");
    // One it already shares with another recording may stay.
    rename(&w, "one");
    set_step(&w, 0, |s| s.text = "".into());
    refused("Step 1: Write what to type, or remove this step.");
    assert_eq!(a.get_macro_steps().row_data(0).unwrap().problem, "Write what to type, or remove this step.");
    set_step(&w, 0, |s| s.text = "a<Enter>".into());
    set_step(&w, 1, |s| s.seconds = "soon".into());
    refused("Step 2: Write a number of seconds, such as 2 or 0.5.");
    set_step(&w, 1, |s| s.kind = 3);
    refused("Step 2: Choose a macro.");
    // "two" plays this one.
    let two = a.get_macro_targets().iter().position(|n| n == "two").unwrap() as i32;
    set_step(&w, 1, |s| s.target = two);
    refused("Step 2: This would play the macro again from inside itself. Choose another macro.");
    w.ui.macro_step_remove(1);
    w.ui.macro_step_remove(0);
    refused("Add at least one step.");
    // Removed in another window meanwhile: what was written stays in view.
    w.ui.macro_step_add();
    set_step(&w, 0, |s| s.text = "c".into());
    w.ui.core.store.remove::<Macro>(&["m1".into()], "").unwrap();
    w.ui.macro_save();
    assert!(a.get_macro_open());
    assert_eq!(a.get_macro_problem(), "This was removed meanwhile, so it can't be changed any more.");
    assert!(w.ui.core.store.get::<Macro>("m1").unwrap().is_none());
}

#[test]
fn closing_a_changed_macro_asks_first() {
    let w = world();
    let a = w.ui.api();
    page(&w, &[recorded("m1", "one", vec![typed("a\r"), typed("b\r")])]);
    w.ui.macro_edit("m1");
    w.ui.macro_dismiss();
    assert!(!a.get_macro_open() && !a.get_prompt_open());
    let changes: [&dyn Fn(); 4] = [
        &|| rename(&w, "other"),
        &|| set_step(&w, 0, |s| s.text = "x".into()),
        &|| w.ui.macro_step_move(0, 1),
        &|| w.ui.macro_step_add(),
    ];
    for change in changes {
        w.ui.macro_edit("m1");
        change();
        w.ui.macro_dismiss();
        assert!(a.get_prompt_open() && a.get_macro_open());
        w.ui.prompt_done(false);
        assert!(a.get_macro_open());
        w.ui.macro_dismiss();
        w.ui.prompt_done(true);
        assert!(!a.get_macro_open());
    }
    assert_eq!(stored(&w, "m1").steps, [typed("a\r"), typed("b\r")]);
}

#[test]
fn a_removed_macro_another_plays_is_kept_until_changed() {
    let w = world();
    let gone = MacroStep::Run { macro_id: "gone".into() };
    page(&w, &[recorded("m1", "one", vec![typed("a\r"), gone.clone()])]);
    w.ui.macro_edit("m1");
    let names: Vec<String> = w.ui.api().get_macro_targets().iter().map(Into::into).collect();
    assert_eq!(names, ["A macro that was removed"]);
    rename(&w, "first");
    w.ui.macro_save();
    let m = stored(&w, "m1");
    assert_eq!((m.label.as_str(), &m.steps[1]), ("first", &gone));
}

#[test]
fn with_macros_turned_off_they_are_edited_but_not_played() {
    let w = world_with(Policy::load(&FeaturesOff));
    page(&w, &[recorded("m1", "one", vec![typed("a\r")])]);
    assert_eq!(controls(&w.ui, "Play").first().unwrap().accessible_enabled(), Some(false));
    press(&w.ui, "one");
    assert!(w.ui.api().get_macro_open());
    rename(&w, "first");
    w.ui.macro_save();
    assert_eq!(stored(&w, "m1").label, "first");
}
