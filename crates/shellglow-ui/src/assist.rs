// SPDX-License-Identifier: GPL-3.0-only
//! Assist in the window (ADR 0032): the robot button, what it shows over a pane, and Settings › Assist. What it
//! shows is drawn over the terminal's rows and never into them, so it is never in the text, a copy or a log.

use crate::SettingRow;
use crate::ui::{Ui, model, strings};
use shellglow_core::assist::provider::{Models, OLLAMA, OLLAMA_CLOUD, Status};
use shellglow_core::assist::{Level, Missing, Pressed, Toggle, View, Why};
use shellglow_core::engine::ASSIST_LOCAL as LOCAL_HOST;
use shellglow_core::terminal::render::{Renderer, Strip};
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use std::rc::Rc;

/// The setting that tells the model to answer without thinking first.
pub const QUICK: &str = "ai_assist.answer_quickly";

/// What the AI app chosen said about itself, for Settings › Assist.
pub struct Said {
    pub app: String,
    pub model: String,
    pub status: Status,
    pub models: Models,
    pub efforts: Vec<String>,
    /// How the last test of a model typed by hand went: the model, and the problem if any.
    pub tested: Option<(String, Option<String>)>,
}

/// Assist's suggestion and remark as last drawn for a pane.
#[derive(Default)]
pub struct Shown {
    pub view: View,
    pub ghost: Image,
    pub remark: Image,
}

impl Shown {
    /// Draw what changed. True when anything did.
    pub fn update(&mut self, view: View, renderer: &mut Renderer) -> bool {
        if view == self.view {
            return false;
        }
        if view.ghost.as_ref().map(|g| &g.text) != self.view.ghost.as_ref().map(|g| &g.text) {
            self.ghost =
                view.ghost.as_ref().map(|g| image(renderer.paint_strip(&g.text, false))).unwrap_or_default();
        }
        if view.remark.as_ref().map(|r| &r.remark) != self.view.remark.as_ref().map(|r| &r.remark) {
            self.remark = view
                .remark
                .as_ref()
                .map(|r| image(renderer.paint_strip(&r.remark.shown(), true)))
                .unwrap_or_default();
        }
        self.view = view;
        true
    }
    /// The remark's level as the pane colours it: 0 info, 1 warning, 2 error.
    pub fn level(&self) -> i32 {
        match self.view.remark.as_ref().map(|r| r.remark.level) {
            Some(Level::Warning) => 1,
            Some(Level::Error) => 2,
            _ => 0,
        }
    }
}

/// Coverage as a white picture the pane colours from the theme.
fn image(strip: Option<Strip>) -> Image {
    let Some(s) = strip else { return Image::default() };
    let mut b = SharedPixelBuffer::<Rgba8Pixel>::new(s.width, s.height);
    for (px, a) in b.make_mut_slice().iter_mut().zip(&s.alpha) {
        *px = Rgba8Pixel { r: 255, g: 255, b: 255, a: *a };
    }
    Image::from_rgba8(b)
}

impl Ui {
    /// The robot button for the tab in front.
    pub fn refresh_assist(&self) {
        if self.core.assist_policy_check() {
            self.toast(&self.say("assist-policy-off", "", ""), 1);
        }
        let id = self.active();
        let pressing = self.state.borrow().assist_pressing;
        let (state, why) = match self.core.assist_toggle(id.as_deref()) {
            Toggle::Off if pressing => (3, self.say("manager-checking", "", "")),
            Toggle::Off => (0, String::new()),
            Toggle::On => (1, String::new()),
            Toggle::Unavailable(w) => (2, self.say(why_word(w), "", "")),
        };
        let a = self.api();
        if a.get_assist_state() != state {
            a.set_assist_state(state);
        }
        if a.get_assist_why().as_str() != why {
            a.set_assist_why(why.into());
        }
    }

