// SPDX-License-Identifier: GPL-3.0-only
//! Choosing hosts for a snippet, looking a run over and watching it, as the window shows them.

use super::keyboard::{key, tab_to, with};
use super::{World, labelled, press, world};
use crate::ui::Ui;
use shellglow_core::engine::batch::Batch;
use shellglow_core::model::{Group, Host, Id, Options, Snippet};
use slint::platform::Key;
use slint::{ComponentHandle, Model};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A port nothing listens on, so a run there fails at once without asking anything.
fn closed_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

fn host(ui: &Ui, label: &str, group: Option<&str>, port: u16) -> Id {
    ui.core
        .save_host(Host {
            label: label.into(),
            address: "127.0.0.1".into(),
            group: group.map(str::to_string),
            options: Options {
                port: Some(port),
                username: Some("ana".into()),
                agent_auth: Some(false),
                ..Options::default()
            },
            ..Host::default()
        })
        .unwrap()
}

/// The Snippets page with one snippet, and hosts whose names sort by their numbers. Returns the snippet.
fn page(w: &World, names: &[&str], script: &str) -> String {
    let _in = w._rt.enter();
    let ui = &w.ui;
    let port = closed_port();
    let group = Group { id: "prod".into(), name: "Production".into(), ..Group::default() };
    ui.core.store.put_all(&[group], "Added a group").unwrap();
    for name in names {
        host(ui, name, name.starts_with("web").then_some("prod"), port);
    }
    let snippet = Snippet { label: "Restart".into(), script: script.into(), ..Snippet::default() };
    ui.core.store.put_all(&[snippet], "Added a snippet").unwrap();
    ui.refresh_hosts();
    ui.go("snippets");
    ui.refresh_snippets();
    settle();
    ui.core.store.all::<Snippet>().unwrap().remove(0).id
}

fn settle() {
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
}

fn listed(ui: &Ui) -> Vec<String> {
    ui.api().get_targets().iter().map(|r| r.title.to_string()).collect()
}
fn ticked(ui: &Ui) -> Vec<String> {
    ui.api().get_targets().iter().filter(|r| r.on).map(|r| r.title.to_string()).collect()
}
fn search(ui: &Ui, text: &str) {
    ui.api().set_target_search(text.into());
    ui.refresh_targets();
    settle();
}
fn id_of(ui: &Ui, name: &str) -> slint::SharedString {
    ui.api().get_targets().iter().find(|r| r.title == name).unwrap().id
}

/// Wait for the run the window started, then draw it as the change notice would.
fn finish(w: &World) -> Arc<Batch> {
    let batch = w.ui.state.borrow().snippets.run.clone().unwrap();
    let until = Instant::now() + Duration::from_secs(30);
    while !batch.is_over() {
        assert!(Instant::now() < until, "the run didn't end");
        std::thread::sleep(Duration::from_millis(20));
    }
    w.ui.show_run();
    settle();
    batch
}

#[test]
fn hosts_are_searched_and_chosen_without_losing_what_the_search_hides() {
    let w = world();
    let ui = &w.ui;
    page(&w, &["web-10", "web-2", "db-1", "web-1", "Ação-1"], "uptime");
    let a = ui.api();
    assert_eq!(listed(ui), ["Ação-1", "db-1", "web-1", "web-2", "web-10"]);
    assert_eq!((a.get_targets_total(), a.get_targets_chosen(), a.get_target_state()), (5, 0, 0));

    ui.target_toggle(&id_of(ui, "db-1"));
    assert_eq!((a.get_targets_chosen(), a.get_target_state()), (1, 1));

    // A search by group; the host chosen before is out of sight and stays chosen.
    search(ui, "PRODUCTION");
    assert_eq!(listed(ui), ["web-1", "web-2", "web-10"]);
    assert_eq!((a.get_targets_chosen(), a.get_target_state()), (1, 0));
    ui.targets_toggle_shown();
    assert_eq!(ticked(ui), ["web-1", "web-2", "web-10"]);
    assert_eq!((a.get_targets_chosen(), a.get_target_state()), (4, 2));
    ui.targets_toggle_shown();
    assert_eq!((a.get_targets_chosen(), a.get_target_state()), (1, 0), "only what shows is let go");

    // Choosing all of a search twice adds nobody twice.
    ui.targets_toggle_shown();
    search(ui, "ação");
    assert_eq!(listed(ui), ["Ação-1"]);
    ui.targets_toggle_shown();
    search(ui, "");
    assert_eq!(ticked(ui).len(), 5);
    assert_eq!(a.get_targets_chosen(), 5);

    search(ui, "nothing like this");
    assert!(listed(ui).is_empty());
    assert!(!labelled(ui, "No host matches").is_empty(), "an empty search says so");
    assert_eq!(a.get_targets_chosen(), 5);
    search(ui, "");

    // A host that is removed is chosen no more.
    let gone = id_of(ui, "web-2").to_string();
    ui.core.remove_hosts(&[gone]).unwrap();
    ui.refresh_hosts();
    ui.refresh_snippets();
    assert_eq!((a.get_targets_total(), a.get_targets_chosen()), (4, 4));

    ui.targets_clear();
    assert_eq!((a.get_targets_chosen(), ticked(ui).len()), (0, 0));
}

