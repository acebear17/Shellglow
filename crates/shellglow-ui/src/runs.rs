// SPDX-License-Identifier: GPL-3.0-only
//! Snippets on several hosts: choosing them, looking a run over and showing how it goes. The running is core's.

use crate::pages::row;
use crate::ui::{HostCache, Ui, model, with_ui};
use crate::{PlainRow, ReviewData, RunData, RunRow, TargetRow};
use shellglow_core::engine::batch::{AT_ONCE, Batch, Cancelled, HostRun, Plan, Skip, Stage, TIME_LIMIT};
use shellglow_core::snippets::looks_secret;
use shellglow_core::targets::{self, Chosen, Target};
use slint::{Model, ModelRc, VecModel};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// The most of a host's output the window lays out; copying the results gives all that was kept.
const SHOWN: usize = 64 << 10;

/// What the snippets page keeps between redraws.
#[derive(Default)]
pub struct State {
    pub chosen: Chosen,
    /// The picker is lent to a script's run (`scripts.rs`): while this is there it ticks these hosts, and the
    /// snippets' own choice stays as it was.
    pub lent: Option<Chosen>,
    /// The hosts as the picker lists them, and the host cache they were made from.
    list: Option<(Rc<HostCache>, Rc<Vec<Target>>)>,
    plan: Option<Plan>,
    pub run: Option<Arc<Batch>>,
    /// Which of the run's hosts the rows show, in order.
    shown: Vec<usize>,
    /// The picked host, by its place in the run.
    picked: usize,
    failed_only: bool,
    rows: Rc<VecModel<RunRow>>,
}

fn count(n: usize) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX)
}

impl State {
    /// The choice the picker shows and changes now.
    fn picking(&mut self) -> &mut Chosen {
        self.lent.as_mut().unwrap_or(&mut self.chosen)
    }
    fn picked(&self) -> &Chosen {
        self.lent.as_ref().unwrap_or(&self.chosen)
    }
}

/// The end of a long output, from the start of a line or a character.
fn tail(text: &str) -> &str {
    let Some(cut) = text.len().checked_sub(SHOWN).filter(|c| *c > 0) else { return text };
    let from = (cut..text.len()).find(|i| text.is_char_boundary(*i)).unwrap_or(text.len());
    let rest = text.get(from..).unwrap_or_default();
    rest.split_once('\n').map_or(rest, |(_, after)| after)
}

