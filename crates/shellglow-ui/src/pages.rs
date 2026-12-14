// SPDX-License-Identifier: GPL-3.0-only
//! Forwarding, snippets, keys, logs, tools, AI access and settings.

use crate::sides::date;
use crate::ui::{Ui, model, strings};
use crate::{
    Api, ApprovalRow, AssistantRow, ForwardForm, ForwardRow, KeyRow, PlainRow, PolicyRow, ResultRow,
    ServerRow, SettingRow, SnippetForm, SnippetRow,
};
use shellglow_core::access::programs::WEB;
use shellglow_core::access::{AuditFilter, Event as Audit, Grant, Mode, Scope, Tool};
use shellglow_core::assistants::Restart;
use shellglow_core::model::{Forward, ForwardKind, Identity, Key, KnownHost, Macro, Protocol, Snippet};
use shellglow_core::secret::{Secret, SecretRef};
use shellglow_core::secrets::{BitwardenAccount, PassboltAccount, ProviderStatus};
use shellglow_core::servers::{NotStarted, ServerEvent, ServerHandle, ServerKind, firewall, setup};
use shellglow_core::snippets::asked;
use shellglow_core::store::Item;
use shellglow_core::tools::{Cancel, keygen};
use shellglow_core::{Error, hosts, logs, tools, tunnel};
use shellglow_policy::{Kind, Schema, Value};
use slint::Model;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// The kind of network scan at a place in its list; the regular one when the place is out of range.
pub(crate) fn scan_profile(index: i32) -> &'static str {
    let at = usize::try_from(index).ok();
    at.and_then(|i| tools::scanprofile::Profile::ALL.get(i)).copied().unwrap_or_default().id()
}

/// A setting's value as text.
fn value_text(value: &Value) -> String {
    match value {
        Value::Bool(b) => b.to_string(),
        Value::Int(n) => n.to_string(),
        Value::Str(t) => t.clone(),
        Value::List(v) => v.join(", "),
    }
}

/// Where hosts can come from: id, icon, the kinds of file it makes.
const SOURCES: [(&str, &str, &[&str]); 8] = [
    ("mxt", "terminal", &["mxtsessions", "mobaconf"]),
    ("putty", "terminal", &["reg"]),
    ("openssh", "key", &[]),
    ("securecrt", "terminal", &["xml"]),
    ("mremoteng", "desktop", &["xml"]),
    ("superputty", "terminal", &["xml"]),
    ("csv", "logs", &["csv", "tsv", "txt"]),
    ("shellglow", "hosts", &["json", "shellglow", crate::LEGACY_FILE]),
];

/// Setting name, provider id, shown name, the program it needs.
pub(crate) type Manager = (&'static str, &'static str, &'static str, &'static str);
pub(crate) const MANAGERS: [Manager; 5] = [
    ("onepassword", "1password", "1Password", "op"),
    ("protonpass", "proton_pass", "Proton Pass", "pass-cli"),
    // Spoken to directly (ADR 0023): no program.
    ("passbolt", "passbolt", "Passbolt", ""),
    ("bitwarden", "bitwarden", "Bitwarden", "bw"),
    // Spoken to directly through its own app's Browser Integration (ADR 0031): no program.
    ("keepassxc", "keepassxc", "KeePassXC", ""),
];

/// The small program an assistant starts to reach this one.
pub(crate) fn ai_program() -> std::path::PathBuf {
    let name = if cfg!(windows) { "shellglow-mcp.exe" } else { "shellglow-mcp" };
    std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join(name))).unwrap_or_else(|| name.into())
}

/// Whether connecting (`on`) or disconnecting an AI program that was connected (`was`) before is undone when it
/// is taken back. Connecting one connected already only gave it a new key, which is kept: it stays connected,
/// as it was.
pub(crate) fn put_back(was: bool, on: bool) -> bool {
    was != on
}

/// How connecting or disconnecting an AI program ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AiEnd {
    /// Done as asked.
    Done,
    /// Taken back, and put as it was.
    Undone,
    /// Taken back when there was nothing to undo: it is as it was.
    Kept,
}

/// How it ended, from whether it was taken back meanwhile, whether it was connected before (`was`) and whether
/// it was being connected (`on`).
pub(crate) fn ai_end(cancelled: bool, was: bool, on: bool) -> AiEnd {
    match (cancelled, put_back(was, on)) {
        (false, _) => AiEnd::Done,
        (true, true) => AiEnd::Undone,
        (true, false) => AiEnd::Kept,
    }
}

/// What the toast says once it ended, for a program that needs `restart` before it uses Shellglow.
pub(crate) fn ai_end_words(end: AiEnd, on: bool, restart: Restart) -> &'static str {
    match end {
        AiEnd::Done if on => match restart {
            Restart::Program => "ai-done",
            Restart::Window => "ai-done-reload",
            Restart::Session => "ai-done-session",
        },
        AiEnd::Done => "ai-undone",
        AiEnd::Undone => "ai-cancelled",
        // A reconnect taken back: still connected, but the new key was given all the same.
        AiEnd::Kept if on => "ai-kept-new-key",
        AiEnd::Kept => "ai-kept",
    }
}

/// What a connected program's row says while it hasn't come in yet.
pub(crate) fn ai_set_up_words(restart: Restart) -> &'static str {
    match restart {
        Restart::Program => "ai-set-up",
        Restart::Window => "ai-set-up-reload",
        Restart::Session => "ai-set-up-session",
    }
}

pub(crate) fn row(id: &str, title: &str, detail: &str, on: bool) -> PlainRow {
    PlainRow { id: id.into(), title: title.into(), detail: detail.into(), on, icon: "".into() }
}

/// How long a list of AI requests stays as it is before one of them can be allowed.
const APPROVAL_SETTLE: std::time::Duration = std::time::Duration::from_millis(1200);

/// Timers whose 0 shows as "Never". The PIN's hours have their own "Never expire" switch (ADR 0027).
const NEVER_TIMERS: [&str; 1] = ["vault.auto_lock_minutes"];

impl Ui {
    // ---- forwards ----

    pub fn refresh_forwards(&self) {
        let core = self.core.clone();
        self.spawn(async move { core.running_forwards().await }, |ui, running| {
            let mut all = ui.core.store.all::<Forward>().unwrap_or_default();
            all.sort_by_key(|f| (f.order, f.label.to_lowercase()));
            let rows = all
                .iter()
                .map(|f| {
                    let host = ui.core.host(&f.host).map(|h| h.label).unwrap_or_default();
                    let live = running.iter().find(|(id, _, _)| *id == f.id);
                    ForwardRow {
                        id: f.id.as_str().into(),
                        title: if f.label.is_empty() { host.clone() } else { f.label.clone() }.into(),
                        detail: tunnel::describe(f, &host).into(),
                        kind: f.kind as i32,
                        running: live.is_some(),
                        note: live
                            .map(|(_, p, _)| ui.say("listening", &p.to_string(), ""))
                            .unwrap_or_default()
                            .into(),
                    }
                })
                .collect();
            ui.api().set_forwards(model(rows));
        });
    }
    /// What a form is about to show: a new one without an id. One that is gone or can't be read is said, and
    /// never shown as a new one.
    fn to_edit<T: Item + Default>(&self, id: &str) -> Option<T> {
        if id.is_empty() {
            return Some(T::default());
        }
        match self.core.store.get(id) {
            Ok(Some(found)) => Some(found),
            Ok(None) => {
                self.toast(&self.say("edit-gone", "", ""), 2);
                None
            }
            Err(e) => {
                self.toast_error(&e);
                None
            }
        }
    }
    /// Why a form wasn't saved. It stays open with what was typed.
    pub fn not_saved(&self, e: &Error) -> String {
        match e {
            Error::NotFound(_) => self.say("edit-gone", "", ""),
            e => self.explain(e),
        }
    }
    pub fn forward_edit(&self, id: &str) {
        let Some(f) = self.to_edit::<Forward>(id) else { return self.refresh_forwards() };
        let mut ids = Vec::new();
        let mut names = Vec::new();
        for h in self.core.hosts().into_iter().filter(|h| h.protocol == Protocol::Ssh) {
            ids.push(h.id);
            names.push(h.label);
        }
        let a = self.api();
        a.set_host_names(strings(names));
        a.set_forward_problem("".into());
        let num = |n: u16| if n == 0 { String::new() } else { n.to_string() };
        a.set_forward_form(ForwardForm {
            id: f.id.as_str().into(),
            label: f.label.as_str().into(),
            kind: f.kind as i32,
            host: ids.iter().position(|i| *i == f.host).unwrap_or(0) as i32,
            bind_address: f.bind_address.as_str().into(),
            bind_port: num(f.bind_port).into(),
            target_host: f.target_host.as_str().into(),
            target_port: num(f.target_port).into(),
            auto_start: f.auto_start,
        });
        self.state.borrow_mut().forward_hosts = ids;
        a.set_forward_open(true);
    }
    pub fn forward_save(&self) {
        let a = self.api();
        let f = a.get_forward_form();
        let port = |s: &str| s.trim().parse::<u16>().unwrap_or(0);
        let rule = Forward {
            id: f.id.as_str().into(),
            label: f.label.trim().into(),
            kind: match f.kind {
                1 => ForwardKind::Remote,
                2 => ForwardKind::Dynamic,
                _ => ForwardKind::Local,
            },
            host: self.state.borrow().forward_hosts.get(f.host.max(0) as usize).cloned().unwrap_or_default(),
            bind_address: f.bind_address.trim().into(),
            bind_port: port(&f.bind_port),
            target_host: f.target_host.trim().into(),
            target_port: port(&f.target_port),
            auto_start: f.auto_start,
            order: 0,
        };
        if let Some((_, why)) = tunnel::validate(&rule).first() {
            return a.set_forward_problem(self.say(why, "", "").into());
        }
        let store = &self.core.store;
        let saved = if rule.id.is_empty() {
            store.put(&rule).map(drop)
        } else {
            store.edit::<Forward>(&rule.id, "", |old| *old = Forward { order: old.order, ..rule.clone() })
        };
        match saved {
            Ok(()) => a.set_forward_open(false),
            Err(e) => a.set_forward_problem(self.not_saved(&e).into()),
        }
        self.refresh_forwards();
    }
    pub fn forward_toggle(&self, id: &str) {
        let running = self.api().get_forwards().iter().any(|f| f.id == id && f.running);
        let (core, id) = (self.core.clone(), id.to_string());
        self.attempt(
            async move {
                if running {
                    core.stop_forward(&id).await;
                    return Ok(0);
                }
                core.start_forward(&id).await
            },
            |ui, port| {
                if port > 0 {
                    ui.toast(&ui.say("listening", &port.to_string(), ""), 0);
                }
                ui.refresh_forwards();
            },
        );
    }
    pub fn forward_copy(&self, id: &str) {
        match self.core.store.get::<Forward>(id) {
            Ok(Some(mut f)) => {
                f.id = String::new();
                f.auto_start = false;
                if let Err(e) = self.core.store.put(&f) {
                    self.toast_error(&e);
                }
            }
            Ok(None) => {}
            Err(e) => self.toast_error(&e),
        }
        self.refresh_forwards();
    }
    pub fn forward_remove(&self, id: &str) {
        let name = self.core.store.get::<Forward>(id).ok().flatten().map(|f| f.label).unwrap_or_default();
        let (core, owned) = (self.core.clone(), id.to_string());
        self.core.runtime.spawn(async move { core.stop_forward(&owned).await });
        if let Ok(change) = self.core.store.remove::<Forward>(&[id.to_string()], "Removed a rule") {
            self.toast_undo(&self.say("removed", &name, ""), change);
        }
        self.refresh_forwards();
    }

    // ---- snippets and macros ----

    pub fn refresh_snippets(&self) {
        let a = self.api();
        let all = self.core.store.all::<Snippet>().unwrap_or_default();
        let text: String = a.get_snippet_search().into();
        let mut found: Vec<&Snippet> = shellglow_core::snippets::search(&all, &text);
        found.sort_by_key(|s| (s.package.to_lowercase(), s.label.to_lowercase()));
        let rows = found
            .iter()
            .map(|s| SnippetRow {
                id: s.id.as_str().into(),
                title: s.label.as_str().into(),
                detail: s.script.lines().next().unwrap_or("").into(),
                package: s.package.as_str().into(),
            })
            .collect();
        a.set_snippets(model(rows));
        let chosen = self.state.borrow().targets.clone();
        let targets = self
            .core
            .hosts()
            .into_iter()
            .filter(|h| h.protocol == Protocol::Ssh)
            .map(|h| row(&h.id, &h.label, &h.address, chosen.contains(&h.id)))
            .collect();
        a.set_targets(model(targets));
        let macros = self
            .core
            .store
            .all::<Macro>()
            .unwrap_or_default()
            .iter()
            .map(|m| row(&m.id, &m.label, &format!("{} ×", m.steps.len()), false))
            .collect();
        a.set_macros(model(macros));
    }
    pub fn snippet_edit(&self, id: &str) {
        let Some(s) = self.to_edit::<Snippet>(id) else { return self.refresh_snippets() };
        let a = self.api();
        a.set_snippet_form(SnippetForm {
            id: s.id.into(),
            label: s.label.into(),
            script: s.script.into(),
            package: s.package.into(),
        });
        self.state.borrow_mut().original_snippet = a.get_snippet_form();
        a.set_snippet_open(true);
    }
    pub fn snippet_save(&self) {
        let a = self.api();
        let f = a.get_snippet_form();
        if f.script.trim().is_empty() {
            return;
        }
        let fill = |s: &mut Snippet| {
            s.script = f.script.as_str().into();
            s.package = f.package.trim().into();
            s.label = f.label.trim().into();
            if s.label.is_empty() {
                s.label = s.script.lines().next().unwrap_or("").chars().take(40).collect();
            }
        };
        let (store, label) = (&self.core.store, "Saved a snippet");
        let saved = if f.id.is_empty() {
            let mut new = Snippet::default();
            fill(&mut new);
            store.put_all(&[new], label).map(drop)
        } else {
            store.edit(&f.id, label, fill)
        };
        match saved {
            Ok(()) => a.set_snippet_open(false),
            Err(e) => self.toast(&self.not_saved(&e), 2),
        }
        self.refresh_snippets();
    }
    pub fn snippet_remove(&self, id: &str) {
        let name = self.core.store.get::<Snippet>(id).ok().flatten().map(|s| s.label).unwrap_or_default();
        if let Ok(change) = self.core.store.remove::<Snippet>(&[id.to_string()], "Removed a snippet") {
            self.toast_undo(&self.say("removed", &name, ""), change);
        }
        self.refresh_snippets();
    }
    pub fn target_toggle(&self, id: &str) {
        let mut st = self.state.borrow_mut();
        match st.targets.iter().position(|t| t == id) {
            Some(i) => {
                st.targets.remove(i);
            }
            None => st.targets.push(id.into()),
        }
    }
    /// Ask for each variable in a script, one at a time, then go on with the answers. The built-in ones are
    /// never asked for: they are filled in for each server.
    fn fill_blanks(
        self: &Rc<Self>,
        script: String,
        done: BTreeMap<String, String>,
        then: fn(&Rc<Ui>, String, BTreeMap<String, String>),
    ) {
        let next = asked(&script).into_iter().find(|v| !done.contains_key(&v.name));
        let Some(v) = next else {
            return then(self, script, done);
        };
        let start = v.default.clone().unwrap_or_default();
        let name = v.name.clone();
        let y = self.say("ok", "", "");
        self.prompt(
            &name.clone(),
            "",
            Some(&start),
            &y,
            false,
            Box::new(move |ui, yes, text| {
                if yes {
                    let mut done = done;
                    done.insert(name, text);
                    ui.fill_blanks(script, done, then);
                }
            }),
        );
    }
    /// Put a snippet into the terminal in front of the person.
    pub fn snippet_here(self: &Rc<Self>, id: &str) {
        let Ok(Some(s)) = self.core.store.get::<Snippet>(id) else { return };
        self.fill_blanks(s.script, BTreeMap::new(), |ui, script, values| match ui.active() {
            Some(id) => match ui.core.snippet_here(&id, &script, &values) {
                Ok(text) => {
                    ui.api().set_page("terminal".into());
                    if let Some(s) = ui.core.session(&id) {
                        s.send(format!("{}\r", text.trim_end().replace('\n', "\r")).into_bytes());
                    }
                }
                Err(e) => ui.toast_error(&e),
            },
            None => ui.toast(&ui.say("nothing-chosen", "", ""), 1),
        });
    }
    /// Run a snippet on every chosen host and show what each printed.
    pub fn snippet_run(self: &Rc<Self>, id: &str) {
        if self.state.borrow().targets.is_empty() {
            return self.toast(&self.say("nothing-chosen", "", ""), 1);
        }
        let Ok(Some(s)) = self.core.store.get::<Snippet>(id) else { return };
        self.fill_blanks(s.script, BTreeMap::new(), |ui, text, values| {
            let targets = ui.state.borrow().targets.clone();
            let run = ui.begin_run("snippet");
            let rows: Vec<ResultRow> = targets
                .iter()
                .map(|t| ResultRow {
                    host: ui.core.host(t).map(|h| h.label).unwrap_or_default().into(),
                    text: "".into(),
                    ok: false,
                    running: true,
                })
                .collect();
            ui.api().set_results(model(rows));
            for (i, t) in targets.into_iter().enumerate() {
                let (core, text, values) = (ui.core.clone(), text.clone(), values.clone());
                ui.spawn(async move { core.run_on(&t, &text, &values).await }, move |ui, r| {
                    if !ui.is_newest("snippet", run) {
                        return;
                    }
                    let rows = ui.api().get_results();
                    let Some(mut row) = rows.row_data(i) else { return };
                    row.running = false;
                    match r {
                        Ok(o) => {
                            row.ok = o.code == Some(0);
                            let all = [o.stdout, o.stderr].concat();
                            row.text = logs::plain(&all).trim_end().into();
                        }
                        Err(e) => row.text = ui.explain(&e).into(),
                    }
                    rows.set_row_data(i, row);
                });
            }
        });
    }
    pub fn macro_play(self: &Rc<Self>, id: &str) {
        let Some(session) = self.active() else { return self.toast(&self.say("nothing-chosen", "", ""), 1) };
        self.api().set_page("terminal".into());
        let (core, id) = (self.core.clone(), id.to_string());
        self.attempt(async move { core.play_macro(&id, &session).await }, |_, _| {});
    }
    pub fn macro_remove(&self, id: &str) {
        let name = self.core.store.get::<Macro>(id).ok().flatten().map(|m| m.label).unwrap_or_default();
        if let Ok(change) = self.core.store.remove::<Macro>(&[id.to_string()], "Removed a macro") {
            self.toast_undo(&self.say("removed", &name, ""), change);
        }
        self.refresh_snippets();
    }

