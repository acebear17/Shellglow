// SPDX-License-Identifier: GPL-3.0-only
//! Resizing split panes without the pointer (#82): the shortcuts, the palette, the menu and the dividers.

use super::{World, click_again_at, hands, labelled, sent_to, world};
use crate::ui::Ui;
use shellglow_core::shortcuts::{Chord, Key as Bound};
use shellglow_core::workspace::Toward;
use slint::platform::{Key, WindowEvent};
use slint::{ComponentHandle, Model};

const HIDDEN: &str = "Panes can be resized when all of them are shown.";
const SIDE_BY_SIDE: &str = "Divider between panes side by side";
const ONE_ABOVE: &str = "Divider between panes one above the other";

/// The keys an action has now, as the window's key capture hands them over. Not sent as key events: on
/// Windows the headless backend can't tell Ctrl+Alt with an arrow from AltGr, as the real one does.
fn press_keys(ui: &Ui, action: &str) {
    let chord = ui.core.shortcuts().keys(action).unwrap_or_else(|| panic!("{action} has no keys"));
    let text: slint::SharedString = match chord.key {
        Bound::Left => Key::LeftArrow.into(),
        Bound::Right => Key::RightArrow.into(),
        Bound::Up => Key::UpArrow.into(),
        Bound::Down => Key::DownArrow.into(),
        Bound::Char(c) => c.to_ascii_lowercase().to_string().into(),
        other => panic!("{other:?} isn't pressed by this test"),
    };
    assert!(
        ui.api().invoke_shortcut(text, chord.ctrl, chord.alt, chord.shift, chord.meta),
        "{action}'s keys did nothing"
    );
}

/// Where each pane is, in hundredths of the tab, by its id.
fn places(ui: &Ui) -> Vec<(String, [i32; 4])> {
    let hundredths = |v: f32| (v * 100.0).round() as i32;
    ui.api().get_panes().iter().map(|p| (p.id.to_string(), [p.x, p.y, p.w, p.h].map(hundredths))).collect()
}
fn front(ui: &Ui) -> [i32; 4] {
    let id = ui.active().unwrap();
    places(ui).into_iter().find(|(i, _)| *i == id).unwrap().1
}

/// One pane on the left, two on the right one above the other, the lower one in front. Nothing has the
/// keyboard until time passes.
fn laid_out() -> World {
    let w = world();
    let _in = w._rt.enter();
    w.ui.local_shell();
    w.ui.split(true);
    w.ui.split(false);
    drop(_in);
    assert_eq!(front(&w.ui), [50, 50, 50, 50]);
    w
}

/// [`laid_out`], as in use: the terminal in front has the keyboard.
fn three() -> World {
    let w = laid_out();
    // Looking at the tree makes the panes, as drawing
    // them would.
    assert_eq!(labelled(&w.ui, SIDE_BY_SIDE).len(), 1);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(200));
    assert_eq!(w.ui.state.borrow().typing_in, w.ui.active());
    w
}

#[test]
fn the_shortcuts_resize_the_pane_in_front_which_keeps_the_keyboard() {
    let w = three();
    let ui = &w.ui;
    let pane = ui.active();
    press_keys(ui, "panes.resize_left");
    assert_eq!(front(ui), [45, 50, 55, 50]);
    press_keys(ui, "panes.resize_up");
    assert_eq!(front(ui), [45, 45, 55, 55]);
    press_keys(ui, "panes.resize_right");
    press_keys(ui, "panes.resize_down");
    assert_eq!(front(ui), [50, 50, 50, 50]);
    assert_eq!(ui.active(), pane);
    // Held down: it stops while every pane can still be used.
    for _ in 0..40 {
        press_keys(ui, "panes.resize_left");
        press_keys(ui, "panes.resize_up");
    }
    for (_, [_, _, w, h]) in places(ui) {
        assert!(w >= 8 && h >= 8, "{w} by {h}");
    }
    // The dividers moved with the panes, and nothing was laid out anew.
    let at: Vec<i32> = ui.api().get_dividers().iter().map(|d| (d.at * 100.0).round() as i32).collect();
    assert!(at.iter().all(|&at| (8..=92).contains(&at)) && at[0] < 50, "{at:?}");
    // What is kept for next time has the sizes.
    ui.remember_open();
    let kept = ui.core.store.get::<shellglow_core::workspace::Workspace>("last").unwrap().unwrap();
    let (saved, _) = kept.tabs[0].layout.layout();
    assert_eq!((saved[0].1.w * 100.0).round() as i32, places(ui)[0].1[2]);
}