/// The words of each stage, read once for a redraw of many rows.
struct Words(Vec<(&'static str, String)>);

impl Words {
    fn new(ui: &Ui) -> Self {
        let ids = [
            "run-waiting",
            "run-connecting",
            "run-running",
            "run-stopping",
            "run-succeeded",
            "run-failed",
            "run-timed-out",
            "run-unknown",
            "run-not-started",
            "run-stopped",
            "run-maybe-running",
            "run-removed",
            "run-changed",
        ];
        Self(ids.into_iter().map(|id| (id, ui.say(id, "", ""))).collect())
    }
    fn of(&self, id: &str) -> &str {
        self.0.iter().find(|(k, _)| *k == id).map_or("", |(_, v)| v)
    }
}

/// The number the markup knows a stage by.
fn number(stage: Stage) -> i32 {
    match stage {
        Stage::Queued => 0,
        Stage::Connecting => 1,
        Stage::Running => 2,
        Stage::Cancelling => 3,
        Stage::Completed => 4,
        Stage::Failed => 5,
        Stage::TimedOut => 6,
        Stage::Unknown => 7,
        Stage::Cancelled(_) => 8,
        Stage::Skipped(_) => 9,
    }
}

impl Ui {
    fn state_words(&self, words: &Words, r: &HostRun) -> String {
        let id = match r.stage {
            Stage::Queued => "run-waiting",
            Stage::Connecting => "run-connecting",
            Stage::Running => "run-running",
            Stage::Cancelling => "run-stopping",
            Stage::Completed => "run-succeeded",
            Stage::Failed => match r.code {
                Some(code) => return self.say("run-failed-code", &code.to_string(), ""),
                None => "run-failed",
            },
            Stage::TimedOut => "run-timed-out",
            Stage::Unknown => "run-unknown",
            Stage::Cancelled(Cancelled::NotStarted) => "run-not-started",
            Stage::Cancelled(Cancelled::Ended) => "run-stopped",
            Stage::Cancelled(Cancelled::MaybeRunning) => "run-maybe-running",
            Stage::Skipped(Skip::Removed) => "run-removed",
            Stage::Skipped(Skip::Changed) => "run-changed",
        };
        words.of(id).into()
    }

    // ---- choosing the hosts ----

    /// The SSH hosts in order, made again only when the hosts were read again. A host that went is chosen no more.
    fn target_list(&self) -> Rc<Vec<Target>> {
        let cache = self.host_cache();
        if let Some((from, list)) = &self.state.borrow().snippets.list
            && Rc::ptr_eq(from, &cache)
        {
            return list.clone();
        }
        let list = Rc::new(targets::list(&cache.hosts, &cache.groups));
        let mut st = self.state.borrow_mut();
        st.snippets.chosen.keep_only(&list);
        st.snippets.list = Some((cache, list.clone()));
        list
    }

    /// The hosts the search shows, ticked as chosen.
    pub fn refresh_targets(&self) {
        let list = self.target_list();
        let a = self.api();
        let found = targets::matching(&list, &a.get_target_search());
        let offline = self.say("run-offline", "", "");
        let rows: Vec<TargetRow> = {
            let st = self.state.borrow();
            found
                .iter()
                .filter_map(|i| list.get(*i))
                .map(|t| TargetRow {
                    id: t.id.as_str().into(),
                    title: t.label.as_str().into(),
                    detail: match t.group.as_str() {
                        "" => t.address.as_str().into(),
                        group => format!("{} · {group}", t.address).into(),
                    },
                    note: if self.answers_not(&t.id) { offline.as_str().into() } else { "".into() },
                    on: st.snippets.picked().contains(&t.id),
                })
                .collect()
        };
        a.set_targets_total(count(list.len()));
        a.set_targets(model(rows));
        a.set_run_has(self.state.borrow().snippets.run.is_some());
        self.count_chosen();
    }

    fn answers_not(&self, id: &str) -> bool {
        crate::dots::reach_number(self.core.host_reach(id)) == 2
    }

    /// How many are chosen, and whether all that show are.
    fn count_chosen(&self) {
        let a = self.api();
        let shown = a.get_targets();
        let on = shown.iter().filter(|r| r.on).count();
        a.set_target_state(if on == 0 {
            0
        } else if on == shown.row_count() {
            2
        } else {
            1
        });
        a.set_targets_chosen(count(self.state.borrow().snippets.picked().len()));
    }

    /// Ticks the shown rows as the choice has them, without making the list again.
    fn tick_rows(&self) {
        let shown = self.api().get_targets();
        for i in 0..shown.row_count() {
            let Some(mut r) = shown.row_data(i) else { continue };
            let on = self.state.borrow().snippets.picked().contains(&r.id);
            if r.on != on {
                r.on = on;
                shown.set_row_data(i, r);
            }
        }
        self.count_chosen();
    }

    pub fn target_toggle(&self, id: &str) {
        self.state.borrow_mut().snippets.picking().toggle(id);
        self.tick_rows();
    }

    /// Choose every host the search shows, or none of them when all are chosen. Hosts it hides stay as they are.
    pub fn targets_toggle_shown(&self) {
        let a = self.api();
        let all = a.get_target_state() == 2;
        let shown: Vec<slint::SharedString> = a.get_targets().iter().map(|r| r.id).collect();
        {
            let mut st = self.state.borrow_mut();
            let ids = shown.iter().map(slint::SharedString::as_str);
            if all {
                st.snippets.picking().remove(ids);
            } else {
                st.snippets.picking().add(ids);
            }
        }
        self.tick_rows();
    }

    pub fn targets_clear(&self) {
        self.state.borrow_mut().snippets.picking().clear();
        self.tick_rows();
    }

    // ---- looking a run over ----

    /// Whether a run is still going. Only one goes at a time.
    fn run_going(&self) -> bool {
        self.state.borrow().snippets.run.as_ref().is_some_and(|b| !b.is_over())
    }

    /// Run a snippet on every chosen host: ask for its blanks, then show what is about to happen.
    pub fn snippet_run(self: &Rc<Self>, id: &str) {
        if self.run_going() {
            self.api().set_run_shown(true);
            return self.toast(&self.say("run-busy", "", ""), 1);
        }
        self.target_list();
        if self.state.borrow().snippets.chosen.is_empty() {
            return self.toast(&self.say("run-choose", "", ""), 1);
        }
        let Ok(Some(s)) = self.core.store.get::<shellglow_core::model::Snippet>(id) else { return };
        let name = s.label;
        self.fill_blanks(s.script, BTreeMap::new(), move |ui, script, values| {
            ui.review_run(&name, &script, &values);
        });
    }

    fn review_run(&self, name: &str, script: &str, values: &BTreeMap<String, String>) {
        self.target_list();
        let chosen = self.state.borrow().snippets.chosen.clone();
        match self.core.plan_run(name, script, values, &chosen) {
            Ok(plan) => self.show_review(plan),
            Err(e) => self.toast_error(&e),
        }
    }

    fn show_review(&self, plan: Plan) {
        let a = self.api();
        let mut groups = BTreeMap::<String, usize>::new();
        for h in &plan.hosts {
            *groups.entry(h.group.clone()).or_default() += 1;
        }
        // Hosts that are all in no group have nothing to say about groups.
        let none = groups.len() == 1 && groups.contains_key("");
        let groups: Vec<String> = groups
            .into_iter()
            .filter(|_| !none)
            .map(|(name, n)| {
                let name = if name.is_empty() { self.say("no-group", "", "") } else { name };
                format!("{name} ({n})")
            })
            .collect();
        let values: Vec<String> = plan
            .values
            .iter()
            .map(|(name, value)| {
                let value = if looks_secret(name) { "••••••" } else { value };
                format!("{name} = {value}")
            })
            .collect();
        let mut excluded: Vec<String> = plan
            .refused
            .iter()
            .take(20)
            .map(|(name, why)| format!("{name}: {}", self.explain(why)))
            .collect();
        if plan.refused.len() > excluded.len() {
            excluded.push(self.say("run-more", &(plan.refused.len() - excluded.len()).to_string(), ""));
        }
        let hosts: Vec<PlainRow> = plan
            .hosts
            .iter()
            .map(|h| {
                let detail = match h.group.as_str() {
                    "" => h.address.clone(),
                    group => format!("{} · {group}", h.address),
                };
                row(&h.id, &h.label, &detail, false)
            })
            .collect();
        a.set_run_review(ReviewData {
            snippet: plan.name.as_str().into(),
            hosts: count(plan.hosts.len()),
            groups: groups.join(", ").into(),
            script: plan.script.as_str().into(),
            values: values.join("\n").into(),
            excluded: excluded.join("\n").into(),
            gone: count(plan.gone),
            offline: count(plan.hosts.iter().filter(|h| self.answers_not(&h.id)).count()),
            again: count(plan.again),
            destructive: plan.care == Some(shellglow_core::terminal::paste::Care::Destructive),
            seconds: i32::try_from(TIME_LIMIT.as_secs()).unwrap_or(i32::MAX),
            at_once: count(AT_ONCE),
        });
        a.set_review_hosts(model(hosts));
        self.state.borrow_mut().snippets.plan = Some(plan);
        a.set_run_review_open(true);
    }

    // ---- the run ----

    /// Start what was looked over.
    pub fn run_confirm(self: &Rc<Self>) {
        let a = self.api();
        if !a.get_run_review_open() {
            return;
        }
        a.set_run_review_open(false);
        let Some(plan) = self.state.borrow_mut().snippets.plan.take() else { return };
        if plan.hosts.is_empty() || self.run_going() {
            return;
        }
        let batch = Batch::new(plan);
        {
            let mut st = self.state.borrow_mut();
            st.snippets.run = Some(batch.clone());
            st.snippets.picked = 0;
            st.snippets.failed_only = false;
            st.snippets.rows = Rc::default();
        }
        self.each_window(|a| {
            a.set_run_has(true);
            a.set_run_failed_only(false);
        });
        a.set_run_shown(true);
        a.set_run_focus(true);
        self.show_run();

        // Many hosts move on at once: one redraw covers all that happened before it.
        let waiting = Arc::new(AtomicBool::new(false));
        let changed: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            if !waiting.swap(true, Ordering::SeqCst) {
                let waiting = waiting.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    waiting.store(false, Ordering::SeqCst);
                    with_ui(|ui| ui.show_run());
                });
            }
        });
        let core = self.core.clone();
        self.spawn_kept(async move { core.run_batch(batch, changed).await }, |ui, ()| ui.run_over());
    }

    /// The run ended: said, too, when the person is somewhere else by now.
    fn run_over(&self) {
        self.show_run();
        let Some(batch) = self.state.borrow().snippets.run.clone() else { return };
        if self.api().get_page() == "snippets" {
            return;
        }
        match batch.counts().failed {
            0 => self.toast(&self.say("run-done", &batch.name, ""), 0),
            n => self.toast(&self.say("run-done-failed", &batch.name, &n.to_string()), 2),
        }
    }

    /// How far the run is, in every window.
    fn show_summary(&self, batch: &Batch) {
        let c = batch.counts();
        let seconds = batch.elapsed().as_secs();
        let data = RunData {
            snippet: batch.name.as_str().into(),
            total: count(c.total),
            done: count(c.done()),
            succeeded: count(c.completed),
            failed: count(c.failed),
            stopped: count(c.cancelled),
            skipped: count(c.skipped),
            active: count(c.active),
            queued: count(c.queued),
            elapsed: format!("{}:{:02}", seconds / 60, seconds % 60).into(),
            over: batch.is_over(),
            stopping: batch.stop_asked(),
        };
        self.each_window(|a| a.set_run(data.clone()));
    }

    /// The run as it stands: rows that changed are changed in place, so the list stays where it was.
    pub fn show_run(&self) {
        let Some(batch) = self.state.borrow().snippets.run.clone() else { return };
        self.show_summary(&batch);
        let (failed_only, was, rows) = {
            let st = &self.state.borrow().snippets;
            (st.failed_only, st.picked, st.rows.clone())
        };
        let words = Words::new(self);
        let (mut shown, mut wanted) = (Vec::new(), Vec::new());
        batch.each(|i, r| {
            if !failed_only || r.stage.failed() {
                shown.push(i);
                wanted.push(RunRow {
                    title: r.label.as_str().into(),
                    stage: number(r.stage),
                    state: self.state_words(&words, r).into(),
                    // What it printed last, or else why it failed.
                    preview: match &r.problem {
                        Some(e) if r.preview.is_empty() => self.explain(e).into(),
                        _ => r.preview.as_str().into(),
                    },
                });
            }
        });
        if rows.row_count() == wanted.len() {
            for (i, row) in wanted.into_iter().enumerate() {
                if rows.row_data(i).as_ref() != Some(&row) {
                    rows.set_row_data(i, row);
                }
            }
        } else {
            rows.set_vec(wanted);
        }
        let at = shown.iter().position(|i| *i == was).or_else(|| (!shown.is_empty()).then_some(0));
        let picked = at.and_then(|at| shown.get(at).copied());
        {
            let mut st = self.state.borrow_mut();
            st.snippets.shown = shown;
            if let Some(picked) = picked {
                st.snippets.picked = picked;
            }
        }
        let rows = ModelRc::from(rows);
        let at = at.map_or(-1, count);
        self.each_window(|a| {
            a.set_run_rows(rows.clone());
            a.set_run_picked(at);
        });
        self.show_output(&words, picked.and_then(|i| batch.row(i)));
    }

    /// What the picked host printed, and what can be done about it.
    fn show_output(&self, words: &Words, r: Option<HostRun>) {
        let (title, text, live, failed) = match r {
            None => (String::new(), String::new(), false, false),
            Some(r) => {
                let title = format!("{} · {}", r.label, self.state_words(words, &r));
                let mut text = tail(&r.output).to_string();
                let cut = r.truncated || text.len() < r.output.len();
                let note = match r.stage {
                    Stage::Cancelled(Cancelled::MaybeRunning) => self.say("run-maybe-note", "", ""),
                    Stage::Unknown => self.say("run-unknown-note", "", ""),
                    Stage::Skipped(Skip::Changed) => self.say("run-changed-note", "", ""),
                    Stage::Completed if text.is_empty() => self.say("run-silent", "", ""),
                    _ => String::new(),
                };
                let problem = r.problem.as_ref().map(|e| self.explain(e)).unwrap_or_default();
                let cut = if cut { self.say("run-cut", "", "") } else { String::new() };
                for more in [problem, note, cut].into_iter().filter(|m| !m.is_empty()) {
                    if !text.is_empty() {
                        text.push_str("\n\n");
                    }
                    text.push_str(&more);
                }
                let live = !r.stage.is_over() && r.stage != Stage::Cancelling;
                (title, text, live, r.stage.failed())
            }
        };
        self.each_window(|a| {
            a.set_run_output_title(title.as_str().into());
            a.set_run_output(text.as_str().into());
            a.set_run_picked_live(live);
            a.set_run_picked_failed(failed);
        });
    }

    /// The run's time, once a second.
    pub fn run_tick(&self) {
        let Some(batch) = self.state.borrow().snippets.run.clone() else { return };
        self.show_summary(&batch);
    }

    pub fn run_pick(&self, at: i32) {
        {
            let st = &mut self.state.borrow_mut().snippets;
            let Some(i) = usize::try_from(at).ok().and_then(|at| st.shown.get(at)) else { return };
            st.picked = *i;
        }
        self.show_run();
    }

    pub fn run_filter(&self, failed_only: bool) {
        self.state.borrow_mut().snippets.failed_only = failed_only;
        self.each_window(|a| a.set_run_failed_only(failed_only));
        self.show_run();
    }

    pub fn run_stop(&self) {
        let run = self.state.borrow().snippets.run.clone();
        if let Some(batch) = run {
            batch.stop();
        }
        self.show_run();
    }

    pub fn run_stop_host(&self) {
        let (run, picked) = {
            let st = &self.state.borrow().snippets;
            (st.run.clone(), st.picked)
        };
        if let Some(batch) = run {
            batch.stop_host(picked);
        }
        self.show_run();
    }

    /// The run's failed hosts again, or only the picked one, looked over like the first time.
    pub fn run_retry(&self, only_picked: bool) {
        let (run, picked) = {
            let st = &self.state.borrow().snippets;
            (st.run.clone(), st.picked)
        };
        let Some(batch) = run.filter(|b| b.is_over()) else { return };
        match self.core.plan_again(&batch, only_picked.then_some(picked)) {
            Ok(plan) => self.show_review(plan),
            Err(e) => self.toast_error(&e),
        }
    }

    /// Every host's result as text. The script and the answers to its blanks are left out.
    pub fn run_results(&self) -> Option<String> {
        let batch = self.state.borrow().snippets.run.clone()?;
        let words = Words::new(self);
        let mut text = format!("{}\n", batch.name);
        batch.each(|_, r| {
            // Writing to a String doesn't fail.
            let _ = writeln!(text, "\n== {} ({}): {}", r.label, r.address, self.state_words(&words, r));
            if !r.output.is_empty() {
                let _ = writeln!(text, "{}", r.output);
            }
            if let Some(e) = &r.problem {
                let _ = writeln!(text, "{}", self.explain(e));
            }
            if r.truncated {
                let _ = writeln!(text, "{}", self.say("run-cut", "", ""));
            }
        });
        Some(text)
    }

    pub fn run_copy(&self) {
        if let Some(text) = self.run_results() {
            self.copy(&text);
        }
    }
}