    // ---- keys ----

    pub fn refresh_keys(&self) {
        let a = self.api();
        a.set_key_kinds(strings(["Ed25519", "ECDSA P-256", "ECDSA P-384", "ECDSA P-521", "RSA 4096"]));
        let keys = self
            .core
            .store
            .all::<Key>()
            .unwrap_or_default()
            .into_iter()
            .map(|k| {
                let print = keygen::read_public(&k.public).map(|p| p.fingerprint).unwrap_or_default();
                KeyRow {
                    id: k.id.into(),
                    title: k.label.into(),
                    detail: format!("{}  {print}", k.algorithm).into(),
                    public: k.public.into(),
                }
            })
            .collect();
        a.set_keys(model(keys));
        let ids = self.core.store.all::<Identity>().unwrap_or_default();
        a.set_identities(model(ids.iter().map(|i| row(&i.id, &i.label, &i.username, false)).collect()));
        let known = self.core.store.all::<KnownHost>().unwrap_or_default();
        let rows = known
            .iter()
            .map(|k| row(&k.id, &k.host, &shellglow_core::session::ssh::fingerprint_of(&k.key), false))
            .collect();
        a.set_known(model(rows));
        let secrets = self.core.secrets.clone();
        let run = self.begin_run("providers");
        self.spawn(
            async move { tokio::task::spawn_blocking(move || secrets.status()).await.unwrap_or_default() },
            move |ui, list| {
                if !ui.is_newest("providers", run) {
                    return;
                }
                let rows = list
                    .into_iter()
                    .filter_map(|(id, s)| {
                        let m = MANAGERS.iter().find(|m| m.1 == id && ui.core.manager_on(m.0))?;
                        let (on, text) = ui.manager_state(m, &s);
                        Some(row(id, m.2, &text, on))
                    })
                    .collect();
                ui.api().set_providers(model(rows));
            },
        );
    }
    pub fn key_make(&self, name: &str, kind: i32, passphrase: &str) {
        let kind = match kind {
            1 => keygen::KeyKind::EcdsaP256,
            2 => keygen::KeyKind::EcdsaP384,
            3 => keygen::KeyKind::EcdsaP521,
            4 => keygen::KeyKind::Rsa(4096),
            _ => keygen::KeyKind::Ed25519,
        };
        let pass = (!passphrase.is_empty()).then(|| Secret::new(passphrase));
        let (core, name) = (self.core.clone(), name.trim().to_string());
        let shown = name.clone();
        self.attempt(
            async move {
                let pair = keygen::generate(kind, name.clone(), pass.clone()).await?;
                store_key(&core, &name, pair, pass).await
            },
            move |ui, ()| {
                ui.toast(&ui.say("saved", &shown, ""), 0);
                ui.refresh_keys();
            },
        );
    }
    pub fn key_import(&self) {
        let core = self.core.clone();
        self.attempt(
            async move {
                let Some(p) = crate::outside::pick_file().await else { return Err(Error::Cancelled) };
                let text = Secret::new(tokio::fs::read_to_string(&p).await?);
                let name = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                let info = keygen::inspect(&text)?;
                // A locked key stays locked: its passphrase is asked for when it is used.
                let public = if info.encrypted {
                    Default::default()
                } else {
                    let pair = keygen::load(text.clone(), None).await?;
                    (pair.public.algorithm, pair.public.line)
                };
                let private = core.keep_secret(&name, text).await?;
                core.store.put(&Key {
                    label: name.clone(),
                    algorithm: public.0,
                    public: public.1,
                    private: Some(private),
                    ..Key::default()
                })?;
                Ok(name)
            },
            |ui, name| {
                ui.toast(&ui.say("saved", &name, ""), 0);
                ui.refresh_keys();
            },
        );
    }
    pub fn key_copy(&self, id: &str) {
        if let Ok(Some(k)) = self.core.store.get::<Key>(id) {
            self.copy(&k.public);
        }
    }
    /// Put a public key on a host, so it lets that key in.
    pub fn key_send(&self, id: &str) {
        let Ok(Some(k)) = self.core.store.get::<Key>(id) else { return };
        let title = self.say("connect", "", "");
        let y = self.say("ok", "", "");
        self.prompt(
            &title,
            &k.label.clone(),
            Some(""),
            &y,
            false,
            Box::new(move |ui, yes, text| {
                let want = text.trim().to_lowercase();
                let host =
                    ui.core.hosts().into_iter().find(|h| h.label.to_lowercase() == want || h.address == want);
                let Some(h) = host.filter(|_| yes) else { return };
                let core = ui.core.clone();
                let label = h.label.clone();
                ui.attempt(
                    async move {
                        let cmd = keygen::install_command(&k.public)?;
                        let o = core
                            .ssh(&h.id)
                            .await?
                            .exec(&cmd, None, 4096, std::time::Duration::from_secs(20))
                            .await?;
                        if o.code == Some(0) {
                            return Ok(());
                        }
                        Err(Error::Denied(String::from_utf8_lossy(&o.stderr).trim().to_string()))
                    },
                    move |ui, ()| ui.toast(&ui.say("key-sent", &label, ""), 0),
                );
            }),
        );
    }
    pub fn key_remove(&self, id: &str) {
        if let Ok(Some(k)) = self.core.store.get::<Key>(id) {
            // The secret itself stays in the vault, so the removal can be undone.
            if let Ok(change) = self.core.store.remove::<Key>(&[id.to_string()], "Removed a key") {
                self.toast_undo(&self.say("removed", &k.label, ""), change);
            }
        }
        self.refresh_keys();
    }
    pub fn identity_save(&self, label: &str, user: &str, password: &str) {
        let (core, user, password) = (self.core.clone(), user.trim().to_string(), Secret::new(password));
        let label = if label.trim().is_empty() { user.clone() } else { label.trim().to_string() };
        self.attempt(
            async move {
                let reference = match password.expose().parse::<SecretRef>() {
                    Ok(r) => Some(r),
                    Err(_) if password.is_empty() => None,
                    Err(_) => Some(core.keep_secret(&label, password).await?),
                };
                core.store.put(&Identity {
                    label,
                    username: user,
                    password: reference,
                    ..Identity::default()
                })
            },
            |ui, _| ui.refresh_keys(),
        );
    }
    pub fn remove_plain(&self, kind: &str, id: &str) {
        let ids = [id.to_string()];
        let r = match kind {
            "identity" => self.core.store.remove::<Identity>(&ids, "Removed a sign-in"),
            _ => self.core.store.remove::<KnownHost>(&ids, "Forgot a server"),
        };
        match r {
            Ok(change) => self.toast_undo(&self.say("removed", "", ""), change),
            Err(e) => self.toast_error(&e),
        }
        self.refresh_keys();
    }

    // ---- logs ----

    pub fn refresh_logs(&self) {
        let all = self.core.store.logs().unwrap_or_default();
        let rows = all.iter().map(|l| row(&l.id, &l.label, &date(l.started), l.bookmarked)).collect();
        self.api().set_logs(model(rows));
    }
    pub fn log_open(&self, id: &str) {
        let Some(l) = self.core.store.logs().unwrap_or_default().into_iter().find(|l| l.id == id) else {
            return;
        };
        for s in self.core.sessions() {
            s.flush_recording();
        }
        // Another log opened meanwhile is the one shown.
        let run = self.begin_run("log");
        self.attempt(
            async move {
                let raw = tokio::fs::read(&l.path).await?;
                // The end of a long log is what a person wants.
                let tail = raw.get(raw.len().saturating_sub(400_000)..).unwrap_or_default();
                Ok(logs::plain(tail))
            },
            move |ui, text| {
                if ui.is_newest("log", run) {
                    ui.api().set_log_text(text.into());
                }
            },
        );
    }
    pub fn log_mark(&self, id: &str) {
        if let Some(mut l) = self.core.store.logs().unwrap_or_default().into_iter().find(|l| l.id == id) {
            l.bookmarked = !l.bookmarked;
            if let Err(e) = self.core.store.put_log(&l) {
                self.toast_error(&e);
            }
        }
        self.refresh_logs();
    }
    pub fn log_find(&self, text: &str) {
        let run = self.begin_run("log");
        if text.trim().len() < 2 {
            return self.refresh_logs();
        }
        let all = self.core.store.logs().unwrap_or_default();
        let text = text.trim().to_string();
        self.spawn(
            async move {
                tokio::task::spawn_blocking(move || logs::search(&all, &text, 200)).await.unwrap_or_default()
            },
            move |ui, found| {
                if !ui.is_newest("log", run) {
                    return;
                }
                let lines: Vec<String> =
                    found.iter().map(|(l, n, t)| format!("{}  {n}: {t}", l.label)).collect();
                ui.api().set_log_text(lines.join("\n").into());
                let mut seen = Vec::new();
                let mut rows = Vec::new();
                for (l, _, _) in &found {
                    if !seen.contains(&l.id) {
                        seen.push(l.id.clone());
                        rows.push(row(&l.id, &l.label, &date(l.started), l.bookmarked));
                    }
                }
                ui.api().set_logs(model(rows));
            },
        );
    }
    pub fn log_remove(&self, id: &str) {
        let Some(l) = self.core.store.logs().unwrap_or_default().into_iter().find(|l| l.id == id) else {
            return;
        };
        let (t, n, y) = (
            self.say("remove-files", &l.label, ""),
            self.say("remove-note", "", ""),
            self.say("delete", "", ""),
        );
        self.prompt(
            &t,
            &n,
            None,
            &y,
            true,
            Box::new(move |ui, yes, _| {
                if yes {
                    if let Err(e) = ui.core.remove_log(&l.id) {
                        ui.toast_error(&e);
                    }
                    ui.refresh_logs();
                }
            }),
        );
    }

    // ---- tools and servers ----