#[test]
fn a_tab_with_one_pane_leaves_the_keys_to_its_program() {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    ui.local_shell();
    for id in ["panes.resize_left", "panes.bigger", "panes.even"] {
        assert!(!ui.run_action(id), "{id}");
    }
    ui.split(true);
    // Split one way only: the keys are Shellglow's, and there is nothing to move up.
    assert!(ui.run_action("panes.resize_up"));
    assert_eq!(front(ui), [50, 0, 50, 100]);
}

#[test]
fn nothing_is_resized_while_only_one_pane_is_shown() {
    let w = three();
    let ui = &w.ui;
    let before = places(ui);
    ui.toggle_focus_mode();
    press_keys(ui, "panes.resize_left");
    assert_eq!(ui.api().get_toasts().iter().last().unwrap().text, HIDDEN);
    assert_eq!(front(ui), [0, 0, 100, 100]);
    ui.toggle_focus_mode();
    assert_eq!(places(ui), before);
}

#[test]
fn a_pane_that_is_picked_while_only_one_is_shown_takes_its_place() {
    let w = three();
    let ui = &w.ui;
    let ids: Vec<String> = places(ui).into_iter().map(|(id, _)| id).collect();
    let shown = || places(ui).into_iter().map(|(id, _)| id).collect::<Vec<_>>();
    ui.toggle_focus_mode();
    assert_eq!(shown(), ids[2..]);
    // From elsewhere in the window, or with the keys.
    ui.show_pane(&ids[0]);
    assert_eq!((shown(), ui.active()), (ids[..1].to_vec(), Some(ids[0].clone())));
    ui.move_focus(Toward::Right);
    assert_eq!((shown(), ui.active()), (ids[1..2].to_vec(), Some(ids[1].clone())));
    ui.toggle_focus_mode();
    assert_eq!(shown(), ids);
}

/// Let some time pass, in milliseconds.
fn passes(ms: u64) {
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(ms));
}

#[test]
fn the_keyboard_goes_to_the_next_pane_though_the_find_bar_is_open() {
    let w = three();
    let ui = &w.ui;
    for (alone, to) in [(false, Toward::Left), (true, Toward::Right)] {
        if alone {
            ui.toggle_focus_mode();
        }
        // Looking at the tree makes the panes, as drawing them would.
        assert_eq!(labelled(ui, SIDE_BY_SIDE).is_empty(), alone);
        passes(200);
        ui.api().set_find_open(true);
        assert!(!labelled(ui, "Find in this terminal").is_empty());
        passes(200);
        let left = ui.active();
        ui.move_focus(to);
        passes(0);
        assert!(labelled(ui, "Find in this terminal").is_empty());
        passes(200);
        assert_ne!(ui.active(), left);
        assert_eq!(ui.state.borrow().typing_in, ui.active());
    }
}

#[test]
fn the_palette_the_menu_and_keys_of_ones_own_resize_too() {
    let w = three();
    let ui = &w.ui;
    // No keys until someone gives them.
    assert_eq!(ui.core.shortcuts().keys("panes.bigger"), None);
    ui.core.change_shortcuts(|k| k.set("panes.bigger", Chord::parse("Ctrl+Alt+B").unwrap(), false)).unwrap();
    press_keys(ui, "panes.bigger");
    assert_eq!(front(ui), [45, 45, 55, 55]);

    ui.palette_search("even out");
    let even = ui.api().get_palette().iter().position(|p| p.id == "do:panes.even").unwrap();
    ui.palette_run(even as i32);
    assert_eq!(front(ui), [50, 50, 50, 50]);

    let pane = ui.active().unwrap();
    // Ctrl keeps the menu where a right click pastes.
    ui.mouse(&pane, 1, 2, 1.0, 1.0, true, false, false);
    let menu: Vec<(String, String)> =
        ui.api().get_menu().iter().map(|r| (r.id.to_string(), r.title.to_string())).collect();
    for (id, title) in
        [("panes.bigger", "Bigger pane"), ("panes.smaller", "Smaller pane"), ("panes.even", "Even out panes")]
    {
        assert!(menu.contains(&(id.into(), title.into())), "{menu:?}");
    }
    ui.term_action("panes.smaller");
    assert_eq!(front(ui), [55, 55, 45, 45]);
}

#[test]
fn a_tab_with_one_pane_offers_no_sizes() {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    ui.local_shell();
    ui.palette_search("pane");
    assert!(!ui.api().get_palette().iter().any(|p| p.id.starts_with("do:panes.resize")));
    ui.mouse(&ui.active().unwrap(), 1, 2, 1.0, 1.0, true, false, false);
    assert!(!ui.api().get_menu().iter().any(|r| r.id == "panes.even"));
}

