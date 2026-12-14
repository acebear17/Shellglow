// SPDX-License-Identifier: GPL-3.0-only
//! The editor, the comparison and the hex viewer in a window of their own: to try them, and to show what an
//! application does to have them (docs/editor/embedding.md). Files named on the command line are opened.
#![deny(unsafe_code)]

mod samples;
#[cfg(test)]
mod tests;

#[allow(
    clippy::all,
    clippy::pedantic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]
mod window {
    slint::include_modules!();
    shellglow_editor_ui::bind_editor!(DemoWindow);
}

use shellglow_editor::actions::{Action, ActionRegistry};
use shellglow_editor::config::EditorConfig;
use shellglow_editor::diff::{DiffOptions, Side};
use shellglow_editor::document::{Document, OpenOptions};
use shellglow_editor::language::LanguageServices;
use shellglow_editor::panels::OutputKind;
use shellglow_editor::provider::LocalFileProvider;
use shellglow_editor::provider::{MemoryProvider, MockRemoteProvider};
use shellglow_editor::recovery::RecoveryStore;
use shellglow_editor::syntax::LanguageRegistry;
use shellglow_editor_ui::clipboard::SystemClipboard;
use shellglow_editor_ui::diff_session::{DiffEvent, DiffSession, DiffSide};
use shellglow_editor_ui::hex_session::{HexSession, ProviderBytes};
use shellglow_editor_ui::session::{EditorSession, PanelTab, RecoveryStatus, SessionEvent, SessionOptions};
use slint::{CloseRequestResponse, ComponentHandle, Model, ModelRc, VecModel};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use window::editor_hub::{Hub, HubEvent};
use window::{DemoTab, DemoWindow, DemoWords};

const EDITOR: i32 = 0;
const DIFF: i32 = 1;
const HEX: i32 = 2;

thread_local! {
    static DEMO: RefCell<Option<Rc<Demo>>> = const { RefCell::new(None) };
}

/// Runs on the window's thread, from any thread.
fn on_window(f: impl FnOnce(&Rc<Demo>) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || {
        let demo = DEMO.with(|d| d.borrow().clone());
        if let Some(d) = demo {
            f(&d);
        }
    });
}

pub struct Demo {
    app: DemoWindow,
    hub: Rc<Hub>,
    /// What each tab is, in the hub's words.
    tabs: RefCell<Vec<(i32, String)>>,
    model: Rc<VecModel<DemoTab>>,
    services: Arc<LanguageServices>,
    languages: Arc<LanguageRegistry>,
    recovery: Option<Arc<RecoveryStore>>,
    made: Cell<usize>,
    quitting: Cell<bool>,
    remote: MockRemoteProvider,
    log: MemoryProvider,
}

/// The application's own buttons, beside the standard ones, with their names in the person's language.
fn actions(say: impl Fn(&str) -> String) -> ActionRegistry {
    let mut a = ActionRegistry::standard();
    let lua = |s: &shellglow_editor::actions::ActionState| s.language == "lua";
    a.register(
        Action::new("demo.run", say("run"), "script")
            .icon("play")
            .tooltip(say("run-tip"))
            .in_toolbar()
            .visible_when(lua),
        Some("F5"),
    );
    a.register(
        Action::new("demo.stop", say("stop"), "script")
            .icon("stop")
            .in_toolbar()
            .visible_when(lua)
            .enabled_when(|s| s.flag("running")),
        Some("Shift+F5"),
    );
    a.register(
        Action::new("demo.compare", say("compare"), "compare").icon("compare").in_toolbar(),
        Some("Ctrl+Alt+D"),
    );
    a.register(
        Action::new("demo.elsewhere", say("elsewhere"), "remote")
            .icon("cloud")
            .in_toolbar()
            .visible_when(|s| s.flag("remote")),
        None,
    );
    a
}