    pub fn tool_run(&self, tool: &str, a: &str, b: &str) {
        if let Some(k) = tools::run::policy_key(tool)
            && !self.core.settings.bool(k)
        {
            return self.toast(&self.say("fail-denied", &self.say("managed", "", ""), ""), 2);
        }
        let cancel = Cancel::new();
        let run = self.begin_run("tool");
        if let Some(old) = self.state.borrow_mut().tool_cancel.replace(cancel.clone()) {
            old.cancel();
        }
        self.api().set_tool_busy(true);
        self.api().set_tool_out(self.say("load-wait", "", "").into());
        // The network scan's kind comes from its list, by place.
        let b = if tool == "network" {
            scan_profile(self.api().get_scan_profile()).to_string()
        } else {
            b.to_string()
        };
        let (tool, a) = (tool.to_string(), a.to_string());
        let core = self.core.clone();
        let places = match tool.as_str() {
            "diff" | "folders" => self.state.borrow().compare.clone(),
            _ => [None, None],
        };
        let progress = self.tool_progress(run);
        let work = async move {
            if places.iter().all(Option::is_none) {
                return core.run_tool_with(&tool, &a, &b, &cancel, progress).await;
            }
            // Saved servers are connected to by themselves.
            let open = async |p: &Option<shellglow_core::model::Id>| match p {
                Some(h) => core.files(h).await,
                None => Ok(core.local_files()),
            };
            let [x, y] = &places;
            let (l, r) = (open(x).await?, open(y).await?);
            let path = |p: &str, here: bool| if here { p.replace('\\', "/") } else { p.to_string() };
            let (a, b) = (path(a.trim(), x.is_none()), path(b.trim(), y.is_none()));
            if tool == "diff" {
                tools::run::compare_files_until((&*l, &a), (&*r, &b), &cancel).await
            } else {
                tools::run::compare_folders((&*l, &a), (&*r, &b), &cancel).await
            }
        };
        self.spawn(work, move |ui, r| {
            if !ui.is_newest("tool", run) {
                return;
            }
            ui.api().set_tool_busy(false);
            let text = match r {
                Ok(t) => t,
                Err(Error::Cancelled) => String::new(),
                Err(e) => ui.explain(&e),
            };
            ui.api().set_tool_out(text.into());
        });
    }
    /// Where a long tool tells how far it has got: shown in the results box while it works, a few times a
    /// second at most, and only for the newest run.
    fn tool_progress(&self, run: u32) -> tools::run::Progress {
        use tools::scanprofile::Stage;
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<tools::scanprofile::Step>();
        let win = self.win.get();
        self.core.runtime.spawn(async move {
            let mut shown: Option<std::time::Instant> = None;
            while let Some(step) = rx.recv().await {
                let soon = shown.is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(150));
                if soon && step.done < step.total {
                    continue;
                }
                shown = Some(std::time::Instant::now());
                let _ = slint::invoke_from_event_loop(move || {
                    crate::ui::with_ui(|ui| {
                        if win != 0 && !ui.wins.borrow().contains_key(&win) {
                            return;
                        }
                        ui.within(win, || {
                            if !ui.is_newest("tool", run) || !ui.api().get_tool_busy() {
                                return;
                            }
                            let id = match step.stage {
                                Stage::Hosts => "scan-hosts",
                                Stage::Tcp => "scan-tcp",
                                Stage::Udp => "scan-udp",
                                Stage::Services => "scan-services",
                            };
                            let text = ui.say(id, &step.done.to_string(), &step.total.to_string());
                            ui.api().set_tool_out(text.into());
                        });
                    })
                });
            }
        });
        tx
    }
    pub fn tool_stop(&self) {
        if let Some(c) = self.state.borrow_mut().tool_cancel.take() {
            c.cancel();
        }
    }
    /// Every server, whether it is enabled, and where it runs.
    pub fn refresh_servers(&self) {
        // Places to compare come from the same list as the file page's.
        crate::ui::with_ui(|ui| ui.refresh_places());
        let st = self.state.borrow();
        let set = &self.core.settings;
        let network = set.bool("servers.allow_non_loopback");
        let rows = setup::KINDS
            .iter()
            .map(|(k, key)| {
                let live = st.servers.get(k.name());
                let locked = set.get(key).locked || set.get("servers.enabled").locked;
                let (reach, reach_warn) = live.map(|h| self.reach(*k, h, network)).unwrap_or_default();
                ServerRow {
                    reach: reach.into(),
                    reach_warn,
                    id: k.name().into(),
                    title: self.server_title(*k).into(),
                    note: self
                        .say(&format!("server-{}", k.name().to_lowercase().replace(' ', "-")), "", "")
                        .into(),
                    address: live.map(|h| h.addr().to_string()).unwrap_or_default().into(),
                    running: live.is_some(),
                    enabled: set.bool("servers.enabled") && set.bool(key),
                    locked,
                    folder: !matches!(
                        k,
                        ServerKind::Dhcp | ServerKind::Iperf | ServerKind::Dns | ServerKind::Ntp
                    ),
                    password: matches!(
                        k,
                        ServerKind::Http | ServerKind::Ftp | ServerKind::Ssh | ServerKind::Telnet
                    ),
                    dhcp: *k == ServerKind::Dhcp,
                    writes: matches!(
                        k,
                        ServerKind::Http | ServerKind::Ftp | ServerKind::Tftp | ServerKind::Ssh
                    ),
                    list: matches!(k, ServerKind::Cron | ServerKind::Dns),
                    port: setup::usual_port(*k).to_string().into(),
                }
            })
            .collect();
        drop(st);
        let a = self.api();
        a.set_servers(model(rows));
        self.refresh_peers();
        a.set_server_network(set.bool("servers.allow_non_loopback"));
        a.set_ntp_stratum(shellglow_core::servers::NTP_STRATUM.to_string().into());
        if !a.get_server_network() {
            a.set_server_firewall("".into());
        }
        if a.get_server_form().server.is_empty()
            && let Some(ip) = setup::own_address()
        {
            let [x, y, z, _] = ip.octets();
            let mut f = a.get_server_form();
            f.server = ip.to_string().into();
            f.first = format!("{x}.{y}.{z}.100").into();
            f.last = format!("{x}.{y}.{z}.200").into();
            f.mask = "255.255.255.0".into();
            f.minutes = "720".into();
            a.set_server_form(f);
        }
    }
    /// Who has used the server in view; for DHCP, the devices and their addresses.
    pub fn refresh_peers(&self) {
        let a = self.api();
        let at = usize::try_from(a.get_server_at()).ok();
        let Some((kind, _)) = at.and_then(|i| setup::KINDS.get(i)) else { return };
        let running = self.state.borrow().servers.get(kind.name()).cloned();
        let dhcp = *kind == ServerKind::Dhcp;
        let kept = if dhcp {
            match self.core.dhcp_reservations() {
                Ok(list) => {
                    a.set_reservations_failed(false);
                    list
                }
                Err(_) => {
                    a.set_reservations_failed(true);
                    a.set_reservations(model(Vec::new()));
                    a.set_peers(model(Vec::new()));
                    return;
                }
            }
        } else {
            Vec::new()
        };
        let rows = if dhcp {
            let leases = running.map(|h| h.leases()).unwrap_or_default();
            let row = |l: shellglow_core::servers::LeaseInfo| crate::PeerRow {
                can_reserve: !kept.iter().any(|r| r.mac == l.mac && r.ip == l.ip),
                state: i32::from(l.taken),
                last: self.say("lease-until", &crate::sides::clock(l.until), "").into(),
                when: "".into(),
                times: 0,
                ip: l.ip.to_string().into(),
                address: l.mac.into(),
            };
            leases.into_iter().map(row).collect()
        } else {
            self.peer_rows(running.map(|h| h.peers()).unwrap_or_default())
        };
        let same = a.get_peers().row_count() == rows.len()
            && rows.iter().zip(a.get_peers().iter()).all(|(x, y)| *x == y);
        if !same {
            a.set_peers(model(rows));
        }
        if !dhcp {
            return;
        }
        let list: Vec<PlainRow> = kept
            .iter()
            .map(|r| PlainRow {
                id: r.mac.as_str().into(),
                title: r.mac.as_str().into(),
                detail: r.ip.to_string().into(),
                ..PlainRow::default()
            })
            .collect();
        if a.get_reservations().row_count() != list.len()
            || !list.iter().zip(a.get_reservations().iter()).all(|(x, y)| *x == y)
        {
            a.set_reservations(model(list));
        }
    }
    /// Keep an address for a device; a running DHCP server knows at once.
    pub fn reserve(&self, mac: &str, ip: &str) {
        match self.core.reserve(mac, ip) {
            Ok(all) => {
                if let Some(h) = self.state.borrow().servers.get("DHCP") {
                    h.set_reservations(all);
                }
                self.toast(&self.say("reserved", mac.trim(), ip.trim()), 0);
                self.api().set_reserved(self.api().get_reserved().wrapping_add(1));
            }
            Err(e) => self.toast_error(&e),
        }
        self.refresh_peers();
    }
    pub fn unreserve(&self, mac: &str) {
        match self.core.unreserve(mac) {
            Ok(all) => {
                if let Some(h) = self.state.borrow().servers.get("DHCP") {
                    h.set_reservations(all);
                }
            }
            Err(e) => self.toast_error(&e),
        }
        self.refresh_peers();
    }
    /// Measure the network to another Shellglow whose speed test runs.
    pub fn speed_test(&self, target: &str) {
        let target = target.trim().to_string();
        if target.is_empty() {
            return;
        }
        self.api().set_speed_busy(true);
        let to = target.clone();
        let work =
            async move { shellglow_core::servers::measure_to(&to, std::time::Duration::from_secs(5)).await };
        self.spawn(work, move |ui, r| {
            ui.api().set_speed_busy(false);
            match r {
                Ok(t) => {
                    let text = ui.say("speed-result", &format!("{:.1}", t.mbit_per_s()), &target);
                    let old: String = ui.api().get_server_log().into();
                    ui.api().set_server_log(format!("{text}\n{old}").trim_end().into());
                    ui.toast(&text, 0);
                }
                Err(e) => ui.toast_error(&e),
            }
        });
    }
    fn peer_rows(&self, peers: Vec<shellglow_core::servers::Peer>) -> Vec<crate::PeerRow> {
        peers
            .into_iter()
            .map(|p| crate::PeerRow {
                address: p.address.into(),
                state: match p.state {
                    shellglow_core::servers::PeerState::Gone => 0,
                    shellglow_core::servers::PeerState::Connected => 1,
                    shellglow_core::servers::PeerState::Answered => 2,
                    shellglow_core::servers::PeerState::Unanswered => 3,
                    shellglow_core::servers::PeerState::Heard => 4,
                },
                last: p.last.into(),
                when: crate::sides::clock(p.seen).into(),
                times: i32::try_from(p.times).unwrap_or(i32::MAX),
                ip: "".into(),
                can_reserve: false,
            })
            .collect()
    }
    /// Enable a server, or disable it (which also stops it).
    pub fn server_enable(&self, id: &str, on: bool) {
        let Some((_, key)) = setup::KINDS.iter().find(|(k, _)| k.name() == id).copied() else { return };
        let set = |key: &str, v: bool| self.core.settings.set(key, shellglow_policy::Value::Bool(v));
        let done = if on {
            set("servers.enabled", true).and_then(|()| set(key, true))
        } else if key == "servers.enabled" {
            Ok(())
        } else {
            set(key, false)
        };
        if let Err(e) = done {
            self.toast_error(&e);
        }
        let kind = setup::KINDS.iter().map(|(k, _)| *k).find(|k| k.name() == id);
        if !on && let (Some(h), Some(_)) = (self.state.borrow_mut().servers.remove(id), kind) {
            self.stop_server(h);
        }
        self.refresh_servers();
    }
    pub fn server_network(&self, on: bool) {
        if let Err(e) =
            self.core.settings.set("servers.allow_non_loopback", shellglow_policy::Value::Bool(on))
        {
            self.toast_error(&e);
        }
        if !on {
            // The servers listening for other computers stop first, and only then are their leases given back and
            // the firewall closes behind them: one question for all of them. From here on every start asked for
            // earlier is turned away, also if this is switched on again meanwhile; a server that isn't in the list
            // yet, or is being stopped on its own, keeps its rules until it has stopped (ADR 0024).
            let shared: Vec<Arc<ServerHandle>> = {
                let mut st = self.state.borrow_mut();
                let ids: Vec<String> = st
                    .servers
                    .iter()
                    .filter(|(_, h)| listens_for_others(h))
                    .map(|(id, _)| id.clone())
                    .collect();
                ids.iter().filter_map(|id| st.servers.remove(id)).collect()
            };
            let keeper = self.core.firewall.clone();
            let work = shellglow_core::servers::stop_then_close(shared, keeper);
            self.spawn(work, |ui, closed| {
                if closed.is_err() {
                    ui.toast(&ui.say("fw-still-open", "", ""), 1);
                }
                ui.refresh_servers();
            });
        }
        self.refresh_servers();
        self.check_firewall();
    }
    /// The server's name as the page shows it.
    fn server_title(&self, kind: ServerKind) -> String {
        match kind {
            ServerKind::Cron => self.say("scheduler", "", ""),
            ServerKind::Iperf => self.say("speed-test", "", ""),
            k => k.name().to_string(),
        }
    }
    /// Whether other computers can reach a running server, in words; true when it needs the person's attention.
    fn reach(&self, kind: ServerKind, h: &ServerHandle, network: bool) -> (String, bool) {
        use firewall::System;
        if kind == ServerKind::Cron {
            return (String::new(), false);
        }
        if !listens_for_others(h) {
            // Started before other computers were let connect: it still listens on this computer only.
            return (self.say(if network { "reach-restart" } else { "reach-local" }, "", ""), false);
        }
        let keeper = &self.core.firewall;
        let ports: Vec<String> =
            firewall::openings(kind, h.addr().port()).iter().map(|o| o.words()).collect();
        let ports = ports.join(", ");
        match keeper.known_system() {
            // A rule of the person's own keeps others out: left as it is (ADR 0024).
            _ if keeper.is_blocked(kind) => (self.say("reach-blocked", &ports, ""), true),
            _ if keeper.is_open(kind) => (self.say("reach-open", &ports, ""), false),
            Some(System::None) => (self.say("reach-no-firewall", "", ""), false),
            Some(System::Unmanaged) => (self.say("reach-unmanaged", &ports, ""), true),
            Some(_) => (self.say("reach-closed", "", ""), true),
            None => (String::new(), false),
        }
    }
    /// Stop a server, then give its lease back: what the firewall let in for it alone closes behind it, and a rule
    /// another server still needs stays (ADR 0024).
    fn stop_server(&self, h: Arc<ServerHandle>) {
        let lease = h.lease();
        let keeper = self.core.firewall.clone();
        // The lease is given back as part of the work, not of what comes after it: also when the window that asked
        // has closed by then.
        let work = async move {
            h.stop().await;
            release_lease(keeper, lease).await
        };
        self.spawn(work, |ui, closed| ui.firewall_closed(closed));
    }
    /// A server that stopped by itself: its lease is given back, off this thread.
    fn close_firewall(&self, lease: Option<firewall::Lease>) {
        let work = release_lease(self.core.firewall.clone(), lease);
        self.spawn(work, |ui, closed| ui.firewall_closed(closed));
    }
    fn firewall_closed(&self, closed: bool) {
        if !closed {
            self.toast(&self.say("fw-still-open", "", ""), 1);
        }
        self.refresh_servers();
    }
    /// Close what an earlier run left open in the firewall (it ended without closing it). Asked at start, and only
    /// then (ADR 0024).
    pub fn clean_firewall(&self) {
        let keeper = self.core.firewall.clone();
        if !keeper.has_leftovers() {
            return;
        }
        self.toast(&self.say("fw-cleaning", "", ""), 0);
        let work = async move { tokio::task::spawn_blocking(move || keeper.clean_leftovers()).await.ok() };
        self.spawn(work, |ui, cleaned| {
            if !matches!(cleaned, Some(Ok(()))) {
                ui.toast(&ui.say("fw-still-open", "", ""), 1);
            }
        });
    }
    /// What the firewall does with the servers. Finding out takes a moment, so it is asked only when the page opens
    /// or the switch changes.
    pub fn check_firewall(&self) {
        use firewall::System;
        let a = self.api();
        if !a.get_server_network() {
            return;
        }
        a.set_server_firewall(self.say("fw-checking", "", "").into());
        a.set_server_firewall_fix(false);
        let keeper = self.core.firewall.clone();
        let work = move || (keeper.system(), keeper.check());
        let run = self.begin_run("firewall");
        self.spawn(async move { tokio::task::spawn_blocking(work).await.ok() }, move |ui, found| {
            if !ui.is_newest("firewall", run) {
                return;
            }
            let a = ui.api();
            let Some((system, reading)) = found else {
                a.set_server_firewall("".into());
                return;
            };
            let (word, warn) = match (system, reading) {
                (_, Some(r)) if r.public_only => ("fw-public", true),
                (_, Some(r)) if r.organisation => ("fw-organisation", true),
                (System::None, _) => ("fw-none", false),
                (System::Unmanaged, _) => ("fw-unmanaged", true),
                _ => ("fw-opens", false),
            };
            a.set_server_firewall(ui.say(word, "", "").into());
            a.set_server_firewall_fix(warn);
            a.set_server_firewall_wide(reading.is_some_and(|r| r.wide > 0));
            ui.refresh_servers();
        });
    }
    /// Take away the older rule that let other computers reach every port of Shellglow; Windows asks for an
    /// administrator's yes first.
    pub fn firewall_tidy(&self) {
        let keeper = self.core.firewall.clone();
        self.api().set_server_firewall_busy(true);
        let work = async move { tokio::task::spawn_blocking(move || keeper.remove_wide()).await.ok() };
        self.spawn(work, |ui, r| {
            ui.api().set_server_firewall_busy(false);
            match r {
                Some(Ok(())) => ui.toast(&ui.say("fw-wide-done", "", ""), 0),
                _ => ui.toast(&ui.say("fw-no", "", ""), 1),
            }
            ui.check_firewall();
        });
    }
    pub fn server_folder(&self) {
        self.spawn(crate::outside::pick_folder(), |ui, p| {
            if let Some(p) = p {
                let mut f = ui.api().get_server_form();
                f.folder = p.to_string_lossy().into_owned().into();
                ui.api().set_server_form(f);
            }
        });
    }
    pub fn server_toggle(&self, id: &str) {
        let Some((kind, _)) = setup::KINDS.iter().find(|(k, _)| k.name() == id).copied() else { return };
        if self.state.borrow().servers_starting.contains(id) {
            return;
        }
        let old = self.state.borrow_mut().servers.remove(id);
        if let Some(h) = old {
            self.stop_server(h);
            return;
        }
        let f = self.api().get_server_form();
        let guard = setup::guard(&self.core.settings);
        let wanted = setup::Wanted {
            folder: f.folder.into(),
            password: Secret::new(f.password.as_str()),
            port: f.port.into(),
            stratum: f.stratum.into(),
            writes: f.writes,
            list: f.list.into(),
            reservations: if kind == ServerKind::Dhcp {
                match self.core.dhcp_reservations() {
                    Ok(list) => list,
                    Err(e) => return self.toast_error(&e),
                }
            } else {
                Vec::new()
            },
            dhcp: setup::WantedRange {
                server: f.server.into(),
                first: f.first.into(),
                last: f.last.into(),
                mask: f.mask.into(),
                router: f.router.into(),
                dns: f.dns.into(),
                minutes: f.minutes.into(),
            },
        };
        let cfg = match setup::prepare(kind, wanted, &guard) {
            Ok(cfg) => cfg,
            Err(problem) => {
                let word = match problem {
                    setup::Problem::Folder => "no-folder",
                    setup::Problem::Port => "bad-port",
                    setup::Problem::Network => "dhcp-network",
                    setup::Problem::Address => "bad-address",
                    setup::Problem::Stratum => "bad-stratum",
                };
                return self.toast(&self.say(word, "", ""), 1);
            }
        };
        let id = id.to_string();
        let keeper = self.core.firewall.clone();
        let bind = cfg.bind;
        let shared = !bind.to_canonical().is_loopback();
        let port = cfg.port;
        if shared
            && keeper.known_system().is_some_and(firewall::System::is_managed)
            && let Some(ports) = Some(firewall::openings(kind, port)).filter(|o| !o.is_empty())
        {
            let words: Vec<String> = ports.iter().map(firewall::Opening::words).collect();
            self.toast(&self.say("fw-asking", &words.join(", "), ""), 0);
        }
        // The firewall's question can wait long for its answer: whether other computers may still connect is read
        // again at each step, never from what held when the start was asked for. The start belongs to the stretch
        // of time in which it is asked for, here and now: once other computers are turned away it stays turned
        // away (ADR 0024).
        let settings = self.core.settings.clone();
        let work =
            shellglow_core::servers::start_for_others(cfg, move || setup::guard(&settings), keeper.clone());
        self.state.borrow_mut().servers_starting.insert(id.clone());
        // Also when the window that asked has closed by then: the server listens, with its way in open.
        self.spawn_kept(work, move |ui, r| {
            ui.state.borrow_mut().servers_starting.remove(&id);
            // "Let other computers connect" may have been turned off since the start last looked, when this
            // server wasn't in the list to be stopped with the others: its lease is no longer honoured, also if
            // the switch is on again. It stops now, and only then is its lease given back.
            let guard = setup::guard(&ui.core.settings);
            let r =
                r.and_then(|h| match shellglow_core::servers::may_still_listen(&h, kind, &guard, &keeper) {
                    Ok(()) => Ok(h),
                    Err(e) => {
                        ui.stop_server(Arc::new(h));
                        Err(NotStarted::Server(e))
                    }
                });
            match r {
                Err(NotStarted::Firewall(t)) => {
                    let word = match t {
                        firewall::Trouble::SaidNo => "fw-said-no",
                        firewall::Trouble::NotAllowed => "fw-not-allowed",
                        firewall::Trouble::Failed => "fw-failed",
                    };
                    ui.toast(&ui.say(word, &ui.server_title(kind), ""), 2);
                }
                Err(NotStarted::Server(e)) => ui.toast_error(&e),
                Ok(h) => {
                    let mut events = h.subscribe();
                    let lease = h.lease();
                    ui.core.runtime.spawn(async move {
                        use tokio::sync::broadcast::error::RecvError;
                        loop {
                            let e = match events.recv().await {
                                Ok(e) => e,
                                Err(RecvError::Lagged(_)) => continue,
                                Err(RecvError::Closed) => return,
                            };
                            let text = match e {
                                ServerEvent::Client { peer, what } => format!("{peer}  {what}"),
                                ServerEvent::Warning(t) | ServerEvent::Error(t) => t,
                                ServerEvent::Reach => {
                                    let _ = slint::invoke_from_event_loop(|| {
                                        crate::ui::with_ui(|ui| ui.refresh_servers());
                                    });
                                    continue;
                                }
                                // Stopped by itself (its time was up): its lease is given back, and the firewall
                                // closes behind it. One stopped from the page has left the list already, and
                                // gives its lease back there.
                                ServerEvent::Stopped => {
                                    let id = kind.name();
                                    let _ = slint::invoke_from_event_loop(move || {
                                        crate::ui::with_ui(|ui| {
                                            if ui.state.borrow().servers.contains_key(id) {
                                                ui.close_firewall(lease);
                                            }
                                        });
                                    });
                                    continue;
                                }
                                _ => continue,
                            };
                            let _ = slint::invoke_from_event_loop(move || {
                                crate::ui::with_ui(|ui| {
                                    ui.refresh_peers();
                                    let old: String = ui.api().get_server_log().into();
                                    let keep: Vec<&str> =
                                        std::iter::once(text.as_str()).chain(old.lines()).take(12).collect();
                                    ui.api().set_server_log(keep.join("\n").into());
                                });
                            });
                        }
                    });
                    ui.state.borrow_mut().servers.insert(id, Arc::new(h));
                }
            }
            ui.refresh_servers();
        });
        // Its password is in the server now; the form lets go of it.
        let mut f = self.api().get_server_form();
        f.password = "".into();
        self.api().set_server_form(f);
    }

    // ---- AI access ----

    pub fn refresh_ai(&self) {
        let a = self.api();
        let groups = self.core.groups();
        let scope_name = |s: &Scope| match s {
            Scope::All => self.say("all-hosts", "", ""),
            Scope::Group(id) => hosts::path(Some(id), &groups),
            Scope::Host(id) => self.core.host(id).map(|h| h.label).unwrap_or_default(),
        };
        // Every host, each group, then each host on its own. The host sheet's lists are left alone: a sheet may
        // be open in another window.
        let mut sorted: Vec<&shellglow_core::model::Group> = groups.iter().collect();
        sorted.sort_by_cached_key(|g| hosts::path(Some(&g.id), &groups).to_lowercase());
        let mut scopes: Vec<Scope> = std::iter::once(Scope::All)
            .chain(sorted.into_iter().map(|g| Scope::Group(g.id.clone())))
            .collect();
        scopes.extend(self.core.hosts().into_iter().map(|h| Scope::Host(h.id)));
        a.set_scope_names(strings(scopes.iter().map(scope_name)));
        let programs = self.rule_programs();
        let mut names = vec![self.say("every-program", "", "")];
        names.extend(programs.iter().map(|(_, n)| n.clone()));
        a.set_program_names(strings(names));
        let rows = self
            .core
            .grants()
            .iter()
            .map(|g| {
                let mode = self.say(mode_word(g.mode), "", "");
                let detail = match g.programs.as_slice() {
                    [] => mode,
                    some => {
                        let who: Vec<String> = some.iter().map(|p| self.program_name(p)).collect();
                        self.say("only-for", &mode, &who.join(", "))
                    }
                };
                row(&g.id, &scope_name(&g.scope), &detail, true)
            })
            .collect();
        a.set_grants(model(rows));
        {
            let mut st = self.state.borrow_mut();
            st.ai_scopes = scopes;
            st.ai_programs =
                std::iter::once(None).chain(programs.into_iter().map(|(id, _)| Some(id))).collect();
        }
        self.refresh_standing();
        self.refresh_web();
        self.refresh_audit();
        a.set_ai_address(ai_program().to_string_lossy().into_owned().into());
        self.refresh_assistants();
        self.refresh_approvals();
    }
    /// What assistants did, of the kinds chosen, and whether the record of it is whole. Read and narrowed off the
    /// window's thread: it may be long. Only the newest answer is shown, so ticking fast never shows an older choice.
    fn refresh_audit(&self) {
        self.show_audit_filter();
        let core = self.core.clone();
        let events = audit_events(&self.state.borrow().audit_hidden);
        let work = move || {
            let gate = core.gate().ok()?;
            let list = audit_lines(gate.audit(), events);
            let closed = core.settings.bool("ai_access.enabled").then(|| gate.closed()).flatten();
            Some((list, core.audit_problem(), closed))
        };
        let run = self.begin_run("audit");
        self.spawn(
            async move { tokio::task::spawn_blocking(work).await.ok().flatten() },
            move |ui, found| {
                let Some((list, problem, closed)) = found else { return };
                if !ui.is_newest("audit", run) {
                    return;
                }
                let a = ui.api();
                a.set_audit(model(ui.audit_rows(&list)));
                if let Some(why) = problem.or(closed.map(str::to_string)) {
                    a.set_ai_state(ui.say("ai-record", &why, "").into());
                }
            },
        );
    }
    /// The AI audit log's lines, newest first, each saying what kind of entry it is.
    pub fn audit_rows(&self, list: &[shellglow_core::access::AuditEntry]) -> Vec<PlainRow> {
        list.iter()
            .map(|e| {
                let good = !matches!(e.event, Audit::Denied | Audit::Refused | Audit::Failed);
                let more = e.detail.clone().or(e.reason.clone()).unwrap_or_default();
                let kind = audit_kind(e.event).map(|(word, _)| self.say(word, "", "")).unwrap_or_default();
                PlainRow {
                    title: format!("{} {}", e.tool, e.host.clone().unwrap_or_default()).into(),
                    detail: format!("{}  {}  {kind}  {more}", date(e.time), e.client).into(),
                    on: good,
                    ..PlainRow::default()
                }
            })
            .collect()
    }
    /// Show a kind of entry in the AI audit log, or leave it out; the log is read again with that choice.
    pub fn audit_show(&self, kind: i32, on: bool) {
        let Some(kind) = usize::try_from(kind).ok().filter(|k| *k < AUDIT_KINDS.len()) else { return };
        {
            let mut st = self.state.borrow_mut();
            if on {
                st.audit_hidden.remove(&kind);
            } else {
                st.audit_hidden.insert(kind);
            }
        }
        self.refresh_audit();
    }
    /// The AI audit log's filter as its button shows it: each kind, whether it is shown, and in a few words.
    fn show_audit_filter(&self) {
        let hidden = self.state.borrow().audit_hidden.clone();
        let a = self.api();
        let names: Vec<slint::SharedString> =
            AUDIT_KINDS.iter().map(|(word, _)| self.say(word, "", "").into()).collect();
        let shown: Vec<bool> = (0..AUDIT_KINDS.len()).map(|i| !hidden.contains(&i)).collect();
        let count = shown.iter().filter(|s| **s).count();
        let summary = match count {
            0 => self.say("audit-none", "", ""),
            n if n == AUDIT_KINDS.len() => self.say("audit-all", "", ""),
            1 => shown
                .iter()
                .position(|s| *s)
                .and_then(|i| names.get(i))
                .map(ToString::to_string)
                .unwrap_or_default(),
            n => self.say("audit-some", &n.to_string(), &AUDIT_KINDS.len().to_string()),
        };
        if a.get_audit_kinds().iter().ne(names.iter().cloned()) {
            a.set_audit_kinds(model(names));
        }
        if a.get_audit_shown().iter().ne(shown.iter().copied()) {
            a.set_audit_shown(model(shown));
        }
        a.set_audit_summary(summary.into());
        a.set_audit_narrowed(!hidden.is_empty());
    }
    /// The AI programs here, and whether each is connected.
    pub fn refresh_assistants(&self) {
        self.spawn(
            async {
                tokio::task::spawn_blocking(|| {
                    let places = shellglow_core::assistants::Places::here()?;
                    Some(shellglow_core::assistants::list(&places, &ai_program()))
                })
                .await
                .ok()
                .flatten()
                .unwrap_or_default()
            },
            |ui, list| {
                let rows: Vec<AssistantRow> =
                    list.into_iter().map(|x| ui.assistant_row(x.id, x.name, x.connected)).collect();
                ui.show_assistants(rows);
            },
        );
    }
    /// One AI program's row: whether it is connected, or what is being done about that right now.
    fn assistant_row(&self, id: &str, name: &str, connected: bool) -> AssistantRow {
        let working = self.state.borrow().ai_working.get(id).cloned();
        let word = match &working {
            Some((_, cancel)) if cancel.load(Ordering::SeqCst) => "ai-undoing",
            Some((true, _)) => "ai-linking",
            Some((false, _)) => "ai-unlinking",
            // In its settings is not yet in use: it reads them when it starts.
            None if connected && self.core.program_seen(id) => "ai-linked",
            None if connected => ai_set_up_words(shellglow_core::assistants::restart(id)),
            None => "ai-unlinked",
        };
        AssistantRow {
            id: id.into(),
            title: name.into(),
            detail: self.say(word, name, "").into(),
            on: connected,
            busy: working.is_some(),
            lasting: matches!(working, Some((false, _))) && !self.core.program_allowed(Some(id)),
        }
    }
    /// Something the AI access page shows changed in the core (a program came in, the kill switch, a call on
    /// record): its rows and its record are shown again, without reading the programs' settings again.
    pub fn ai_live(&self) {
        if self.api().get_page() != "ai" {
            return;
        }
        self.mark_assistants();
        self.refresh_audit();
    }
    /// Show at once what is being worked on, without asking the programs again.
    fn mark_assistants(&self) {
        let a = self.api();
        let all = a.get_assistants().iter().chain(a.get_ai_addable().iter()).collect::<Vec<_>>();
        let rows = all.iter().map(|r| self.assistant_row(&r.id, &r.title, r.on)).collect();
        self.show_assistants(rows);
    }
    /// Connected programs on the page, and those that could be in the list for adding.
    pub(crate) fn show_assistants(&self, rows: Vec<AssistantRow>) {
        // A connected program stays shown, so it can be disconnected; one policy leaves out isn't offered.
        let (shown, addable): (Vec<_>, Vec<_>) = rows.into_iter().partition(|r| r.on || r.busy);
        let addable: Vec<_> =
            addable.into_iter().filter(|r| self.core.program_allowed(Some(&r.id))).collect();
        let keyless = self.core.program_allowed(None);
        let limited = !keyless
            || shellglow_core::assistants::names()
                .into_iter()
                .any(|(id, _)| !self.core.program_allowed(Some(id)));
        self.api().set_assistants(model(shown));
        self.api().set_ai_addable(model(addable));
        self.api().set_ai_keyless(keyless);
        self.api().set_ai_limited(limited);
    }
    /// Connect an AI program to Shellglow, or disconnect it. It takes a moment, which the button shows;
    /// pressed again meanwhile, it is taken back and the program is left as it was.
    pub fn ai_connect(&self, id: &str, on: bool) {
        let working = self.state.borrow().ai_working.get(id).cloned();
        if let Some((connecting, cancel)) = working {
            // Disconnecting a program policy leaves out can't be taken back: connecting it again is refused.
            if !connecting && !self.core.program_allowed(Some(id)) {
                return;
            }
            cancel.store(true, Ordering::SeqCst);
            return self.mark_assistants();
        }
        let program = ai_program();
        if on && !program.is_file() {
            return self.toast(&self.say("ai-missing", "", ""), 2);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.state.borrow_mut().ai_working.insert(id.to_string(), (on, cancel.clone()));
        self.mark_assistants();
        let (id, done) = (id.to_string(), id.to_string());
        let profile = self.core.profile().to_path_buf();
        let core = self.core.clone();
        self.spawn(
            async move {
                tokio::task::spawn_blocking(move || {
                    let places = shellglow_core::assistants::Places::here()
                        .ok_or_else(|| Error::NotFound("the home folder".into()))?;
                    // Connected already (connecting again gives it a new key): taking it back leaves it connected.
                    let was = shellglow_core::assistants::list(&places, &program)
                        .iter()
                        .any(|x| x.id == id && x.connected);
                    // Each program gets a key of its own, so Shellglow can tell it from the others.
                    let change = |on: bool| {
                        if on {
                            let name = shellglow_core::assistants::name(&id).unwrap_or("AI program");
                            // Settings that can't be written leave the program with the key it had.
                            core.connect_program_with(&id, name, |key| {
                                shellglow_core::assistants::connect(&places, &id, &program, &profile, key)
                            })
                        } else {
                            shellglow_core::assistants::disconnect(&places, &id)?;
                            core.forget_program(&id)
                        }
                    };
                    change(on)?;
                    // Taken back meanwhile: put as it was.
                    let end = ai_end(cancel.load(Ordering::SeqCst), was, on);
                    if end == AiEnd::Undone {
                        change(!on)?;
                    }
                    Ok(end)
                })
                .await
                .map_err(|_| Error::Cancelled)?
            },
            move |ui, r: Result<AiEnd, Error>| {
                ui.state.borrow_mut().ai_working.remove(&done);
                match r {
                    Ok(end) => {
                        // Connecting is of no use while the door is shut.
                        if end == AiEnd::Done && on && !ui.core.settings.bool("ai_access.enabled") {
                            ui.ai_toggle(true);
                        }
                        let restart = shellglow_core::assistants::restart(&done);
                        let name = shellglow_core::assistants::name(&done).unwrap_or_default();
                        ui.toast(&ui.say(ai_end_words(end, on, restart), name, ""), 0);
                    }
                    Err(e) => ui.toast_error(&e),
                }
                ui.refresh_assistants();
            },
        );
    }
    pub fn ai_copy(&self) {
        if !self.core.program_allowed(None) {
            return;
        }
        if crate::outside::set_clipboard(&format!("\"{}\"", ai_program().to_string_lossy())) {
            self.toast(&self.say("copied", "", ""), 0);
        }
    }
    pub fn refresh_approvals(&self) {
        // Asked twice a second: nothing is built while nothing is asked, or while the same requests are shown.
        let pending = self.core.approvals.pending();
        // Every window shows the questions: the banner over a tab in another window answers them too.
        let shown = slint::ComponentHandle::global::<Api>(&self.app).get_approvals();
        if pending.is_empty() && shown.row_count() == 0 {
            return;
        }
        // For a moment after the list changes nothing can be allowed: another request may have moved under the
        // pointer.
        let calm = self.approvals_at.get().is_none_or(|t| t.elapsed() > APPROVAL_SETTLE);
        let ids: Vec<i32> = pending.iter().filter_map(|p| crate::ui::small(p.id)).collect();
        let same = ids.len() == shown.row_count() && ids.iter().zip(shown.iter()).all(|(a, b)| *a == b.id);
        if same {
            return self.each_window(|a| a.set_approvals_calm(calm));
        }
        let programs = self.core.programs();
        let rows: Vec<ApprovalRow> = pending
            .into_iter()
            .filter_map(|p| Some((crate::ui::small(p.id)?, p)))
            .map(|(id, p)| ApprovalRow {
                id,
                stand: p.standing.is_some(),
                // Only what it said of itself: the program's own name is beside it.
                who: p.told.into(),
                program: p
                    .program
                    .and_then(|id| programs.iter().find(|k| k.id == id).map(|k| k.name.clone()))
                    .unwrap_or_default()
                    .into(),
                what: p.what.into(),
                why: p.why.into(),
                // A host that can't be found (gone meanwhile) shows as none, never as its inner id.
                host: p.host.and_then(|h| self.core.host(&h)).map(|h| h.label).unwrap_or_default().into(),
            })
            .collect();
        self.notice_new(&rows);
        let rows = model(rows);
        self.approvals_at.set(Some(std::time::Instant::now()));
        self.each_window(|a| {
            a.set_approvals(rows.clone());
            a.set_approvals_calm(false);
        });
    }
    pub fn approve(&self, id: i32, yes: bool) {
        self.refresh_approvals();
        if yes && !self.api().get_approvals_calm() {
            return;
        }
        if let Some(id) = crate::ui::big(id) {
            self.core.approvals.answer(id, yes);
        }
        self.refresh_approvals();
    }
    pub fn ai_toggle(&self, on: bool) {
        match self.core.set_ai(on) {
            Ok(()) => crate::start_ai(self),
            Err(e) => self.toast_error(&e),
        }
        self.dress();
        self.refresh_ai();
    }
    pub fn ai_kill(&self) {
        if let Err(e) = self.core.stop_ai() {
            self.toast_error(&e);
        }
        self.dress();
        self.refresh_ai();
    }
    pub fn grant_add(&self, scope: i32, mode: i32, program: i32) {
        let (scope, program) = {
            let st = self.state.borrow();
            let scope = st.ai_scopes.get(scope.max(0) as usize).cloned().unwrap_or_default();
            (scope, st.ai_programs.get(program.max(0) as usize).cloned().flatten())
        };
        let g = Grant {
            id: shellglow_core::model::new_id(),
            programs: program.into_iter().collect(),
            scope,
            tools: Tool::ALL.into_iter().collect(),
            mode: match mode {
                0 => Mode::Read,
                2 => Mode::AskOnce,
                3 => Mode::Allow,
                _ => Mode::Ask,
            },
            ..Grant::default()
        };
        // The same rule twice changes nothing but the list's length.
        let bare = |g: &Grant| Grant { id: Default::default(), ..g.clone() };
        if self.core.grants().iter().any(|o| bare(o) == bare(&g)) {
            return self.toast(&self.say("rule-same", "", ""), 0);
        }
        if g.mode != Mode::Allow {
            return self.grant_keep(g);
        }
        // Acting without asking is the one rule worth a second look.
        self.prompt(
            &self.say("allow-rule-title", "", ""),
            &self.say("allow-rule-note", "", ""),
            None,
            &self.say("allow-rule-yes", "", ""),
            true,
            Box::new(move |ui, yes, _| {
                if yes {
                    ui.grant_keep(g);
                }
            }),
        );
    }
    fn grant_keep(&self, g: Grant) {
        let mut all = self.core.grants();
        all.push(g);
        if let Err(e) = self.core.set_grants(all) {
            self.toast_error(&e);
        }
        self.refresh_ai();
    }
    pub fn grant_remove(&self, id: &str) {
        let mut all = self.core.grants();
        let gone: Vec<Grant> = all.iter().filter(|g| g.id == id).cloned().collect();
        all.retain(|g| g.id != id);
        match self.core.set_grants(all) {
            Ok(()) if !gone.is_empty() => {
                // Rules are settings, outside the history of changes: the rule itself is kept for Undo.
                let mut st = self.state.borrow_mut();
                st.grants_gone.extend(gone);
                let extra = st.grants_gone.len().saturating_sub(8);
                st.grants_gone.drain(..extra);
                drop(st);
                self.toast_with(
                    &self.say("rule-removed", "", ""),
                    0,
                    &self.say("undo", "", ""),
                    &format!("grant:{id}"),
                );
            }
            Ok(()) => {}
            Err(e) => self.toast_error(&e),
        }
        self.refresh_ai();
    }
    /// Put back a rule removed a moment ago.
    pub fn grant_back(&self, id: &str) {
        let back = {
            let mut st = self.state.borrow_mut();
            let at = st.grants_gone.iter().position(|g| g.id == id);
            at.map(|i| st.grants_gone.remove(i))
        };
        let Some(g) = back else { return };
        if self.core.grants().iter().any(|o| o.id == g.id) {
            return;
        }
        self.grant_keep(g);
        self.toast(&self.say("undone", "", ""), 0);
    }
    /// The programs a rule can be for: every one Shellglow knows how to connect, and assistants on the web.
    fn rule_programs(&self) -> Vec<(String, String)> {
        let mut all: Vec<(String, String)> = shellglow_core::assistants::names()
            .into_iter()
            .map(|(id, name)| (id.to_string(), name.to_string()))
            .collect();
        all.push((WEB.to_string(), self.say("web-name", "", "")));
        all
    }
    fn program_name(&self, id: &str) -> String {
        if id == WEB {
            return self.say("web-name", "", "");
        }
        let known = shellglow_core::assistants::name(id).map(str::to_string);
        known
            .or_else(|| self.core.programs().into_iter().find(|p| p.id == id).map(|p| p.name))
            .unwrap_or_else(|| id.into())
    }
    /// Commands allowed for good, each of which can be taken back.
    fn refresh_standing(&self) {
        let rows = self
            .core
            .standing()
            .into_iter()
            .map(|s| {
                let host = self.core.host(&s.host).map(|h| h.label).unwrap_or(s.host.clone());
                let who = match &s.program {
                    Some(p) => self.program_name(p),
                    None => self.say("keyless", "", ""),
                };
                row(&s.id, &s.command, &self.say("stand-detail", &host, &who), true)
            })
            .collect();
        self.api().set_standing(model(rows));
    }
    pub fn standing_remove(&self, id: &str) {
        if let Err(e) = self.core.remove_standing(id) {
            self.toast_error(&e);
        }
        self.refresh_ai();
    }
    /// "Always allow" on a question: the same command, on the same host, from the same program, is allowed from
    /// now on without asking, and this one is allowed too.
    pub fn approve_always(&self, id: i32) {
        self.refresh_approvals();
        if !self.api().get_approvals_calm() {
            return;
        }
        let Some(id) = crate::ui::big(id) else { return };
        match self.core.allow_always(id) {
            Ok(()) => {
                self.core.approvals.answer(id, true);
                self.toast(&self.say("always-done", "", ""), 0);
            }
            Err(e) => self.toast_error(&e),
        }
        self.refresh_approvals();
        self.refresh_ai();
    }
    /// A notification for each new question, when no Shellglow window is in front.
    fn notice_new(&self, rows: &[ApprovalRow]) {
        let fresh: Vec<&ApprovalRow> = {
            let mut st = self.state.borrow_mut();
            let fresh = rows.iter().filter(|r| !st.noticed.contains(&r.id)).collect();
            st.noticed = rows.iter().map(|r| r.id).collect();
            fresh
        };
        let away = self.focused_win.get().is_none();
        if !away || !self.core.settings.bool("notices.ai_questions") || self.core.secrets.is_locked() {
            return;
        }
        // One at a time is enough to bring the person back; the rest are on the page. What is asked stays
        // out of the notice: notices can be read on the lock screen and are kept by the system.
        if let Some(r) = fresh.first() {
            let (title, body) = self.notice_words(r);
            crate::notice::question(&title, &body, &self.say("notice-open", "", ""));
        }
    }
    /// What a notification about a question says: which AI program asks, and on which saved host. Never what it
    /// wants to run.
    pub fn notice_words(&self, r: &ApprovalRow) -> (String, String) {
        // A notice shows outside Shellglow, where a name a program gave itself could pass for anything: only the
        // name Shellglow knows it by, by its key.
        let who = if r.program.trim().is_empty() {
            self.say("ask-notice-someone", "", "")
        } else {
            r.program.to_string()
        };
        let title = self.say("ask-notice-title", &who, "");
        let body = match r.host.trim() {
            "" => self.say("ask-notice-body", &who, ""),
            host => self.say("ask-notice-on", &who, host),
        };
        (title, body)
    }

    // ---- assistants on the web ----

    /// What the web line on the AI page says.
    pub fn refresh_web(&self) {
        let a = self.api();
        let web = self.web.borrow();
        a.set_web_on(web.is_some());
        a.set_web_can_tunnel(self.can_tunnel());
        let Some(w) = web.as_ref() else { return a.set_web_state("".into()) };
        a.set_web_tunnel_up(w.tunnel.is_some());
        let state = if a.get_web_busy() {
            self.say("web-tunneling", "", "")
        } else if let Some(t) = &w.tunnel {
            // The key stays out of sight; Copy address gives all of it.
            self.say("web-public", &format!("{}/mcp/…", t.origin), "")
        } else if a.get_web_can_tunnel() {
            self.say("web-local", "", "")
        } else {
            self.say("web-own", &w.door.port().to_string(), "")
        };
        a.set_web_state(state.into());
    }
    /// Let assistants on the web in, or stop them. Each time it is turned on, the address gets a new key, so an
    /// address given out earlier stops working.
    pub fn web_toggle(&self, on: bool) {
        if !on {
            self.begin_run("web");
            self.web.borrow_mut().take();
            if let Err(e) = self.core.forget_program(WEB) {
                self.toast_error(&e);
            }
            self.api().set_web_busy(false);
            return self.refresh_ai();
        }
        if !self.core.settings.bool("ai_access.web_allowed") {
            return self.toast(&self.say("web-policy", "", ""), 1);
        }
        if self.web.borrow().is_some() || self.api().get_web_busy() {
            return;
        }
        let gate = match self.core.gate() {
            Ok(g) => g,
            Err(e) => return self.toast_error(&e),
        };
        let key = match self.core.connect_program(WEB, &self.say("web-name", "", "")) {
            Ok(k) => k,
            Err(e) => return self.toast_error(&e),
        };
        let port = u16::try_from(self.core.settings.int("ai_web.port")).unwrap_or(0);
        self.api().set_web_busy(true);
        // Turned off while it was opening, the door is closed again at once.
        let run = self.begin_run("web");
        self.spawn(shellglow_mcp::WebDoor::start(gate, port, key), move |ui, r| {
            if !ui.is_newest("web", run) {
                return;
            }
            ui.api().set_web_busy(false);
            match r {
                Ok(door) => {
                    *ui.web.borrow_mut() = Some(crate::ui::Web { door, tunnel: None });
                    if !ui.core.settings.bool("ai_access.enabled") {
                        ui.ai_toggle(true);
                    }
                    if ui.api().get_web_can_tunnel() {
                        ui.web_tunnel();
                    }
                }
                Err(e) => {
                    let _ = ui.core.forget_program(WEB);
                    let text = match e {
                        shellglow_mcp::EndpointError::InUse => ui.say("web-in-use", &port.to_string(), ""),
                        e => ui.say("fail", &e.to_string(), ""),
                    };
                    ui.toast(&text, 2);
                }
            }
            ui.refresh_ai();
        });
    }
    /// Whether cloudflared is on this computer. Looking walks every folder on the path, so the answer is kept for
    /// half a minute: one installed meanwhile still shows up soon after.
    fn can_tunnel(&self) -> bool {
        let now = std::time::Instant::now();
        if let Some((when, found)) = self.tunnel_seen.get()
            && now.duration_since(when) < std::time::Duration::from_secs(30)
        {
            return found;
        }
        let found = shellglow_core::reach::cloudflared().is_some();
        self.tunnel_seen.set(Some((now, found)));
        found
    }
    /// Open a quick tunnel with the person's own cloudflared.
    pub fn web_tunnel(&self) {
        let port = match self.web.borrow().as_ref() {
            Some(w) if w.tunnel.is_none() => w.door.port(),
            _ => return,
        };
        // Turned off meanwhile, this tunnel would lead nowhere.
        let run = self.begin_run("web");
        let Some(program) = shellglow_core::reach::cloudflared() else { return };
        self.api().set_web_busy(true);
        self.refresh_web();
        self.spawn(async move { shellglow_core::reach::open(&program, port).await }, move |ui, r| {
            ui.api().set_web_busy(false);
            match r {
                // Only when it is still the same door: turned off and on meanwhile, this tunnel leads nowhere.
                Ok(t) => match ui.web.borrow_mut().as_mut() {
                    Some(w) if ui.is_newest("web", run) && w.tunnel.is_none() => w.tunnel = Some(t),
                    _ => {}
                },
                Err(e) => ui.toast(&ui.say("web-no-tunnel", &e.to_string(), ""), 2),
            }
            ui.refresh_web();
        });
    }
    /// The whole address, key included, for the assistant's connector settings.
    pub fn web_copy(&self) {
        let address = match self.web.borrow().as_ref() {
            Some(w) => match &w.tunnel {
                Some(t) => w.door.address_on(&t.origin),
                None => w.door.local_address(),
            },
            None => return,
        };
        if crate::outside::set_secret_clipboard(&address, std::time::Duration::from_secs(60)) {
            self.toast(&self.say("copied-for-a-minute", "", ""), 0);
        }
    }

    // ---- settings ----

    /// Ask for what a password manager needs to sign in: Passbolt and Bitwarden are given an account; KeePassXC
    /// is asked at once, and asks the person itself, in its own window.
    pub(crate) fn manager_ask(&self, id: &str) {
        let a = self.api();
        // Never behind the lock screen, where it would take the keyboard from it, nor over another question.
        let busy = [
            a.get_locked(),
            a.get_asking(),
            a.get_picker_open(),
            a.get_ai_add_open(),
            a.get_prompt_open(),
            a.get_update_open(),
            a.get_paste_open(),
            a.get_menu_open(),
            a.get_reservations_open(),
            a.get_sheet_open(),
            a.get_palette_open(),
            a.get_import_step() > 0,
            // Its first field would take what is being typed in a terminal.
            self.typed_at.get().is_some_and(|t| t.elapsed() < crate::ui::TYPED),
            // The two share what says they are connecting: one at a time.
            a.get_passbolt_open(),
            a.get_bitwarden_open(),
        ];
        if busy.into_iter().any(|b| b) {
            // Asked once that closes (not for the other one, which is open already).
            let open_already =
                (id == "passbolt" && a.get_passbolt_open()) || (id == "bitwarden" && a.get_bitwarden_open());
            self.state.borrow_mut().manager_waiting = (!open_already).then(|| id.to_string());
            return;
        }
        self.state.borrow_mut().manager_waiting = None;
        a.set_manager_problem("".into());
        match id {
            "passbolt" => {
                let address = self.core.passbolt_address();
                if !address.is_empty() {
                    a.set_passbolt_cloud(address.starts_with("https://cloud.passbolt.com"));
                }
                a.set_passbolt_address(address.into());
                a.set_passbolt_address_fixed(self.core.passbolt_address_fixed());
                a.set_passbolt_key("".into());
                a.set_passbolt_key_problem("".into());
                a.set_passbolt_open(true);
            }
            "bitwarden" => {
                // Not installed: said at once, before anything is typed for nothing.
                let missing = self
                    .state
                    .borrow()
                    .managers_said
                    .iter()
                    .any(|(i, s)| *i == "bitwarden" && *s == Some(ProviderStatus::NotInstalled));
                if missing {
                    a.set_manager_problem(self.say("manager-missing", "bw", "").into());
                }
                a.set_bitwarden_open(true);
                // Opened where the account kept is, read off this thread: changing account mustn't quietly
                // move it to another server.
                let (at, address) = (a.get_bitwarden_where(), a.get_bitwarden_address());
                let core = self.core.clone();
                self.spawn(
                    async move {
                        tokio::task::spawn_blocking(move || core.bitwarden_server()).await.ok().flatten()
                    },
                    move |ui, server| {
                        if let Some(server) = server {
                            ui.bitwarden_place(&server, at, &address);
                        }
                    },
                );
            }
            "keepassxc" => self.keepassxc_connect(),
            "protonpass" => self.pass_install_open(),
            _ => {}
        }
    }
    /// Whether Shellglow may run Proton's installer, when asked: the organisation allows it, and allows a terminal
    /// on this computer to run it in.
    pub(crate) fn pass_install_allowed(&self) -> bool {
        self.core.settings.bool("secrets.allow_installers")
            && self.core.allowed(shellglow_core::model::Protocol::Shell).is_ok()
    }
    /// Show where to get Proton Pass's program, Proton's command for this computer, and (when allowed) the offer to
    /// run it.
    pub(crate) fn pass_install_open(&self) {
        let a = self.api();
        a.set_pass_install_command(
            shellglow_core::secrets::installer::pass_cli_command(cfg!(windows)).into(),
        );
        a.set_pass_install_can(self.pass_install_allowed());
        a.set_pass_install_note("".into());
        a.set_pass_install_open(true);
    }
    /// What Proton Pass said about itself came in: missing just after it was turned on, the dialog offers its
    /// program; found while the dialog is open, the dialog closes and says so.
    pub(crate) fn pass_install_learnt(&self) {
        let offer = std::mem::take(&mut self.state.borrow_mut().pass_offer);
        let said = {
            let st = self.state.borrow();
            st.managers_said.iter().find(|(i, _)| *i == "proton_pass").and_then(|(_, s)| s.clone())
        };
        let a = self.api();
        match said {
            Some(ProviderStatus::NotInstalled) if a.get_pass_install_open() => {
                a.set_pass_install_note(self.say("pass-install-missing", "", "").into());
            }
            Some(ProviderStatus::NotInstalled) if offer => self.pass_install_open(),
            Some(ProviderStatus::NotInstalled) => {}
            // Found (signed in or not): nothing left to install.
            Some(_) if a.get_pass_install_open() => {
                a.set_pass_install_open(false);
                self.toast(&self.say("pass-install-found", "", ""), 0);
            }
            Some(_) => {}
            // Turned off, or no longer allowed, meanwhile.
            None => a.set_pass_install_open(false),
        }
    }
    /// Ask Proton Pass again how it is (after an install).
    fn pass_install_check(&self) {
        self.state.borrow_mut().managers_recheck.insert("proton_pass");
        self.ask_manager("proton_pass");
    }
    /// A button of the install dialog.
    pub fn pass_install_do(self: &Rc<Self>, what: &str) {
        use shellglow_core::secrets::installer;
        let command = installer::pass_cli_command(cfg!(windows));
        match what {
            "page" => {
                if let Err(e) = crate::outside::open_link(installer::PASS_CLI_PAGE) {
                    self.toast_error(&e);
                }
            }
            "copy" => self.copy(command),
            "check" => {
                self.api().set_pass_install_note(self.say("pass-install-checking", "", "").into());
                self.pass_install_check();
            }
            "install" if self.pass_install_allowed() => self.pass_install_confirm(),
            "close" => self.api().set_pass_install_open(false),
            _ => {}
        }
    }
    /// Said plainly before anything runs: it downloads Proton's installer from proton.me and runs it, in a tab.
    fn pass_install_confirm(&self) {
        let (t, n, y) = (
            self.say("pass-install-ask", "", ""),
            self.say("pass-install-ask-note", "", ""),
            self.say("pass-install-yes", "", ""),
        );
        self.prompt(
            &t,
            &n,
            None,
            &y,
            false,
            Box::new(|ui, yes, _| {
                if yes {
                    ui.pass_install_run();
                }
            }),
        );
    }
    /// The terminal tab that runs Proton's command, or None when there is nothing to run it in.
    pub(crate) fn pass_install_program(&self) -> Option<shellglow_core::session::local::Program> {
        let folder = std::env::temp_dir().to_string_lossy().into_owned();
        shellglow_core::secrets::installer::pass_cli_install(cfg!(windows), &self.core.shells(), &folder)
    }
    /// Run Proton's command in a new terminal tab, and ask Proton Pass again once it ends.
    fn pass_install_run(self: &Rc<Self>) {
        if !self.pass_install_allowed() {
            return;
        }
        let Some(p) = self.pass_install_program() else {
            return self.toast(&self.say("pass-install-no-shell", "", ""), 2);
        };
        let s = match self.core.open_program(p, (100, 30)) {
            Ok(s) => s,
            Err(e) => return self.toast_error(&e),
        };
        let a = self.api();
        a.set_pass_install_open(false);
        self.show_session(&s);
        // Waited for off this thread: polled once a second, until the tab's program ends or the tab is closed.
        self.attempt(
            async move {
                let ended = async {
                    while !s.is_closed() && !matches!(s.state(), shellglow_core::live::State::Ended(_)) {
                        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                    }
                };
                // An installer still running after half an hour is left to say for itself.
                let _ = tokio::time::timeout(std::time::Duration::from_secs(30 * 60), ended).await;
                Ok(())
            },
            |ui, ()| {
                // Shown again while it is asked: found, it closes and says so; still missing, it says that.
                ui.state.borrow_mut().pass_offer = false;
                ui.pass_install_open();
                ui.api().set_pass_install_note(ui.say("pass-install-checking", "", "").into());
                ui.pass_install_check();
            },
        );
    }
    /// Connect KeePassXC: it shows its own window asking whether Shellglow may read its logins, and names the
    /// connection. Nothing is typed here. Waited for off this thread; pressing Connect again takes it back.
    fn keepassxc_connect(&self) {
        if self.api().get_manager_busy() {
            return;
        }
        let (run, cancel) = self.manager_begin("keepassxc");
        let core = self.core.clone();
        let work = move || core.keepassxc_connect(&|| cancel.load(Ordering::SeqCst));
        self.spawn(
            async move { tokio::task::spawn_blocking(work).await.map_err(|_| Error::Cancelled)? },
            move |ui, r| ui.manager_done("keepassxc", run, r),
        );
    }
    /// Show the Bitwarden dialog at the server its account is on, unless it was closed, or the person chose
    /// another place, since it opened (at `at`, `address`).
    pub(crate) fn bitwarden_place(&self, server: &str, at: i32, address: &str) {
        let a = self.api();
        let untouched = a.get_bitwarden_open()
            && !a.get_manager_busy()
            && a.get_bitwarden_where() == at
            && a.get_bitwarden_address() == address;
        if !untouched {
            return;
        }
        match server {
            "https://vault.bitwarden.com" => a.set_bitwarden_where(0),
            "https://vault.bitwarden.eu" => a.set_bitwarden_where(1),
            _ => {
                a.set_bitwarden_address(server.into());
                a.set_bitwarden_where(2);
            }
        }
    }
    /// The button beside a setting's switch was pressed.
    pub fn setting_action(self: &Rc<Self>, key: &str) {
        if let Some(id) = key.strip_prefix("manager:") {
            self.manager_ask(id);
        } else if let Some(what) = key.strip_prefix("vault:") {
            self.vault_action(what);
        } else if key == "hosts:import" {
            self.import_open();
        } else if key == "hosts:export" {
            self.export_file();
        } else if key == "history:clear" {
            match self.core.clear_history() {
                Ok(()) => self.toast(&self.say("history-cleared", "", ""), 0),
                Err(e) => self.toast_error(&e),
            }
        } else {
            self.assist_action(key);
        }
    }
    /// A manager starts being connected. An earlier try that is still on its way is taken back.
    pub(crate) fn manager_begin(&self, id: &'static str) -> (u32, Arc<AtomicBool>) {
        let cancel = Arc::new(AtomicBool::new(false));
        let old = {
            let mut st = self.state.borrow_mut();
            st.manager_off.remove(id);
            st.connecting_since = Some(std::time::Instant::now());
            st.connecting.replace((id, cancel.clone()))
        };
        if let Some((_, old)) = old {
            old.store(true, Ordering::SeqCst);
        }
        let a = self.api();
        a.set_manager_problem("".into());
        a.set_manager_busy(true);
        (self.begin_run("manager"), cancel)
    }
    /// Connect Passbolt with the address, the file that holds the account's key, and the key's passphrase.
    /// Shellglow signs in to the server with them off this thread; the dialog says plainly how it went.
    pub fn passbolt_connect(&self, address: &str, key_file: &str, passphrase: &str) {
        if self.api().get_manager_busy() {
            return;
        }
        let (address, key_file) = (address.trim().to_string(), key_file.trim().to_string());
        if !address.starts_with("https://") || key_file.is_empty() || passphrase.is_empty() {
            return self.api().set_manager_problem(self.say("passbolt-check", "", "").into());
        }
        let passphrase = Secret::new(passphrase);
        let (run, cancel) = self.manager_begin("passbolt");
        let core = self.core.clone();
        let work = move || {
            let key = shellglow_core::secrets::key_file(std::path::Path::new(&key_file))?;
            let account = PassboltAccount { address, key, passphrase };
            core.passbolt_connect(&account, &|| cancel.load(Ordering::SeqCst))
        };
        self.spawn(
            async move { tokio::task::spawn_blocking(work).await.map_err(|_| Error::Cancelled)? },
            move |ui, r| ui.manager_done("passbolt", run, r),
        );
    }
    /// Connect Bitwarden: its cloud in the US (0) or the EU (1), or a server of one's own at `address`.
    pub fn bitwarden_connect(
        &self,
        at: i32,
        address: &str,
        client_id: &str,
        client_secret: &str,
        password: &str,
    ) {
        if self.api().get_manager_busy() {
            return;
        }
        let server = match at {
            0 => "https://vault.bitwarden.com".to_string(),
            1 => "https://vault.bitwarden.eu".to_string(),
            _ => address.trim().to_string(),
        };
        let (client_id, client_secret) = (client_id.trim(), client_secret.trim());
        let given = !client_id.is_empty() && !client_secret.is_empty() && !password.is_empty();
        if !given || !server.starts_with("https://") {
            return self.api().set_manager_problem(self.say("bitwarden-check", "", "").into());
        }
        let account = BitwardenAccount {
            client_id: Secret::new(client_id),
            client_secret: Secret::new(client_secret),
            password: Secret::new(password),
        };
        let (run, cancel) = self.manager_begin("bitwarden");
        let core = self.core.clone();
        let work = move || core.bitwarden_connect(&server, &account, &|| cancel.load(Ordering::SeqCst));
        self.spawn(
            async move { tokio::task::spawn_blocking(work).await.map_err(|_| Error::Cancelled)? },
            move |ui, r| ui.manager_done("bitwarden", run, r),
        );
    }
    /// Turn a password manager on or off: at once, or after a connect on its way, which may take a while to
    /// give up, waited for off this thread. Changed again meanwhile, only how it should end is applied after.
    fn manager_apply(&self, id: &'static str, on: bool) {
        if !on {
            let mut st = self.state.borrow_mut();
            if st.manager_waiting.as_deref() == Some(id) {
                st.manager_waiting = None;
            }
        }
        let waiting =
            self.state.borrow_mut().manager_pending.get_mut(id).map(|wanted| *wanted = on).is_some();
        if waiting {
            // Shown as wanted at once, saying it waits; done once the change before it is.
            return self.refresh_settings();
        }
        if let Some(done) = self.core.set_manager_now(id, on) {
            if !on && done.is_ok() {
                // What it kept to sign in is forgotten off this thread: that may mean asking its program.
                let core = self.core.clone();
                self.attempt(
                    async move {
                        tokio::task::spawn_blocking(move || core.forget_if_off(id))
                            .await
                            .map_err(|_| Error::Cancelled)?
                    },
                    |_, ()| {},
                );
            }
            return self.manager_set(id, on, done);
        }
        self.state.borrow_mut().manager_pending.insert(id, on);
        self.refresh_settings();
        let core = self.core.clone();
        self.spawn(
            async move {
                tokio::task::spawn_blocking(move || core.set_manager(id, on))
                    .await
                    .map_err(|_| Error::Cancelled)?
            },
            move |ui, done| {
                let wanted = ui.state.borrow_mut().manager_pending.remove(id);
                match wanted {
                    Some(wanted) if wanted != on => ui.manager_apply(id, wanted),
                    _ => ui.manager_set(id, on, done),
                }
            },
        );
    }
    /// What turning a password manager on or off came to.
    fn manager_set(&self, id: &str, on: bool, done: Result<(), Error>) {
        if done.is_ok() {
            self.manager_changed(id, on);
        }
        match done {
            // Passbolt and Bitwarden need to know who you are, KeePassXC to allow Shellglow: asked at once.
            Ok(()) if on && matches!(id, "passbolt" | "bitwarden" | "keepassxc") => self.manager_ask(id),
            // Its program missing is offered to be installed once it is known to be (ADR 0025 §A2).
            Ok(()) if on && id == "protonpass" => self.state.borrow_mut().pass_offer = true,
            Ok(()) => {
                // Turned off: its dialog no longer waits to open.
                let mut st = self.state.borrow_mut();
                if st.manager_waiting.as_deref() == Some(id) {
                    st.manager_waiting = None;
                }
            }
            Err(e) => self.toast_error(&e),
        }
        self.refresh_settings();
    }
    /// Take back the connecting that is on its way. Nothing it did is kept, unless it had already finished.
    /// The busy Connect button pressed again: taken back, but not by what comes just after it was pressed
    /// to start (a double-click's second click, a key held down).
    pub fn manager_take_back(&self) {
        let just = self
            .state
            .borrow()
            .connecting_since
            .is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(600));
        if !just {
            self.manager_cancel();
        }
    }
    pub fn manager_cancel(&self) {
        let connecting = self.state.borrow_mut().connecting.take();
        if let Some((_, cancel)) = connecting {
            cancel.store(true, Ordering::SeqCst);
            self.begin_run("manager");
        }
        self.api().set_manager_busy(false);
    }
    /// The same, only if it is this manager that is being connected.
    fn manager_cancel_of(&self, id: &str) {
        let mine = self.state.borrow().connecting.as_ref().is_some_and(|(c, _)| *c == id);
        if mine {
            self.manager_cancel();
        }
    }
    pub(crate) fn manager_done(&self, id: &'static str, run: u32, r: Result<ProviderStatus, Error>) {
        let shown = |ui: &Self| {
            if ui.api().get_page() == "settings" {
                ui.refresh_settings();
            }
        };
        if !self.is_newest("manager", run) {
            // Taken back while it worked. Each manager asks whether it was, last thing before keeping the
            // account: one that is Ready all the same had kept it before being taken back. That is said, not
            // undone, which would lose the account kept before it too. A later try on its way says for itself,
            // and turning the manager off forgot what it kept.
            let later = {
                let st = self.state.borrow();
                st.connecting.as_ref().is_some_and(|(c, _)| *c == id)
                    || st.manager_off.contains(id)
                    || st.manager_kept.get(id).is_some_and(|k| k.wrapping_sub(run) < u32::MAX / 2)
            };
            if matches!(r, Ok(ProviderStatus::Ready))
                && !later
                && let Some(m) = MANAGERS.iter().find(|m| m.0 == id)
            {
                self.state.borrow_mut().manager_kept.insert(id, run);
                self.manager_known(id, ProviderStatus::Ready);
                self.toast(&self.say("manager-connected", m.2, ""), 0);
                shown(self);
            }
            return;
        }
        self.state.borrow_mut().connecting = None;
        let a = self.api();
        a.set_manager_busy(false);
        let Some(m) = MANAGERS.iter().find(|m| m.0 == id) else { return };
        // A try that failed may have changed what it had: asked again, its last state shown meanwhile.
        if r.as_ref().is_err_and(|e| !matches!(e, Error::Cancelled)) {
            self.state.borrow_mut().managers_recheck.insert(m.1);
        }
        match r {
            Ok(ProviderStatus::Ready) => {
                self.state.borrow_mut().manager_kept.insert(id, run);
                self.manager_known(id, ProviderStatus::Ready);
                a.set_passbolt_open(false);
                a.set_bitwarden_open(false);
                self.toast(&self.say("manager-connected", m.2, ""), 0);
                // A connection's question held back while the dialog was open.
                self.show_question();
            }
            // KeePassXC has no dialog here to say it in.
            Ok(s) if id == "keepassxc" => {
                self.toast(&self.manager_state(m, &s).1, 2);
                self.manager_known(id, s);
            }
            Ok(s) => {
                a.set_manager_problem(self.manager_state(m, &s).1.into());
                self.manager_known(id, s);
            }
            Err(Error::Cancelled) => {}
            Err(e) if id == "keepassxc" => self.toast_error(&e),
            Err(e @ Error::Invalid(_)) if id == "passbolt" && self.key_problem(&e) != self.explain(&e) => {
                a.set_passbolt_key_problem(self.key_problem(&e).into());
            }
            Err(e) => a.set_manager_problem(self.explain(&e).into()),
        }
        shown(self);
    }
    pub fn passbolt_key(&self) {
        self.spawn(crate::outside::pick_kind("Passbolt", &["asc", "txt", "key"]), |ui, p| {
            if let Some(p) = p
                && ui.api().get_passbolt_open()
                && !ui.is_locked()
            {
                ui.api().set_passbolt_key(p.to_string_lossy().into_owned().into());
                ui.passbolt_key_check(p);
            }
        });
    }
    /// Whether the chosen file holds a private key, said beside it at once. Only looked at: what it holds is
    /// dropped (wiped) straight away, and read again when Connect is pressed.
    pub fn passbolt_key_check(&self, path: std::path::PathBuf) {
        self.api().set_passbolt_key_problem("".into());
        let run = self.begin_run("passbolt-key");
        let checked = path.to_string_lossy().into_owned();
        let work = move || shellglow_core::secrets::key_file(&path).map(drop);
        self.spawn(
            async move { tokio::task::spawn_blocking(work).await.map_err(|_| Error::Cancelled)? },
            move |ui, r: Result<(), Error>| {
                // Said only beside the file it is about: not after the field was changed or the dialog closed.
                let a = ui.api();
                if ui.is_newest("passbolt-key", run)
                    && a.get_passbolt_open()
                    && a.get_passbolt_key().as_str() == checked
                    && let Err(e) = r
                {
                    ui.api().set_passbolt_key_problem(ui.key_problem(&e).into());
                }
            },
        );
    }
    pub(crate) fn key_problem(&self, e: &Error) -> String {
        match e {
            Error::Invalid(m) if m == shellglow_core::secrets::external::NO_KEY => {
                self.say("passbolt-not-key", "", "")
            }
            e => self.explain(e),
        }
    }

    /// Settings' pages by their ids, in the menu's order (ADR 0033 §1).
    fn setting_pages(&self) -> Vec<String> {
        crate::nav::pages().map(|p| p.id.to_string()).collect()
    }
    /// A word of Settings' menu in the person's language: its own words, else the schema's.
    pub(crate) fn nav_word(&self, text: &str) -> String {
        let w: String =
            slint::ComponentHandle::global::<crate::NavWords>(&self.app).invoke_say(text.into()).into();
        if w == text { self.setting_word(text) } else { w }
    }
    /// The menu's lines: each group's heading, which is only words, and its pages by their numbers.
    fn setting_nav(&self) -> Vec<crate::SettingNavRow> {
        crate::nav::lines()
            .into_iter()
            .map(|l| match l {
                crate::nav::Line::Heading(g) => {
                    crate::SettingNavRow { heading: true, label: self.nav_word(g.label).into(), page: -1 }
                }
                crate::nav::Line::Page(n, p) => crate::SettingNavRow {
                    heading: false,
                    label: self.nav_word(p.label).into(),
                    page: i32::try_from(n).unwrap_or(-1),
                },
            })
            .collect()
    }
    pub(crate) fn visible_settings<'a>(
        &'a self,
        category: Option<&'a str>,
    ) -> impl Iterator<Item = &'static shellglow_policy::Setting> + 'a {
        Schema::embedded()
            .settings()
            .iter()
            .filter(move |s| s.show && category.is_none_or(|cat| s.category == cat))
            // Its switch is on the Highlighting page, with its profiles.
            .filter(|s| s.key != shellglow_core::terminal::highlight::profiles::ON)
            // Only what means something here (the tray is Windows-only).
            .filter(|s| s.supports(shellglow_policy::Platform::current()))
            // A setting that only means something with another one comes and goes with it.
            .filter(|s| s.needs.as_deref().is_none_or(|k| self.core.settings.get(k).value.is_on()))
    }
    pub fn refresh_settings(&self) {
        let a = self.api();
        a.set_setting_target("".into());
        let cats = self.setting_pages();
        let at = a.get_setting_group().max(0) as usize;
        let cat = cats.get(at).cloned().unwrap_or_default();
        let managers = cat == crate::nav::MANAGERS;
        let about = cat == crate::nav::ABOUT;
        let shortcuts = cat == crate::nav::SHORTCUTS;
        a.set_about_shown(about);
        a.set_shortcuts_shown(shortcuts);
        let highlighting = cat == crate::nav::HIGHLIGHTING && a.get_page() == "settings";
        self.highlight_page(highlighting);
        if !shortcuts {
            self.shortcut_cancel();
        }
        a.set_about_version(format!("{}  ·  GPL-3.0", env!("CARGO_PKG_VERSION")).into());
        a.set_about_link(env!("CARGO_PKG_REPOSITORY").into());
        if !about {
            a.set_policies_open(false);
        }
        a.set_policies(model(self.policy_rows()));
        // Turning updates off or on shows at once, in the title bar too.
        self.show_update(&self.core.update_view());
        // The vault's own rows come first on its page.
        let mut rows: Vec<SettingRow> = match cat.as_str() {
            "Vault" => self.vault_rows(),
            "Hosts" => self.host_file_rows(),
            "History" => vec![self.action_row(
                "history:clear",
                "history-clear-title",
                "history-clear-note",
                "history-clear",
            )],
            "Assist" => self.assist_rows(),
            _ => Vec::new(),
        };
        rows.extend(self.visible_settings(Some(&cat)).map(|s| self.setting_row(s)));
        if cat == "Assist" {
            rows.extend(self.assist_host_row());
        }
        self.state.borrow_mut().setting_groups.clone_from(&cats);
        let labels = crate::nav::pages().map(|p| self.nav_word(p.label)).collect::<Vec<_>>();
        a.set_setting_groups(strings(labels));
        a.set_setting_nav(model(self.setting_nav()));
        // The line under the page's title says what is on it, and where what isn't on it is.
        let note = crate::nav::page(&cat).map(|p| p.note).unwrap_or_default();
        a.set_about(
            if note.is_empty() {
                format!("Shellglow {}  ·  GPL-3.0", env!("CARGO_PKG_VERSION"))
            } else {
                self.nav_word(note)
            }
            .into(),
        );
        if shortcuts {
            self.show_shortcuts();
        }
        if !managers {
            return self.put_settings(rows);
        }
        // What they are for, in plain words, at the top of their page.
        // And plainly, which ones can't be connected yet (ADR 0031).
        let explain =
            format!("{}\n\n{}", self.say("managers-explain", "", ""), self.say("managers-others", "", ""));
        a.set_about(explain.into());
        // Asking a program whether it is signed in takes a moment: until then the rows say so.
        self.ask_managers();
        self.show_managers();
    }
    /// Settings shown anew (opened, or another of its pages picked): every password manager is asked again how
    /// it is when its page shows, each still showing the state last known for it meanwhile.
    pub fn refresh_settings_anew(&self) {
        let ids = self.core.secrets.status_ids();
        self.state.borrow_mut().managers_recheck.extend(ids);
        self.refresh_settings();
    }
    /// Ask the password managers how they are, each on its own, so a slow one holds back only its own row: those
    /// not known yet, and those marked to be asked again. A state known stays shown until the new one comes.
    fn ask_managers(&self) {
        let ids = self.core.secrets.status_ids();
        let ask = {
            let mut st = self.state.borrow_mut();
            // Locked, or no longer allowed: not shown as asked.
            st.managers_said.retain(|(i, _)| ids.contains(i));
            let again = std::mem::take(&mut st.managers_recheck);
            let mut ask = Vec::new();
            for id in &ids {
                let known = st.managers_said.iter().any(|(i, _)| i == id);
                if !known {
                    st.managers_said.push((id, None));
                }
                if !known || again.contains(id) {
                    ask.push(*id);
                }
            }
            ask
        };
        for id in ask {
            self.ask_manager(id);
        }
    }
    /// A password manager's switch changed (`key`, as in `MANAGERS`): only it is asked again. Turned off, what
    /// it said is forgotten, as is what it kept to sign in.
    fn manager_changed(&self, key: &str, on: bool) {
        let Some(id) = MANAGERS.iter().find(|m| m.0 == key).map(|m| m.1) else { return };
        let mut st = self.state.borrow_mut();
        if on {
            st.managers_recheck.insert(id);
        } else {
            st.managers_said.retain(|(i, _)| *i != id);
        }
    }
    /// A password manager's state learnt otherwise (connecting it said how it is).
    pub(crate) fn manager_known(&self, key: &str, status: ProviderStatus) {
        let Some(id) = MANAGERS.iter().find(|m| m.0 == key).map(|m| m.1) else { return };
        let mut st = self.state.borrow_mut();
        match st.managers_said.iter_mut().find(|(i, _)| *i == id) {
            Some(said) => said.1 = Some(status),
            None => st.managers_said.push((id, Some(status))),
        }
        // An answer on its way was asked before this: it is asked once more rather than believed.
        if st.managers_asking.contains(id) {
            st.managers_again.insert(id);
        }
    }
    /// Ask one password manager how it is; asked again meanwhile, once more after its answer, not alongside.
    fn ask_manager(&self, id: &'static str) {
        {
            let mut st = self.state.borrow_mut();
            if !st.managers_asking.insert(id) {
                st.managers_again.insert(id);
                return;
            }
        }
        let secrets = self.core.secrets.clone();
        self.spawn(
            async move { tokio::task::spawn_blocking(move || secrets.status_of(id)).await.ok().flatten() },
            move |ui, said| {
                let again = {
                    let mut st = ui.state.borrow_mut();
                    st.managers_asking.remove(id);
                    let again = st.managers_again.remove(id);
                    if !again {
                        match said {
                            Some(s) => {
                                if let Some(e) = st.managers_said.iter_mut().find(|(i, _)| *i == id) {
                                    e.1 = Some(s);
                                }
                            }
                            // Locked, or no longer allowed, meanwhile: not asked after all.
                            None => st.managers_said.retain(|(i, _)| *i != id),
                        }
                    }
                    again
                };
                if again {
                    return ui.ask_manager(id);
                }
                if id == "proton_pass" {
                    ui.pass_install_learnt();
                }
                let open = ui
                    .state
                    .borrow()
                    .setting_groups
                    .get(ui.api().get_setting_group().max(0) as usize)
                    .cloned();
                if open.as_deref() == Some(crate::nav::MANAGERS) {
                    ui.show_managers();
                }
            },
        );
    }
    /// What a password manager's state is, in words that say exactly what is missing.
    fn manager_state(&self, m: &Manager, s: &ProviderStatus) -> (bool, String) {
        let (key, _, name, program) = *m;
        let words = match s {
            // KeePassXC is its own app, reached through its Browser Integration (ADR 0031).
            _ if key == "keepassxc" => match s {
                ProviderStatus::Ready => self.say("kpxc-ready", "", ""),
                ProviderStatus::NotInstalled => self.say("kpxc-closed", "", ""),
                ProviderStatus::SignedOut(_) => self.say("kpxc-locked", "", ""),
                ProviderStatus::NotConnected => self.say("kpxc-unconnected", "", ""),
                ProviderStatus::Refused => self.say("kpxc-refused", "", ""),
                _ => self.say("kpxc-failed", "", ""),
            },
            // What being ready gives (ADR 0025): its logins are offered, or only its references are used.
            ProviderStatus::Ready if key == "protonpass" => self.say("manager-ready-reference", "", ""),
            ProviderStatus::Ready => self.say("manager-ready-logins", "", ""),
            ProviderStatus::NotInstalled => self.say("manager-missing", program, ""),
            // Each is signed in to its own way.
            ProviderStatus::SignedOut(_) => match key {
                "onepassword" => self.say("manager-out-op", "", ""),
                "protonpass" => self.say("manager-out", "pass-cli login", ""),
                _ => self.say("manager-failed", "", ""),
            },
            ProviderStatus::NotConnected => self.say("manager-unconnected", "", ""),
            ProviderStatus::Mfa => self.say("manager-mfa", name, ""),
            ProviderStatus::Refused => self.say("manager-refused", "", ""),
            ProviderStatus::Unreachable => self.say("manager-unreachable", "", ""),
            ProviderStatus::Untrusted => self.say("manager-untrusted", "", ""),
        };
        (*s == ProviderStatus::Ready, words)
    }
    /// The managers, each with what state it is in. `None` while they are still being asked.
    pub(crate) fn show_managers(&self) {
        let (said, pending) = {
            let st = self.state.borrow();
            (st.managers_said.clone(), st.manager_pending.clone())
        };
        let locked = self.core.settings.get("vault.providers").locked;
        let rows: Vec<SettingRow> = MANAGERS
            .iter()
            .map(|m| {
                let (key, id, name, program) = *m;
                // A change waiting for one before it shows as wanted.
                let waiting = pending.get(key).copied();
                let on = waiting.unwrap_or_else(|| self.core.manager_on(key));
                // Passbolt and Bitwarden are given an account here, KeePassXC is connected from here; the others
                // sign in by themselves.
                let account = matches!(key, "passbolt" | "bitwarden" | "keepassxc");
                let state = said.iter().find(|(i, _)| *i == id).map(|(_, s)| s.as_ref());
                // What a manager that is off, or not yet asked, needs: its program, or only an account.
                let needs = if key == "keepassxc" {
                    self.say("kpxc-needs", "", "")
                } else if key == "onepassword" {
                    self.say("op-needs", "", "")
                } else if program.is_empty() {
                    self.say("manager-unconnected", "", "")
                } else {
                    self.say("manager-needs", program, "")
                };
                let (note, action) = match state {
                    _ if waiting.is_some() => (self.say("manager-waiting", "", ""), ""),
                    _ if !on => (needs, ""),
                    // Connected again only when KeePassXC no longer knows Shellglow, which it then says.
                    Some(Some(s)) if *s == ProviderStatus::Ready && key == "keepassxc" => {
                        (self.manager_state(m, s).1, "")
                    }
                    Some(Some(s)) if *s == ProviderStatus::Ready => {
                        (self.manager_state(m, s).1, "manager-change")
                    }
                    Some(Some(s)) => (self.manager_state(m, s).1, "connect"),
                    // Being asked for the first time: no state known, so no button that might be the wrong one.
                    Some(None) => (self.say("manager-checking", "", ""), ""),
                    None => (needs, "connect"),
                };
                // Proton Pass's program missing: its install dialog opens again from here (ADR 0025 §A2).
                let install =
                    key == "protonpass" && on && matches!(state, Some(Some(ProviderStatus::NotInstalled)));
                let action = if install { "pass-install-action" } else { action };
                SettingRow {
                    key: format!("manager:{key}").into(),
                    title: name.into(),
                    note: note.into(),
                    on,
                    locked,
                    from: self.say("managed", "", "").into(),
                    action: if (account || install) && on {
                        self.say(action, "", "").into()
                    } else {
                        "".into()
                    },
                    // Only the switch is the organisation's: an account can still be given, and its state is said.
                    free_action: true,
                    ..SettingRow::default()
                }
            })
            .collect();
        self.put_settings(rows);
    }
    /// The settings page's rows: changed in place when they are the same rows, so the keyboard and the scroll
    /// stay where they were while a password manager's state comes in.
    fn put_settings(&self, rows: Vec<SettingRow>) {
        use slint::Model;
        let a = self.api();
        let now = a.get_settings();
        let same = now.row_count() == rows.len() && rows.iter().zip(now.iter()).all(|(r, n)| r.key == n.key);
        if !same {
            return a.set_settings(model(rows));
        }
        for (i, row) in rows.into_iter().enumerate() {
            if now.row_data(i).as_ref() != Some(&row) {
                now.set_row_data(i, row);
            }
        }
    }
    /// Every policy value set, as About → Policies lists it (ADR 0004 M8).
    pub(crate) fn policy_rows(&self) -> Vec<PolicyRow> {
        use shellglow_policy::{Layer, Status};
        let source = |layer: Layer| {
            self.say(
                match layer {
                    Layer::MachineManaged => "policy-machine",
                    Layer::UserManaged => "policy-user",
                    Layer::MachineRecommended => "policy-machine-rec",
                    Layer::UserRecommended => "policy-user-rec",
                },
                "",
                "",
            )
        };
        let pictures = self.core.branding_problems().into_iter().map(|(key, why)| {
            let layer = match self.core.settings.get(&key).origin {
                shellglow_policy::Origin::UserManaged => Layer::UserManaged,
                shellglow_policy::Origin::MachineRecommended => Layer::MachineRecommended,
                shellglow_policy::Origin::UserRecommended => Layer::UserRecommended,
                _ => Layer::MachineManaged,
            };
            PolicyRow {
                value: self.core.settings.text(&key).into(),
                key: key.into(),
                source: source(layer).into(),
                status: self.say("policy-ignored", &why, "").into(),
                ok: false,
            }
        });
        let mut rows: Vec<PolicyRow> = self
            .core
            .settings
            .policy()
            .entries()
            .into_iter()
            .map(|e| {
                let (status, ok) = match &e.status {
                    Status::InEffect => (self.say("policy-in-effect", "", ""), true),
                    Status::Overridden(by) => (self.say("policy-overridden", &source(*by), ""), false),
                    Status::Ignored(why) => (self.say("policy-ignored", why, ""), false),
                };
                PolicyRow {
                    key: e.key.into(),
                    value: e.value.as_ref().map(value_text).unwrap_or_default().into(),
                    source: source(e.layer).into(),
                    status: status.into(),
                    ok,
                }
            })
            .collect();
        rows.extend(pictures);
        rows
    }

    pub(crate) fn setting_row(&self, s: &shellglow_policy::Setting) -> SettingRow {
        let accent = s.key == "ui.accent";
        // The organisation's branding decides the accent colour over the person's own.
        let r = if accent { self.core.settings.accent() } else { self.core.settings.get(&s.key) };
        // The organisation updates this copy: looking for updates isn't the person's to turn on (ADR 0021 R11).
        let updates_managed = s.key == "updates.check" && self.core.update_view().managed;
        let text = value_text(&r.value);
        let (values, shown) = choices(s, &text);
        // A timer at 0 never runs out (ADR 0020 D12); an organisation's 0 counts as the default instead.
        let never = NEVER_TIMERS.contains(&s.key.as_str()) && r.as_int() == 0 && !r.locked;
        // What the timer really uses then: the default, shown as such.
        let text = if NEVER_TIMERS.contains(&s.key.as_str()) && r.as_int() == 0 && r.locked {
            s.default.as_int().map_or(text, |d| d.to_string())
        } else {
            text
        };
        // The PIN's hours mean nothing while it never expires: greyed, not the organisation's (ADR 0027).
        let rules = self.core.vault_rules();
        let idle = s.key == "vault.pin_max_hours" && rules.pin_max_hours.is_none();
        // Hours the organisation fixed can't be set aside by Never, unless it fixed Never too.
        let hours_fixed = s.key == "vault.pin_never_expires"
            && self.core.settings.get("vault.pin_max_hours").locked
            && rules.pin_max_hours.is_some();
        // A list of a few known things: each ticked or not, and the button says which.
        let few = s.kind == Kind::StringList && !s.values.is_empty();
        let picked: Vec<bool> = if few {
            let now = self.core.settings.list(&s.key);
            s.values.iter().map(|v| now.contains(v)).collect()
        } else {
            Vec::new()
        };
        let (shown, text) = if few {
            // Their labels from the schema (translated as the list is shown), or the values themselves.
            let labels: Vec<String> =
                s.values.iter().enumerate().map(|(i, v)| s.labels.get(i).unwrap_or(v).clone()).collect();
            let chosen: Vec<String> = labels
                .iter()
                .zip(&picked)
                .filter(|(_, on)| **on)
                .map(|(l, _)| self.setting_word(l))
                .collect();
            let summary = self.picked_summary(&chosen);
            (labels, summary)
        } else {
            (shown, text)
        };
        SettingRow {
            key: s.key.as_str().into(),
            title: self.setting_word(&s.title).into(),
            note: self.setting_word(&s.description).into(),
            picked: model(picked),
            kind: match s.kind {
                _ if few => 6,
                _ if accent => 7,
                _ if !values.is_empty() => 3,
                Kind::Bool => 0,
                Kind::Int => 1,
                Kind::StringList => 4,
                Kind::String | Kind::Enum => 2,
            },
            // A colour that isn't one of those offered is none of them.
            index: values
                .iter()
                .position(|v| v.eq_ignore_ascii_case(&text))
                .map_or(if accent { -1 } else { 0 }, |i| i as i32),
            colors: model(if accent { self.accent_colors() } else { Vec::new() }),
            options: strings(shown.iter().map(|l| self.setting_word(l)).collect::<Vec<_>>()),
            text: if never { self.say("never", "", "").into() } else { text.into() },
            // Shown as it really is: off, when the organisation's hours rule Never out.
            on: r.as_bool() && !hours_fixed,
            locked: r.locked || updates_managed || hours_fixed,
            idle,
            from: self.say(if updates_managed { "updates-managed" } else { "managed" }, "", "").into(),
            action: "".into(),
            free_action: false,
        }
    }
    /// The accent colours offered, as the window's look shows them. The first, the look's own, is the theme's to say.
    fn accent_colors(&self) -> Vec<slint::Color> {
        let look = slint::ComponentHandle::global::<crate::Theme>(&self.app).get_look();
        ACCENTS.iter().map(|c| crate::ui::readable(c, look).unwrap_or_default()).collect()
    }
    /// What a button for choosing any of a few says: the ones chosen, or how many when that is too long.
    pub(crate) fn picked_summary(&self, chosen: &[String]) -> String {
        match chosen.len() {
            0 => self.say("picked-none", "", ""),
            n if n <= 3 => chosen.join(", "),
            n => self.say("picked-many", &n.to_string(), ""),
        }
    }
    /// One of a few was ticked or not, by its place in the list: the list keeps the schema's order.
    pub fn tick_setting(&self, key: &str, i: i32, on: bool) {
        if self.assist_tick(key, i, on) {
            return;
        }
        let Some(s) = Schema::embedded().setting(key) else { return };
        let Some(which) = s.values.get(i.max(0) as usize) else { return };
        let now = self.core.settings.list(key);
        let list: Vec<&str> = s
            .values
            .iter()
            .filter(|v| if *v == which { on } else { now.contains(v) })
            .map(String::as_str)
            .collect();
        self.set_setting(key, &list.join(","));
    }
    /// A choice was picked, by its place in the list.
    pub fn pick_setting(&self, key: &str, i: i32) {
        if self.assist_pick(key, i) {
            return;
        }
        let Some(s) = Schema::embedded().setting(key) else { return };
        let now = self.core.settings.text(key);
        if let Some(v) = choices(s, &now).0.get(i.max(0) as usize) {
            self.set_setting(key, v);
        }
    }
    /// The little arrows: one step up or down, within the limits.
    pub fn step_setting(&self, key: &str, by: i32) {
        let Some(s) = Schema::embedded().setting(key) else { return };
        // Big numbers move in bigger steps.
        let size = match s.max.unwrap_or(0) {
            m if m >= 100_000 => 1000,
            m if m >= 2000 => 50,
            m if m > 150 => 5,
            _ => 1,
        };
        let n = self.core.settings.int(key) + i64::from(by) * size;
        let n = n.clamp(s.min.unwrap_or(i64::MIN), s.max.unwrap_or(i64::MAX));
        self.set_setting(key, &n.to_string());
    }
    /// A word of the settings screen (from the schema) in the person's language.
    pub(crate) fn setting_word(&self, text: &str) -> String {
        slint::ComponentHandle::global::<crate::SettingWords>(&self.app).invoke_say(text.into()).into()
    }
    /// Open Settings at one of its pages.
    pub fn open_settings(self: &Rc<Self>, name: &str) {
        // By id; "managers" and "about" are what other parts of the window have long called two of them.
        let id = match name {
            "managers" => crate::nav::MANAGERS,
            "about" => crate::nav::ABOUT,
            other => other,
        };
        let at = self.setting_pages().iter().position(|c| c == id).unwrap_or(0);
        self.api().set_setting_group(at as i32);
        self.go("settings");
    }
    pub fn set_setting(&self, key: &str, text: &str) {
        if let Some(id) = key.strip_prefix("manager:") {
            let Some(id) = MANAGERS.iter().find(|m| m.0 == id).map(|m| m.0) else { return };
            let on = text == "true";
            if !on {
                // Turning it off also forgets what was kept to sign in to it, and takes back its connecting.
                self.state.borrow_mut().manager_off.insert(id);
                self.manager_cancel_of(id);
            }
            return self.manager_apply(id, on);
        }
        if key == "ai_access.enabled" {
            self.ai_toggle(text == "true");
            return self.refresh_settings();
        }
        if self.assist_setting(key, text) {
            return;
        }
        // Asked about first; off needs no question.
        if key == crate::assist::QUICK && text == "true" && !self.core.settings.bool(key) {
            return self.assist_offer_quick();
        }
        let Some(s) = Schema::embedded().setting(key) else { return };
        let text = text.trim();
        let never = NEVER_TIMERS.contains(&key)
            && (text.eq_ignore_ascii_case("never")
                || text.to_lowercase() == self.say("never", "", "").to_lowercase());
        let text = if never { "0" } else { text };
        let value = match s.kind {
            Kind::Bool => Value::Bool(text == "true"),
            Kind::Int => match text.parse() {
                Ok(n) => Value::Int(n),
                Err(_) => return self.toast(&self.say("fail", text, ""), 2),
            },
            Kind::StringList => {
                Value::List(text.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect())
            }
            _ => Value::Str(text.into()),
        };
        if let Err(e) = self.core.change_setting(key, value) {
            self.toast_error(&e);
        }
        if key.starts_with("ui.") || key.starts_with("branding.") {
            self.dress();
        }
        // The inventory caches translated shell labels, group names and history.
        if key == "ui.language" {
            self.refresh_hosts();
        }
        if key.starts_with("terminal.") || key == "ui.theme" {
            for s in self.core.sessions() {
                let o = s
                    .host
                    .as_deref()
                    .and_then(|h| self.core.host(h))
                    .map(|h| hosts::effective(&h, &self.core.groups()));
                let t = self.core.term_options(&o.unwrap_or_default());
                s.with(|x| x.set_options(t));
            }
            self.redress_panes();
        }
        if key.starts_with("ai_assist.") {
            self.refresh_assist();
        }
        self.refresh_settings();
    }

    // ---- import and export ----

    /// First: where are the hosts now?
    pub fn import_open(&self) {
        self.in_main(|| {
            let rows = SOURCES
                .iter()
                .map(|(id, icon, _)| PlainRow {
                    id: (*id).into(),
                    title: self.say(&format!("from-{id}"), "", "").into(),
                    detail: self.say(&format!("kind-{id}"), "", "").into(),
                    icon: (*icon).into(),
                    ..PlainRow::default()
                })
                .collect();
            let a = self.api();
            a.set_import_sources(model(rows));
            a.set_import_problem("".into());
            a.set_import_step(1);
        });
    }
    /// Then: how to get them out of there.
    pub fn import_pick(&self, id: &str) {
        self.state.borrow_mut().import_from = id.into();
        let a = self.api();
        a.set_import_title(self.say(&format!("from-{id}"), "", "").into());
        a.set_import_how(self.say(&format!("how-{id}"), "", "").into());
        a.set_import_here(self.core.can_read_here(id));
        a.set_import_sheet(id == "csv");
        a.set_import_problem("".into());
        a.set_import_step(2);
    }
    /// Read the file they choose, or what is on this computer.
    pub fn import_read(&self, here: bool) {
        let core = self.core.clone();
        let from = self.state.borrow().import_from.clone();
        self.spawn(
            async move {
                let path = if here {
                    None
                } else {
                    let kinds = SOURCES.iter().find(|s| s.0 == from).map_or(&[][..], |s| s.2);
                    match crate::outside::pick_kind(&kinds.join(", "), kinds).await {
                        Some(p) => Some(p),
                        None => return Err(Error::Cancelled),
                    }
                };
                tokio::task::spawn_blocking(move || match path {
                    Some(p) => core.read_import(&p),
                    None => core.read_here(&from),
                })
                .await
                .map_err(|_| Error::Cancelled)?
            },
            |ui, r| match r {
                // Closed meanwhile.
                _ if ui.api().get_import_step() == 0 => {}
                Ok(p) => ui.import_show(p),
                Err(Error::Cancelled) => {}
                Err(_) => {
                    let name = ui.api().get_import_title();
                    ui.api().set_import_problem(ui.say("import-unread", &name, "").into());
                }
            },
        );
    }
    /// Last: look at what was found, before anything is added.
    pub fn import_show(&self, p: shellglow_core::engine::Preview) {
        let a = self.api();
        if p.added.is_empty() && p.updated.is_empty() && p.same.is_empty() && p.others == 0 {
            let why = p.warnings.first().cloned().unwrap_or_else(|| self.say("import-empty", "", ""));
            return a.set_import_problem(why.into());
        }
        let mut rows = Vec::new();
        for (list, word) in [(&p.added, ""), (&p.updated, "import-more"), (&p.same, "import-same")] {
            for h in list {
                let mut d = crate::ui::detail(self, h, &p.groups);
                if let Some(g) = p.groups.iter().find(|g| Some(&g.id) == h.group.as_ref()) {
                    d = format!("{d}  ·  {}", g.name);
                }
                if !word.is_empty() {
                    d = format!("{d}  ·  {}", self.say(word, "", ""));
                }
                rows.push(PlainRow {
                    id: h.id.as_str().into(),
                    title: h.label.as_str().into(),
                    detail: d.into(),
                    icon: crate::ui::icon(h.protocol).into(),
                    on: word != "import-same",
                });
            }
        }
        let changes = p.added.len() + p.updated.len();
        a.set_import_count((changes + p.others) as i32);
        a.set_import_yes(
            match changes {
                0 if p.others == 0 => self.say("done", "", ""),
                0 => self.say("import-rest", "", ""),
                n => self.say("import-n", &n.to_string(), ""),
            }
            .into(),
        );
        a.set_import_rows(model(rows));
        a.set_import_warnings(strings(p.warnings));
        a.set_import_problem("".into());
        a.set_import_step(3);
        self.state.borrow_mut().importing = Some(p.found);
    }
    pub fn import_apply(&self) {
        let found = self.state.borrow_mut().importing.take();
        self.api().set_import_step(0);
        let Some(found) = found else { return };
        if self.api().get_import_count() == 0 {
            return;
        }
        match self.core.add_import(found) {
            Ok((r, change)) => {
                let text = self.say("imported", &r.added.len().to_string(), &r.updated.len().to_string());
                self.toast_undo(&text, change);
                self.refresh_hosts();
            }
            Err(e) => self.toast_error(&e),
        }
    }
    pub fn import_close(&self) {
        self.state.borrow_mut().importing = None;
        self.api().set_import_step(0);
    }
    /// A spreadsheet to fill in, for programs that cannot export.
    pub fn import_sheet(&self) {
        self.attempt(
            async move {
                let Some(p) = crate::outside::pick_save("hosts.csv").await else {
                    return Err(Error::Cancelled);
                };
                tokio::fs::write(&p, shellglow_core::import::sheet_to_fill()).await?;
                Ok(p)
            },
            |ui, p| ui.toast(&ui.say("saved", &p.to_string_lossy(), ""), 0),
        );
    }
    /// Settings › Hosts begins with bringing hosts in and saving them to a file: once there are hosts, this is
    /// where Import and Export are (an empty Hosts page offers Import itself).
    pub(crate) fn host_file_rows(&self) -> Vec<SettingRow> {
        let mut rows =
            vec![self.action_row("hosts:import", "hosts-import-title", "hosts-import-note", "import")];
        if self.core.may_export().is_ok() {
            rows.push(self.action_row("hosts:export", "hosts-export-title", "hosts-export-note", "export"));
        }
        rows
    }
    /// A row of Settings that is a button, not a setting. The words are named by their ids.
    fn action_row(&self, key: &str, title: &str, note: &str, action: &str) -> SettingRow {
        SettingRow {
            key: key.into(),
            title: self.say(title, "", "").into(),
            note: self.say(note, "", "").into(),
            kind: 5,
            action: self.say(action, "", "").into(),
            ..SettingRow::default()
        }
    }
    pub fn export_file(&self) {
        if let Err(e) = self.core.may_export() {
            return self.toast_error(&e);
        }
        let core = self.core.clone();
        self.attempt(
            async move {
                // What it writes is TOML; named for Shellglow, so Import finds it.
                let Some(p) = crate::outside::pick_save("hosts.shellglow").await else {
                    return Err(Error::Cancelled);
                };
                // Shared files never hold where one person keeps their secrets.
                let strip = shellglow_core::export::Strip { secrets: true, usernames: false };
                let at = p.clone();
                tokio::task::spawn_blocking(move || core.export(&at, strip))
                    .await
                    .map_err(|_| Error::Cancelled)??;
                Ok(p)
            },
            |ui, p| ui.toast(&ui.say("exported", &p.to_string_lossy(), ""), 0),
        );
    }

    /// Make a first look worth having: only for pictures of the program.
    pub fn demo(self: &Rc<Self>) {
        crate::demo::fill(self);
    }
}