    /// The robot button or its shortcut: on or off for the tab's host, which Settings › AI Assist's list follows.
    /// The app is looked at before it goes on, off this thread; the button says so meanwhile.
    pub fn toggle_assist(self: &Rc<Self>) {
        if std::mem::replace(&mut self.state.borrow_mut().assist_pressing, true) {
            return;
        }
        self.refresh_assist();
        let (core, id) = (self.core.clone(), self.active());
        // Kept: the button answers again even when the window it was pressed in closed meanwhile.
        self.spawn_kept(async move { core.assist_press(id.as_deref()).await }, |ui, r| ui.assist_pressed(r));
    }
    /// What a press of the robot button came to.
    pub(crate) fn assist_pressed(self: &Rc<Self>, r: shellglow_core::Result<Pressed>) {
        self.state.borrow_mut().assist_pressing = false;
        match r {
            Ok(Pressed::On | Pressed::Off) => {}
            Ok(Pressed::NeedsSetup(missing)) => self.assist_offer_setup(missing),
            Ok(Pressed::Refused(w)) => self.toast(&self.say(why_word(w), "", ""), 1),
            Err(e) => self.toast_error(&e),
        }
        self.refresh_assist();
        if self.api().get_page() == "settings" {
            self.refresh_settings();
        }
    }

    /// No AI app can answer: what is missing, and the way to the page that sets it up. Cancel leaves Assist off.
    fn assist_offer_setup(&self, missing: Missing) {
        let app = self.core.settings.text("ai_assist.provider");
        let name = self.say(&format!("assist-app-{app}"), "", "");
        let why = match missing {
            Missing::NoApp => self.say("assist-setup-none", "", ""),
            Missing::NotFound if app == OLLAMA || app == OLLAMA_CLOUD => {
                self.say("assist-setup-ollama", "", "")
            }
            Missing::NotFound => self.say("assist-setup-missing", &name, ""),
            Missing::SignedOut => {
                let command = shellglow_core::assist::provider::sign_in_command(&app);
                self.say("assist-setup-signed-out", &name, command)
            }
            Missing::NoModel => self.say("assist-setup-model", &name, ""),
        };
        let title =
            if matches!(missing, Missing::NoApp) { "assist-setup-none-title" } else { "assist-setup-title" };
        self.prompt(
            &self.say(title, "", ""),
            &why,
            None,
            &self.say("assist-setup-open", "", ""),
            false,
            Box::new(|ui, yes, _| {
                if yes {
                    // The page looks at the app again, so it says the same as this did.
                    ui.assist_forget();
                    ui.open_settings("Assist");
                }
            }),
        );
    }

    /// Before the model is told to answer without thinking: what that costs. Cancel leaves it off.
    pub(crate) fn assist_offer_quick(&self) {
        let note = ["assist-quick-warning", "assist-quick-first"].map(|w| self.say(w, "", "")).join("\n\n");
        self.prompt(
            &self.say("assist-quick-title", "", ""),
            &note,
            None,
            &self.say("assist-quick-yes", "", ""),
            true,
            Box::new(|ui, yes, _| {
                if yes && let Err(e) = ui.core.change_setting(QUICK, shellglow_policy::Value::Bool(true)) {
                    ui.toast_error(&e);
                }
                ui.refresh_settings();
            }),
        );
    }

