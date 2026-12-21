// SPDX-License-Identifier: GPL-3.0-only
//! Terminals an AI program holds, and views of what one runs: what their tab and their strip say, what a
//! person does about them, and that nothing a person types there goes anywhere.

use super::{World, controls, labelled, press, sent_to, three_tabs, titles, wait_for, world};
use shellglow_core::access::{Grant, Handling, Mode, Scope, Tool, Why};
use shellglow_core::engine::Event;
use shellglow_core::live::{Held, HeldAs, Live, Notice, State};
use shellglow_core::session::LinkEnd;
use slint::{ComponentHandle, Model};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

/// AI access on, for a profile that never used it: the careful defaults count.
fn ai_on(w: &World) -> Arc<shellglow_core::access::Gate> {
    let _in = w._rt.enter();
    assert!(!w.ui.core.ai_as_before());
    w.ui.core.set_ai(true).unwrap();
    w.ui.core.gate().unwrap()
}
/// A terminal in a tab in front, whose other end the test holds.
fn linked(w: &World, name: &str) -> (Arc<Live>, LinkEnd) {
    let (l, end) = shellglow_core::session::link();
    let s = {
        let _in = w._rt.enter();
        w.ui.core.open_link(name, l, (80, 24))
    };
    w.ui.show_session(&s);
    wait_for("the terminal", &|| s.state() == State::Ready);
    (s, end)
}
/// Claude gets a terminal as its own, as a shared one, or as a view of what it runs; the window hears of it.
fn hand(w: &World, s: &Live, kind: HeldAs) {
    let to = Held { program: Some("claude".into()), name: "Claude".into(), kind };
    s.hand_to(to, true).unwrap();
    if kind == HeldAs::View {
        s.read_only.store(true, Ordering::Relaxed);
    }
    w.ui.session_event(&s.id, Notice::Hands);
}
fn session(w: &World, title: &str) -> Arc<Live> {
    w.ui.core.sessions().into_iter().find(|s| s.title() == title).unwrap()
}
fn tab(w: &World, at: usize) -> crate::TabRow {
    w.ui.api().get_tabs().row_data(at).unwrap()
}
fn pane(w: &World, id: &str) -> crate::PaneRow {
    w.ui.touch_pane(id);
    w.ui.api().get_panes().iter().find(|p| p.id == id).unwrap()
}
fn toasts(w: &World) -> Vec<crate::ToastRow> {
    w.ui.api().get_toasts().iter().collect()
}
/// Nothing reached the other end, also not a moment later.
fn nothing_sent(end: &mut LinkEnd) {
    std::thread::sleep(Duration::from_millis(60));
    assert_eq!(sent_to(end), b"", "nothing a person types where a program types goes anywhere");
}
fn set(w: &World, key: &str, on: bool) {
    w.ui.core.change_setting(key, shellglow_policy::Value::Bool(on)).unwrap();
}

#[test]
fn a_tab_says_which_program_holds_its_terminal_and_how_that_program_is_doing() {
    let w = world();
    let ui = &w.ui;
    let gate = ai_on(&w);
    three_tabs(&w);
    ui.app.show().unwrap();
    assert!(
        !tab(&w, 1).held && tab(&w, 1).held_text.is_empty(),
        "a terminal of the person's own has no mark"
    );
    let (one, two, three) = (session(&w, "one"), session(&w, "two"), session(&w, "three"));
    hand(&w, &two, HeldAs::Own);
    hand(&w, &three, HeldAs::View);
    // A program that only passed by leaves the other mark, with other words.
    one.used_by_ai("Claude");
    ui.session_event(&one.id, Notice::UsedByAi);
    assert_eq!(
        titles(ui),
        ["one", "two \u{b7} Claude", "three \u{b7} Claude"],
        "the program is in the tab's name"
    );
    let held: Vec<(bool, bool, bool)> =
        ui.api().get_tabs().iter().map(|t| (t.ai_used, t.held, t.held_view)).collect();
    assert_eq!(held, [(true, false, false), (false, true, false), (false, true, true)]);
    assert_eq!(labelled(ui, "Used by Claude").len(), 1, "only the one it passed by");
    assert_eq!(tab(&w, 1).holder, "Claude");
    assert_eq!(tab(&w, 1).held_state, 4);
    assert_eq!(tab(&w, 1).held_text, "Claude is using this terminal: Idle");
    assert_eq!(tab(&w, 2).held_text, "Shows what Claude runs: Idle");
    // The words are the tab's own description, for whoever can't see the mark.
    let named = labelled(ui, "two \u{b7} Claude");
    let said = named.iter().filter_map(|e| e.accessible_description()).map(|d| d.to_string());
    assert!(said.into_iter().any(|d| d == "Claude is using this terminal: Idle"));
    // Paused: said in the tab too.
    assert!(gate.pause(Some("claude")));
    ui.ai_live();
    assert_eq!(tab(&w, 1).held_state, 3);
    assert_eq!(tab(&w, 1).held_text, "Claude is using this terminal: Paused by you");
    // Marks for what passes turned off: who holds a terminal is still said, and that it is paused; that a
    // program passed by, or is idle, isn't.
    set(&w, "ai_terminals.activity_marks", false);
    ui.refresh_tabs();
    assert!(!tab(&w, 0).ai_used && labelled(ui, "Used by Claude").is_empty());
    assert!(tab(&w, 1).held && tab(&w, 2).held);
    assert_eq!(tab(&w, 1).held_state, 3, "paused is no passing thing");
    assert!(gate.resume(Some("claude")).unwrap());
    ui.ai_live();
    assert_eq!(tab(&w, 1).held_state, 0);
    assert_eq!(tab(&w, 1).held_text, "Claude is using this terminal");
    assert_eq!(tab(&w, 2).held_text, "Shows what Claude runs");
    assert_eq!(titles(ui)[1], "two \u{b7} Claude");
    // Taken back: the tab is the person's again.
    ui.ai_do(&two.id, "take-over");
    assert!(!tab(&w, 1).held);
    assert_eq!(titles(ui)[1], "two");
}

