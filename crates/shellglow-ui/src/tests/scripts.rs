// SPDX-License-Identifier: GPL-3.0-only
//! Lua scripts in the app (scripts.rs, ADR 0056): the Scripts page, a script's tab, and a run from it. Every
//! script here is one that came with Shellglow or one the test wrote, in a profile made for the test; none
//! reaches a server, and every host is made up.

use super::{CLOSE_TAB, World, connected, goes_on, question, tab_of, world, world_with};
use crate::ScriptRow;
use crate::content::{Closing, Content};
use crate::doc::Doc;
use shellglow_core::model::Host;
use shellglow_script::execution::Status;
use shellglow_script::registry::OnConflict;
use slint::Model;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// What an organisation set, by key: 0 is off.
struct Rules(&'static [(&'static str, u32)]);
impl shellglow_policy::Source for Rules {
    fn read(
        &self,
        layer: shellglow_policy::Layer,
    ) -> std::collections::BTreeMap<String, shellglow_policy::RawValue> {
        if layer != shellglow_policy::Layer::MachineManaged {
            return Default::default();
        }
        self.0.iter().map(|(key, on)| ((*key).to_string(), shellglow_policy::RawValue::Dword(*on))).collect()
    }
}
fn ruled(rules: &'static [(&'static str, u32)]) -> World {
    world_with(shellglow_policy::Policy::load(&Rules(rules)))
}