    /// Settings › Assist's own rows, before the switches: the app, its model and its effort.
    pub(crate) fn assist_rows(&self) -> Vec<SettingRow> {
        let s = &self.core.settings;
        let app = s.text("ai_assist.provider");
        let app = if app.is_empty() { "none".to_string() } else { app };
        self.assist_ask_soon(&app);
        let values = self.assist_apps();
        let labels: Vec<String> =
            values.iter().map(|v| self.say(&format!("assist-app-{v}"), "", "")).collect();
        let name =
            values.iter().position(|v| *v == app).and_then(|i| labels.get(i)).cloned().unwrap_or_default();
        let st = self.state.borrow();
        let said = st.assist_said.as_ref().filter(|x| x.app == app);
        let mut note = if app == "none" {
            self.say("assist-pick", "", "")
        } else if st.assist_asking && said.is_none() {
            self.say("manager-checking", "", "")
        } else {
            match said.map(|x| &x.status) {
                None => self.say("manager-checking", "", ""),
                Some(st) if !st.installed && (app == OLLAMA || app == OLLAMA_CLOUD) => {
                    self.say("assist-ollama-missing", "", "")
                }
                Some(st) if !st.installed => self.say("assist-missing", &name, ""),
                Some(st) if st.signed_in == Some(false) => {
                    let command = shellglow_core::assist::provider::sign_in_command(&app);
                    self.say("assist-signed-out", &name, command)
                }
                Some(st) => self.say("assist-ready", &name, st.version.trim()),
            }
        };
        if let Some(p) = self.core.assist_problem() {
            note = format!("{note}\n{}", self.say("assist-problem", &p, ""));
        }
        let locked = |k: &str| s.get(k).locked;
        let managed = self.say("managed", "", "");
        let mut rows = vec![SettingRow {
            key: "assist:provider".into(),
            title: self.say("assist-app-title", "", "").into(),
            note: note.into(),
            kind: 3,
            index: values.iter().position(|v| *v == app).unwrap_or(0) as i32,
            options: strings(labels),
            text: name.into(),
            locked: locked("ai_assist.provider"),
            from: managed.clone().into(),
            ..SettingRow::default()
        }];
        if app == "none" {
            return rows;
        }
        rows.push(SettingRow {
            key: "assist:check".into(),
            title: self.say("assist-check-title", "", "").into(),
            note: self.say("assist-check-note", "", "").into(),
            kind: 5,
            action: self.say("assist-check", "", "").into(),
            ..SettingRow::default()
        });
        let chosen = s.text("ai_assist.model");
        let own = self.say("assist-own-choice", "", "");
        match said.map(|x| &x.models) {
            Some(Models::Listed(list)) if !list.is_empty() => {
                let mut options = vec![own.clone()];
                options.extend(list.iter().cloned());
                let at = list.iter().position(|m| *m == chosen).map_or(0, |i| i + 1);
                rows.push(SettingRow {
                    key: "assist:model".into(),
                    title: self.say("assist-model-title", "", "").into(),
                    note: self.say("assist-model-note", "", "").into(),
                    kind: 3,
                    index: at as i32,
                    text: options.get(at).cloned().unwrap_or_default().into(),
                    options: strings(options),
                    locked: locked("ai_assist.model"),
                    from: managed.clone().into(),
                    ..SettingRow::default()
                });
            }
            other => {
                let known = match other {
                    Some(Models::Free { presets }) => presets.join(", "),
                    _ => String::new(),
                };
                rows.push(SettingRow {
                    key: "assist:model".into(),
                    title: self.say("assist-model-title", "", "").into(),
                    note: self.say("assist-model-free", &known, "").into(),
                    kind: 2,
                    text: chosen.clone().into(),
                    locked: locked("ai_assist.model"),
                    from: managed.clone().into(),
                    ..SettingRow::default()
                });
                let tested = said.and_then(|x| x.tested.as_ref()).filter(|(m, _)| *m == chosen);
                let note = match tested {
                    _ if st.assist_testing => self.say("manager-checking", "", ""),
                    Some((_, None)) => self.say("assist-test-ok", "", ""),
                    Some((_, Some(p))) => self.say("assist-test-failed", p, ""),
                    None => self.say("assist-test-note", "", ""),
                };
                rows.push(SettingRow {
                    key: "assist:test".into(),
                    title: self.say("assist-test-title", "", "").into(),
                    note: note.into(),
                    kind: 5,
                    action: self.say("assist-test", "", "").into(),
                    ..SettingRow::default()
                });
            }
        }
        // Only where the app and model let it be chosen.
        if let Some(efforts) = said.map(|x| &x.efforts).filter(|e| !e.is_empty()) {
            let effort = s.text("ai_assist.effort");
            let mut options = vec![own];
            options.extend(efforts.iter().cloned());
            let at = efforts.iter().position(|e| *e == effort).map_or(0, |i| i + 1);
            rows.push(SettingRow {
                key: "assist:effort".into(),
                title: self.say("assist-effort-title", "", "").into(),
                note: self.say("assist-effort-note", "", "").into(),
                kind: 3,
                index: at as i32,
                text: options.get(at).cloned().unwrap_or_default().into(),
                options: strings(options),
                locked: locked("ai_assist.effort"),
                from: managed.into(),
                ..SettingRow::default()
            });
        }
        rows.extend(shellglow_policy::Schema::embedded().setting(QUICK).map(|q| SettingRow {
            title: self.say("assist-quick-name", "", "").into(),
            note: self.say("assist-quick-note", "", "").into(),
            ..self.setting_row(q)
        }));
        rows
    }