#[test]
fn hosts_are_chosen_with_the_keyboard_alone() {
    let w = world();
    let ui = &w.ui;
    page(&w, &["web-1", "web-2", "web-3"], "uptime");
    tab_to(ui, &labelled(ui, "Select all")[0]);
    key(ui, " ");
    assert_eq!(ui.api().get_targets_chosen(), 3);
    key(ui, " ");
    assert_eq!(ui.api().get_targets_chosen(), 0);
    // Past "Select all" the list is one stop.
    key(ui, Key::Tab);
    key(ui, Key::DownArrow);
    key(ui, " ");
    assert_eq!(ticked(ui), ["web-2"]);
    key(ui, Key::End);
    key(ui, "\n");
    assert_eq!(ticked(ui), ["web-2", "web-3"]);
    key(ui, Key::Home);
    key(ui, " ");
    key(ui, " ");
    assert_eq!(ticked(ui), ["web-2", "web-3"]);
    with(ui, &[Key::Control], "a");
    assert_eq!(ticked(ui), ["web-1", "web-2", "web-3"]);
}

#[test]
fn ten_thousand_hosts_are_listed_and_chosen() {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    let many: Vec<Host> = (0..10_000)
        .map(|i| Host { label: format!("node-{i}"), address: "10.0.0.1".into(), ..Host::default() })
        .collect();
    ui.core.store.put_all(&many, "Added hosts").unwrap();
    ui.refresh_hosts();
    ui.go("snippets");
    ui.refresh_snippets();
    settle();
    let a = ui.api();
    assert_eq!(a.get_targets_total(), 10_000);
    assert_eq!(a.get_targets().row_data(2).unwrap().title, "node-2");
    ui.targets_toggle_shown();
    search(ui, "node-99");
    assert_eq!(a.get_targets().row_count(), 111);
    ui.targets_toggle_shown();
    search(ui, "");
    assert_eq!((a.get_targets_chosen(), a.get_target_state()), (9_889, 1));
}

#[test]
fn a_run_is_looked_over_first_and_keeps_the_hosts_it_showed() {
    let w = world();
    let ui = &w.ui;
    let snippet =
        page(&w, &["web-1", "web-2", "db-1"], "systemctl restart {{service:nginx}}; echo {{token:abc}}");
    let _in = w._rt.enter();
    let a = ui.api();

    ui.snippet_run(&snippet);
    assert!(!a.get_run_review_open(), "nobody is chosen yet");

    ui.targets_toggle_shown();
    ui.snippet_run(&snippet);
    // The blanks are asked for first.
    while a.get_prompt_open() {
        ui.prompt_done(true);
    }
    assert!(a.get_run_review_open());
    let review = a.get_run_review();
    assert_eq!((review.snippet.as_str(), review.hosts, review.gone), ("Restart", 3, 0));
    assert_eq!(review.groups, "No group (1), Production (2)");
    assert!(review.script.contains("systemctl restart"));
    assert!(review.values.contains("service = nginx") && !review.values.contains("abc"), "{}", review.values);
    assert!(!review.destructive);
    let hosts: Vec<_> = a.get_review_hosts().iter().map(|r| r.title.to_string()).collect();
    assert_eq!(hosts, ["db-1", "web-1", "web-2"]);
    assert!(ui.state.borrow().snippets.run.is_none(), "nothing runs before it is confirmed");

    // Searching or ticking now changes nothing of what was looked over.
    search(ui, "web");
    ui.targets_clear();
    ui.run_confirm();
    let batch = finish(&w);
    assert_eq!(batch.counts().total, 3);
    assert!(!a.get_run_review_open() && a.get_run_shown() && a.get_run_has());
}