/// A folder of its own for a test, gone with it.
struct Folder(PathBuf);
impl Folder {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("sy-scripts-{}", shellglow_core::model::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    fn file(&self, name: &str, text: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, text).unwrap();
        path
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Waits for `done`, taking in what the scripts' and the documents' threads finished meanwhile: there are no
/// timers to do it here.
fn until(w: &World, what: &str, done: impl Fn() -> bool) {
    let from = Instant::now();
    loop {
        w.ui.scripts_take_in();
        w.ui.documents_take_in();
        if done() {
            return;
        }
        assert!(from.elapsed() < Duration::from_secs(30), "never: {what}");
        std::thread::sleep(Duration::from_millis(4));
    }
}

/// Gives work that should come to nothing the time to come to something.
fn a_while(w: &World) {
    for _ in 0..40 {
        w.ui.scripts_take_in();
        w.ui.documents_take_in();
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn rows(w: &World) -> Vec<ScriptRow> {
    w.ui.api().get_scripts().iter().collect()
}

/// The page listed, with everything that came with Shellglow.
fn listed(w: &World) -> Vec<ScriptRow> {
    w.ui.open_page("scripts");
    until(w, "the scripts are listed", || rows(w).iter().any(|r| !r.head));
    rows(w)
}

fn id_of(w: &World, title: &str) -> String {
    let found = rows(w).into_iter().find(|r| !r.head && r.title == title);
    found.unwrap_or_else(|| panic!("no script is called {title}")).id.to_string()
}

fn read(w: &World, doc: &Rc<Doc>) {
    until(w, "the script is read", || doc.with_editor(&w.ui, |e| !e.busy()).unwrap_or(false));
}

/// Opens a listed script in its tab, and waits until its text is there.
fn open(w: &World, title: &str) -> Rc<Doc> {
    let doc = w.ui.script_open(&id_of(w, title)).expect("the script opens");
    read(w, &doc);
    doc
}

fn text(w: &World, doc: &Doc) -> String {
    doc.with_editor(&w.ui, |e| e.document().text().to_string()).expect("a window has the editor")
}

/// Everything under Output, as it would be copied.
fn output(w: &World, doc: &Doc) -> String {
    doc.with_editor(&w.ui, |e| e.panel.output.copy("")).unwrap_or_default()
}

/// How the run stands, as the panel says it.
fn stands(w: &World, doc: &Doc) -> String {
    doc.with_editor(&w.ui, |e| e.panel.status.clone().map(|s| s.0)).flatten().unwrap_or_default()
}

fn busy(doc: &Doc) -> bool {
    doc.busy_script().is_some()
}

fn over(w: &World, doc: &Rc<Doc>) {
    until(w, "the run is over", || !busy(doc));
}

fn form_open(w: &World) -> bool {
    w.ui.api().get_script_form_open()
}

fn last_toast(w: &World) -> String {
    w.ui.api().get_toasts().iter().last().map(|t| t.text.to_string()).unwrap_or_default()
}

/// Writes at the end of what the editor holds, without saving it.
fn append(w: &World, doc: &Doc, typed: &str) {
    doc.with_editor(&w.ui, |e| {
        let lines = e.document().text().to_string().lines().count();
        e.editor_mut().go_to(lines + 1, 1);
        e.type_text(typed);
    })
    .expect("a window has the editor");
    w.ui.documents_take_in();
}

/// Makes a script of the person's own through the page's form, and gives its tab.
fn made(w: &World, name: &str) -> Rc<Doc> {
    listed(w);
    w.ui.script_do("new", "");
    assert!(form_open(w), "making a script asks for its name");
    w.ui.script_form_set(0, name, false, 0);
    w.ui.script_form_answer(1);
    until(w, "the new script opens", || w.ui.documents_open().iter().any(|d| d.script.borrow().is_some()));
    let doc = w.ui.documents_open().into_iter().find(|d| d.script.borrow().is_some()).unwrap();
    read(w, &doc);
    until(w, "the new script is listed", || rows(w).iter().any(|r| r.title == name));
    doc
}

/// No engine was built: nothing of any script has run, been checked for a run, or been asked to.
fn nothing_ran(w: &World) -> bool {
    w.ui.scripts.shared.made().is_none()
}

/// An engine may have been built to take a script's approvals away with it; no script of it has run.
fn no_script_ran(w: &World) -> bool {
    w.ui.scripts.shared.made().is_none_or(|engine| engine.list().is_empty())
}

#[test]
fn the_page_lists_what_came_with_shellglow_and_runs_none_of_it() {
    let w = world();
    let all = listed(&w);
    let heads: Vec<String> = all.iter().filter(|r| r.head).map(|r| r.title.to_string()).collect();
    assert_eq!(heads, ["Getting started", "Examples"], "the person's own come first, once there are any");
    let hello = all.iter().find(|r| r.title == "Hello, world").expect("the first script to try is there");
    assert_eq!(hello.kind, 1, "it came with Shellglow");
    assert!(!hello.may_change, "what came with Shellglow isn't renamed or removed");
    assert!(hello.may_copy && hello.may_export);
    assert!(!hello.running);
    assert!(nothing_ran(&w), "listing reads the scripts and runs none");
    // The search narrows the list, and an empty one brings it back.
    w.ui.api().set_script_search("uptime".into());
    w.ui.refresh_scripts();
    until(&w, "the search is done", || !rows(&w).iter().any(|r| r.title == "Hello, world"));
    assert!(rows(&w).iter().any(|r| r.title.to_lowercase().contains("uptime")));
    w.ui.api().set_script_search("".into());
    w.ui.refresh_scripts();
    until(&w, "everything is listed again", || rows(&w).iter().any(|r| r.title == "Hello, world"));
}

#[test]
fn opening_a_script_shows_it_and_runs_nothing() {
    let w = world();
    listed(&w);
    let doc = open(&w, "Hello, world");
    assert!(text(&w, &doc).contains("shellglow.log.info"));
    assert_eq!(output(&w, &doc), "", "nothing was written: nothing ran");
    assert!(!busy(&doc));
    assert!(nothing_ran(&w));
    // Opened again, it is the same tab.
    let again = w.ui.script_open(&id_of(&w, "Hello, world")).unwrap();
    assert_eq!(again.id(), doc.id());
    assert_eq!(w.ui.documents_open().len(), 1);
    // What came with Shellglow is read only.
    assert!(doc.with_editor(&w.ui, |e| e.editor().is_read_only()).unwrap());
}

#[test]
fn a_run_says_what_the_script_wrote_and_how_it_ended() {
    let w = world();
    listed(&w);
    let doc = open(&w, "Hello, world");
    w.ui.script_run(&doc);
    assert!(busy(&doc), "it is running from the moment Run is pressed");
    over(&w, &doc);
    let said = output(&w, &doc);
    assert!(said.contains("Hello from Hello, world"), "{said}");
    assert!(said.contains("print() writes to the output too"), "{said}");
    assert!(said.contains("Result: "), "what it returned is shown: {said}");
    assert!(stands(&w, &doc).starts_with("Done in "), "{}", stands(&w, &doc));
    assert!(!form_open(&w), "a script that asks for nothing isn't asked about");
    // Run again: only the new run's lines are there.
    w.ui.script_run(&doc);
    over(&w, &doc);
    assert_eq!(output(&w, &doc).matches("Hello from").count(), 1, "the earlier run's lines are gone");
}

#[test]
fn a_new_script_is_the_persons_own_and_runs_what_the_editor_holds() {
    let w = world();
    let doc = made(&w, "Disk check");
    let row = rows(&w).into_iter().find(|r| r.title == "Disk check").unwrap();
    assert_eq!(row.kind, 0);
    assert!(row.may_change);
    assert_eq!(rows(&w).first().map(|r| r.title.to_string()).as_deref(), Some("Your scripts"));
    assert!(text(&w, &doc).starts_with("-- @name Disk check"), "{}", text(&w, &doc));
    assert!(nothing_ran(&w), "making a script doesn't run it");
    // Typed and not saved: the run is of what is on screen, and the file stays as it was.
    append(&w, &doc, "\nprint(\"typed, not saved\")\n");
    assert!(doc.dirty());
    w.ui.script_run(&doc);
    over(&w, &doc);
    assert!(output(&w, &doc).contains("typed, not saved"), "{}", output(&w, &doc));
    assert!(doc.dirty(), "running doesn't save for the person");
    let kept = w.ui.scripts.shared.library().unwrap().get(&row.id).unwrap();
    assert!(!kept.source.contains("typed, not saved"), "the file is as it was saved");
}

#[test]
fn a_mistake_is_shown_where_it_is_and_nothing_runs() {
    let w = world();
    let doc = made(&w, "Broken");
    append(&w, &doc, "\nlocal = 5\n");
    w.ui.script_run(&doc);
    over(&w, &doc);
    assert!(stands(&w, &doc).starts_with("Not run"), "{}", stands(&w, &doc));
    let problems = doc.with_editor(&w.ui, |e| e.panel.problems.all().len()).unwrap();
    assert!(problems > 0, "the mistake is listed under Problems");
    assert!(output(&w, &doc).contains("Line "), "and said with its line: {}", output(&w, &doc));
    assert!(nothing_ran(&w), "a script with a mistake never reaches the engine");
}

#[test]
fn a_script_asks_for_its_values_first_and_refuses_one_that_does_not_fit() {
    let w = world();
    listed(&w);
    let doc = open(&w, "Parameters");
    w.ui.script_run(&doc);
    until(&w, "the values are asked for", || form_open(&w));
    let a = w.ui.api();
    assert_eq!(a.get_script_form_title(), "Run Parameters");
    let fields: Vec<crate::ScriptField> = a.get_script_form().iter().collect();
    let names: Vec<String> = fields.iter().map(|f| f.name.to_string()).collect();
    assert_eq!(names, ["service", "threshold", "verbose", "format", "window"]);
    assert_eq!(fields[0].label, "Service");
    assert_eq!(fields[0].text, "nginx", "its default is filled in");
    // Out of its range: the form stays, and says so at that line.
    w.ui.script_form_set(1, "500", false, 0);
    w.ui.script_form_answer(1);
    assert!(form_open(&w), "a value that doesn't fit keeps the form open");
    let wrong: Vec<crate::ScriptField> = a.get_script_form().iter().collect();
    assert_ne!(wrong[1].problem, "", "the line it is wrong in says why");
    assert!(nothing_ran(&w), "nothing runs with a value that doesn't fit");
    // Right now: it runs with what was typed.
    w.ui.script_form_set(0, "postgres", false, 0);
    w.ui.script_form_set(1, "60", false, 0);
    w.ui.script_form_answer(1);
    assert!(!form_open(&w));
    over(&w, &doc);
    assert!(output(&w, &doc).contains("postgres: "), "{}", output(&w, &doc));
    assert!(stands(&w, &doc).starts_with("Done in "));
    // The next run starts from what was given last.
    w.ui.script_run(&doc);
    until(&w, "the values are asked for again", || form_open(&w));
    let again: Vec<crate::ScriptField> = a.get_script_form().iter().collect();
    assert_eq!(again[0].text, "postgres");
    // Closed without an answer: not run.
    w.ui.script_form_answer(0);
    assert!(!busy(&doc));
    assert_eq!(stands(&w, &doc), "Not run");
}

/// Starts the script that counts for a while, and waits until it has said something.
fn counting(w: &World) -> Rc<Doc> {
    listed(w);
    let doc = open(w, "Long-running work");
    counts(w, &doc);
    doc
}
/// Runs that script, and waits until it counts.
fn counts(w: &World, doc: &Rc<Doc>) {
    w.ui.script_run(doc);
    until(w, "its values are asked for", || form_open(w));
    w.ui.script_form_answer(1);
    until(w, "it counts", || output(w, doc).contains("step 1 of"));
}

#[test]
fn a_running_script_is_stopped_and_says_so() {
    let w = world();
    let doc = counting(&w);
    assert!(busy(&doc));
    assert!(rows(&w).iter().any(|r| r.running), "its row says it runs");
    assert_eq!(w.ui.api().get_scripts_running(), 1);
    // Run again while it runs: refused, and the run goes on.
    w.ui.script_run(&doc);
    assert!(last_toast(&w).contains("is running"), "{}", last_toast(&w));
    w.ui.script_stop(&doc);
    over(&w, &doc);
    assert!(stands(&w, &doc).starts_with("Stopped after "), "{}", stands(&w, &doc));
    assert!(!output(&w, &doc).contains("finished in"), "it didn't run to its end");
    until(&w, "its row says it is over", || !rows(&w).iter().any(|r| r.running));
    assert_eq!(w.ui.api().get_scripts_running(), 0);
}

#[test]
fn closing_the_tab_of_a_running_script_asks_and_then_stops_it() {
    let w = world();
    let doc = counting(&w);
    assert!(matches!(doc.closing(&w.ui), Closing::Ask { .. }), "closing it asks first");
    // Quitting counts it as a script that runs, not as a document.
    let activity = w.ui.activity();
    assert_eq!((activity.scripts, activity.documents), (1, 0));
    let exec = doc.script.borrow().as_ref().and_then(|l| l.exec.clone()).expect("the run is known");
    let engine = w.ui.scripts.shared.made().expect("something runs");
    w.ui.close_pane_now(doc.id());
    until(&w, "the run ends with its tab", || engine.get(&exec).is_ok_and(|r| r.status.is_final()));
    assert_eq!(engine.get(&exec).unwrap().status, Status::Cancelled);
    assert_eq!(w.ui.activity().scripts, 0);
}

const RUNNING: &str = "Long-running work is still running Closing the tab stops it.";

/// The page of the scripts can run it again from another window, while this one asks.
#[test]
fn a_script_that_is_run_again_while_it_is_asked_about_is_asked_about_again() {
    let w = world();
    let ui = &w.ui;
    let doc = counting(&w);
    ui.close_tab(doc.id());
    assert_eq!(question(ui).as_deref(), Some(RUNNING));
    ui.script_stop(&doc);
    over(&w, &doc);
    counts(&w, &doc);
    ui.prompt_done(true);
    assert!(busy(&doc) && ui.document(doc.id()).is_some(), "nobody was asked about this run");
    assert_eq!(question(ui).as_deref(), Some(RUNNING));
    ui.prompt_done(false);
    assert_eq!(question(ui), None);
    assert!(busy(&doc));
    // The run it was asked about: one question, and it closes.
    ui.close_tab(doc.id());
    ui.prompt_done(true);
    assert_eq!(question(ui), None);
    assert!(ui.document(doc.id()).is_none());
}

/// Don't save is about what was typed. That closing stops the run as well is said apart.
#[test]
fn a_running_script_with_unsaved_changes_is_asked_about_after_them() {
    let w = world();
    let ui = &w.ui;
    let doc = made(&w, "Count");
    append(&w, &doc, "\nfor n = 1, 100 do shellglow.log.info(\"step \" .. n) shellglow.sleep(0.2) end\n");
    ui.script_run(&doc);
    until(&w, "it counts", || output(&w, &doc).contains("step 1"));
    assert!(doc.dirty());
    let running = "Count is still running Closing the tab stops it.";
    ui.close_tab(doc.id());
    assert_eq!(ui.api().get_prompt_title(), "Save the changes to Count?");
    ui.prompt_other();
    assert!(busy(&doc) && ui.document(doc.id()).is_some(), "nobody said that this stops it");
    assert_eq!(question(ui).as_deref(), Some(running));
    ui.prompt_done(false);
    assert_eq!(question(ui), None);
    assert!(busy(&doc) && doc.dirty());
    ui.close_tab(doc.id());
    ui.prompt_other();
    ui.prompt_done(true);
    assert_eq!(question(ui), None);
    assert!(ui.document(doc.id()).is_none());
}

/// A script that runs isn't what "still connected" speaks of.
#[test]
fn a_running_script_beside_a_connected_terminal_has_its_own_question() {
    let w = world();
    let ui = &w.ui;
    let doc = counting(&w);
    let one = connected(&w, "one");
    ui.pick_tab(ui.tab_index(doc.id()).unwrap());
    ui.tab_into(&tab_of(ui, &one));
    ui.close_tab(doc.id());
    assert_eq!(question(ui).as_deref(), Some(CLOSE_TAB));
    ui.prompt_done(true);
    assert!(busy(&doc) && ui.document(doc.id()).is_some(), "nobody said that this stops it");
    assert_eq!(question(ui).as_deref(), Some(RUNNING));
    ui.prompt_done(false);
    assert_eq!(question(ui), None);
    assert!(busy(&doc) && goes_on(ui, &one));
    ui.close_tab(doc.id());
    ui.prompt_done(true);
    ui.prompt_done(true);
    assert_eq!(question(ui), None);
    assert!(ui.document(doc.id()).is_none() && ui.core.session(&one.id).is_none());
}

#[test]
fn locking_takes_away_what_a_script_asks() {
    let w = world();
    listed(&w);
    let doc = open(&w, "Parameters");
    w.ui.script_run(&doc);
    until(&w, "the values are asked for", || form_open(&w));
    w.ui.scripts_locked();
    assert!(!form_open(&w), "nothing a script asks stays on screen behind the lock");
    assert!(!busy(&doc));
    assert_eq!(stands(&w, &doc), "Not run");
    assert!(nothing_ran(&w));
}

#[test]
fn a_script_that_reaches_hosts_asks_which_and_then_whether_it_may() {
    let w = world();
    let host =
        w.ui.core
            .save_host(Host { label: "made-up".into(), address: "192.0.2.1".into(), ..Host::default() })
            .unwrap();
    listed(&w);
    let doc = open(&w, "Uptime");
    w.ui.script_run(&doc);
    until(&w, "the hosts are asked for", || form_open(&w));
    let a = w.ui.api();
    assert!(a.get_script_form_hosts(), "the hosts are chosen in the form");
    // None chosen: it doesn't start.
    w.ui.script_form_answer(1);
    assert!(form_open(&w));
    assert_eq!(a.get_script_form_problem(), "Choose at least one host.");
    w.ui.target_toggle(&host);
    w.ui.script_form_answer(1);
    // Before anything runs, Shellglow says what the script asks to do, and on which host.
    until(&w, "it asks whether the script may", || {
        form_open(&w) && a.get_script_form_title().starts_with("Let ")
    });
    let asked: Vec<String> = a.get_script_form().iter().map(|f| f.label.to_string()).collect();
    assert!(asked.iter().any(|l| l.contains("Run any command on the hosts below")), "{asked:?}");
    assert!(asked.iter().any(|l| l == "Hosts: made-up"), "{asked:?}");
    assert!(a.get_script_form_danger(), "running commands is said as something to look at twice");
    // The snippets' own choice of hosts is as it was: the picker was only lent.
    assert!(w.ui.state.borrow().snippets.chosen.is_empty());
    // Not allowed: nothing of it runs, and nothing is connected to.
    w.ui.script_form_answer(0);
    over(&w, &doc);
    assert_eq!(stands(&w, &doc), "Not run");
    assert!(w.ui.core.sessions().is_empty(), "no connection was opened");
}

#[test]
fn turned_off_by_the_organisation_nothing_about_scripts_works() {
    let w = ruled(&[("scripts.enabled", 0)]);
    w.ui.open_page("scripts");
    a_while(&w);
    let a = w.ui.api();
    assert!(a.get_scripts_off(), "the page says scripts are turned off");
    assert!(rows(&w).is_empty(), "and lists none");
    assert!(w.ui.script_palette().is_empty(), "the palette offers nothing that would only be refused");
    for what in ["new", "import", "run", "open"] {
        w.ui.script_do(what, "builtin:hello-world");
        a_while(&w);
        assert!(!form_open(&w));
        assert!(w.ui.documents_open().is_empty(), "{what} opens nothing");
        assert!(last_toast(&w).starts_with("Scripts are turned off"), "{what}: {}", last_toast(&w));
    }
    assert!(w.ui.script_open("builtin:hello-world").is_none());
    assert!(nothing_ran(&w));
}

#[test]
fn what_the_organisation_keeps_from_changing_cannot_be_changed() {
    let w = ruled(&[("scripts.allow_create", 0), ("scripts.allow_import", 0), ("scripts.allow_export", 0)]);
    let all = listed(&w);
    let a = w.ui.api();
    assert!(!a.get_scripts_may_create() && !a.get_scripts_may_import());
    assert!(all.iter().filter(|r| !r.head).all(|r| !r.may_copy && !r.may_export));
    w.ui.script_do("new", "");
    assert!(!form_open(&w), "a new script isn't asked about when none may be made");
    assert!(last_toast(&w).starts_with("Changing scripts is turned off"), "{}", last_toast(&w));
    let dir = Folder::new();
    let file = dir.file("from-outside.lua", "-- @name From outside\nprint('hello')\n");
    w.ui.script_import(&file, OnConflict::Stop);
    a_while(&w);
    assert!(last_toast(&w).starts_with("Importing scripts is turned off"), "{}", last_toast(&w));
    assert!(!rows(&w).iter().any(|r| r.title == "From outside"));
    let out = dir.0.join("out.lua");
    w.ui.script_export_to(&id_of(&w, "Hello, world"), &out);
    a_while(&w);
    assert!(!out.exists(), "nothing is written when exporting is turned off");
    // Reading and running what is there still works.
    let doc = open(&w, "Hello, world");
    w.ui.script_run(&doc);
    over(&w, &doc);
    assert!(stands(&w, &doc).starts_with("Done in "), "{}", stands(&w, &doc));
}

#[test]
fn a_script_is_renamed_copied_exported_and_removed() {
    let w = world();
    let doc = made(&w, "First");
    let id = id_of(&w, "First");
    // Renamed: its tab and its row say the new name.
    w.ui.script_do("rename", &id);
    assert!(w.ui.api().get_prompt_open(), "renaming asks for the name");
    w.ui.api().set_prompt_text("Renamed ✓ ünï".into());
    w.ui.prompt_done(true);
    until(&w, "it is listed under its new name", || rows(&w).iter().any(|r| r.title == "Renamed ✓ ünï"));
    assert_eq!(id_of(&w, "Renamed ✓ ünï"), id, "it is the same script");
    assert_eq!(Content::title(&*doc, &w.ui), "Renamed ✓ ünï");
    // Copied: a second script of the person's own.
    w.ui.script_do("duplicate", &id);
    assert_eq!(w.ui.api().get_prompt_text(), "Copy of Renamed ✓ ünï");
    w.ui.prompt_done(true);
    until(&w, "the copy is listed", || rows(&w).iter().any(|r| r.title == "Copy of Renamed ✓ ünï"));
    // Exported: the file holds what the script holds.
    let dir = Folder::new();
    let out = dir.0.join("kept.lua");
    w.ui.script_export_to(&id, &out);
    until(&w, "the file is written", || out.exists());
    let kept = w.ui.scripts.shared.library().unwrap().get(&id).unwrap().source;
    assert_eq!(std::fs::read_to_string(&out).unwrap(), kept);
    assert!(kept.starts_with("-- @name Renamed ✓ ünï"), "its header says its name: {kept}");
    // With changes not saved, renaming waits: the name is a line of the text.
    append(&w, &doc, "\nprint(1)\n");
    w.ui.script_do("rename", &id);
    assert!(!w.ui.api().get_prompt_open());
    assert!(last_toast(&w).starts_with("Save your changes"), "{}", last_toast(&w));
    doc.with_editor(&w.ui, |e| e.run(shellglow_editor::actions::ids::SAVE)).unwrap();
    until(&w, "it is saved", || !doc.dirty());
    // Removed: asked first, then gone with its tab.
    w.ui.script_do("remove", &id);
    assert!(w.ui.api().get_prompt_open() && w.ui.api().get_prompt_danger(), "removing asks, as a loss");
    w.ui.prompt_done(false);
    a_while(&w);
    assert!(rows(&w).iter().any(|r| r.id == id), "not removed when the person says no");
    w.ui.script_do("remove", &id);
    w.ui.prompt_done(true);
    until(&w, "it is gone from the list", || !rows(&w).iter().any(|r| r.id == id));
    until(&w, "its tab closed", || w.ui.script_document(&id).is_none());
    assert!(no_script_ran(&w));
}

#[test]
fn an_imported_script_is_listed_as_imported_and_not_run() {
    let w = world();
    listed(&w);
    let dir = Folder::new();
    let file =
        dir.file("from-outside.lua", "-- @name From outside\n-- @api 1\nprint('hello from outside')\n");
    w.ui.script_import(&file, OnConflict::Stop);
    until(&w, "it is listed", || rows(&w).iter().any(|r| r.title == "From outside"));
    let row = rows(&w).into_iter().find(|r| r.title == "From outside").unwrap();
    assert_eq!(row.kind, 2, "it is told apart from the person's own");
    assert!(row.detail.contains("Imported"), "{}", row.detail);
    // It is shown to be read, and nothing of it runs.
    until(&w, "it is shown", || w.ui.script_document(&row.id).is_some());
    let shown = w.ui.script_document(&row.id).unwrap();
    read(&w, &shown);
    assert_eq!(output(&w, &shown), "");
    assert!(nothing_ran(&w), "importing runs nothing");
    // The same file again: asked about, not written over.
    w.ui.script_import(&file, OnConflict::Stop);
    until(&w, "the second import asks", || w.ui.api().get_prompt_open());
    w.ui.prompt_done(false);
    a_while(&w);
    assert_eq!(rows(&w).iter().filter(|r| r.title.starts_with("From outside")).count(), 1);
    // A file that isn't text is refused: nothing is added.
    let bad = dir.0.join("not-text.lua");
    std::fs::write(&bad, [0xff, 0xfe, 0x00, 0x80]).unwrap();
    let before = rows(&w).len();
    w.ui.script_import(&bad, OnConflict::Stop);
    a_while(&w);
    assert_eq!(rows(&w).len(), before, "nothing was added");
}

#[test]
fn a_script_deleted_outside_shellglow_is_said_to_be_gone() {
    let w = world();
    let doc = made(&w, "Short-lived");
    let id = id_of(&w, "Short-lived");
    let library = w.ui.scripts.shared.library().unwrap();
    let info = library.get(&id).unwrap().info;
    let file = w.ui.scripts.shared.folder().join(&info.folder).join(&info.file_name);
    assert!(file.exists(), "it is a plain .lua file in the scripts folder: {}", file.display());
    std::fs::remove_file(&file).unwrap();
    doc.with_editor(&w.ui, |e| e.check_external()).unwrap();
    until(&w, "the editor says the file is gone", || {
        doc.with_editor(&w.ui, |e| e.banner().is_some()).unwrap_or(false)
    });
    // What is on screen is still there to be saved elsewhere.
    assert!(text(&w, &doc).contains("@name Short-lived"));
}