impl Demo {
    pub fn new(recovery: Option<RecoveryStore>) -> Result<Rc<Self>, slint::PlatformError> {
        let app = DemoWindow::new()?;
        let hub = Hub::attach(&app);
        let model = Rc::new(VecModel::default());
        let word = |code: &str| app.global::<DemoWords>().invoke_say(code.into(), "".into()).to_string();
        let services = samples::services([word("left-to-do"), word("deprecated"), word("not-allowed")]);
        app.set_tabs(ModelRc::from(model.clone()));
        let demo = Rc::new(Self {
            app,
            hub,
            tabs: RefCell::default(),
            model,
            services: Arc::new(services),
            languages: Arc::new(LanguageRegistry::builtin()),
            recovery: recovery.map(Arc::new),
            made: Cell::new(0),
            quitting: Cell::new(false),
            remote: MockRemoteProvider::new("db-1.example.net", "/etc/service.toml", samples::CONFIG)
                .with_latency(Duration::from_millis(400)),
            log: MemoryProvider::new("service.log", (0..400).map(samples::log_line).collect::<String>()),
        });
        let d = Rc::downgrade(&demo);
        demo.hub.on_event(move |_, id, e| {
            if let Some(d) = d.upgrade() {
                d.heard(id, e);
            }
        });
        let d = Rc::downgrade(&demo);
        demo.app.on_close_tab(move |i| {
            if let Some(d) = d.upgrade() {
                d.close(usize::try_from(i).unwrap_or(0));
            }
        });
        let d = Rc::downgrade(&demo);
        demo.app.on_open_file(move || {
            if let Some(d) = d.upgrade() {
                d.choose_file();
            }
        });
        let d = Rc::downgrade(&demo);
        demo.app.window().on_close_requested(move || match d.upgrade() {
            Some(d) if d.quit() => CloseRequestResponse::HideWindow,
            Some(_) => CloseRequestResponse::KeepWindowShown,
            None => CloseRequestResponse::HideWindow,
        });
        Ok(demo)
    }

    /// The demo's own words, in the person's language. `d` is data that goes in them.
    fn say(&self, code: &str, d: &str) -> String {
        self.app.global::<DemoWords>().invoke_say(code.into(), d.into()).to_string()
    }

    fn options(&self) -> SessionOptions {
        SessionOptions {
            config: EditorConfig::default(),
            actions: actions(|code| self.say(code, "")),
            languages: self.languages.clone(),
            services: self.services.clone(),
            clipboard: Box::new(SystemClipboard::default()),
            recovery: self.recovery.clone(),
            recover_at_most: std::time::Duration::from_secs(20),
            toolbar: true,
            status_bar: true,
            panels: true,
        }
    }

    fn id(&self, what: &str) -> String {
        self.made.set(self.made.get() + 1);
        format!("{what}-{}", self.made.get())
    }

    fn add_tab(&self, kind: i32, id: &str, title: &str) {
        self.tabs.borrow_mut().push((kind, id.to_string()));
        self.model.push(DemoTab { title: title.into(), kind, index: 0 });
        self.renumber();
        self.app.set_tab(i32::try_from(self.model.row_count()).unwrap_or(1) - 1);
    }

    /// Each tab's place in the hub's list of its kind.
    fn renumber(&self) {
        let mut next = [0, 0, 0];
        for i in 0..self.model.row_count() {
            let Some(mut t) = self.model.row_data(i) else { continue };
            if let Some(n) = usize::try_from(t.kind).ok().and_then(|k| next.get_mut(k)) {
                t.index = *n;
                *n += 1;
            }
            self.model.set_row_data(i, t);
        }
    }

    pub fn add_document(&self, doc: Document, flags: &[&str]) -> Option<String> {
        let title = doc.name().to_string();
        let mut s = EditorSession::new(doc, self.options())?;
        for f in flags {
            s.set_flag(f, true);
        }
        let id = self.id("editor");
        self.hub.add_editor(&id, s);
        self.add_tab(EDITOR, &id, &title);
        Some(id)
    }

    /// Opens something a provider has, without waiting for it.
    pub fn open(
        &self,
        name: &str,
        provider: Arc<dyn shellglow_editor::provider::DocumentProvider>,
        options: OpenOptions,
        flags: &[&str],
    ) -> Option<String> {
        let id = self.add_document(Document::untitled(name), flags)?;
        self.hub.with_editor(&id, |e| e.open(provider, options));
        Some(id)
    }

    /// The tabs the demo starts with.
    pub fn samples(&self) {
        self.add_document(Document::from_text("report.lua", samples::SCRIPT), &[]);
        self.open("service.toml", Arc::new(self.remote.clone()), OpenOptions::default(), &["remote"]);
        let viewer = OpenOptions { read_only: true, ..OpenOptions::default() };
        if let Some(id) = self.open("service.log", Arc::new(self.log.clone()), viewer, &[]) {
            self.hub.with_editor(&id, |e| e.set_follow(true));
        }
        let (old, new) = (self.say("old", "nginx.conf"), self.say("new", "nginx.conf"));
        self.compare(&old, samples::OLD, &new, samples::NEW, "nginx");
        self.bytes("program.bin", Arc::new(MemoryProvider::new("program.bin", samples::bytes())));
        self.app.set_tab(0);
    }

    fn compare(&self, old: &str, a: &str, new: &str, b: &str, language: &str) {
        self.compare_sides(DiffSide::editable(old, a), DiffSide::editable(new, b), language);
    }