/// What a mode of AI access is called.
fn mode_word(m: Mode) -> &'static str {
    match m {
        Mode::Off => "mode-off",
        Mode::Read => "mode-read",
        Mode::Ask => "mode-ask",
        Mode::AskOnce => "mode-ask-once",
        Mode::Allow => "mode-allow",
    }
}

/// The text sizes offered, in percent, named by the schema's labels for the setting (Small, Medium, Large, Extra large).
const ACCENTS: [&str; 6] = ["", "#4c8dff", "#2fb5a6", "#5fae57", "#a57bff", "#ec6fb0"];
const TEXT_SIZES: [&str; 4] = ["100", "110", "125", "150"];

/// The values a setting offers, and what each is called. Empty when anything may be typed.
fn choices(s: &shellglow_policy::Setting, now: &str) -> (Vec<String>, Vec<String>) {
    if s.key == "ui.text_scale_percent" {
        let mut values: Vec<String> = TEXT_SIZES.iter().map(ToString::to_string).collect();
        let mut shown = if s.labels.len() == values.len() {
            s.labels.clone()
        } else {
            values.iter().map(|v| format!("{v}%")).collect()
        };
        // Another size (an organisation's, or one set before) is shown as it is, as its percentage.
        if !now.is_empty() && !values.iter().any(|v| v == now) {
            values.push(now.into());
            shown.push(format!("{now}%"));
        }
        return (values, shown);
    }
    if s.key == "ui.accent" {
        return (ACCENTS.iter().map(ToString::to_string).collect(), s.labels.clone());
    }
    if s.key == "terminal.font_family" {
        let mut v = shellglow_core::terminal::fonts::names();
        if !now.is_empty() && !v.iter().any(|n| n == now) {
            v.push(now.into());
        }
        return (v.clone(), v);
    }
    if s.key == "terminal.theme" {
        let v: Vec<String> =
            shellglow_core::terminal::theme::built_in().into_iter().map(|t| t.name).collect();
        let mut values = vec!["auto".to_string()];
        values.extend(v.iter().cloned());
        let mut shown = vec!["Auto".to_string()];
        shown.extend(v);
        return (values, shown);
    }
    if s.kind != Kind::Enum {
        return Default::default();
    }
    let shown = if s.labels.len() == s.values.len() { s.labels.clone() } else { s.values.clone() };
    (s.values.clone(), shown)
}

