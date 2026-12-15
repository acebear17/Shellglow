// SPDX-License-Identifier: GPL-3.0-only
//! The macro editor: a macro's name and its steps, changed without playing it.

use crate::ui::{Ui, model, strings};
use crate::{MacroForm, MacroStepRow};
use shellglow_core::macros::{plays_itself, read_keys, read_seconds, show_keys, show_seconds};
use shellglow_core::model::{Id, Macro, MacroStep};
use slint::{Model, ModelRc, VecModel};
use std::collections::HashMap;

/// What the editor opened with, to know whether something in it changed.
#[derive(Default)]
pub struct MacroDraft {
    form: MacroForm,
    steps: Vec<MacroStepRow>,
    /// The macros a step can play, in the order of their names in the list.
    targets: Vec<Id>,
}

/// A step as the editor shows it.
fn step_row(step: &MacroStep, targets: &[Id]) -> MacroStepRow {
    let mut row = MacroStepRow { target: -1, ..MacroStepRow::default() };
    match step {
        MacroStep::Type { text } => row.text = show_keys(text).into(),
        MacroStep::Wait { ms } => {
            row.kind = 1;
            row.seconds = show_seconds(*ms).into();
        }
        MacroStep::Expect { text, timeout_ms } => {
            row.kind = 2;
            row.text = show_keys(text).into();
            row.seconds = show_seconds(*timeout_ms).into();
        }
        MacroStep::Run { macro_id } => {
            row.kind = 3;
            row.target = targets.iter().position(|t| t == macro_id).map_or(-1, |i| i as i32);
        }
    }
    row
}

/// The step a row stands for, or the word for what is wrong with it.
fn read_step(row: &MacroStepRow, targets: &[Id]) -> Result<MacroStep, &'static str> {
    let seconds = || read_seconds(&row.seconds).ok_or("macro-seconds");
    let text = |missing| if row.text.is_empty() { Err(missing) } else { Ok(read_keys(&row.text)) };
    Ok(match row.kind {
        0 => MacroStep::Type { text: text("macro-type")? },
        1 => MacroStep::Wait { ms: seconds()? },
        2 => MacroStep::Expect { text: text("macro-expect")?, timeout_ms: seconds()? },
        _ => {
            let target = usize::try_from(row.target).ok().and_then(|i| targets.get(i));
            MacroStep::Run { macro_id: target.ok_or("macro-target")?.clone() }
        }
    })
}

impl Ui {
    /// Open a macro to rename it or change its steps.
    pub fn macro_edit(&self, id: &str) {
        let Some(m) = self.to_edit::<Macro>(id).filter(|m| !m.id.is_empty()) else {
            return self.refresh_snippets();
        };
        let mut others = self.core.store.all::<Macro>().unwrap_or_default();
        others.retain(|o| o.id != m.id);
        others.sort_by_key(|o| o.label.to_lowercase());
        let (mut targets, mut names): (Vec<Id>, Vec<String>) =
            others.into_iter().map(|o| (o.id, o.label)).unzip();
        // One that was removed (or is this one) stays as it is until something else is chosen.
        for step in &m.steps {
            if let MacroStep::Run { macro_id } = step
                && !targets.contains(macro_id)
            {
                let gone = *macro_id != m.id;
                targets.push(macro_id.clone());
                names.push(if gone { self.say("macro-gone", "", "") } else { m.label.clone() });
            }
        }
        let steps: Vec<MacroStepRow> = m.steps.iter().map(|s| step_row(s, &targets)).collect();
        let form = MacroForm { id: m.id.into(), label: m.label.into() };
        let a = self.api();
        a.set_macro_form(form.clone());
        a.set_macro_steps(model(steps.clone()));
        a.set_macro_targets(strings(names));
        a.set_macro_step_new(-1);
        a.set_macro_name_problem("".into());
        a.set_macro_problem("".into());
        self.state.borrow_mut().macro_draft = MacroDraft { form, steps, targets };
        a.set_macro_open(true);
    }