#[test]
fn the_review_keeps_its_title_and_its_buttons_in_a_short_window() {
    let w = world();
    let ui = &w.ui;
    ui.app.window().set_size(slint::PhysicalSize::new(900, 500));
    let names: Vec<String> = (1..=40).map(|i| format!("web-{i}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let snippet = page(&w, &names, "rm -rf /srv/old\ndf -h\nuptime");
    let _in = w._rt.enter();
    ui.targets_toggle_shown();
    ui.snippet_run(&snippet);
    settle();

    // The card and its title are both called by the title; the card is the taller one.
    let mut titled = labelled(ui, "Run “Restart” on 40 hosts?");
    titled.sort_by(|a, b| b.size().height.total_cmp(&a.size().height));
    let (card, title) = (&titled[0], &titled[titled.len() - 1]);
    let run = &labelled(ui, "Run on 40 hosts")[0];
    let bottom = card.absolute_position().y + card.size().height;
    assert!(title.absolute_position().y >= card.absolute_position().y, "the title scrolled away");
    assert!(run.absolute_position().y + run.size().height <= bottom, "Run is out of sight");
}

#[test]
fn leaving_or_cancelling_the_review_runs_nothing() {
    let w = world();
    let ui = &w.ui;
    let snippet = page(&w, &["web-1"], "rm -rf /srv/old");
    let _in = w._rt.enter();
    let a = ui.api();
    ui.targets_toggle_shown();
    ui.snippet_run(&snippet);
    assert!(a.get_run_review_open() && a.get_run_review().destructive);
    settle();
    // The keyboard starts on Cancel for a script that can destroy something.
    key(ui, "\n");
    assert!(!a.get_run_review_open());
    ui.run_confirm();
    assert!(ui.state.borrow().snippets.run.is_none(), "a closed review can't be confirmed");

    ui.snippet_run(&snippet);
    settle();
    key(ui, Key::Escape);
    assert!(!a.get_run_review_open());

    ui.snippet_run(&snippet);
    ui.go("hosts");
    settle();
    assert!(!a.get_run_review_open());
    assert!(ui.state.borrow().snippets.run.is_none());
}

#[test]
fn a_run_shows_each_host_and_retries_only_what_failed() {
    let w = world();
    let ui = &w.ui;
    let snippet = page(&w, &["web-1", "web-2"], "echo {{password:hunter2}}");
    let _in = w._rt.enter();
    let a = ui.api();
    ui.targets_toggle_shown();
    ui.snippet_run(&snippet);
    while a.get_prompt_open() {
        ui.prompt_done(true);
    }
    ui.run_confirm();
    finish(&w);

    let run = a.get_run();
    assert_eq!((run.total, run.done, run.failed, run.succeeded, run.over), (2, 2, 2, 0, true));
    let rows: Vec<_> = a.get_run_rows().iter().map(|r| (r.title.to_string(), r.state.to_string())).collect();
    assert_eq!(rows, [("web-1".into(), "Failed".into()), ("web-2".into(), "Failed".into())]);
    assert!(a.get_run_picked_failed() && !a.get_run_picked_live());
    assert!(!a.get_run_output().is_empty(), "why it couldn't run is said");
    ui.run_pick(1);
    assert!(a.get_run_output_title().starts_with("web-2 ·"));

    let copied = ui.run_results().unwrap();
    assert!(copied.contains("== web-1 (127.0.0.1): Failed"));
    assert!(!copied.contains("hunter2") && !copied.contains("echo"), "{copied}");

    ui.run_retry(true);
    assert!(a.get_run_review_open());
    assert_eq!(
        (a.get_run_review().hosts, a.get_review_hosts().row_data(0).unwrap().title.as_str()),
        (1, "web-2")
    );
    a.set_run_review_open(false);
    ui.run_retry(false);
    assert_eq!(a.get_run_review().hosts, 2);
    a.set_run_review_open(false);

    // The buttons are there to be found by name.
    settle();
    for name in ["Close results", "Retry failed", "Copy results", "Choose hosts", "Only what failed"] {
        assert!(!labelled(ui, name).is_empty(), "{name}");
    }
    press(ui, "Choose hosts");
    settle();
    assert!(!a.get_run_shown());
    press(ui, "Show the run");
    settle();
    assert!(a.get_run_shown());
}

#[test]
fn stopping_a_run_says_how_each_host_ended() {
    let w = world();
    let ui = &w.ui;
    let snippet = page(&w, &[], "uptime");
    let _in = w._rt.enter();
    // Takes the connection and never says a word.
    let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    host(ui, "slow-1", None, silent.local_addr().unwrap().port());
    ui.refresh_hosts();
    ui.refresh_snippets();
    let a = ui.api();
    ui.targets_toggle_shown();
    ui.snippet_run(&snippet);
    ui.run_confirm();
    settle();
    assert!(!a.get_run().over);
    assert!(a.get_run_picked_live());
    // Only one run at a time.
    ui.snippet_run(&snippet);
    assert!(!a.get_run_review_open());

    press(ui, "Stop");
    ui.run_stop();
    finish(&w);
    let run = a.get_run();
    assert_eq!((run.stopped, run.over), (1, true));
    assert_eq!(a.get_run_rows().row_data(0).unwrap().state, "Stopped before it ran");
}

#[test]
fn closing_shellglow_names_a_run_that_is_still_going_on() {
    let w = world();
    let ui = &w.ui;
    let snippet = page(&w, &[], "uptime");
    let _in = w._rt.enter();
    // Takes the connection and never says a word.
    let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    host(ui, "slow-1", None, silent.local_addr().unwrap().port());
    ui.refresh_hosts();
    ui.refresh_snippets();
    ui.targets_toggle_shown();
    ui.snippet_run(&snippet);
    ui.run_confirm();
    settle();
    assert_eq!(ui.activity(), crate::quit::Activity { runs: 1, ..Default::default() });
    assert!(!ui.may_quit());
    let a = ui.api();
    assert_eq!(a.get_prompt_title(), "Close Shellglow?");
    assert!(a.get_prompt_note().contains("1 host still running a snippet"), "{}", a.get_prompt_note());
    assert!(labelled(ui, "Close when transfers finish").is_empty());
    ui.prompt_done(false);
    // Once it is over, closing loses nothing.
    ui.run_stop();
    finish(&w);
    assert!(ui.closing_loses_nothing(), "{:?}", ui.activity());
}