async fn store_key(
    core: &Arc<shellglow_core::engine::Core>,
    name: &str,
    pair: keygen::KeyPair,
    pass: Option<Secret>,
) -> shellglow_core::Result<()> {
    let private = core.keep_secret(name, pair.private).await?;
    let passphrase = match pass {
        Some(p) => Some(core.keep_secret(&format!("{name}-passphrase"), p).await?),
        None => None,
    };
    core.store.put(&Key {
        label: name.into(),
        algorithm: pair.public.algorithm,
        public: pair.public.line,
        private: Some(private),
        passphrase,
        ..Key::default()
    })?;
    Ok(())
}

/// Whether a running server listens for other computers (not on this computer alone, and somewhere at all).
/// Give a stopped server's lease back, off the window's thread: the firewall may ask for an administrator's yes.
/// False when something that should have closed is still open.
async fn release_lease(keeper: Arc<firewall::Keeper>, lease: Option<firewall::Lease>) -> bool {
    let Some(lease) = lease else { return true };
    matches!(tokio::task::spawn_blocking(move || keeper.release(&[lease])).await, Ok(Ok(())))
}

fn listens_for_others(h: &ServerHandle) -> bool {
    let at = h.addr();
    at.port() != 0 && !at.ip().to_canonical().is_loopback()
}