    /// The apps that can be chosen: none, then those the organisation allows, in the schema's order.
    fn assist_apps(&self) -> Vec<String> {
        let allowed = self.core.settings.list("ai_assist.allowed_providers");
        let mut values = vec!["none".to_string()];
        if let Some(p) = shellglow_policy::Schema::embedded().setting("ai_assist.provider") {
            values.extend(p.values.iter().filter(|v| *v != "none" && allowed.contains(v)).cloned());
        }
        values
    }

    /// Settings › Assist's last row: the hosts it is on for, the local terminal first.
    pub(crate) fn assist_host_row(&self) -> Option<SettingRow> {
        if !self.core.settings.bool("ai_assist.per_host_opt_in") {
            return None;
        }
        let (labels, keys) = self.assist_host_choices();
        let on = self.core.assist_hosts();
        let picked: Vec<bool> = keys.iter().map(|k| on.contains(k)).collect();
        let chosen: Vec<String> =
            labels.iter().zip(&picked).filter(|(_, p)| **p).map(|(l, _)| l.clone()).collect();
        Some(SettingRow {
            key: "assist:hosts".into(),
            title: self.say("assist-hosts-title", "", "").into(),
            note: self.say("assist-hosts-note", "", "").into(),
            kind: 6,
            options: strings(labels),
            picked: model(picked),
            text: self.picked_summary(&chosen).into(),
            ..SettingRow::default()
        })
    }
    /// The hosts that can be picked, as shown and as kept: the local terminal, then the saved hosts by name.
    fn assist_host_choices(&self) -> (Vec<String>, Vec<String>) {
        let mut hosts = self.core.hosts();
        hosts.sort_by_key(|h| h.label.to_lowercase());
        let mut labels = vec![self.say("assist-local", "", "")];
        let mut keys = vec![LOCAL_HOST.to_string()];
        for h in hosts {
            labels.push(h.label);
            keys.push(h.id);
        }
        (labels, keys)
    }

    /// One of Settings › Assist's own rows changed. False when the key isn't one of them.
    pub(crate) fn assist_setting(&self, key: &str, text: &str) -> bool {
        let Some(what) = key.strip_prefix("assist:") else { return false };
        let done = match what {
            "model" => {
                self.core.change_setting("ai_assist.model", shellglow_policy::Value::Str(text.trim().into()))
            }
            _ => return true,
        };
        if let Err(e) = done {
            self.toast_error(&e);
        }
        self.assist_forget();
        self.refresh_settings();
        self.refresh_assist();
        true
    }
    /// A choice in one of Settings › Assist's own rows, by its place.
    pub(crate) fn assist_pick(&self, key: &str, i: i32) -> bool {
        let Some(what) = key.strip_prefix("assist:") else { return false };
        let i = i.max(0) as usize;
        let s = &self.core.settings;
        let set = |k: &str, v: String| self.core.change_setting(k, shellglow_policy::Value::Str(v));
        let done = match what {
            "provider" => {
                let Some(v) = self.assist_apps().get(i).cloned() else { return true };
                if v == s.text("ai_assist.provider") {
                    return true;
                }
                // Another app: its own models and efforts.
                let _ = set("ai_assist.model", String::new());
                let _ = set("ai_assist.effort", String::new());
                set("ai_assist.provider", v)
            }
            "model" => {
                let list = match self.state.borrow().assist_said.as_ref().map(|x| &x.models) {
                    Some(Models::Listed(l)) => l.clone(),
                    _ => Vec::new(),
                };
                let v = if i == 0 { String::new() } else { list.get(i - 1).cloned().unwrap_or_default() };
                let _ = set("ai_assist.effort", String::new());
                set("ai_assist.model", v)
            }
            "effort" => {
                let list =
                    self.state.borrow().assist_said.as_ref().map(|x| x.efforts.clone()).unwrap_or_default();
                let v = if i == 0 { String::new() } else { list.get(i - 1).cloned().unwrap_or_default() };
                set("ai_assist.effort", v)
            }
            _ => return true,
        };
        if let Err(e) = done {
            self.toast_error(&e);
        }
        if what != "effort" {
            self.assist_forget();
        }
        self.refresh_settings();
        self.refresh_assist();
        true
    }
    /// A host ticked or not.
    pub(crate) fn assist_tick(&self, key: &str, i: i32, on: bool) -> bool {
        if key != "assist:hosts" {
            return false;
        }
        let (_, keys) = self.assist_host_choices();
        if let Some(h) = keys.get(i.max(0) as usize)
            && let Err(e) = self.core.set_assist_host(h, on)
        {
            self.toast_error(&e);
        }
        self.refresh_settings();
        self.refresh_assist();
        true
    }
    /// A button of Settings › Assist.
    pub(crate) fn assist_action(self: &Rc<Self>, key: &str) -> bool {
        match key {
            "assist:check" => {
                self.assist_forget();
                self.refresh_settings();
            }
            "assist:test" => self.assist_test(),
            _ => return false,
        }
        true
    }

