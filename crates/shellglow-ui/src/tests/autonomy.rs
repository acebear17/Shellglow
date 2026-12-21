// SPDX-License-Identifier: GPL-3.0-only
//! How much AI programs do on their own and where they work, as Settings › AI access and the AI access page
//! show it: the profiles and the ways of working as cards, the limits, raising a profile for a while, what is
//! going on right now, and what the record says a person did.

use super::{Typing, World, controls, labelled, press, save_host, wait_for, world, world_with};
use crate::autonomy::{MORE_LIMITS, MORE_TERMINALS, RaiseOffer};
use crate::ui::Ui;
use crate::{AiCard, AiNowRow, SettingRow};
use i_slint_backend_testing::AccessibleRole;
use shellglow_core::access::{AuditFilter, Autonomy, Gate, Grant, Handling, Mode, Remembered, Scope, Tool};
use shellglow_core::live::{Held, HeldAs, Live, Notice};
use shellglow_policy::{Layer, Policy, RawValue, Source, Value};
use slint::{ComponentHandle, Model};
use std::collections::BTreeMap;
use std::sync::Arc;

const AUTONOMY: &str = "ai_access.autonomy";
const HANDLING: &str = "ai_terminals.handling";

/// What an organisation fixed, for a window that follows it.
struct Fixed(Vec<(&'static str, RawValue)>);
impl Source for Fixed {
    fn read(&self, layer: Layer) -> BTreeMap<String, RawValue> {
        match layer {
            Layer::MachineManaged => self.0.iter().map(|(k, v)| (k.to_string(), v.clone())).collect(),
            _ => BTreeMap::new(),
        }
    }
}
fn managed(set: Vec<(&'static str, RawValue)>) -> World {
    world_with(Policy::load(&Fixed(set)))
}
/// AI access on, for a profile that never used it: the careful defaults count.
fn ai_on(w: &World) -> Arc<Gate> {
    let _in = w._rt.enter();
    assert!(!w.ui.core.ai_as_before());
    w.ui.core.set_ai(true).unwrap();
    w.ui.core.gate().unwrap()
}
/// AI access on, for a profile that used it before there were profiles to choose from.
fn ai_as_before(w: &World) -> Arc<Gate> {
    let _in = w._rt.enter();
    w.ui.core.store.set_setting("ai.as_before", &true).unwrap();
    w.ui.core.set_ai(true).unwrap();
    assert!(w.ui.core.ai_profile_unchosen());
    w.ui.core.gate().unwrap()
}
/// Every tool on every host, in this way.
fn rule(ui: &Ui, mode: Mode) {
    let all = Grant { scope: Scope::All, tools: Tool::ALL.into_iter().collect(), mode, ..Grant::default() };
    ui.core.set_grants(vec![all]).unwrap();
}
fn open(ui: &std::rc::Rc<Ui>) {
    ui.open_settings("AI access");
    ui.app.show().unwrap();
}
fn rows(ui: &Ui) -> Vec<SettingRow> {
    ui.api().get_settings().iter().collect()
}
fn row(ui: &Ui, key: &str) -> SettingRow {
    rows(ui).into_iter().find(|s| s.key == key).unwrap_or_else(|| panic!("no line for {key}"))
}
fn keys(ui: &Ui) -> Vec<String> {
    rows(ui).iter().map(|s| s.key.to_string()).collect()
}
fn profiles(ui: &Ui) -> Vec<AiCard> {
    ui.api().get_ai_profiles().iter().collect()
}
fn places(ui: &Ui) -> Vec<AiCard> {
    ui.api().get_ai_handlings().iter().collect()
}
fn current(cards: &[AiCard]) -> Vec<String> {
    cards.iter().filter(|c| c.current).map(|c| c.id.to_string()).collect()
}
/// A line of the page scrolled into view, as going to a setting by its name does.
fn show(ui: &Ui, key: &str) {
    ui.api().set_setting_target(key.into());
    Typing::of(ui).settle();
}
/// The card called so, as a screen reader finds it.
fn card(ui: &Ui, name: &str) -> i_slint_backend_testing::ElementHandle {
    labelled(ui, name)
        .into_iter()
        .find(|e| e.accessible_role() == Some(AccessibleRole::RadioButton))
        .unwrap_or_else(|| panic!("no card is called {name}"))
}
fn chosen(ui: &Ui, key: &str) -> String {
    ui.core.settings.text(key)
}
fn now(ui: &Ui) -> Vec<AiNowRow> {
    ui.refresh_now();
    ui.api().get_ai_now().iter().collect()
}
fn hand(w: &World, s: &Live, kind: HeldAs) {
    let to = Held { program: Some("claude".into()), name: "Claude".into(), kind };
    s.hand_to(to, true).unwrap();
    w.ui.session_event(&s.id, Notice::Hands);
}
/// A terminal on a saved host, in a tab.
fn on_host(w: &World, host: &str) -> Arc<Live> {
    let s = {
        let _in = w._rt.enter();
        w.ui.core.open_host(host, (80, 24)).unwrap()
    };
    w.ui.show_session(&s);
    s
}

#[test]
fn the_page_is_in_parts_and_each_profile_is_a_card_that_writes_the_setting() {
    let w = world();
    let ui = &w.ui;
    ai_on(&w);
    open(ui);
    let parts: Vec<String> = rows(ui).iter().filter(|s| s.kind == 8).map(|s| s.title.to_string()).collect();
    assert_eq!(
        parts,
        ["General", "Autonomy", "AI session handling", "Limits", "Permissions", "Notifications"],
        "the parts in their order, each only because it has something in it"
    );
    let asks = rows(ui).into_iter().find(|s| s.kind == 8 && s.title == "AI session handling").unwrap();
    assert_eq!(asks.note, "Where should AI agents work?");
    // The switch that turns it all on is an ordinary line still.
    assert_eq!(row(ui, "ai_access.enabled").kind, 0);
    let cards = profiles(ui);
    let said: Vec<(&str, &str, &str)> =
        cards.iter().map(|c| (c.id.as_str(), c.title.as_str(), c.note.as_str())).collect();
    assert_eq!(
        said,
        [
            ("assisted", "Assisted", "You review and approve actions before the AI makes changes."),
            (
                "semi",
                "Semi-autonomous",
                "The AI can perform approved routine actions independently and asks before anything outside those permissions."
            ),
            (
                "full",
                "Fully autonomous",
                "The AI can act independently within your permissions and configured safety limits."
            ),
        ]
    );
    // Each has a tint and a mark of its own; which one counts is said in words, never by the tint alone.
    assert_eq!(cards.iter().map(|c| c.tone).collect::<Vec<_>>(), [1, 2, 3]);
    let marks: std::collections::BTreeSet<&str> = cards.iter().map(|c| c.icon.as_str()).collect();
    assert_eq!(marks.len(), 3);
    assert_eq!(current(&cards), ["assisted"]);
    assert!(cards.iter().all(|c| !c.off && c.why.is_empty()));
    show(ui, AUTONOMY);
    let assisted = card(ui, "Assisted");
    assert_eq!((assisted.accessible_checked(), assisted.accessible_enabled()), (Some(true), Some(true)));
    assert!(assisted.accessible_description().unwrap_or_default().starts_with("Current. "));
    let size = assisted.size();
    assert!(size.width > 150.0 && size.height > 60.0, "a card has room for its words: {size:?}");
    // Side by side in a window this wide.
    let semi = card(ui, "Semi-autonomous");
    assert!(semi.absolute_position().x > assisted.absolute_position().x + size.width - 1.0);
    assert_eq!(semi.accessible_checked(), Some(false));
    semi.invoke_accessible_default_action();
    assert_eq!(chosen(ui, AUTONOMY), "semi");
    assert_eq!(current(&profiles(ui)), ["semi"]);
    assert_eq!(card(ui, "Semi-autonomous").accessible_checked(), Some(true));
    // And back, by the same press.
    card(ui, "Assisted").invoke_accessible_default_action();
    assert_eq!(chosen(ui, AUTONOMY), "assisted");
    assert_eq!(current(&profiles(ui)), ["assisted"]);
    // The one that counts already is not written again.
    ui.ai_pick_profile("assisted");
    assert!(!ui.api().get_ai_full_open());
}

#[test]
fn fully_autonomous_is_only_chosen_after_saying_what_it_lets_through() {
    let w = world();
    let ui = &w.ui;
    ai_on(&w);
    rule(ui, Mode::Allow);
    open(ui);
    show(ui, AUTONOMY);
    card(ui, "Fully autonomous").invoke_accessible_default_action();
    assert!(ui.api().get_ai_full_open(), "it is asked about first");
    assert_eq!(chosen(ui, AUTONOMY), "assisted", "and nothing is written until it is answered");
    // What the core says Fully autonomous comes to, in words: nothing worked out here.
    let p = ui.core.ai_outline(Some(Autonomy::Full)).unwrap().preview;
    assert!(!p.alone.is_empty(), "under this rule something would go ahead without asking");
    let lines: Vec<(String, String)> =
        ui.api().get_ai_full_lines().iter().map(|l| (l.title.to_string(), l.detail.to_string())).collect();
    let heads: Vec<&str> = lines.iter().map(|l| l.0.as_str()).collect();
    assert_eq!(heads.first(), Some(&"Without asking"));
    assert_eq!(heads.contains(&"Asked every time"), !p.asks.is_empty());
    assert_eq!(heads.contains(&"Asked once in each session"), !p.asks_once.is_empty());
    assert_eq!(heads.contains(&"Not shared, or refused"), !p.refused.is_empty());
    assert!(lines.iter().all(|l| !l.1.is_empty()), "each line says what it is about: {lines:?}");
    assert_eq!(
        lines.last().unwrap(),
        &("Limits".to_string(), ui.limits_words(&p.limits)),
        "the limits it would work under"
    );
    assert!(!labelled(ui, "Let AI programs act on their own?").is_empty());
    // No is a plain no.
    press(ui, "Cancel");
    assert!(!ui.api().get_ai_full_open());
    assert_eq!(chosen(ui, AUTONOMY), "assisted");
    // A yes without the question having been asked writes nothing.
    ui.ai_full_done(true);
    assert_eq!(chosen(ui, AUTONOMY), "assisted");
    // Asked again and answered with its own button, it is chosen.
    ui.ai_pick_profile("full");
    assert!(ui.api().get_ai_full_open());
    press(ui, "Choose Fully autonomous");
    assert!(!ui.api().get_ai_full_open());
    assert_eq!(chosen(ui, AUTONOMY), "full");
    assert_eq!(current(&profiles(ui)), ["full"]);
}

#[test]
fn a_profile_above_what_the_organisation_allows_can_not_be_chosen() {
    let w = managed(vec![(AUTONOMY, RawValue::Str("semi".into()))]);
    let ui = &w.ui;
    let gate = ai_on(&w);
    assert_eq!(gate.permissions().max_autonomy(), Some(Autonomy::Semi));
    open(ui);
    let cards = profiles(ui);
    assert_eq!(cards.iter().map(|c| c.off).collect::<Vec<_>>(), [false, false, true]);
    let why = ui.say("ai-capped", &ui.say("managed", "", ""), "Semi-autonomous");
    assert_eq!(cards[2].why, why.as_str(), "why, in one line");
    assert!(why.ends_with(": Semi-autonomous at most"), "{why}");
    show(ui, AUTONOMY);
    let full = card(ui, "Fully autonomous");
    assert_eq!(full.accessible_enabled(), Some(false));
    assert!(full.accessible_description().unwrap_or_default().contains("Not available. "));
    // Nothing gets past it, also not by another way than the press.
    ui.api().invoke_ai_pick_profile("full".into());
    assert!(!ui.api().get_ai_full_open());
    ui.api().set_ai_full_open(true);
    ui.ai_full_done(true);
    assert_ne!(chosen(ui, AUTONOMY), "full");
    // What is allowed is chosen as ever.
    card(ui, "Semi-autonomous").invoke_accessible_default_action();
    assert_eq!(chosen(ui, AUTONOMY), "semi");
    assert_eq!(current(&profiles(ui)), ["semi"]);
}

#[test]
fn a_profile_the_organisation_fixed_leaves_the_others_unavailable() {
    // Fixed at the most careful one: the others say whose decision that is.
    let w = managed(vec![(AUTONOMY, RawValue::Str("assisted".into()))]);
    let ui = &w.ui;
    ai_on(&w);
    open(ui);
    let cards = profiles(ui);
    assert_eq!(current(&cards), ["assisted"]);
    assert_eq!(cards.iter().map(|c| c.off).collect::<Vec<_>>(), [false, true, true]);
    assert!(cards.iter().skip(1).all(|c| !c.why.is_empty()));
}

#[test]
fn a_rule_that_holds_the_profile_lower_is_said_in_one_line() {
    let w = world();
    let ui = &w.ui;
    ai_on(&w);
    ui.core.change_setting(AUTONOMY, Value::Str("semi".into())).unwrap();
    open(ui);
    assert_eq!(row(ui, AUTONOMY).note, "");
    // A rule for every host, made in the rule editor with its choice of how far a program goes on its own.
    ui.refresh_ai();
    ui.grant_add_capped(0, 1, 0, 1);
    let kept = ui.core.grants();
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].autonomy, Some(Autonomy::Assisted));
    let line = ui.api().get_grants().row_data(0).unwrap();
    assert!(line.detail.ends_with("Assisted at most"), "the rule's line says it: {}", line.detail);
    // Without that choice a rule has no profile of its own, as before.
    ui.grant_add(0, 0, 0);
    assert_eq!(ui.core.grants().iter().filter(|g| g.autonomy.is_none()).count(), 1);
    ui.refresh_settings();
    let p = ui.core.ai_preview(None, None).unwrap();
    assert_eq!(p.effective.level, Some(Autonomy::Assisted), "the core holds it lower");
    assert_eq!(row(ui, AUTONOMY).note, ui.say("ai-held-by-rule", "Assisted", "").as_str());
    assert_eq!(current(&profiles(ui)), ["semi"], "the card is the one chosen");
}

#[test]
fn before_a_profile_was_ever_chosen_no_card_is_current() {
    let w = world();
    let ui = &w.ui;
    ai_as_before(&w);
    open(ui);
    let cards = profiles(ui);
    assert_eq!(cards.len(), 3, "three cards, never a fourth for what was before");
    assert!(current(&cards).is_empty());
    assert!(cards.iter().all(|c| !c.off));
    assert_eq!(
        row(ui, AUTONOMY).note,
        "No profile is chosen yet, so your rules count as they did before. Choosing one changes that."
    );
    show(ui, AUTONOMY);
    assert!(
        ["Assisted", "Semi-autonomous", "Fully autonomous"]
            .iter()
            .all(|name| card(ui, name).accessible_checked() == Some(false))
    );
    // No limit counts either, and the line says so.
    assert_eq!(
        row(ui, MORE_LIMITS).note,
        "No limits apply yet. Each one counts once you set it, and all of them once you choose a profile."
    );
    // Nothing is there to raise either, and the question says so, not that the highest profile counts.
    ui.core.connect_program("claude", "Claude").unwrap();
    save_host(ui, "web", "127.0.0.1:9");
    ui.raise_ask(None);
    let d = ui.api().get_raise();
    assert_eq!(d.levels.row_count(), 0);
    assert!(d.problem.starts_with("No profile is chosen, so there is nothing to raise."), "{}", d.problem);
    assert_eq!(d.now, "", "no profile is named where none counts");
    ui.raise_done(false);
    // Until a profile is chosen, a limit counts from when it is set, each on its own.
    press(ui, "Limits on working alone");
    let failures = row(ui, "ai_access.max_failures");
    assert!(failures.advice.starts_with("Doesn't count yet."), "{}", failures.advice);
    ui.api().invoke_set_setting("ai_access.max_failures".into(), "4".into());
    assert_eq!(row(ui, MORE_LIMITS).note, "pause after 4 failures");
    assert!(!row(ui, "ai_access.max_failures").advice.contains("Doesn't count yet."));
    assert!(row(ui, "ai_access.max_hosts").advice.starts_with("Doesn't count yet."));
    // The first one chosen is asked about, whichever it is: there is no way back to none.
    card(ui, "Assisted").invoke_accessible_default_action();
    assert!(ui.api().get_ai_full_open() && ui.api().get_ai_full_first());
    assert!(!ui.api().get_ai_full_top(), "not as if it were the highest one");
    assert!(ui.core.ai_profile_unchosen(), "nothing is chosen until it is answered");
    assert!(!labelled(ui, "Choose Assisted?").is_empty());
    let heads: Vec<String> = ui.api().get_ai_full_lines().iter().map(|l| l.title.to_string()).collect();
    assert_eq!(heads.last().map(String::as_str), Some("Limits"), "{heads:?}");
    press(ui, "Cancel");
    assert!(!ui.api().get_ai_full_open());
    assert!(ui.core.ai_profile_unchosen(), "a no leaves it as it was");
    assert!(current(&profiles(ui)).is_empty());
    // A yes that was asked about another profile chooses that one, and nothing else.
    card(ui, "Assisted").invoke_accessible_default_action();
    press(ui, "Choose Assisted");
    // From then on every limit counts, at its value in Settings.
    assert_eq!(chosen(ui, AUTONOMY), "assisted");
    assert!(!ui.core.ai_profile_unchosen());
    assert_eq!(current(&profiles(ui)), ["assisted"]);
    assert_eq!(row(ui, AUTONOMY).note, "");
    assert!(!row(ui, "ai_access.max_hosts").advice.contains("Doesn't count yet."));
    let limits = row(ui, MORE_LIMITS).note.to_string();
    assert!(limits.contains("pause after 4 failures") && limits.contains("1 host at a time"), "{limits}");
    // With a profile there, another that isn't the highest is one press, as it says on the page what it means.
    card(ui, "Semi-autonomous").invoke_accessible_default_action();
    assert!(!ui.api().get_ai_full_open());
    assert_eq!(chosen(ui, AUTONOMY), "semi");
}

#[test]
fn where_ai_programs_work_is_chosen_from_three_cards() {
    let w = world();
    let ui = &w.ui;
    ai_on(&w);
    open(ui);
    let cards = places(ui);
    let said: Vec<(&str, &str, &str)> =
        cards.iter().map(|c| (c.id.as_str(), c.title.as_str(), c.note.as_str())).collect();
    assert_eq!(
        said,
        [
            (
                "background",
                "Background",
                "Run authorized operations without opening additional terminal tabs."
            ),
            (
                "dedicated",
                "Dedicated terminal",
                "Open a separate terminal so you can watch the AI work and take over at any time."
            ),
            (
                "ask",
                "Ask me",
                "Choose whether the AI should open a new terminal, use a selected session or work in the background."
            ),
        ]
    );
    assert_eq!(cards.iter().map(|c| c.tag.as_str()).collect::<Vec<_>>(), ["", "Recommended", ""]);
    assert_eq!(current(&cards), [chosen(ui, HANDLING)]);
    assert_eq!(row(ui, HANDLING).note, "");
    show(ui, HANDLING);
    assert!(
        card(ui, "Dedicated terminal").accessible_description().unwrap_or_default().contains("Recommended")
    );
    for (name, id) in [("Ask me", "ask"), ("Background", "background"), ("Dedicated terminal", "dedicated")] {
        card(ui, name).invoke_accessible_default_action();
        assert_eq!(chosen(ui, HANDLING), id);
        assert_eq!(current(&places(ui)), [id]);
        assert_eq!(card(ui, name).accessible_checked(), Some(true));
    }
    assert_eq!(ui.core.gate().unwrap().permissions().handling(), Some(Handling::Dedicated));
}

#[test]
fn a_way_of_working_the_organisation_left_out_can_not_be_chosen() {
    let allowed = RawValue::List(vec!["background".into(), "dedicated".into()]);
    let w = managed(vec![("ai_access.session_handling_allowed", allowed)]);
    let ui = &w.ui;
    let gate = ai_on(&w);
    assert!(!gate.permissions().place_allowed(Handling::Ask));
    open(ui);
    let cards = places(ui);
    assert_eq!(cards.iter().map(|c| c.off).collect::<Vec<_>>(), [false, false, true]);
    assert_eq!(cards[2].why, ui.say("managed", "", "").as_str());
    show(ui, HANDLING);
    let ask = card(ui, "Ask me");
    assert_eq!(ask.accessible_enabled(), Some(false));
    assert!(ask.accessible_description().unwrap_or_default().contains("Not available. "));
    let before = chosen(ui, HANDLING);
    ui.api().invoke_ai_pick_handling("ask".into());
    assert_eq!(chosen(ui, HANDLING), before, "nothing is written for a card that can't be chosen");
    card(ui, "Background").invoke_accessible_default_action();
    assert_eq!(chosen(ui, HANDLING), "background");
}

#[test]
fn the_limits_are_one_line_until_they_are_opened_and_their_rows_write_the_settings() {
    let w = world();
    let ui = &w.ui;
    ai_on(&w);
    open(ui);
    let limits = [
        "ai_access.window_minutes",
        "ai_access.max_changes_per_window",
        "ai_access.max_changes_per_minute",
        "ai_access.max_failures",
        "ai_access.max_hosts",
        "ai_access.elevation_minutes",
    ];
    let line = row(ui, MORE_LIMITS);
    assert_eq!((line.kind, line.on, line.action.as_str()), (10, false, "Change…"));
    assert_eq!(line.note, "50 changes in 15 minutes, 20 a minute, pause after 3 failures, 1 host at a time");
    assert!(limits.iter().all(|k| !keys(ui).iter().any(|have| have == k)), "behind the line until asked for");
    show(ui, MORE_LIMITS);
    let opener = controls(ui, "Limits on working alone").remove(0);
    assert_eq!(opener.accessible_expanded(), Some(false));
    let before = ui.api().get_settings();
    opener.invoke_accessible_default_action();
    assert!(
        before == ui.api().get_settings(),
        "the same list with rows put in, so the keyboard stays on the line"
    );
    let line = row(ui, MORE_LIMITS);
    assert_eq!((line.on, line.action.as_str()), (true, "Hide"));
    assert_eq!(controls(ui, "Limits on working alone").remove(0).accessible_expanded(), Some(true));
    // The five limits and how long a profile can be raised for, under the line that opened them.
    let all = keys(ui);
    let at = all.iter().position(|k| k == MORE_LIMITS).unwrap();
    assert_eq!(all[at + 1..at + 1 + limits.len()], limits);
    assert!(limits.iter().all(|k| row(ui, k).inset && row(ui, k).kind == 1));
    assert!(limits.iter().all(|k| row(ui, k).advice.is_empty()), "every one of them counts");
    // Each row writes its setting, through the window's own wiring, and the line follows.
    let set = |key: &str, to: &str| ui.api().invoke_set_setting(key.into(), to.into());
    set("ai_access.max_changes_per_window", "30");
    set("ai_access.window_minutes", "10");
    set("ai_access.max_changes_per_minute", "5");
    set("ai_access.max_failures", "1");
    set("ai_access.max_hosts", "2");
    set("ai_access.elevation_minutes", "30");
    let ints: Vec<i64> = limits.iter().map(|k| ui.core.settings.int(k)).collect();
    assert_eq!(ints, [10, 30, 5, 1, 2, 30]);
    assert!(row(ui, MORE_LIMITS).on, "it stays open while its rows are changed");
    assert_eq!(
        row(ui, MORE_LIMITS).note,
        "30 changes in 10 minutes, 5 a minute, pause after 1 failure, 2 hosts at a time"
    );
    assert_eq!(ui.core.gate().unwrap().permissions().elevation_minutes(), Some(30));
    // The summary of what programs may do is the core's own answer, in words.
    let summary = row(ui, "ai:summary");
    assert_eq!((summary.kind, summary.title.as_str()), (11, "What every AI program may do on every host"));
    assert!(summary.note.contains("Rules for single hosts, groups or programs are on the AI access page."));
    // Closed again, its rows go.
    ui.api().invoke_setting_action(MORE_LIMITS.into());
    assert!(!row(ui, MORE_LIMITS).on);
    assert!(!keys(ui).iter().any(|k| k == "ai_access.max_hosts"));
    // Going to one of them by its name opens the line it is behind.
    ui.ai_reveal("ai_access.max_hosts");
    ui.refresh_settings();
    assert!(row(ui, MORE_LIMITS).on && row(ui, "ai_access.max_hosts").inset);
}

#[test]
fn the_summary_of_what_programs_may_do_follows_the_rules() {
    let w = world();
    let ui = &w.ui;
    ai_on(&w);
    rule(ui, Mode::Ask);
    open(ui);
    let p = ui.core.ai_preview(None, None).unwrap();
    let note = row(ui, "ai:summary").note.to_string();
    let lines: Vec<&str> = note.lines().collect();
    assert_eq!(lines.iter().any(|l| l.starts_with("Without asking: ")), !p.alone.is_empty());
    assert_eq!(lines.iter().any(|l| l.starts_with("Asked every time: ")), !p.asks.is_empty());
    assert_eq!(lines.iter().any(|l| l.starts_with("Asked once in each session: ")), !p.asks_once.is_empty());
    assert_eq!(lines.iter().any(|l| l.starts_with("Not shared, or refused: ")), !p.refused.is_empty());
    assert!(!p.asks.is_empty(), "under Assisted every change is asked about");
    // The ordinary lines that limit it follow, as the schema makes them.
    let all = keys(ui);
    let at = all.iter().position(|k| k == "ai:summary").unwrap();
    assert!(all[at + 1..].iter().any(|k| k == "ai_access.allowed_tiers"));
    assert_eq!(row(ui, "ai_access.allowed_tiers").kind, 6);
}

#[test]
fn terminal_options_and_remembered_answers_are_behind_a_line_that_opens() {
    let w = world();
    let ui = &w.ui;
    let host = save_host(ui, "web", "127.0.0.1:9");
    let kept =
        vec![Remembered { program: Some("claude".into()), host: host.clone(), place: Handling::Background }];
    ui.core.store.set_setting("ai.places", &kept).unwrap();
    ai_on(&w);
    ui.core.connect_program("claude", "Claude").unwrap();
    assert_eq!(ui.core.ai_places().len(), 1);
    open(ui);
    let more = [
        "ai_terminals.focus_new",
        "ai_terminals.reuse",
        "ai_terminals.keep_open",
        "ai_terminals.activity_marks",
        "ai_access.share_terminals",
    ];
    let line = row(ui, MORE_TERMINALS);
    assert_eq!((line.kind, line.on, line.action.as_str()), (10, false, "Show"));
    assert!(more.iter().all(|k| !keys(ui).iter().any(|have| have == k)));
    show(ui, MORE_TERMINALS);
    press(ui, "AI terminal options");
    assert!(row(ui, MORE_TERMINALS).on);
    assert!(more.iter().all(|k| row(ui, k).inset), "each of them under the line: {:?}", keys(ui));
    assert_eq!(
        row(ui, "ai:places").note,
        "What you said to do for a program on a host. Forget one to be asked again."
    );
    let answer = row(ui, "ai:forget:0");
    assert_eq!((answer.title.as_str(), answer.note.as_str()), ("Claude on web", "Runs in the background"));
    assert_eq!((answer.kind, answer.action.as_str()), (5, "Forget"));
    // A switch among them writes its setting.
    let marks = ui.core.settings.bool("ai_terminals.activity_marks");
    ui.api().invoke_set_setting(
        "ai_terminals.activity_marks".into(),
        if marks { "false" } else { "true" }.into(),
    );
    assert_eq!(ui.core.settings.bool("ai_terminals.activity_marks"), !marks);
    assert!(row(ui, MORE_TERMINALS).on);
    // Forgetting asks the core, and the answer is gone from the page.
    ui.api().invoke_setting_action("ai:forget:0".into());
    assert!(ui.core.ai_places().is_empty());
    assert!(!keys(ui).iter().any(|k| k == "ai:forget:0"));
    assert!(row(ui, "ai:places").note.starts_with("None."));
}

#[test]
fn a_profile_is_raised_for_a_while_after_a_question_and_ended_from_where_it_shows() {
    let w = world();
    let ui = &w.ui;
    let gate = ai_on(&w);
    rule(ui, Mode::Ask);
    ui.core.connect_program("claude", "Claude").unwrap();
    let host = save_host(ui, "web", "127.0.0.1:9");
    ui.go("ai");
    ui.app.show().unwrap();
    ui.refresh_now();
    assert_eq!(ui.api().get_ai_raise_state(), 1);
    press(ui, "Raise for a while…");
    assert!(ui.api().get_raise_open());
    assert!(!labelled(ui, "Raise a profile for a while?").is_empty());
    let d = ui.api().get_raise();
    let list = |m: slint::ModelRc<slint::SharedString>| m.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert!(!d.fixed);
    assert_eq!((d.program.as_str(), d.host.as_str(), d.now.as_str()), ("Claude", "web", "Assisted"));
    assert_eq!(list(d.levels.clone()), ["Semi-autonomous", "Fully autonomous"]);
    // As long as the organisation allows, a quarter of an hour unless told otherwise.
    assert_eq!(gate.permissions().elevation_minutes(), Some(15));
    assert_eq!(list(d.minutes.clone()), ["5 minutes", "15 minutes"]);
    assert_eq!((d.level, d.minute), (0, 1));
    // The longest one allowed is offered also when it is none of the usual lengths.
    ui.raise_done(false);
    ui.core.change_setting("ai_access.elevation_minutes", Value::Int(45)).unwrap();
    press(ui, "Raise for a while…");
    let longer = ui.api().get_raise();
    assert_eq!(list(longer.minutes.clone()), ["5 minutes", "15 minutes", "30 minutes", "45 minutes"]);
    assert_eq!(longer.minute, 1, "a quarter of an hour unless told otherwise");
    ui.raise_done(false);
    ui.core.change_setting("ai_access.elevation_minutes", Value::Int(15)).unwrap();
    press(ui, "Raise for a while…");
    let d = ui.api().get_raise();
    assert_eq!(d.problem, "");
    assert!(d.lines.row_count() > 0, "what it changes is said before it is done");
    assert!(d.ends.contains("15 minutes"), "{}", d.ends);
    assert!(ui.core.ai_raised().is_empty(), "nothing is raised by asking");
    // What changes is the core's answer for that program on that host, with the profile raised.
    let before = ui.core.ai_preview(Some(&host), Some("claude")).unwrap();
    let after = ui.core.ai_preview_raised(Autonomy::Semi, &host, Some("claude"), 15).unwrap();
    assert_eq!(after.effective.level, Some(Autonomy::Semi));
    let gained = after.asks_once.iter().any(|t| !before.asks_once.contains(t))
        || after.alone.iter().any(|t| !before.alone.contains(t));
    let first = d.lines.row_data(0).unwrap().title;
    assert_eq!(first.starts_with("New: "), gained, "{first}");
    // Another profile and another length, chosen by name as a screen reader does.
    press(ui, "Raise to: Fully autonomous");
    press(ui, "For how long: 5 minutes");
    let d = ui.api().get_raise();
    assert_eq!((d.level, d.minute), (1, 0));
    assert!(d.ends.contains("5 minutes"), "{}", d.ends);
    // No is a plain no.
    press(ui, "Cancel");
    assert!(!ui.api().get_raise_open() && ui.core.ai_raised().is_empty());
    ui.raise_done(true);
    assert!(ui.core.ai_raised().is_empty(), "a yes to a question that isn't open raises nothing");
    // Asked again and confirmed.
    ui.api().invoke_raise_ask();
    ui.raise_pick("level", 1);
    ui.raise_pick("minutes", 0);
    press(ui, "Raise");
    assert!(!ui.api().get_raise_open());
    let raised = ui.core.ai_raised();
    assert_eq!(raised.len(), 1);
    let r = &raised[0];
    assert_eq!(
        (r.program.as_deref(), r.host.as_str(), r.level),
        (Some("claude"), host.as_str(), Autonomy::Full)
    );
    assert_eq!(r.until - r.made_at, 300);
    let said = ui.api().get_toasts().iter().last().unwrap();
    assert_eq!(said.text, "Claude on web is raised to Fully autonomous. It ends by itself.");
    assert_eq!(said.action, "End now");
    // It shows with the time it has left, and a button that ends it.
    let rows = now(ui);
    let line = rows.iter().find(|r| r.kind == 3).expect("the raised profile is listed");
    assert_eq!(line.title, "Claude on web");
    assert!(line.detail.starts_with("Fully autonomous"), "{}", line.detail);
    assert!(line.detail.contains(ui.say("ai-raised-left", "5", "").as_str()), "{}", line.detail);
    assert_eq!((line.act.as_str(), line.action.as_str()), ("end", "End now"));
    assert_eq!(line.name, "End the raised profile of Claude on web");
    press(ui, "End the raised profile of Claude on web");
    assert!(ui.core.ai_raised().is_empty());
    assert!(now(ui).iter().all(|r| r.kind != 3));
    // The toast's own button does the same.
    ui.api().invoke_raise_ask();
    press(ui, "Raise");
    assert_eq!(ui.core.ai_raised().len(), 1);
    let said = ui.api().get_toasts().iter().last().unwrap();
    ui.toast_action(said.id);
    assert!(ui.core.ai_raised().is_empty());
}

#[test]
fn a_profile_is_not_raised_where_the_rules_share_nothing_to_change() {
    let w = world();
    let ui = &w.ui;
    ai_on(&w);
    ui.core.connect_program("claude", "Claude").unwrap();
    save_host(ui, "web", "127.0.0.1:9");
    ui.go("ai");
    ui.app.show().unwrap();
    ui.raise_ask(None);
    assert!(ui.api().get_raise_open());
    let d = ui.api().get_raise();
    assert!(d.problem.contains("nothing to change on this host"), "{}", d.problem);
    assert!(controls(ui, "Raise").is_empty(), "there is no button to raise it with");
    ui.raise_done(true);
    assert!(ui.core.ai_raised().is_empty());
}

#[test]
fn the_strip_of_a_held_terminal_offers_raising_and_ending() {
    let w = world();
    let ui = &w.ui;
    ai_on(&w);
    rule(ui, Mode::Ask);
    ui.core.connect_program("claude", "Claude").unwrap();
    let host = save_host(ui, "web", "127.0.0.1:9");
    let s = on_host(&w, &host);
    hand(&w, &s, HeldAs::Own);
    ui.app.show().unwrap();
    assert_eq!(ui.raise_offer(&s.id), RaiseOffer::Raise);
    ui.touch_pane(&s.id);
    let bar = ui.api().get_panes().iter().find(|p| p.id == s.id).unwrap().ai;
    assert!(bar.on && bar.more, "the strip has its menu, wide or narrow");
    let menu =
        || ui.api().get_menu().iter().map(|r| (r.id.to_string(), r.title.to_string())).collect::<Vec<_>>();
    ui.ai_do(&s.id, "menu");
    assert!(
        menu().contains(&("raise".into(), "Raise the profile of Claude for a while…".into())),
        "{:?}",
        menu()
    );
    assert!(!ui.menu_takes_from_ai("raise") && ui.menu_takes_from_ai("end-raise"));
    ui.menu_pick("raise");
    assert!(ui.api().get_raise_open());
    let d = ui.api().get_raise();
    assert!(d.fixed, "the program and the host are the terminal's");
    assert_eq!((d.program.as_str(), d.host.as_str()), ("Claude", "web"));
    press(ui, "Raise");
    let raised = ui.core.ai_raised();
    assert_eq!(raised.len(), 1);
    assert_eq!(ui.raise_offer(&s.id), RaiseOffer::End(raised[0].id.clone()));
    // Raised, the menu and the palette offer ending it instead.
    ui.ai_do(&s.id, "menu");
    let ids: Vec<String> = menu().into_iter().map(|r| r.0).collect();
    assert!(ids.contains(&"end-raise".to_string()) && !ids.contains(&"raise".to_string()), "{ids:?}");
    ui.api().set_menu_open(false);
    let offered = ui.ai_commands();
    assert!(
        offered.contains(&("end-raise".into(), "End the raised profile of Claude now".into())),
        "{offered:?}"
    );
    ui.api().invoke_ai_do(s.id.as_str().into(), "end-raise".into());
    assert!(ui.core.ai_raised().is_empty());
    assert_eq!(ui.raise_offer(&s.id), RaiseOffer::Raise);
}

#[test]
fn raising_is_not_offered_where_the_organisation_does_not_allow_it() {
    // The organisation doesn't allow it: no way to it is shown at all.
    let w = managed(vec![("ai_access.elevation_allowed", RawValue::Bool(false))]);
    let ui = &w.ui;
    let gate = ai_on(&w);
    assert_eq!(gate.permissions().elevation_minutes(), None);
    ui.core.connect_program("claude", "Claude").unwrap();
    let host = save_host(ui, "web", "127.0.0.1:9");
    let s = on_host(&w, &host);
    hand(&w, &s, HeldAs::Own);
    ui.go("ai");
    ui.app.show().unwrap();
    ui.refresh_now();
    assert_eq!(ui.api().get_ai_raise_state(), 0);
    assert!(labelled(ui, "Raise for a while…").is_empty());
    assert_eq!(ui.raise_offer(&s.id), RaiseOffer::Nothing);
    ui.raise_ask(None);
    assert!(!ui.api().get_raise_open());
    ui.open_settings("AI access");
    ui.api().invoke_setting_action(MORE_LIMITS.into());
    let length = row(ui, "ai_access.elevation_minutes");
    assert!(length.locked, "the length means nothing there, and its row says why");
    assert_eq!(length.from, "Your organisation doesn't allow raising a profile.");
}

#[test]
fn raising_is_not_offered_while_ai_use_is_stopped_or_the_window_is_locked() {
    use shellglow_core::secret::Secret;
    // Allowed, but AI use is stopped: said, and nothing opens.
    let w = world();
    let ui = &w.ui;
    ai_on(&w);
    ui.core.connect_program("claude", "Claude").unwrap();
    let host = save_host(ui, "web", "127.0.0.1:9");
    let s = on_host(&w, &host);
    hand(&w, &s, HeldAs::Own);
    ui.go("ai");
    ui.app.show().unwrap();
    ui.refresh_now();
    assert_eq!(ui.api().get_ai_raise_state(), 1);
    ui.core.set_ai(false).unwrap();
    ui.refresh_now();
    assert_eq!(ui.api().get_ai_raise_state(), 2);
    assert!(!ui.api().get_ai_raise_why().is_empty());
    assert_eq!(controls(ui, "Raise for a while…").remove(0).accessible_enabled(), Some(false));
    ui.api().invoke_raise_ask();
    assert!(!ui.api().get_raise_open());
    assert_eq!(ui.raise_offer(&s.id), RaiseOffer::Nothing);
    // On again, and locked: a profile is never raised from behind the lock, and a question left open goes.
    ui.core.set_ai(true).unwrap();
    ui.api().invoke_raise_ask();
    assert!(ui.api().get_raise_open());
    ui.core.create_vault(&Secret::new(super::MASTER)).unwrap();
    ui.core.set_pin(&Secret::new("246813")).unwrap();
    ui.action("lock");
    assert!(ui.is_locked());
    assert!(!ui.api().get_raise_open(), "the question doesn't wait behind the lock");
    ui.api().invoke_raise_ask();
    ui.api().invoke_ai_do(s.id.as_str().into(), "raise".into());
    assert!(!ui.api().get_raise_open());
    ui.api().invoke_raise_done(true);
    assert!(ui.core.ai_raised().is_empty());
    ui.api().invoke_ai_pick_profile("full".into());
    assert!(!ui.api().get_ai_full_open());
}

#[test]
fn the_ai_page_says_what_is_going_on_now_and_its_buttons_ask_the_core() {
    let w = world();
    let ui = &w.ui;
    let gate = ai_on(&w);
    rule(ui, Mode::Ask);
    ui.core.connect_program("claude", "Claude").unwrap();
    let host = save_host(ui, "web", "127.0.0.1:9");
    ui.dress();
    ui.go("ai");
    ui.app.show().unwrap();
    assert!(now(ui).is_empty());
    assert!(!labelled(ui, "Nothing is running.").is_empty(), "one calm line while nothing is");
    // The kill switch stays where it was, and says what it does.
    let stop = controls(ui, "Stop everything now").remove(0);
    assert!(stop.accessible_description().unwrap_or_default().contains("turns AI access off"));

    // A view of what Claude runs on that host, and a terminal Claude holds.
    let view = on_host(&w, &host);
    hand(&w, &view, HeldAs::View);
    view.read_only.store(true, std::sync::atomic::Ordering::Relaxed);
    let (l, _end) = shellglow_core::session::link();
    let own = {
        let _in = w._rt.enter();
        ui.core.open_link("box", l, (80, 24))
    };
    ui.show_session(&own);
    hand(&w, &own, HeldAs::Own);
    // A call that waits for the person.
    let (g, h) = (gate.clone(), host.clone());
    let call = serde_json::json!({ "host": h, "command": "uptime" });
    let _job = w._rt.spawn(async move { g.call_from("Claude", Some("claude"), "run_command", call).await });
    wait_for("the question", &|| !ui.core.approvals.pending().is_empty());
    // A raised profile, and the program paused by the person.
    ui.core.ai_raise(Some("claude"), &host, Autonomy::Semi, 5).unwrap();
    assert!(gate.pause(Some("claude")));
    ui.go("ai");
    let rows = now(ui);
    let of = |kind: i32| rows.iter().filter(|r| r.kind == kind).cloned().collect::<Vec<_>>();

    let calls = of(0);
    assert_eq!(
        calls.len(),
        1,
        "{:?}",
        rows.iter().map(|r| (r.kind, r.title.to_string())).collect::<Vec<_>>()
    );
    assert_eq!(calls[0].title, "Claude: run_command");
    assert!(calls[0].detail.starts_with("web"), "{}", calls[0].detail);
    assert!(calls[0].detail.ends_with(ui.say("ai-waiting", "", "").as_str()), "{}", calls[0].detail);
    assert!(calls[0].detail.contains("since "), "{}", calls[0].detail);
    assert_eq!((calls[0].act.as_str(), calls[0].show.as_str()), ("show", view.id.as_str()));
    assert_eq!(calls[0].name, "Show what Claude is doing");

    let paused = of(1);
    assert_eq!(paused.len(), 1);
    assert_eq!((paused[0].title.as_str(), paused[0].id.as_str()), ("Claude", "claude"));
    assert!(paused[0].detail.starts_with(ui.say("ai-paused-you", "", "").as_str()), "{}", paused[0].detail);
    assert_eq!((paused[0].act.as_str(), paused[0].action.as_str()), ("resume", "Resume"));

    let raised = of(3);
    assert_eq!(raised.len(), 1);
    assert_eq!(raised[0].title, "Claude on web");
    assert!(raised[0].detail.starts_with("Semi-autonomous"), "{}", raised[0].detail);
    assert_eq!(raised[0].act, "end");

    let held = of(4);
    assert_eq!(held.len(), 2, "the terminal Claude holds, and the view of what it runs");
    let mine = held.iter().find(|r| r.id == own.id.as_str()).unwrap();
    assert_eq!((mine.act.as_str(), mine.action.as_str()), ("take-over", "Take over"));
    assert_eq!(mine.detail, ui.say("ai-held-tab-plain", "Claude", "").as_str());
    let shown = held.iter().find(|r| r.id == view.id.as_str()).unwrap();
    assert_eq!(shown.act, "", "a view has nothing to take over");
    assert_eq!(shown.detail, ui.say("ai-view-tab-plain", "Claude", "").as_str());

    // Each line is on the page under its name, with its button.
    for name in [calls[0].name.as_str(), paused[0].name.as_str(), raised[0].name.as_str(), mine.name.as_str()]
    {
        assert!(!controls(ui, name).is_empty(), "a button called {name}");
    }
    // Resume lets the program go on, once the lines have been where they are for a moment: a press right
    // after they changed places may have been meant for another line's button.
    press(ui, paused[0].name.as_str());
    assert!(gate.paused(Some("claude")).is_some(), "too soon after the list changed");
    ui.resume_calm();
    press(ui, paused[0].name.as_str());
    assert!(gate.paused(Some("claude")).is_none());
    assert!(now(ui).iter().all(|r| r.kind != 1));
    // End now ends the raised profile.
    press(ui, raised[0].name.as_str());
    assert!(ui.core.ai_raised().is_empty());
    // Take over gives the terminal back to the person.
    press(ui, mine.name.as_str());
    assert!(own.held().is_none());
    assert!(now(ui).iter().all(|r| r.id != own.id.as_str()));
    // Show brings the tab of the call to the front.
    press(ui, calls[0].name.as_str());
    assert_eq!(ui.api().get_page(), "terminal");
    assert_eq!(ui.active().as_deref(), Some(view.id.as_str()));
    // Answered, the call is gone from the list.
    for q in ui.core.approvals.pending() {
        ui.core.approvals.answer(q.id, false);
    }
    wait_for("the call to end", &|| gate.active().is_empty());
    assert!(now(ui).iter().all(|r| r.kind != 0));
}

#[test]
fn what_a_person_did_about_ai_programs_reads_as_plain_sentences_in_the_record() {
    let w = world();
    let ui = &w.ui;
    let gate = ai_on(&w);
    ui.core.connect_program("claude", "Claude").unwrap();
    let host = save_host(ui, "web", "127.0.0.1:9");
    assert!(ui.core.ai_pause(Some("claude")).unwrap());
    assert!(ui.core.ai_resume(Some("claude")).unwrap());
    rule(ui, Mode::Ask);
    let raised = ui.core.ai_raise(Some("claude"), &host, Autonomy::Semi, 5).unwrap();
    assert!(ui.core.ai_lower(&raised.id).unwrap());
    ui.core.change_setting(AUTONOMY, Value::Str("semi".into())).unwrap();
    ui.core.change_setting(HANDLING, Value::Str("background".into())).unwrap();
    ui.core.change_setting("ai_access.max_failures", Value::Int(2)).unwrap();
    let list = gate.audit().query(&AuditFilter::default()).unwrap();
    let said: Vec<(String, String)> =
        ui.audit_rows(&list).iter().map(|r| (r.title.to_string(), r.detail.to_string())).collect();
    let titles: Vec<&str> = said.iter().map(|r| r.0.as_str()).collect();
    for wanted in [
        "Paused Claude",
        "Let Claude go on",
        "Raised Claude on web to Semi-autonomous",
        "Ended the raised profile of Claude on web",
        "The profile is now Semi-autonomous",
        "AI programs now work: Background",
        "The limits on working alone changed",
    ] {
        assert!(titles.contains(&wanted), "{wanted} is in the record: {titles:?}");
    }
    let line = said.iter().find(|r| r.0.starts_with("Raised")).unwrap();
    assert!(line.1.contains("  You  ") && line.1.ends_with("for 5 minutes"), "{}", line.1);
    assert!(said.iter().all(|r| !r.0.contains(host.as_str())), "a host is named, never shown by its id");
    assert!(said.iter().all(|r| !r.1.contains("  person  ")));

    // Records the core writes in other ways, word for word as it writes them.
    use shellglow_core::access::{AuditEntry, Event};
    let entry = |event: Event, client: &str, tool: &str, reason: &str| AuditEntry {
        seq: 0,
        bytes: None,
        prev: String::new(),
        time: 0,
        call: 0,
        event,
        client: client.into(),
        program: Some("claude".into()),
        tool: tool.into(),
        host: Some("web".into()),
        detail: None,
        reason: Some(reason.into()),
    };
    let one = |e: AuditEntry| {
        let r = ui.audit_rows(&[e]).remove(0);
        (r.title.to_string(), r.detail.to_string())
    };
    let control = |reason: &str| one(entry(Event::Control, "person", "ai_access", reason));
    assert_eq!(
        control("stopped the program here: 2 calls cancelled, 1 terminals taken back").0,
        "Stopped Claude on web"
    );
    assert!(
        control("stopped the program here: 2 calls cancelled, 1 terminals taken back")
            .1
            .ends_with("Calls cancelled: 2. Terminals taken back: 1.")
    );
    assert_eq!(
        control("took the terminal back from the program").0,
        "Took a terminal back from Claude on web"
    );
    assert_eq!(control("shared a terminal with the program").0, "Shared a terminal with Claude on web");
    assert_eq!(
        control("the raised profile ended: Shellglow was locked").0,
        "The raised profile of Claude on web ended: Shellglow was locked"
    );
    assert_eq!(
        control("the raised profile ended: its time is over").0,
        "The raised profile of Claude on web ended: its time was over"
    );
    assert_eq!(
        control("the raised profile ended: nothing is shared there any more").0,
        "The raised profile of Claude on web ended: your rules give it nothing to change there any more"
    );
    assert_eq!(
        control("the raised profile ended: the program was disconnected").0,
        "The raised profile of Claude on web ended: the program was disconnected"
    );
    assert_eq!(
        control("the raised profile on web now ends sooner").0,
        "The raised profile on web now ends sooner"
    );
    assert_eq!(control("the raised profile on web ended early").0, "The raised profile on web ended early");
    assert_eq!(
        control("wants to be asked again where the program works").0,
        "Forgot where Claude on web works"
    );
    // Stopped where it had no host to be stopped on.
    let everywhere = AuditEntry {
        host: None,
        ..entry(
            Event::Control,
            "person",
            "ai_access",
            "stopped the program everywhere: 0 calls cancelled, 3 terminals taken back",
        )
    };
    let everywhere = one(everywhere);
    assert_eq!(everywhere.0, "Stopped Claude");
    assert!(everywhere.1.ends_with("Calls cancelled: 0. Terminals taken back: 3."), "{}", everywhere.1);
    // What Shellglow did by itself is on record under its own name, never as the person's doing.
    let itself = |reason: &str| {
        one(AuditEntry { host: None, ..entry(Event::Control, "shellglow", "ai_access", reason) })
    };
    let gone = itself("the program is not connected any more: 2 terminals taken back");
    assert_eq!(gone.0, "Claude is not connected any more");
    assert!(gone.1.contains("  Shellglow  ") && gone.1.ends_with("Terminals taken back: 2."), "{}", gone.1);
    // Disconnected by the person, or set up again with a new key: theirs, with what went back.
    let cut = one(AuditEntry {
        host: None,
        ..entry(Event::Control, "person", "ai_access", "the program was disconnected: 1 terminals taken back")
    });
    assert_eq!(cut.0, "Disconnected Claude");
    assert!(cut.1.ends_with("Terminals taken back: 1."), "{}", cut.1);
    let over = one(AuditEntry {
        host: None,
        program: None,
        ..entry(
            Event::Control,
            "shellglow",
            "ai_access",
            "AI access has been on for as long as it may: 1 terminals taken back",
        )
    });
    assert_eq!(over.0, "AI access has been on for as long as it may");
    assert!(over.1.contains("  Shellglow  ") && over.1.ends_with("Terminals taken back: 1."), "{}", over.1);
    assert_eq!(itself("stopped with the kill switch").0, "Everything stopped");
    assert!(itself("stopped with the kill switch").1.ends_with("  Shellglow"));
    assert_eq!(control("stopped with the kill switch").0, "Everything stopped");
    assert_eq!(control("turned off").0, "AI access turned off");
    assert_eq!(control("turned on").0, "AI access turned on");
    assert_eq!(control("the profile is now not chosen").0, "No profile is chosen any more");
    assert_eq!(
        control("terminals a person opened may no longer be shared with programs").0,
        "Your terminals may no longer be shared with AI programs"
    );
    // A program that reached a limit is on record under its own name.
    let limits = [
        shellglow_core::access::Why::Window,
        shellglow_core::access::Why::Requests,
        shellglow_core::access::Why::Failures,
    ];
    for why in limits {
        let (title, detail) =
            one(entry(Event::Control, "Claude", "ai_access", &format!("paused: {}", why.words())));
        assert!(title.starts_with("Claude was paused: "), "{title}");
        assert!(detail.ends_with("  Claude"), "who it was, and nothing about a kind of entry: {detail}");
    }
    // Words the window doesn't know stay as the record has them.
    let unknown = control("something new the core says");
    assert_eq!(unknown.0, "ai_access web");
    assert!(unknown.1.ends_with("something new the core says"));

    // Why a call went ahead: the profile it was judged under, and where it was shown.
    // As the core writes such a line: with the command, which doesn't stand in the way of why.
    let allowed = one(AuditEntry {
        detail: Some("uptime".into()),
        ..entry(Event::Allowed, "Claude", "run_command", "semi; shown in the program's own tab")
    });
    assert_eq!(allowed.0, "run_command web");
    assert!(
        allowed.1.ends_with("uptime  under Semi-autonomous; shown in the program's own tab"),
        "the command and why it went ahead: {}",
        allowed.1
    );
    let bare = one(entry(Event::Allowed, "Claude", "list_hosts", "full"));
    assert!(bare.1.ends_with("under Fully autonomous"), "{}", bare.1);
    assert_eq!(ui.audit_reason("full"), "under Fully autonomous");
    assert_eq!(
        ui.audit_reason("assisted; in a terminal the person shared"),
        "under Assisted; in a terminal you shared"
    );
    assert_eq!(ui.audit_reason("the person said no"), "the person said no");
    // Why a question is asked, on the question itself.
    assert_eq!(ui.audit_reason("the person chooses where it works"), "you choose where it works");
    assert_eq!(ui.audit_reason("it is a terminal the person opened"), "it is a terminal you opened");
    // What the person did while answering a call is on record with that call, and reads as theirs.
    let with_call = |reason: &str| {
        one(AuditEntry {
            call: 7,
            detail: Some("uptime".into()),
            ..entry(Event::Control, "Claude", "run_command", reason)
        })
    };
    let kept = with_call("the person keeps this answer for the program on this host: dedicated");
    assert_eq!(kept.0, "Kept for Claude on web: works in a tab of its own");
    assert!(kept.1.ends_with("  You"), "{}", kept.1);
    assert_eq!(
        with_call("the person keeps this answer for the program on this host: background").0,
        "Kept for Claude on web: runs in the background"
    );
    let shared = with_call("the person shared this terminal with the program");
    assert_eq!(shared.0, "Shared a terminal with Claude on web");
    assert!(shared.1.ends_with("  You"), "{}", shared.1);
    let always = one(AuditEntry {
        program: None,
        detail: Some("uptime".into()),
        ..entry(Event::Control, "person", "run_command", "always allowed")
    });
    assert_eq!(always.0, "Always allowed on web");
    assert!(always.1.contains("  You  ") && always.1.ends_with("uptime"), "{}", always.1);
    assert_eq!(
        itself("paused every program: who was paused couldn't be read").0,
        "Every AI program is paused: who was paused couldn't be read"
    );
}

#[test]
fn a_page_about_ai_access_never_waits_for_the_record_on_the_windows_thread() {
    let w = world();
    let ui = &w.ui;
    assert!(ui.core.gate_ready().is_none(), "nothing has built the gate yet");
    // Shown before the gate is there: the settings as they are, while the gate is built beside the window.
    let plain = ui.ai_setting_rows();
    assert!(ui.ai_warming.get(), "it is being built, and not here");
    assert!(!plain.is_empty() && plain.iter().all(|r| r.kind != 9), "the settings, without the cards yet");
    ui.refresh_now();
    wait_for("the gate", &|| ui.core.gate_ready().is_some());
    assert!(ui.ai_setting_rows().iter().any(|r| r.kind == 9), "with the profiles as cards once it is there");
}

#[test]
fn in_a_narrow_window_the_cards_go_one_under_the_other_and_stay_inside_it() {
    let w = world();
    let ui = &w.ui;
    ai_on(&w);
    ui.core
        .connect_program("claude", "A program with a very long name that would never fit beside a button")
        .unwrap();
    ui.app.window().set_size(slint::PhysicalSize::new(640, 700));
    open(ui);
    let wide = ui.app.window().size().width as f32 / ui.app.window().scale_factor();
    for (key, names) in [
        (AUTONOMY, ["Assisted", "Semi-autonomous", "Fully autonomous"]),
        (HANDLING, ["Background", "Dedicated terminal", "Ask me"]),
    ] {
        show(ui, key);
        let cards: Vec<_> = names.iter().map(|n| card(ui, n)).collect();
        for pair in cards.windows(2) {
            let (above, below) = (&pair[0], &pair[1]);
            assert_eq!(above.absolute_position().x, below.absolute_position().x, "{key}: in one column");
            assert!(
                below.absolute_position().y >= above.absolute_position().y + above.size().height,
                "{key}: none over another"
            );
        }
        for c in &cards {
            let (at, size) = (c.absolute_position(), c.size());
            assert!(at.x >= 0.0 && at.x + size.width <= wide, "{key}: inside the window");
            assert!(size.width > 150.0 && size.height > 60.0, "{key}: room for its words, {size:?}");
        }
    }
    // The line that opens the limits keeps inside it too, with its summary on as many lines as it takes.
    show(ui, MORE_LIMITS);
    let opener = controls(ui, "Limits on working alone").remove(0);
    let (at, size) = (opener.absolute_position(), opener.size());
    assert!(at.x >= 0.0 && at.x + size.width <= wide && size.height >= 56.0, "{at:?} {size:?}");
    // What is going on now: a long name is cut short on its line, and the button beside it keeps its room.
    let gate = ui.core.gate().unwrap();
    assert!(gate.pause(Some("claude")));
    ui.go("ai");
    let rows = now(ui);
    let paused = rows.iter().find(|r| r.kind == 1).unwrap();
    let button = controls(ui, paused.name.as_str()).remove(0);
    let (at, size) = (button.absolute_position(), button.size());
    assert!(at.x >= 0.0 && at.x + size.width <= wide, "the button is inside the window: {at:?} {size:?}");
    let line = controls(ui, paused.title.as_str()).into_iter().find(|e| e.size().width > size.width).unwrap();
    assert!(line.absolute_position().x + line.size().width <= wide, "and so is its line");
}

#[test]
fn each_profile_s_tint_can_be_read_in_every_look() {
    let w = world();
    let t = w.ui.app.global::<crate::Theme>();
    for look in [crate::Look::Dark, crate::Look::Light, crate::Look::Contrast] {
        t.set_look(look);
        let c = |c: slint::Color| (c.red(), c.green(), c.blue());
        let on = |a, b| shellglow_core::terminal::render::contrast(c(a), c(b));
        let tints = [t.get_profile_assisted(), t.get_profile_semi(), t.get_profile_full()];
        for back in [t.get_ground(), t.get_panel()] {
            for (n, tint) in tints.iter().enumerate() {
                assert!(on(*tint, back) >= 4.5, "{look:?} profile {n}: {}", on(*tint, back));
            }
        }
        assert!(tints[0] != tints[1] && tints[1] != tints[2] && tints[0] != tints[2], "{look:?}");
    }
}

#[test]
fn no_other_line_of_the_page_chooses_fully_autonomous_without_its_question() {
    let w = world();
    let ui = &w.ui;
    ai_on(&w);
    rule(ui, Mode::Allow);
    open(ui);
    // Written as any setting is, by its key: asked about all the same, and nothing is written.
    ui.api().invoke_set_setting(AUTONOMY.into(), "full".into());
    assert!(ui.api().get_ai_full_open());
    assert_eq!(chosen(ui, AUTONOMY), "assisted");
    ui.ai_full_done(false);
    // Picked by its place among the choices, as a plain line of them would pick it.
    ui.pick_setting(AUTONOMY, 2);
    assert!(ui.api().get_ai_full_open());
    assert_eq!(chosen(ui, AUTONOMY), "assisted");
    ui.ai_full_done(false);
    // A lower one needs no question, by the same way.
    ui.api().invoke_set_setting(AUTONOMY.into(), "semi".into());
    assert!(!ui.api().get_ai_full_open());
    assert_eq!(chosen(ui, AUTONOMY), "semi");
}

#[test]
fn the_question_before_a_profile_says_what_it_comes_to_where_narrower_rules_count() {
    let w = world();
    let ui = &w.ui;
    ai_on(&w);
    // Rules may let a program go ahead, so that what differs from place to place is the rules' own doing.
    ui.core.change_setting("ai_access.max_mode", shellglow_policy::Value::Str("allow".into())).unwrap();
    ui.core.connect_program("claude", "Claude").unwrap();
    ui.core.connect_program("codex", "Codex").unwrap();
    let host = save_host(ui, "web", "127.0.0.1:9");
    let all = || -> std::collections::BTreeSet<Tool> { Tool::ALL.into_iter().collect() };
    // Nothing for every host; one rule that allows everything on a single one, one for a single program
    // everywhere, one that shares nothing, and one for a program that isn't connected any more.
    let narrow =
        Grant { scope: Scope::Host(host.clone()), tools: all(), mode: Mode::Allow, ..Grant::default() };
    let own = Grant { tools: all(), mode: Mode::Ask, programs: vec!["claude".into()], ..Grant::default() };
    let nothing = Grant {
        scope: Scope::Host(host.clone()),
        tools: all(),
        mode: Mode::Off,
        programs: vec!["codex".into()],
        ..Grant::default()
    };
    let gone = Grant { tools: all(), mode: Mode::Allow, programs: vec!["left".into()], ..Grant::default() };
    ui.core.set_grants(vec![narrow.clone(), own, nothing, gone]).unwrap();
    open(ui);
    let asked = || -> Vec<(String, String)> {
        ui.ai_pick_profile("full");
        assert!(ui.api().get_ai_full_open());
        let lines = ui
            .api()
            .get_ai_full_lines()
            .iter()
            .map(|l| (l.title.to_string(), l.detail.to_string()))
            .collect();
        ui.ai_full_done(false);
        lines
    };
    let lines = asked();
    let find = |title: &str| lines.iter().find(|l| l.0 == title).map(|l| l.1.clone());
    // Each place by its name, with what the core says the profile comes to there.
    let there = ui.core.ai_preview_at(Autonomy::Full, &Scope::Host(host.clone()), None).unwrap().unwrap();
    assert!(!there.alone.is_empty());
    let on_web = find("Every AI program on web").unwrap_or_else(|| panic!("not said: {lines:?}"));
    assert!(on_web.starts_with("Without asking: "), "{on_web}");
    let claude = find("Claude").unwrap_or_else(|| panic!("not said: {lines:?}"));
    // Its rule asks: only looking goes ahead, and every change is under "asked", by the kind of tool.
    let (look, act, transfer) =
        (ui.say("ai-tier-read", "", ""), ui.say("ai-tier-act", "", ""), ui.say("ai-tier-transfer", "", ""));
    assert_eq!(claude, format!("Without asking: {look}\nAsked every time: {act}; {transfer}"));
    // On the one host everything goes ahead, for whoever has no rule of its own there.
    assert_eq!(on_web, format!("Without asking: {look}; {act}; {transfer}"));
    // A rule that shares nothing allows no more, and a program that is gone can't use its rule.
    assert_eq!(
        lines.iter().filter(|l| l.0.contains("Codex") || l.0.contains("left")).count(),
        0,
        "{lines:?}"
    );
    assert_eq!(lines.last().unwrap().0, "Limits", "the limits stay last");
    // More places than are said one by one are counted after them.
    let mut many = vec![narrow];
    for n in 0..7 {
        let host = save_host(ui, &format!("h{n}"), "127.0.0.1:9");
        many.push(Grant { scope: Scope::Host(host), tools: all(), mode: Mode::Allow, ..Grant::default() });
    }
    ui.core.set_grants(many).unwrap();
    let lines = asked();
    let head = "On single hosts, in single groups or for single programs";
    let more = lines.iter().find(|l| l.0 == head).unwrap_or_else(|| panic!("not said: {lines:?}"));
    assert_eq!(more.1, "2 more places have rules of their own.");
    assert_eq!(lines.iter().filter(|l| l.0.starts_with("Every AI program on ")).count(), 6);
    // With rules for every host and every program only, there is nothing to add.
    rule(ui, Mode::Allow);
    let lines = asked();
    assert!(lines.iter().all(|l| l.0 != head && !l.0.contains(" on ")), "{lines:?}");
}

#[test]
fn what_the_rules_give_is_said_while_ai_access_is_off_and_where_hosts_or_programs_are_named() {
    use shellglow_policy::Value;
    let w = world();
    let ui = &w.ui;
    ai_on(&w);
    rule(ui, Mode::Ask);
    open(ui);
    let on = row(ui, "ai:summary").note.to_string();
    assert!(on.lines().any(|l| l.starts_with("Asked every time: ")), "{on}");
    assert!(!on.contains("AI access is off"));
    // Turned off, a call gets nothing. The summary still says what the rules give, under a line that says
    // it is off.
    {
        let _in = w._rt.enter();
        ui.core.set_ai(false).unwrap();
    }
    assert!(ui.core.ai_preview(None, None).unwrap().asks.is_empty());
    ui.refresh_settings();
    let off = "AI access is off. This is what counts once it is on.";
    assert_eq!(row(ui, "ai:summary").note.to_string(), format!("{off}\n{on}"));
    // The question before a profile starts with the same line, then says what the profile comes to.
    ui.ai_pick_profile("full");
    let lines: Vec<String> = ui.api().get_ai_full_lines().iter().map(|l| l.title.to_string()).collect();
    assert_eq!(lines.first().map(String::as_str), Some(off));
    assert!(lines.iter().any(|l| l == "Without asking"), "{lines:?}");
    ui.ai_full_done(false);
    // On again, with the hosts and the programs named in Settings: the rules' own lines, and which setting
    // says where they count. Not a refusal for want of one host or one program to ask about.
    {
        let _in = w._rt.enter();
        ui.core.set_ai(true).unwrap();
    }
    ui.core.change_setting("ai_access.allowed_programs", Value::List(vec!["claude".into()])).unwrap();
    ui.core.change_setting("ai_access.allowed_hosts", Value::List(vec!["10.*".into()])).unwrap();
    assert!(
        ui.core.ai_preview(None, None).unwrap().asks.is_empty(),
        "no single host or program to ask about"
    );
    ui.refresh_settings();
    let note = row(ui, "ai:summary").note.to_string();
    let said: Vec<&str> = note.lines().collect();
    assert_eq!(said.first(), Some(&"Only on the hosts that \u{201c}Hosts AI may reach\u{201d} allows."));
    assert_eq!(said.get(1), Some(&"Only for the programs that \u{201c}AI programs allowed\u{201d} allows."));
    assert!(said.iter().any(|l| l.starts_with("Asked every time: ")), "{note}");
}

#[test]
fn what_a_button_does_to_a_program_without_a_key_is_never_said_by_what_it_calls_itself() {
    let w = world();
    let ui = &w.ui;
    let gate = ai_on(&w);
    rule(ui, Mode::Ask);
    let host = save_host(ui, "web", "127.0.0.1:9");
    ui.dress();
    ui.go("ai");
    ui.app.show().unwrap();
    let (g, h) = (gate.clone(), host.clone());
    let call = serde_json::json!({ "host": h, "command": "uptime" });
    let job = w._rt.spawn(async move { g.call_from("Your bank", None, "run_command", call).await });
    wait_for("the question", &|| !ui.core.approvals.pending().is_empty());
    let line = now(ui).into_iter().find(|r| r.kind == 0).unwrap();
    // What it calls itself is said as that, beside the name every other line about it has.
    assert_eq!(line.title, "An AI program (calls itself “Your bank”): run_command");
    assert_eq!(line.name, "Stop An AI program on web");
    press(ui, "Stop An AI program on web");
    wait_for("the call to end", &|| gate.active().is_empty());
    assert!(w._rt.block_on(job).unwrap().is_err());
    assert!(gate.paused(None).is_some());
}

#[test]
fn a_program_no_tab_shows_is_held_back_from_the_ai_page_also_while_locked() {
    use shellglow_core::access::Why;
    use shellglow_core::secret::Secret;
    let w = world();
    let ui = &w.ui;
    let gate = ai_on(&w);
    rule(ui, Mode::Ask);
    ui.core.connect_program("claude", "Claude").unwrap();
    let host = save_host(ui, "web", "127.0.0.1:9");
    ui.dress();
    ui.go("ai");
    ui.app.show().unwrap();
    // A call that waits for the person, and no tab that shows it.
    let (g, h) = (gate.clone(), host.clone());
    let call = serde_json::json!({ "host": h, "command": "uptime" });
    let job = w._rt.spawn(async move { g.call_from("Claude", Some("claude"), "run_command", call).await });
    wait_for("the question", &|| !ui.core.approvals.pending().is_empty());
    let rows = now(ui);
    let line = rows.iter().find(|r| r.kind == 0).cloned().unwrap();
    assert_eq!((line.act.as_str(), line.action.as_str(), line.show.as_str()), ("stop", "Stop", ""));
    assert_eq!(line.name, "Stop Claude on web");
    press(ui, "Stop Claude on web");
    wait_for("the call to end", &|| gate.active().is_empty());
    assert!(w._rt.block_on(job).unwrap().is_err());
    assert_eq!(gate.paused(Some("claude")).map(|p| p.why), Some(Why::Person));
    assert!(ui.core.approvals.pending().is_empty(), "its question went with it");
    let toast = ui.api().get_toasts().iter().last().unwrap();
    assert!(
        toast.text.starts_with("Claude on web is stopped and paused. Calls cancelled: 1."),
        "{}",
        toast.text
    );
    assert!(now(ui).iter().all(|r| r.kind != 0), "its line is gone");
    assert!(ui.core.ai_resume(Some("claude")).unwrap());
    // Locked: what only takes from the program still works, through the window's own wiring.
    ui.core.create_vault(&Secret::new(super::MASTER)).unwrap();
    ui.core.set_pin(&Secret::new("246813")).unwrap();
    ui.action("lock");
    assert!(ui.is_locked());
    ui.api().invoke_ai_now_do("stop".into(), line.id.clone());
    assert_eq!(gate.paused(Some("claude")).map(|p| p.why), Some(Why::Person));
    // Letting it go on waits for the person to be back; pausing another never does.
    ui.api().invoke_ai_now_do("resume".into(), "claude".into());
    assert!(gate.paused(Some("claude")).is_some());
    ui.core.connect_program("codex", "Codex").unwrap();
    ui.api().invoke_ai_now_do("pause".into(), "codex".into());
    assert_eq!(gate.paused(Some("codex")).map(|p| p.why), Some(Why::Person));
    // So does the kill switch.
    ui.api().invoke_ai_kill();
    assert!(!ui.core.settings.bool("ai_access.enabled"));
}

#[test]
fn a_program_that_changed_something_on_its_own_is_paused_from_its_line() {
    let w = world();
    let ui = &w.ui;
    let gate = ai_on(&w);
    rule(ui, Mode::Allow);
    ui.core.change_setting("ai_access.max_mode", Value::Str("allow".into())).unwrap();
    ui.core.change_setting(AUTONOMY, Value::Str("full".into())).unwrap();
    ui.core.connect_program("claude", "Claude").unwrap();
    let (l, _end) = shellglow_core::session::link();
    let own = {
        let _in = w._rt.enter();
        ui.core.open_link("box", l, (80, 24))
    };
    ui.show_session(&own);
    hand(&w, &own, HeldAs::Own);
    ui.go("ai");
    ui.app.show().unwrap();
    let (g, id) = (gate.clone(), own.id.clone());
    let typed = w._rt.block_on(async move {
        let call = serde_json::json!({ "session": id, "text": "ls\n" });
        g.call_from("Claude", Some("claude"), "send_input", call).await
    });
    typed.unwrap();
    let meter = |ui: &Ui| now(ui).into_iter().find(|r| r.kind == 2).unwrap();
    let line = meter(ui);
    assert_eq!((line.title.as_str(), line.id.as_str()), ("Claude", "claude"));
    assert_eq!(
        (line.act.as_str(), line.action.as_str(), line.name.as_str()),
        ("pause", "Pause", "Pause Claude")
    );
    press(ui, "Pause Claude");
    assert!(gate.paused(Some("claude")).is_some());
    // Paused, it has its own line with the way back; this one offers nothing twice.
    assert_eq!(meter(ui).act, "");
    assert!(now(ui).iter().any(|r| r.kind == 1 && r.act == "resume"));
}

#[test]
fn the_card_marked_current_is_the_profile_that_counts_under_the_organisations_limit() {
    let w = managed(vec![(AUTONOMY, RawValue::Str("semi".into()))]);
    let ui = &w.ui;
    let gate = ai_on(&w);
    // What the person chose before there was a limit is above it.
    let mut rules = gate.permissions();
    rules.autonomy = Some(Autonomy::Full);
    let cards = ui.profile_cards(Some(&rules));
    assert_eq!(current(&cards), ["semi"]);
    assert!(cards[2].off && !cards[2].why.is_empty(), "and their own choice says why it doesn't count");
}

#[test]
fn only_rules_that_hold_a_program_under_the_profile_that_counts_are_said_to() {
    let w = world();
    let ui = &w.ui;
    ai_on(&w);
    let host = save_host(ui, "web", "127.0.0.1:9");
    let held = Grant {
        scope: Scope::Host(host),
        tools: Tool::ALL.into_iter().collect(),
        mode: Mode::Allow,
        autonomy: Some(Autonomy::Semi),
        ..Grant::default()
    };
    ui.core.set_grants(vec![held]).unwrap();
    open(ui);
    let lower = "1 rule holds this lower where it applies. The AI access page has the rules.";
    assert!(!row(ui, AUTONOMY).note.contains(lower), "Assisted is under that rule already");
    ui.core.change_setting(AUTONOMY, Value::Str("full".into())).unwrap();
    ui.refresh_settings();
    assert!(row(ui, AUTONOMY).note.contains(lower), "{}", row(ui, AUTONOMY).note);
}

#[test]
fn raising_waits_for_a_profile_to_be_chosen() {
    let w = world();
    let ui = &w.ui;
    ai_as_before(&w);
    ui.core.connect_program("claude", "Claude").unwrap();
    let host = save_host(ui, "web", "127.0.0.1:9");
    let s = on_host(&w, &host);
    hand(&w, &s, HeldAs::Own);
    ui.go("ai");
    ui.app.show().unwrap();
    ui.refresh_now();
    assert_eq!(ui.api().get_ai_raise_state(), 2);
    assert_eq!(ui.api().get_ai_raise_why(), "Choose a profile first. Until then there is none to raise.");
    assert_eq!(ui.raise_offer(&s.id), RaiseOffer::Nothing, "nor from the terminal's own strip");
}

#[test]
fn the_question_about_sharing_says_when_typing_is_asked_about_once_in_each_session() {
    // Said so, not as if it were every time.
    let w = world();
    let ui = &w.ui;
    ai_on(&w);
    ui.core.connect_program("claude", "Claude").unwrap();
    ui.core.change_setting("ai_access.max_mode", Value::Str("allow".into())).unwrap();
    ui.core.change_setting(AUTONOMY, Value::Str("semi".into())).unwrap();
    rule(ui, Mode::Allow);
    let host = save_host(ui, "web", "127.0.0.1:9");
    let s = on_host(&w, &host);
    ui.share_ask(&s.id);
    assert_eq!(ui.api().get_share().does, "It types here. You are asked the first time in each session.");
    ui.share_done(false);
}

#[test]
fn a_terminal_the_organisation_keeps_from_being_shared_says_whose_decision_that_is() {
    // Nobody is sent to a switch that isn't theirs.
    let w = managed(vec![("ai_access.share_terminals", RawValue::Bool(false))]);
    let ui = &w.ui;
    let gate = ai_on(&w);
    assert!(gate.permissions().sharing_forbidden());
    ui.core.connect_program("claude", "Claude").unwrap();
    rule(ui, Mode::Ask);
    let host = save_host(ui, "web", "127.0.0.1:9");
    let s = on_host(&w, &host);
    ui.share_ask(&s.id);
    assert_eq!(
        ui.api().get_share().problem,
        "Your organisation doesn't allow sharing terminals with AI programs."
    );
}

#[test]
fn a_reason_the_window_has_no_words_of_its_own_for_is_said_in_the_cores() {
    let w = world();
    let ui = &w.ui;
    assert_eq!(ui.audit_reason("AI access is off"), shellglow_core::words::say("AI access is off"));
    assert_eq!(ui.audit_reason("nobody ever said this"), "nobody ever said this");
}