/// The kinds of entry the AI audit log can be narrowed to, in the filter's order: the word each is called by and
/// the events of the record it stands for. Grouped by what happened, as a person reads the log (was it let through,
/// asked about, refused, did it work), not by every step of a call.
pub const AUDIT_KINDS: [(&str, &[Audit]); 7] = [
    ("audit-received", &[Audit::Received]),
    ("audit-allowed", &[Audit::Allowed, Audit::Approved]),
    ("audit-asked", &[Audit::Asked]),
    ("audit-refused", &[Audit::Refused, Audit::Denied]),
    ("audit-finished", &[Audit::Finished]),
    ("audit-failed", &[Audit::Failed, Audit::Cancelled]),
    ("audit-control", &[Audit::Control]),
];

/// The kind an event of the record belongs to.
pub fn audit_kind(event: Audit) -> Option<(&'static str, &'static [Audit])> {
    AUDIT_KINDS.iter().copied().find(|(_, events)| events.contains(&event))
}

/// The events to read for the kinds not left out; `None` (every event) when none is.
pub fn audit_events(hidden: &std::collections::BTreeSet<usize>) -> Option<Vec<Audit>> {
    if hidden.is_empty() {
        return None;
    }
    let shown = AUDIT_KINDS.iter().enumerate().filter(|(i, _)| !hidden.contains(i));
    Some(shown.flat_map(|(_, (_, events))| events.iter().copied()).collect())
}

/// The newest lines of the record of these events, newest first. The record is read whole, so this runs off the
/// window's thread.
pub fn audit_lines(
    audit: &shellglow_core::access::Audit,
    events: Option<Vec<Audit>>,
) -> Vec<shellglow_core::access::AuditEntry> {
    let filter = AuditFilter { events, limit: Some(150), ..AuditFilter::default() };
    let mut list = audit.query(&filter).unwrap_or_default();
    list.reverse();
    list
}