#[test]
fn a_terminal_an_ai_program_opens_comes_in_behind_unless_asked_in_front() {
    let w = world();
    let ui = &w.ui;
    three_tabs(&w);
    ui.go("hosts");
    let front = ui.active().unwrap();
    let opened = |name: &str, held: bool| {
        let s = {
            let _in = w._rt.enter();
            let link = shellglow_core::session::replay(vec![(9_000_000, Vec::new())]);
            ui.core.open_link(name, link, (80, 24))
        };
        if held {
            let to = Held { program: Some("claude".into()), name: "Claude".into(), kind: HeldAs::Own };
            s.hand_to(to, false).unwrap();
        }
        ui.event(Event::Opened(s.id.clone()));
        s
    };
    // The program's own terminal gets its tab, and the person stays where they are.
    let own = opened("four", true);
    assert_eq!(titles(ui), ["one", "two", "three", "four \u{b7} Claude"]);
    assert_eq!(ui.active().as_deref(), Some(front.as_str()));
    assert_eq!(ui.api().get_page(), "hosts");
    assert!(!tab(&w, 3).active);
    assert!(ui.api().get_panes().iter().all(|p| p.id != own.id), "nothing of it is laid out in front");
    // They asked for new AI terminals in front.
    set(&w, "ai_terminals.focus_new", true);
    let next = opened("five", true);
    assert_eq!(ui.active().as_deref(), Some(next.id.as_str()));
    assert_eq!(ui.api().get_page(), "terminal");
    // One that is nobody's but the person's comes to the front as it always did.
    set(&w, "ai_terminals.focus_new", false);
    ui.go("hosts");
    let plain = opened("six", false);
    assert_eq!(ui.active().as_deref(), Some(plain.id.as_str()));
    assert_eq!(ui.api().get_page(), "terminal");
}

#[test]
fn the_strip_of_a_held_terminal_says_how_it_stands_and_each_control_does_its_thing() {
    let w = world();
    let ui = &w.ui;
    let gate = ai_on(&w);
    let (s, _end) = linked(&w, "t");
    ui.app.show().unwrap();
    assert!(!pane(&w, &s.id).ai.on, "a terminal of the person's own has no strip");
    assert!(controls(ui, "Pause Claude").is_empty());
    hand(&w, &s, HeldAs::Own);
    let bar = pane(&w, &s.id).ai;
    assert!(bar.on && !bar.view && !bar.paused && !bar.kept);
    assert_eq!(bar.program, "Claude");
    assert_eq!((bar.profile, bar.profile_text.as_str()), (1, "Assisted"));
    assert_eq!((bar.state, bar.state_text.as_str()), (4, "Idle"));
    assert!(!labelled(ui, "Assisted").is_empty(), "the profile is named, by its mark too");
    // Pause, then let it go on: the program, in the core.
    press(ui, "Pause Claude");
    assert_eq!(gate.paused(Some("claude")).map(|p| p.why), Some(Why::Person));
    let bar = pane(&w, &s.id).ai;
    assert!(bar.paused);
    assert_eq!((bar.state, bar.state_text.as_str()), (3, "Paused by you"));
    assert!(controls(ui, "Pause Claude").is_empty());
    // The button that paused it lets it go on now. A press that comes at once may have been meant to pause:
    // it lets nothing go on, and says so.
    press(ui, "Resume Claude");
    assert!(gate.paused(Some("claude")).is_some());
    assert_eq!(toasts(&w).last().unwrap().text, ui.say("ai-resume-again", "Claude", ""));
    // Once the button has been there for a moment, it does what it says.
    ui.resume_calm();
    press(ui, "Resume Claude");
    assert!(gate.paused(Some("claude")).is_none());
    assert_eq!(pane(&w, &s.id).ai.state, 4);
    // Paused anew, the button is new again: the moment counts from this pause, not from the one before.
    press(ui, "Pause Claude");
    assert!(pane(&w, &s.id).ai.paused);
    press(ui, "Resume Claude");
    assert!(gate.paused(Some("claude")).is_some());
    // From the menu or the palette it is chosen by its name, and counts at once.
    ui.ai_do(&s.id, "resume");
    assert!(gate.paused(Some("claude")).is_none());
    // Take over: this terminal goes back to the person, and no program gets it again by itself.
    press(ui, "Take over this terminal");
    assert!(s.held().is_none() && s.hands().taken);
    assert!(!pane(&w, &s.id).ai.on);
    assert_eq!(toasts(&w).last().unwrap().text, ui.say("ai-taken-over", "", ""));
    // Stop: the program lets go of what it holds there and is paused; the toast lets it go on.
    hand(&w, &s, HeldAs::Own);
    press(ui, "Stop Claude everywhere");
    assert!(s.held().is_none());
    assert_eq!(gate.paused(Some("claude")).map(|p| p.why), Some(Why::Person));
    let said = toasts(&w).pop().unwrap();
    assert_eq!(said.text, ui.say("ai-stopped-everywhere", "Claude", "0"));
    assert_eq!(said.action, "Resume");
    ui.toast_action(said.id);
    assert!(gate.paused(Some("claude")).is_none());
}