    /// Change the list of steps in place, so the rest of it keeps the keyboard and where it was.
    fn macro_steps(&self, change: impl FnOnce(&VecModel<MacroStepRow>)) {
        let steps: ModelRc<MacroStepRow> = self.api().get_macro_steps();
        if let Some(steps) = steps.as_any().downcast_ref::<VecModel<MacroStepRow>>() {
            change(steps);
        }
        self.api().set_macro_problem("".into());
    }
    pub fn macro_step_add(&self) {
        let a = self.api();
        a.set_macro_step_new(a.get_macro_steps().row_count() as i32);
        self.macro_steps(|steps| steps.push(MacroStepRow { target: -1, ..MacroStepRow::default() }));
    }
    pub fn macro_step_remove(&self, at: i32) {
        self.api().set_macro_step_new(-1);
        self.macro_steps(|steps| {
            if let Some(at) = usize::try_from(at).ok().filter(|at| *at < steps.row_count()) {
                steps.remove(at);
            }
        });
    }
    pub fn macro_step_move(&self, at: i32, by: i32) {
        self.api().set_macro_step_new(-1);
        self.macro_steps(|steps| {
            let (from, to) = (usize::try_from(at), usize::try_from(at + by));
            if let (Ok(from), Ok(to)) = (from, to)
                && from.max(to) < steps.row_count()
            {
                steps.swap(from, to);
            }
        });
    }

    pub fn macro_save(&self) {
        let a = self.api();
        let form = a.get_macro_form();
        let label = form.label.trim().to_string();
        let library: HashMap<Id, Macro> = self
            .core
            .store
            .all::<Macro>()
            .unwrap_or_default()
            .into_iter()
            .map(|m| (m.id.clone(), m))
            .collect();
        // A recording is named after its first command, so two can share a name; one chosen here says which.
        let renamed = label != self.state.borrow().macro_draft.form.label.trim();
        let taken = renamed && library.values().any(|m| m.id != form.id.as_str() && m.label.trim() == label);
        let word = if label.is_empty() {
            "macro-name"
        } else if taken {
            "macro-taken"
        } else {
            ""
        };
        let said = |word: &str| if word.is_empty() { String::new() } else { self.say(word, "", "") };
        a.set_macro_name_problem(said(word).into());
        let mut first = (!word.is_empty()).then(|| said(word));
        let rows = a.get_macro_steps();
        let mut steps = Vec::new();
        for (i, mut row) in rows.iter().enumerate() {
            let step = read_step(&row, &self.state.borrow().macro_draft.targets);
            let problem = match step {
                Ok(step) if plays_itself(&form.id, std::slice::from_ref(&step), &library) => "macro-loop",
                Ok(step) => {
                    steps.push(step);
                    ""
                }
                Err(problem) => problem,
            };
            let problem = said(problem);
            if !problem.is_empty() && first.is_none() {
                first = Some(self.say("macro-step", &(i + 1).to_string(), &problem));
            }
            if row.problem != problem.as_str() {
                row.problem = problem.into();
                rows.set_row_data(i, row);
            }
        }
        if rows.row_count() == 0 && first.is_none() {
            first = Some(said("macro-empty"));
        }
        if let Some(problem) = first {
            return a.set_macro_problem(problem.into());
        }
        a.set_macro_problem("".into());
        let saved = self.core.store.edit::<Macro>(&form.id, "Saved a macro", |m| {
            m.label = label;
            m.steps = steps;
        });
        match saved {
            Ok(()) => a.set_macro_open(false),
            Err(e) => a.set_macro_problem(self.not_saved(&e).into()),
        }
        self.refresh_snippets();
    }

    /// Close the editor, asking first when something in it would be lost.
    pub fn macro_dismiss(&self) {
        let a = self.api();
        let dirty = {
            let state = self.state.borrow();
            let was = &state.macro_draft;
            let same = |(now, was): (MacroStepRow, &MacroStepRow)| {
                MacroStepRow { problem: "".into(), ..now } == *was
            };
            let steps = a.get_macro_steps();
            a.get_macro_form() != was.form
                || steps.row_count() != was.steps.len()
                || !steps.iter().zip(&was.steps).all(same)
        };
        self.close_asking(dirty, |ui| ui.api().set_macro_open(false));
    }
}