/// Press a key without letting time pass, so the terminal doesn't take the keyboard back in between.
fn tap(ui: &Ui, key: Key) {
    let text: slint::SharedString = key.into();
    ui.app.window().dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    ui.app.window().dispatch_event(WindowEvent::KeyReleased { text });
}

/// Tab until the divider side by side has the keyboard. The arrow that tells moves it a step.
fn tab_to_the_divider(ui: &Ui) {
    let reached = (0..150).any(|_| {
        tap(ui, Key::Tab);
        tap(ui, Key::RightArrow);
        front(ui)[0] == 55
    });
    assert!(reached, "Tab never reaches the divider");
}

#[test]
fn a_divider_is_a_slider_the_keyboard_and_a_screen_reader_can_move() {
    // A terminal keeps Tab for its program, so this starts before it takes the keyboard.
    let w = laid_out();
    let ui = &w.ui;
    let side = labelled(ui, SIDE_BY_SIDE).remove(0);
    assert_eq!(labelled(ui, ONE_ABOVE).len(), 1);
    assert_eq!(side.accessible_value().as_deref(), Some("50"));
    side.invoke_accessible_increment_action();
    assert_eq!(front(ui), [55, 50, 45, 50]);
    side.invoke_accessible_decrement_action();
    assert_eq!(front(ui), [50, 50, 50, 50]);

    // Tab reaches it; the arrows move it and Home evens the panes out.
    tab_to_the_divider(ui);
    tap(ui, Key::RightArrow);
    assert_eq!(front(ui)[0], 60);
    tap(ui, Key::Home);
    assert_eq!(front(ui), [50, 50, 50, 50]);
}

#[test]
fn escape_on_a_divider_gives_the_keyboard_to_the_terminal_in_front() {
    let w = world();
    let ui = &w.ui;
    // Side by side, with their other ends here: what is typed into either is seen.
    let (s, mut end) = hands::linked(&w, "front");
    let (_beside, mut other) = hands::linked(&w, "beside");
    let tab = ui.api().get_tabs().row_data(0).unwrap().id;
    ui.tab_into(&tab);
    assert_eq!((ui.active(), front(ui)), (Some(s.id.clone()), [50, 0, 50, 100]));
    // With the find bar open, a terminal doesn't take the keyboard by itself.
    ui.api().set_find_open(true);
    tab_to_the_divider(ui);
    passes(200);
    assert_eq!(ui.state.borrow().typing_in, None);
    let sizes = front(ui);
    assert_eq!(sent_to(&mut end), b"");
    tap(ui, Key::Escape);
    // At once: the next key isn't for the divider any more, it is for the terminal.
    passes(0);
    tap(ui, Key::RightArrow);
    assert_eq!(front(ui), sizes);
    assert_eq!((sent_to(&mut end), sent_to(&mut other)), (b"\x1b[C".to_vec(), Vec::new()));
    passes(200);
    assert_eq!(ui.state.borrow().typing_in, ui.active());
}

#[test]
fn the_keyboard_is_given_back_to_no_other_pane() {
    let w = three();
    let ui = &w.ui;
    for (id, _) in places(ui) {
        ui.pick_pane(&id);
        passes(0);
        assert_eq!(labelled(ui, SIDE_BY_SIDE).len(), 1);
        passes(200);
        ui.api().set_back_to_pane(ui.api().get_back_to_pane() + 1);
        passes(0);
        assert_eq!(ui.state.borrow().typing_in, Some(id));
    }
}

#[test]
fn find_opened_right_after_escape_on_a_divider_keeps_the_keyboard() {
    let w = laid_out();
    let ui = &w.ui;
    tab_to_the_divider(ui);
    tap(ui, Key::Escape);
    passes(0);
    assert_eq!(ui.state.borrow().typing_in, ui.active());
    ui.api().set_find_open(true);
    passes(0);
    assert!(!labelled(ui, "Find in this terminal").is_empty());
    passes(200);
    assert_eq!(ui.state.borrow().typing_in, None);
}

#[test]
fn a_click_in_the_find_bar_right_after_escape_on_a_divider_takes_the_keyboard_there() {
    let w = laid_out();
    let ui = &w.ui;
    ui.api().set_find_open(true);
    tab_to_the_divider(ui);
    let field = labelled(ui, "Find in this terminal").remove(0);
    let (at, size) = (field.absolute_position(), field.size());
    tap(ui, Key::Escape);
    passes(0);
    assert_eq!(ui.state.borrow().typing_in, ui.active());
    click_again_at(ui, at.x + size.width / 2.0, at.y + size.height / 2.0);
    passes(200);
    assert_eq!(ui.state.borrow().typing_in, None);
}