#[test]
fn a_narrow_strip_has_its_controls_in_one_menu_and_a_view_can_not_be_taken_over() {
    let w = world();
    let ui = &w.ui;
    let gate = ai_on(&w);
    let (s, _end) = linked(&w, "t");
    let (v, _other) = linked(&w, "v");
    hand(&w, &s, HeldAs::Own);
    hand(&w, &v, HeldAs::View);
    ui.app.show().unwrap();
    // With room, the strip has its buttons side by side. Made narrow, they are gone and the menu's is there.
    ui.show_session(&s);
    assert!(!controls(ui, "Pause Claude").is_empty());
    // The profile is named twice: by its bars, for a screen reader, and in words beside them.
    assert_eq!(labelled(ui, "Assisted").len(), 2);
    assert!(controls(ui, "AI program controls").is_empty(), "nothing more to offer than the buttons");
    ui.show_session(&v);
    let menu = || ui.api().get_menu().iter().map(|r| r.id.to_string()).collect::<Vec<_>>();
    ui.ai_do(&s.id, "menu");
    assert!(ui.api().get_menu_open());
    assert_eq!(menu(), ["pause", "take-over", "stop"]);
    let titles: Vec<String> = ui.api().get_menu().iter().map(|r| r.title.to_string()).collect();
    assert_eq!(titles, ["Pause Claude", "Take over this terminal", "Stop Claude everywhere"]);
    // What only takes from the program is never dropped; what gives it something is.
    assert!(ui.menu_takes_from_ai("pause") && ui.menu_takes_from_ai("stop"));
    assert!(ui.menu_takes_from_ai("take-over") && !ui.menu_takes_from_ai("resume"));
    ui.menu_pick("pause");
    assert!(gate.paused(Some("claude")).is_some());
    ui.ai_do(&s.id, "menu");
    assert_eq!(menu(), ["resume", "take-over", "stop"]);
    ui.menu_pick("resume");
    assert!(gate.paused(Some("claude")).is_none());
    // A view shows what the program runs: it says so, and there is nothing to take over.
    let bar = pane(&w, &v.id).ai;
    assert!(bar.on && bar.view);
    assert!(
        !labelled(ui, "A view, not a shell: it shows what the program runs. Nothing can be typed here.")
            .is_empty()
    );
    ui.ai_do(&v.id, "menu");
    assert_eq!(menu(), ["pause", "stop"]);
    ui.ai_do(&v.id, "take-over");
    assert!(v.is_view(), "a view stays a view");
    // The same from the keyboard, by name, for the terminal in front.
    let offered: Vec<String> = ui.ai_commands().into_iter().map(|c| c.0).collect();
    assert_eq!(offered, ["pause", "stop"]);
    ui.pick_tab(0);
    let offered: Vec<String> = ui.ai_commands().into_iter().map(|c| c.0).collect();
    assert_eq!(offered, ["pause", "take-over", "stop"]);
    // Found by its name and run from there, the terminal is the person's again.
    ui.palette_search("");
    ui.palette_search("take over this terminal");
    let found = |what: &str| {
        let end = format!("{}{what}", crate::ui::AI_PART);
        ui.api().get_palette().iter().position(|r| r.id.starts_with("ai:") && r.id.ends_with(end.as_str()))
    };
    assert_eq!(found("take-over"), Some(0), "the command is the first thing found under its own name");
    ui.palette_run(0);
    assert!(s.held().is_none());
    // A command is about the terminal it was found for. Run with another in front by then, it still does what
    // it said to the program it named, and nothing to the one in front.
    ui.show_session(&v);
    ui.palette_search("");
    ui.palette_search("pause claude");
    let at = found("pause").unwrap();
    ui.pick_tab(0);
    assert_eq!(ui.active().as_deref(), Some(s.id.as_str()));
    ui.palette_run(i32::try_from(at).unwrap());
    assert!(gate.paused(Some("claude")).is_some());
    // And one about a terminal that changed hands since it was found does nothing at all.
    ui.palette_search("");
    ui.palette_search("share with ai agent");
    let at = found("share").unwrap();
    hand(&w, &s, HeldAs::Shared);
    ui.palette_run(i32::try_from(at).unwrap());
    assert!(!ui.api().get_share_open());
    assert!(s.held().is_some());
}

#[test]
fn two_terminals_that_read_alike_are_told_apart_by_where_they_are() {
    let w = world();
    let ui = &w.ui;
    ai_on(&w);
    let (a, _one) = linked(&w, "web");
    let (b, _two) = linked(&w, "web");
    let (c, _three) = linked(&w, "db");
    ui.app.show().unwrap();
    // Two tabs with one name: a yes to sharing "web" would say neither which. Each says its tab as well.
    let web = ui.terminal_words(&a.id);
    assert_eq!(ui.terminal_words(&b.id), web);
    assert_eq!(ui.terminal_told_apart(&a.id), format!("{web} \u{b7} tab 1"));
    assert_eq!(ui.terminal_told_apart(&b.id), format!("{web} \u{b7} tab 2"));
    // One that reads like no other is named as ever.
    assert_eq!(ui.terminal_told_apart(&c.id), ui.terminal_words(&c.id));
    // Side by side in one tab, and still alike: the place in the tab is said too.
    ui.pick_tab(0);
    let other = ui.api().get_tabs().iter().find(|t| !t.active).unwrap().id.to_string();
    ui.tab_into(&other);
    assert_eq!(ui.tab_title_of(&a.id), ui.tab_title_of(&b.id), "one tab holds both");
    if ui.terminal_words(&a.id) == ui.terminal_words(&b.id) {
        let both = [ui.terminal_told_apart(&a.id), ui.terminal_told_apart(&b.id)];
        assert!(both.iter().all(|n| n.contains("tab 1, terminal ")), "{both:?}");
    }
    assert_ne!(ui.terminal_told_apart(&a.id), ui.terminal_told_apart(&b.id));
}