    fn compare_sides(&self, old: DiffSide, new: DiffSide, language: &str) {
        let title = format!("{} ↔ {}", old.title, new.title);
        let session = DiffSession::new(
            old,
            new,
            DiffOptions::default(),
            &EditorConfig::default(),
            language,
            &self.languages,
            Box::new(SystemClipboard::default()),
        );
        let Some(session) = session else { return };
        let id = self.id("diff");
        self.hub.add_diff(&id, session);
        self.add_tab(DIFF, &id, &title);
    }

    fn bytes(&self, name: &str, provider: Arc<dyn shellglow_editor::provider::DocumentProvider>) {
        let Some(s) = HexSession::new(name, Arc::new(ProviderBytes(provider)), &EditorConfig::default())
        else {
            return;
        };
        let id = self.id("hex");
        self.hub.add_hex(&id, s);
        self.add_tab(HEX, &id, name);
    }

    pub fn open_path(&self, path: PathBuf) {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.open(&name, Arc::new(LocalFileProvider::new(path)), OpenOptions::default(), &[]);
    }

    fn choose_file(&self) {
        // The system's dialog waits, so it waits on a thread of its own.
        std::thread::spawn(|| {
            if let Some(p) = rfd::FileDialog::new().pick_file() {
                on_window(move |d| d.open_path(p));
            }
        });
    }

    fn heard(&self, id: &str, e: HubEvent) {
        match e {
            HubEvent::Editor(SessionEvent::NewRequested) => {
                self.add_document(Document::untitled(self.say("untitled", "")), &[]);
            }
            HubEvent::Editor(SessionEvent::OpenRequested) => self.choose_file(),
            HubEvent::Editor(SessionEvent::SaveAsRequested) => {
                let id = id.to_string();
                let name = self.hub.with_editor(&id, |e| e.document().name().to_string()).unwrap_or_default();
                std::thread::spawn(move || {
                    let to = rfd::FileDialog::new().set_file_name(name).save_file();
                    on_window(move |d| {
                        d.hub.with_editor(&id, |e| match to {
                            Some(p) => {
                                let place = p.to_string_lossy().into_owned();
                                e.save_as(Arc::new(LocalFileProvider::new(p)), &place);
                            }
                            None => e.save_cancelled(),
                        });
                    });
                });
            }
            HubEvent::Editor(SessionEvent::DirtyChanged(_) | SessionEvent::Saved | SessionEvent::Opened) => {
                self.retitle(id);
            }
            HubEvent::Editor(SessionEvent::CloseRequested) => {
                self.remove(id);
                if self.quitting.get() && self.quit() {
                    let _ = self.app.hide();
                }
            }
            HubEvent::Editor(SessionEvent::CloseCancelled) => self.quitting.set(false),
            HubEvent::Editor(SessionEvent::HexRequested(p)) => {
                let name = self.hub.with_editor(id, |e| e.document().name().to_string()).unwrap_or_default();
                self.remove(id);
                self.bytes(&name, p);
            }
            HubEvent::Editor(SessionEvent::Action(a)) => self.act(id, &a),
            HubEvent::Editor(SessionEvent::RecoveryChanged { status, .. }) => {
                if let RecoveryStatus::NotKept(why) | RecoveryStatus::NotRemoved(why) = status {
                    eprintln!("recovery copy: {why}");
                }
            }
            HubEvent::Editor(SessionEvent::TextChanged(_) | SessionEvent::OpenLocation(_)) => {}
            // What a comparison changed could go back to the document it came from here.
            HubEvent::Diff(DiffEvent::Changed(Side::Old | Side::New)) => {}
        }
    }

    fn act(&self, id: &str, action: &str) {
        match action {
            "demo.run" => {
                let (intro, running) = (self.say("no-scripts", ""), self.say("running", ""));
                let missing = self.say("not-there", "/var/log/report.txt");
                let lines = self.hub.with_editor(id, |e| e.document().text().len_lines()).unwrap_or(0);
                let read = self.say("lines-read", &lines.to_string());
                self.hub.with_editor(id, |e| {
                    e.set_flag("running", true);
                    e.show_panel(PanelTab::Output);
                    let out = &mut e.panel.output;
                    out.line(OutputKind::Status, &intro);
                    out.line(OutputKind::Normal, &read);
                    out.line(OutputKind::Error, &missing);
                    e.panel.status = Some((running, OutputKind::Status));
                });
            }
            "demo.stop" => {
                let stopped = self.say("stopped", "");
                self.hub.with_editor(id, |e| {
                    e.set_flag("running", false);
                    e.panel.output.line(OutputKind::Status, &stopped);
                    e.panel.status = Some((stopped, OutputKind::Error));
                });
            }
            "demo.compare" => {
                let found = self.hub.with_editor(id, |e| {
                    let d = e.document();
                    (d.name().to_string(), d.provider().cloned(), d.snapshot(), e.language().to_string())
                });
                let Some((name, provider, now, language)) = found else { return };
                let id = id.to_string();
                // A server can take its time to answer, so it is asked on a thread of its own.
                std::thread::spawn(move || {
                    // Read as the editor reads it: in the document's encoding, and not more than it would open.
                    let options =
                        OpenOptions { encoding: Some(now.format.encoding), ..OpenOptions::default() };
                    // One never saved has nothing there yet.
                    let saved = provider.map_or_else(
                        || Ok(Document::untitled(name.clone())),
                        |p| Document::open(p, &options).map_err(|e| e.to_string()),
                    );
                    let now = Document::from_text(name.clone(), &now.text.to_string());
                    on_window(move |d| d.compare_saved(&id, &name, saved, now, &language));
                });
            }
            "demo.elsewhere" => {
                let text = samples::CONFIG.replace("keep = 14", "keep = 30");
                self.remote.server().replace_externally(text);
                self.hub.with_editor(id, |e| e.check_external());
            }
            _ => {}
        }
    }