    fn assist_forget(&self) {
        let mut st = self.state.borrow_mut();
        st.assist_said = None;
        st.assist_asking = false;
        drop(st);
        self.begin_run("assist-said");
    }

    /// Ask the app chosen about itself, once per app and model, off this thread.
    fn assist_ask_soon(&self, app: &str) {
        if app == "none" {
            return;
        }
        let model_now = self.core.settings.text("ai_assist.model");
        {
            let st = self.state.borrow();
            let known = st.assist_said.as_ref().is_some_and(|x| x.app == app && x.model == model_now);
            if known || st.assist_asking {
                return;
            }
        }
        self.state.borrow_mut().assist_asking = true;
        let run = self.begin_run("assist-said");
        let core = self.core.clone();
        let (app, chosen) = (app.to_string(), model_now);
        self.spawn(
            async move {
                let status = core.assist_detect(&app).await;
                let models = if status.installed {
                    core.assist_models(&app).await
                } else {
                    Models::Listed(Vec::new())
                };
                let efforts =
                    if status.installed { core.assist_efforts(&app, &chosen).await } else { Vec::new() };
                Said { app, model: chosen, status, models, efforts, tested: None }
            },
            move |ui, said| {
                if !ui.is_newest("assist-said", run) {
                    return;
                }
                {
                    let mut st = ui.state.borrow_mut();
                    st.assist_asking = false;
                    let tested = st.assist_said.take().and_then(|x| x.tested);
                    st.assist_said = Some(Said { tested, ..said });
                }
                if ui.api().get_page() == "settings" {
                    ui.refresh_settings();
                }
            },
        );
    }

    /// Try the model typed by hand with one small made-up request.
    fn assist_test(self: &Rc<Self>) {
        if self.state.borrow().assist_testing {
            return;
        }
        self.state.borrow_mut().assist_testing = true;
        self.refresh_settings();
        let core = self.core.clone();
        let chosen = self.core.settings.text("ai_assist.model");
        self.spawn(async move { core.assist_try().await }, move |ui, r| {
            {
                let problem = r.err().map(|e| ui.explain(&e));
                let mut st = ui.state.borrow_mut();
                st.assist_testing = false;
                if let Some(x) = st.assist_said.as_mut() {
                    x.tested = Some((chosen, problem));
                }
            }
            if ui.api().get_page() == "settings" {
                ui.refresh_settings();
            }
        });
    }

    /// Draw Assist over a pane, if what it shows changed; the pane's row is brought up to date after.
    pub(crate) fn assist_draw(&self, id: &str) {
        let view = self.core.assist_view(id);
        let mut st = self.state.borrow_mut();
        if let Some(v) = st.views.get_mut(id) {
            v.assist.update(view, &mut v.renderer);
        }
    }

    /// A click at a view row: on a remark, it closes it.
    pub(crate) fn assist_clicked(&self, id: &str, row: usize) -> bool {
        let on_remark = self
            .state
            .borrow()
            .views
            .get(id)
            .and_then(|v| v.assist.view.remark.as_ref())
            .is_some_and(|r| r.row == row);
        if on_remark {
            self.core.assist_dismiss(id);
            self.paint(id);
        }
        on_remark
    }
}

fn why_word(w: Why) -> &'static str {
    match w {
        Why::Policy => "assist-why-policy",
        Why::AppNotAllowed => "assist-why-app",
        Why::Stopped => "assist-why-stopped",
    }
}