#[test]
fn a_strip_makes_room_by_what_its_words_need_and_never_cuts_a_button() {
    let w = world();
    let ui = &w.ui;
    ai_on(&w);
    let (s, _end) = linked(&w, "t");
    // A program with a long name: what fits is measured in the words shown, not guessed from the width.
    let long = "Claude for the infrastructure team on the second floor, east";
    let to = Held { program: Some("claude".into()), name: long.into(), kind: HeldAs::Own };
    s.hand_to(to, true).unwrap();
    ui.session_event(&s.id, Notice::Hands);
    ui.app.show().unwrap();
    let pause = format!("Pause {long}");
    // Less and less room: the profile's name gives way first, and the buttons only after it. The bars say the
    // profile all along, and once the buttons are gone the menu has them. Nothing that gave way comes back.
    let mut seen = Vec::new();
    for wide in (720..=2400u32).rev().step_by(20) {
        ui.app.window().set_size(slint::PhysicalSize::new(wide, 820));
        let named = labelled(ui, "Assisted").len();
        assert!((1..=2).contains(&named), "the bars say the profile at {wide}");
        let buttons = !controls(ui, &pause).is_empty();
        assert_eq!(buttons, !controls(ui, "Take over this terminal").is_empty(), "at {wide}");
        assert_eq!(buttons, controls(ui, "AI program controls").is_empty(), "buttons or the menu at {wide}");
        if seen.last() != Some(&(named == 2, buttons)) {
            seen.push((named == 2, buttons));
        }
    }
    assert_eq!(seen, [(true, true), (false, true), (false, false)]);
}

#[test]
fn what_is_typed_into_a_held_terminal_goes_nowhere_and_the_terminal_says_whose_it_is() {
    let w = world();
    let ui = &w.ui;
    ai_on(&w);
    let (s, mut end) = linked(&w, "t");
    ui.app.show().unwrap();
    hand(&w, &s, HeldAs::Shared);
    // A key: taken, sent nowhere, and said.
    assert!(ui.key(&s.id, "a", false, false, false, false));
    assert!(ui.key(&s.id, "\n", false, false, false, false));
    nothing_sent(&mut end);
    // Tab isn't typed there either: it goes on to the strip and its buttons.
    assert!(!ui.key(&s.id, "\t", false, false, false, false));
    nothing_sent(&mut end);
    let bar = pane(&w, &s.id).ai;
    assert!(bar.kept);
    assert_eq!(bar.kept_text, "Claude is using this terminal. What you typed wasn't sent.");
    // It goes by itself.
    i_slint_backend_testing::mock_elapsed_time(crate::hands::KEPT_SHOWN + Duration::from_millis(100));
    assert!(!pane(&w, &s.id).ai.kept);
    // Pasted or dropped: no question about a text that won't be sent, and nothing sent.
    ui.paste(&s.id, "rm -rf /tmp/x\nsudo ls\n".into());
    assert!(!ui.api().get_paste_open());
    nothing_sent(&mut end);
    assert!(pane(&w, &s.id).ai.kept);
    i_slint_backend_testing::mock_elapsed_time(crate::hands::KEPT_SHOWN + Duration::from_millis(100));
    // The wheel only looks; the core's own word that it kept something back shows the same.
    ui.wheel(&s.id, 40.0, 10.0, 10.0, false, false);
    nothing_sent(&mut end);
    assert!(!pane(&w, &s.id).ai.kept);
    ui.session_event(&s.id, Notice::Kept);
    assert!(pane(&w, &s.id).ai.kept);
    // Taken over from there: only what is typed from now on is sent. Nothing of before comes after.
    let take = controls(ui, "Take over this terminal");
    assert_eq!(take.len(), 2, "on the strip, and beside the words");
    press(ui, "Take over this terminal");
    assert!(s.held().is_none());
    assert!(!pane(&w, &s.id).ai.kept && !pane(&w, &s.id).ai.on);
    assert!(ui.key(&s.id, "b", false, false, false, false));
    wait_for("bytes", &|| !end.rx.is_empty());
    assert_eq!(sent_to(&mut end), b"b");
}

#[test]
fn nothing_can_be_typed_into_a_view_and_it_says_so() {
    let w = world();
    let ui = &w.ui;
    ai_on(&w);
    let (v, mut end) = linked(&w, "v");
    ui.app.show().unwrap();
    hand(&w, &v, HeldAs::View);
    assert!(ui.key(&v.id, "a", false, false, false, false));
    ui.paste(&v.id, "ls\n".into());
    nothing_sent(&mut end);
    let bar = pane(&w, &v.id).ai;
    assert!(bar.kept);
    assert_eq!(bar.kept_text, "Nothing can be typed here");
    assert!(controls(ui, "Take over this terminal").is_empty(), "a view is nobody's to take over");
    // Read only can't be switched off there.
    ui.term_action("read-only");
    assert!(v.read_only.load(Ordering::Relaxed));
}