    /// Shows what is saved beside what is in the editor, or says why it can't be read.
    fn compare_saved(
        &self,
        id: &str,
        name: &str,
        saved: Result<Document, String>,
        now: Document,
        language: &str,
    ) {
        match saved {
            Ok(document) => {
                let old = DiffSide { title: self.say("saved", name), document, editable: false };
                let new = DiffSide { title: name.into(), document: now, editable: true };
                self.compare_sides(old, new, language);
            }
            Err(why) => {
                let said = self.say("not-compared", &why);
                self.hub.with_editor(id, |e| {
                    e.show_panel(PanelTab::Output);
                    e.panel.output.line(OutputKind::Error, &said);
                });
            }
        }
    }

    fn retitle(&self, id: &str) {
        let place = self.tabs.borrow().iter().position(|t| t.1 == id);
        let said = self.hub.with_editor(id, |e| (e.document().name().to_string(), e.document().is_dirty()));
        if let (Some(i), Some((name, dirty))) = (place, said)
            && let Some(mut t) = self.model.row_data(i)
        {
            t.title = if dirty { format!("● {name}") } else { name }.into();
            self.model.set_row_data(i, t);
        }
    }

    /// A tab's ✕: an editor is asked first whether anything would be lost.
    fn close(&self, i: usize) {
        let tab = self.tabs.borrow().get(i).cloned();
        match tab {
            Some((EDITOR, id)) => {
                self.app.set_tab(i32::try_from(i).unwrap_or(0));
                self.hub.with_editor(&id, EditorSession::request_close);
            }
            Some((_, id)) => self.remove(&id),
            None => {}
        }
    }

    fn remove(&self, id: &str) {
        let Some(i) = self.tabs.borrow().iter().position(|t| t.1 == id) else { return };
        self.tabs.borrow_mut().remove(i);
        self.model.remove(i);
        if let Some(mut s) = self.hub.remove_editor(id) {
            s.clear_sensitive();
        }
        self.hub.remove_diff(id);
        self.hub.remove_hex(id);
        self.renumber();
        let last = i32::try_from(self.model.row_count()).unwrap_or(0) - 1;
        self.app.set_tab(self.app.get_tab().min(last).max(0));
    }

    /// Whether the window can close now. When something is unsaved, its tab asks, one at a time.
    fn quit(&self) -> bool {
        let Some(id) = self.hub.unsaved().into_iter().next() else { return true };
        self.quitting.set(true);
        let place = self.tabs.borrow().iter().position(|t| t.1 == id);
        if let Some(i) = place {
            self.app.set_tab(i32::try_from(i).unwrap_or(0));
        }
        self.hub.with_editor(&id, EditorSession::request_close);
        false
    }
}

fn main() -> Result<(), slint::PlatformError> {
    let demo = Demo::new(Some(RecoveryStore::new(std::env::temp_dir().join("shellglow-editor-demo"))))?;
    let files: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    if files.is_empty() {
        demo.samples();
    }
    for f in files {
        demo.open_path(f);
    }
    DEMO.with(|d| *d.borrow_mut() = Some(demo.clone()));
    // The log goes on growing, for the tab that follows it.
    let grow = slint::Timer::default();
    let (log, n) = (demo.log.clone(), Cell::new(400));
    grow.start(slint::TimerMode::Repeated, Duration::from_millis(900), move || {
        log.append_externally(samples::log_line(n.get()).as_bytes());
        n.set(n.get() + 1);
    });
    demo.app.run()?;
    DEMO.with(|d| d.borrow_mut().take());
    Ok(())
}