#[test]
fn sharing_a_terminal_is_asked_first_and_says_why_when_it_can_not_be() {
    let w = world();
    let ui = &w.ui;
    ai_on(&w);
    let (s, _end) = linked(&w, "db");
    ui.app.show().unwrap();
    let id = ui.api().get_tabs().row_data(0).unwrap().id.to_string();
    let menu = || ui.api().get_menu().iter().map(|r| r.id.to_string()).collect::<Vec<_>>();
    let ask = || {
        ui.tab_menu(&id);
        assert!(menu().contains(&"share-ai".to_string()), "{:?}", menu());
        ui.menu_pick("share-ai");
        assert_eq!(ui.api().get_tabs().row_count(), 1, "the tab is still there");
        assert!(ui.api().get_share_open());
        ui.api().get_share()
    };
    // No program is connected: said, with nothing to confirm.
    let asked = ask();
    assert_eq!(asked.problem, ui.say("share-none", "", ""));
    assert!(controls(ui, "Share").is_empty());
    press(ui, "Cancel");
    assert!(!ui.api().get_share_open());
    // One is, but the rules don't let it type here.
    ui.core.connect_program("claude", "Claude").unwrap();
    let asked = ask();
    assert_eq!(asked.program, "Claude");
    assert_eq!(asked.problem, ui.say("share-no-rules", "", ""));
    assert!(controls(ui, "Share").is_empty());
    ui.share_done(true);
    assert!(s.held().is_none(), "nothing is shared past a reason not to");
    // With a rule that lets it: who, where, under which profile, and what it will see and do.
    let rule = Grant {
        scope: Scope::All,
        tools: Tool::ALL.into_iter().collect(),
        mode: Mode::Ask,
        ..Grant::default()
    };
    ui.core.set_grants(vec![rule]).unwrap();
    let asked = ask();
    assert_eq!(asked.problem, "");
    assert_eq!((asked.terminal.as_str(), asked.host.as_str()), ("db", "This computer"));
    assert_eq!(asked.profile, "Assisted");
    assert_eq!(asked.sees, ui.say("share-sees", "", ""));
    assert_eq!(asked.does, ui.say("share-does-ask", "", ""));
    assert!(!labelled(ui, "Terminal: db on This computer").is_empty());
    assert!(
        !labelled(
            ui,
            "The strip under the terminal has Pause, Take over and Stop. Sharing ends when you take over."
        )
        .is_empty()
    );
    // Sharing turned off in the settings: said instead of the button.
    set(&w, "ai_access.share_terminals", false);
    ui.share_pick(0);
    assert_eq!(ui.api().get_share().problem, ui.say("share-no-off", "", ""));
    assert!(controls(ui, "Share").is_empty());
    set(&w, "ai_access.share_terminals", true);
    // With more than one program connected, the one to share with is chosen by its name.
    ui.core.connect_program("codex", "Codex").unwrap();
    ui.share_ask(&s.id);
    let names: Vec<String> = ui.api().get_share().programs.iter().map(|n| n.to_string()).collect();
    assert_eq!(names.len(), 2, "{names:?}");
    assert_eq!(labelled(ui, "AI program").len(), 1, "a chooser, named");
    let at = |name: &str| names.iter().position(|n| n == name).unwrap() as i32;
    ui.share_pick(at("Codex"));
    assert_eq!(ui.api().get_share().program, "Codex");
    ui.share_pick(at("Claude"));
    assert_eq!(ui.api().get_share().program, "Claude");
    press(ui, "Share");
    assert!(!ui.api().get_share_open());
    let held = s.held().unwrap();
    assert_eq!((held.program.as_deref(), held.kind), (Some("claude"), HeldAs::Shared));
    assert_eq!(toasts(&w).last().unwrap().text, ui.say("share-done", "Claude", ""));
    assert!(pane(&w, &s.id).ai.on);
    // Now the tab's menu offers the way back, and that doesn't close the tab either.
    ui.tab_menu(&id);
    assert!(menu().contains(&"take-over".to_string()) && !menu().contains(&"share-ai".to_string()));
    ui.menu_pick("take-over");
    assert!(s.held().is_none());
    assert_eq!(ui.api().get_tabs().row_count(), 1);
    // A view is neither shared nor taken over.
    hand(&w, &s, HeldAs::View);
    ui.tab_menu(&id);
    assert!(!menu().contains(&"take-over".to_string()) && !menu().contains(&"share-ai".to_string()));
}

#[test]
fn a_question_says_its_profile_the_terminal_it_shares_and_offers_each_place() {
    use shellglow_core::access::{ApprovalRequest, Approver, Autonomy, Candidate, PlaceQuestion};
    let w = world();
    let ui = &w.ui;
    let (s, _end) = linked(&w, "db");
    ui.go("hosts");
    ui.app.show().unwrap();
    let queue = ui.core.approvals.clone();
    let request = ApprovalRequest {
        id: 21,
        client: "Claude".into(),
        told: "Claude".into(),
        tool: Tool::OpenSession,
        host: None,
        what: "open a terminal".into(),
        why: "it asks where to work".into(),
        asked_at: 0,
        program: None,
        standing: None,
        profile: Some(Autonomy::Semi),
        place: Some(PlaceQuestion {
            choices: vec![Handling::Dedicated, Handling::Background],
            terminals: vec![Candidate { session: s.id.clone(), title: "db".into() }],
            can_remember: true,
        }),
        // A call that asks where to work shares nothing by a plain yes: a terminal is shared by choosing it.
        share: None,
    };
    let asked = request.clone();
    let answer = w._rt.spawn(async move { queue.ask(request).await });
    wait_for("the question", &|| !ui.core.approvals.pending().is_empty());
    ui.refresh_approvals();
    let row = ui.api().get_approvals().row_data(0).unwrap();
    assert_eq!(row.profile, "Semi-autonomous");
    assert_eq!(row.share, "");
    assert!(row.placed && row.can_remember && !row.stand);
    assert!(row.shares_own, "a terminal of the person's own is among the places");
    let places: Vec<(String, String)> =
        row.places.iter().map(|p| (p.id.to_string(), p.title.to_string())).collect();
    let want = [
        ("dedicated".to_string(), "Open a terminal for it".to_string()),
        ("background".to_string(), "Run in the background".to_string()),
        (format!("shared:{}", s.id), "Share my terminal \u{201c}db\u{201d} with it".to_string()),
    ];
    assert_eq!(places, want);
    // Choosing that one hands the terminal over, and the question says what that means.
    let means =
        "In a terminal of yours, it reads what the terminal shows, and only it types until you take over.";
    assert!(!labelled(ui, means).is_empty());
    assert!(!labelled(ui, "Profile: Semi-autonomous").is_empty());
    assert!(!controls(ui, "Remember for this program on this host").is_empty());
    // A place is the yes: there is no other, and none of them can be pressed before the question was read.
    assert!(controls(ui, "Allow once").is_empty());
    assert!(!ui.api().get_approvals_calm());
    ui.approve_at(21, "background", false);
    assert_eq!(ui.core.approvals.pending().len(), 1, "too soon after it came: nothing is allowed");
    ui.approve_at(21, "elsewhere", false);
    assert_eq!(ui.core.approvals.pending().len(), 1);
    // No stays a plain no.
    press(ui, "No");
    assert!(!w._rt.block_on(answer).unwrap());
    assert_eq!(ui.api().get_approvals().row_count(), 0);
    // A terminal no tab of this window holds is named all the same, and the call is said without the core's
    // own words for sharing: the line under it says that in the person's language.
    let (l, _far) = shellglow_core::session::link();
    let loose = {
        let _in = w._rt.enter();
        ui.core.open_link("loose", l, (80, 24))
    };
    let queue = ui.core.approvals.clone();
    let second = ApprovalRequest {
        id: 22,
        tool: Tool::SendInput,
        what: format!("{}type: uptime", shellglow_core::access::SHARES_AND),
        place: None,
        share: Some(loose.id.clone()),
        ..asked
    };
    let answer = w._rt.spawn(async move { queue.ask(second).await });
    wait_for("the second question", &|| !ui.core.approvals.pending().is_empty());
    ui.refresh_approvals();
    let row = ui.api().get_approvals().row_data(0).unwrap();
    assert!(!row.share.is_empty(), "the terminal a yes hands over is named");
    assert!(!row.shares_own && !row.placed);
    assert_eq!(row.what, "type: uptime");
    ui.core.approvals.answer(22, false);
    assert!(!w._rt.block_on(answer).unwrap());
}

#[test]
fn a_terminal_that_shares_its_tab_with_others_is_asked_about_by_its_own_name() {
    let w = world();
    let ui = &w.ui;
    ai_on(&w);
    ui.core.connect_program("claude", "Claude").unwrap();
    let (a, _one) = linked(&w, "alpha");
    let (b, _two) = linked(&w, "beta");
    ui.app.show().unwrap();
    // Alone in its tab, a terminal goes by the name on the tab.
    assert_eq!(ui.terminal_words(&b.id), ui.tab_title_of(&b.id));
    // Side by side in one tab, each goes by its own name: the tab's name would say neither which.
    ui.pick_tab(0);
    let other = ui.api().get_tabs().iter().find(|t| !t.active).unwrap().id.to_string();
    ui.tab_into(&other);
    assert_eq!(ui.tab_title_of(&a.id), ui.tab_title_of(&b.id), "one tab holds both");
    assert_ne!(ui.terminal_words(&a.id), ui.terminal_words(&b.id));
    for s in [&a, &b] {
        ui.share_ask(&s.id);
        assert_eq!(ui.api().get_share().terminal, ui.name_of(s).as_str());
        ui.api().set_share_open(false);
    }
}

#[test]
fn choosing_a_place_answers_the_question_and_keeps_the_answer_when_asked_to() {
    let w = world();
    let ui = &w.ui;
    let gate = ai_on(&w);
    let host = super::save_host(ui, "web", "127.0.0.1:9");
    let ask = shellglow_policy::Value::Str("ask".into());
    ui.core.change_setting("ai_terminals.handling", ask).unwrap();
    let rule = Grant {
        scope: Scope::All,
        tools: Tool::ALL.into_iter().collect(),
        mode: Mode::Ask,
        ..Grant::default()
    };
    ui.core.set_grants(vec![rule]).unwrap();
    // A terminal of that program's on that host, to see it say that the program waits for an answer.
    let own = {
        let _in = w._rt.enter();
        ui.core.open_host(&host, (80, 24)).unwrap()
    };
    ui.show_session(&own);
    hand(&w, &own, HeldAs::View);
    assert_eq!(pane(&w, &own.id).ai.state, 4);
    // On a host, Stop is about that host; the strip's button says so.
    assert_eq!(ui.stop_words(&own.id, "Claude"), "Stop Claude on this host");
    assert_eq!(pane(&w, &own.id).ai.stop_name, "Stop Claude on this host");
    // Settings is open on its list of kept answers all the while: the question shows over any page.
    let listed = || ui.api().get_settings().iter().filter(|r| r.key.starts_with("ai:forget:")).count();
    ui.open_settings("AI access");
    ui.state.borrow_mut().ai_more.insert(crate::autonomy::MORE_TERMINALS);
    ui.refresh_settings();
    ui.app.show().unwrap();
    assert_eq!(listed(), 0);
    let (g, h) = (gate.clone(), host.clone());
    let call = serde_json::json!({ "host": h, "command": "uptime" });
    let _job = w._rt.spawn(async move { g.call_from("Claude", Some("claude"), "run_command", call).await });
    wait_for("the question", &|| !ui.core.approvals.pending().is_empty());
    ui.refresh_approvals();
    let row = ui.api().get_approvals().row_data(0).unwrap();
    assert!(row.placed && row.can_remember, "it asks where the command should work");
    assert_eq!(row.profile, "Assisted");
    let places: Vec<String> = row.places.iter().map(|p| p.title.to_string()).collect();
    assert_eq!(places, ["Show it in a tab", "Run in the background"]);
    // The view of what that program runs there says it waits, and so does its tab.
    let bar = pane(&w, &own.id).ai;
    assert_eq!((bar.state, bar.state_text.as_str()), (2, "Waiting for your answer"));
    assert_eq!(tab(&w, 0).held_state, 2);
    assert_eq!(tab(&w, 0).held_text, "Shows what Claude runs: Waiting for your answer");
    // Read long enough: the tick, then the place, which is the yes.
    ui.approvals_at.set(Some(std::time::Instant::now() - Duration::from_secs(5)));
    ui.refresh_approvals();
    assert!(ui.api().get_approvals_calm());
    press(ui, "Remember for this program on this host");
    press(ui, "Run in the background");
    assert!(ui.core.approvals.pending().is_empty(), "answered");
    // The answer is kept once nothing else can refuse the call, a moment after it is given.
    wait_for("the answer to be kept", &|| !ui.core.ai_places().is_empty());
    let kept = ui.core.ai_places();
    assert_eq!(kept.len(), 1);
    assert_eq!((kept[0].program.as_deref(), kept[0].host.as_str()), (Some("claude"), host.as_str()));
    assert_eq!(kept[0].place, Handling::Background);
    // Settings follows what is kept while its list is open: the answer shows once the window hears that
    // something changed, and goes the same way, without the page being opened again.
    assert_eq!(listed(), 0, "nothing told the window yet");
    ui.ai_live();
    assert_eq!(listed(), 1);
    ui.core.ai_forget_place(Some("claude"), &host).unwrap();
    ui.ai_live();
    assert_eq!(listed(), 0);
}

#[test]
fn typing_into_all_panes_passes_by_a_held_terminal_and_is_not_switched_on_from_one() {
    let w = world();
    let ui = &w.ui;
    ai_on(&w);
    three_tabs(&w);
    let a = ui.api();
    // All three in one tab.
    ui.pick_tab(0);
    for _ in 0..2 {
        let other = a.get_tabs().iter().find(|t| !t.active).unwrap().id.to_string();
        ui.tab_into(&other);
    }
    assert_eq!(a.get_panes().row_count(), 3);
    let (mine, held) = (session(&w, "one"), session(&w, "two"));
    hand(&w, &held, HeldAs::Own);
    ui.pick_pane(&mine.id);
    ui.toggle_broadcast();
    assert!(a.get_broadcast());
    let into = ui.typed_into(&mine.id);
    assert_eq!(into.len(), 2, "the person's two: {into:?}");
    assert!(!into.contains(&held.id));
    assert!(!pane(&w, &held.id).chosen, "it isn't shown as one of them");
    // Asked for by name, it still isn't one of them.
    ui.toggle_pane(&held.id);
    assert!(!ui.typed_into(&mine.id).contains(&held.id));
    assert!(pane(&w, &held.id).ai.kept);
    // And from the held one it can't be switched on at all.
    ui.toggle_broadcast();
    assert!(!a.get_broadcast());
    ui.pick_pane(&held.id);
    ui.toggle_broadcast();
    assert!(!a.get_broadcast());
    // Back with the person, it is one of them again.
    ui.ai_do(&held.id, "take-over");
    ui.toggle_broadcast();
    assert!(a.get_broadcast());
    assert_eq!(ui.typed_into(&held.id).len(), 3);
}

#[test]
fn a_snippet_or_a_macro_is_not_typed_into_a_held_terminal_and_no_error_is_shown() {
    use shellglow_core::model::{Macro, Snippet};
    let w = world();
    let ui = &w.ui;
    ai_on(&w);
    let (s, mut end) = linked(&w, "t");
    let snippet =
        Snippet { id: "s1".into(), label: "up".into(), script: "uptime".into(), ..Default::default() };
    let recorded = Macro { id: "m1".into(), label: "greet".into(), ..Macro::default() };
    ui.core.store.put_all(&[snippet], "test").unwrap();
    ui.core.store.put_all(&[recorded], "test").unwrap();
    hand(&w, &s, HeldAs::Own);
    ui.app.show().unwrap();
    // From the Snippets page: the terminal comes into view and says whose it is.
    ui.go("snippets");
    ui.snippet_here("s1");
    nothing_sent(&mut end);
    assert_eq!(ui.api().get_page(), "terminal");
    assert!(pane(&w, &s.id).ai.kept);
    i_slint_backend_testing::mock_elapsed_time(crate::hands::KEPT_SHOWN + Duration::from_millis(100));
    assert!(!pane(&w, &s.id).ai.kept);
    ui.macro_play("m1");
    nothing_sent(&mut end);
    assert!(pane(&w, &s.id).ai.kept);
    assert!(toasts(&w).is_empty(), "said calmly on the terminal, not as a failure");
    // The person's again: the snippet is typed.
    ui.ai_do(&s.id, "take-over");
    ui.snippet_here("s1");
    wait_for("bytes", &|| !end.rx.is_empty());
    assert_eq!(sent_to(&mut end), b"uptime\r");
}

#[test]
fn holding_a_program_back_works_while_locked_and_giving_it_something_does_not() {
    use shellglow_core::secret::Secret;
    let w = world();
    let ui = &w.ui;
    let gate = ai_on(&w);
    let (s, _end) = linked(&w, "t");
    let (mine, _other) = linked(&w, "mine");
    hand(&w, &s, HeldAs::Own);
    ui.core.create_vault(&Secret::new(super::MASTER)).unwrap();
    ui.core.set_pin(&Secret::new("246813")).unwrap();
    ui.action("lock");
    assert!(ui.is_locked());
    assert!(s.held().is_some(), "locking takes no terminal from a program by itself");
    // Through the window's own wiring, as a press would go.
    let press = |session: &str, what: &str| ui.api().invoke_ai_do(session.into(), what.into());
    press(&s.id, "pause");
    assert_eq!(gate.paused(Some("claude")).map(|p| p.why), Some(Why::Person));
    press(&s.id, "resume");
    assert!(gate.paused(Some("claude")).is_some(), "letting it go on waits for the person to be back");
    press(&mine.id, "share");
    assert!(!ui.api().get_share_open(), "nothing is shared from behind the lock");
    // No menu opens there, but a line of one that was open when the lock came still takes from the program.
    press(&s.id, "menu");
    assert!(!ui.api().get_menu_open());
    ui.state.borrow_mut().menu_for.insert(ui.win.get(), format!("ai:{}", s.id));
    ui.api().invoke_menu_pick("resume".into());
    assert!(gate.paused(Some("claude")).is_some());
    let (other, _far) = linked(&w, "other");
    hand(&w, &other, HeldAs::Own);
    ui.state.borrow_mut().menu_for.insert(ui.win.get(), format!("ai:{}", s.id));
    ui.api().invoke_menu_pick("stop".into());
    assert!(s.held().is_none() && other.held().is_none(), "stopped wherever it is: these have no host");
    hand(&w, &s, HeldAs::Own);
    press(&s.id, "take-over");
    assert!(s.held().is_none());
}

#[test]
fn the_strip_says_how_long_a_raised_profile_still_lasts() {
    use shellglow_core::access::Autonomy;
    let w = world();
    let ui = &w.ui;
    ai_on(&w);
    let host = super::save_host(ui, "web", "127.0.0.1:9");
    let s = {
        let _in = w._rt.enter();
        ui.core.open_host(&host, (80, 24)).unwrap()
    };
    ui.show_session(&s);
    hand(&w, &s, HeldAs::Own);
    assert_eq!(titles(ui), ["web \u{b7} Claude"], "the host's name, then the program's");
    let bar = pane(&w, &s.id).ai;
    assert_eq!((bar.profile, bar.detail.as_str()), (1, ""));
    let all = Grant { tools: Tool::ALL.into_iter().collect(), mode: Mode::Ask, ..Grant::default() };
    ui.core.set_grants(vec![all]).unwrap();
    ui.core.ai_raise(Some("claude"), &host, Autonomy::Full, 10).unwrap();
    ui.refresh_held();
    let bar = pane(&w, &s.id).ai;
    assert_eq!((bar.profile, bar.profile_text.as_str()), (3, "Fully autonomous"));
    assert_eq!(bar.detail, "Raised for 10 more minutes");
}

#[test]
fn a_question_over_the_page_leaves_the_strip_free_and_its_controls_working() {
    use shellglow_core::access::{ApprovalRequest, Approver};
    let w = world();
    let ui = &w.ui;
    let gate = ai_on(&w);
    let (s, _end) = linked(&w, "t");
    hand(&w, &s, HeldAs::Own);
    ui.app.show().unwrap();
    let queue = ui.core.approvals.clone();
    let request = ApprovalRequest {
        id: 31,
        client: "Claude".into(),
        told: "Claude".into(),
        tool: Tool::RunCommand,
        host: None,
        what: "run: uptime".into(),
        why: "every change is asked about".into(),
        asked_at: 0,
        program: None,
        standing: None,
        profile: None,
        place: None,
        share: None,
    };
    let answer = w._rt.spawn(async move { queue.ask(request).await });
    wait_for("the question", &|| !ui.core.approvals.pending().is_empty());
    ui.refresh_approvals();
    super::Typing::of(ui).settle();
    assert_eq!(ui.api().get_page(), "terminal");
    // The question is over the top of the page; the strip is at the terminal's foot, clear of it.
    let banner = labelled(ui, "Waiting for you");
    let banner = banner.first().expect("the question is shown over the terminal");
    let below = banner.absolute_position().y + banner.size().height;
    for name in ["Pause Claude", "Take over this terminal", "Stop Claude everywhere"] {
        let control = controls(ui, name);
        let control = control.first().unwrap_or_else(|| panic!("{name} is on the strip"));
        assert!(control.absolute_position().y >= below, "{name} is under the question");
    }
    // Asked a moment ago, so no yes counts yet; holding the program back does.
    assert!(!ui.api().get_approvals_calm());
    press(ui, "Pause Claude");
    assert_eq!(gate.paused(Some("claude")).map(|p| p.why), Some(Why::Person));
    press(ui, "Take over this terminal");
    assert!(s.held().is_none());
    ui.approve(31, false);
    assert!(!w._rt.block_on(answer).unwrap());
}

#[test]
fn the_strip_is_worked_out_when_what_it_says_changes_and_not_for_every_frame() {
    let w = world();
    let ui = &w.ui;
    let gate = ai_on(&w);
    let (s, _end) = linked(&w, "db");
    ui.app.show().unwrap();
    assert!(!pane(&w, &s.id).ai.on);
    assert!(ui.ai_bars.borrow().is_empty(), "nothing is kept for a terminal of the person's own");
    hand(&w, &s, HeldAs::Shared);
    let first = pane(&w, &s.id).ai;
    assert!(first.on && ui.ai_bars.borrow().contains_key(&s.id));
    // Drawn again and again, it is the same strip, from what was kept: a mark put there shows it is not
    // worked out anew for a frame.
    if let Some(kept) = ui.ai_bars.borrow_mut().get_mut(&s.id) {
        kept.1.detail = "kept".into();
    }
    for _ in 0..3 {
        ui.paint(&s.id);
    }
    assert_eq!(pane(&w, &s.id).ai.detail, "kept");
    // Once something it says may have changed, it is.
    ui.refresh_held();
    assert_eq!(pane(&w, &s.id).ai, first);
    // The program is paused: the window hears of it, and the strip says so.
    assert!(gate.pause(Some("claude")));
    ui.ai_live();
    assert!(pane(&w, &s.id).ai.paused);
    // Another program holds it now: never the strip of the one before, also before the window heard of it.
    s.take_back();
    let codex = Held { program: Some("codex".into()), name: "Codex".into(), kind: HeldAs::Shared };
    s.hand_to(codex, true).unwrap();
    assert_eq!(pane(&w, &s.id).ai.program, "Codex");
    // The person's again: nothing is kept.
    s.take_back();
    ui.session_event(&s.id, Notice::Hands);
    assert!(!pane(&w, &s.id).ai.on);
    assert!(!ui.ai_bars.borrow().contains_key(&s.id));
}
