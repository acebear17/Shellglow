// SPDX-License-Identifier: GPL-3.0-only
//! Lua scripts in the window (ADR 0049, ADR 0056): the Scripts page, a script open in a tab, and a run from the
//! first press to its last line of output.
//!
//! The engine is `shellglow-script`'s, and everything is decided there: what a script may reach, what is asked
//! first, what the organisation allows, when a run ends. This is what a window adds to it. The library is listed
//! and changed from the Scripts page. A script is a document like any other (`doc.rs`), read and saved through
//! the library, so its versions and the rule about changing scripts hold here too. A run writes to the panel
//! under its own document and to no other, and is stopped from there.
//!
//! Nothing here is done on the window's thread that reads a file or waits: the library and the engine are made
//! the first time they are needed, on a thread of the runtime, and what they came to arrives as a message the
//! window takes in ([`Ui::scripts_take_in`]). Opening, listing, importing and looking at a script never run it.

use crate::content::Content;
use crate::doc::Doc;
use crate::ui::{Ui, model, with_ui};
use crate::{ScriptField, ScriptRow};
use shellglow_core::access::FileSink;
use shellglow_core::engine::Core;
use shellglow_core::model::Id;
use shellglow_core::targets::Chosen;
use shellglow_core::words;
use shellglow_editor::catalog::{ApiCatalog, CatalogProvider};
use shellglow_editor::language::{
    CompletionItem, CompletionProvider, Diagnostic, DiagnosticsProvider, DocumentContext, Hover,
    HoverProvider, Severity as Shown, SignatureHelp, SignatureProvider,
};
use shellglow_editor::panels::OutputKind;
use shellglow_editor::provider::{
    Capabilities, DocumentProvider, ExternalChange, Loaded, Metadata, ProviderError, Sensitivity,
    VersionToken,
};
use shellglow_editor_ui::session::{EditorSession, PanelTab};
use shellglow_script::audit::ScriptAudit;
use shellglow_script::broker::{RuntimeApprover, RuntimeQuestion};
use shellglow_script::events::{EventKind, ExecutionEvent, LogEntry};
use shellglow_script::execution::{
    EngineParts, ExecutionRecord, ExecutionRequest, ScriptEngine, ScriptSource, Status, Validation,
};
use shellglow_script::history::History;
use shellglow_script::limits::Limits;
use shellglow_script::metadata::{Diagnostic as Found, ScriptMeta, Severity};
use shellglow_script::parameters::{ParamKind, Parameter};
use shellglow_script::permissions::{
    ApprovalStore, Authority, Capability, CapabilityInfo, Decision, Forbidden, PermissionRequest, ScopeKind,
};
use shellglow_script::policy::{PolicySource, ScriptPolicy};
use shellglow_script::protocol::{Answer, Interaction, Level, ReportData};
use shellglow_script::providers::core::CoreProviders;
use shellglow_script::providers::{BoxFuture, Interact, PResult, ScriptOrigin};
use shellglow_script::registry::{OnConflict, Origin, ScriptInfo, ScriptLibrary, TEMPLATES, Values};
use shellglow_script::worker::WorkerCommand;
use shellglow_script::{Error, ScriptError};
use slint::{ComponentHandle, Model};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;
use tokio::sync::{broadcast, oneshot};

/// Runs the script of the document in front.
pub const RUN: &str = "script.run";
/// Stops its run.
pub const STOP: &str = "script.stop";
/// Copies a script that came with Shellglow, to change the copy.
pub const COPY: &str = "script.copy";

/// What the id of a script that came with Shellglow begins with.
const BUILTIN: &str = "builtin:";
/// Where such a script says it is: it is in no folder.
const SHIPPED: &str = "Shellglow/";
/// The most rows of a table the panel lists; exporting it gives all of them.
const TABLE_ROWS: usize = 200;
/// The most characters of one cell the panel shows.
const CELL: usize = 60;
/// How long the scripts get to end when Shellglow closes.
pub const AT_CLOSE: Duration = Duration::from_secs(5);

/// What ties a document to a script of the library.
#[derive(Clone, Default)]
pub struct Link {
    /// The library's id of the script.
    pub id: String,
    /// What it is called: empty until its text was read.
    pub title: String,
    /// It came with Shellglow: it is only read here, and copied to be changed.
    pub builtin: bool,
    /// A run of it was asked for and has not ended.
    pub busy: bool,
    /// How often a run of it was asked for here: which run it is that hasn't ended.
    pub runs: u64,
    /// The execution its panel shows, from the moment the engine named it.
    pub exec: Option<String>,
    /// Stop was pressed before the engine had named the execution.
    pub stop: bool,
    /// It was run from the list: it runs as soon as its text is there.
    pub run_when_read: bool,
    /// The last table a run showed, to export.
    pub report: Option<ReportData>,
}

/// What the window does once work on another thread ended.
type Later = Box<dyn FnOnce(&Rc<Ui>) + Send>;

/// What reaches the window from the threads the scripts work on.
pub enum Msg {
    /// Work that ended, with what the window does about it, in the window that asked.
    Then(u32, Later),
    /// The engine named the execution a document asked for. Sent before anything of it can be said.
    Bound {
        doc: Id,
        exec: String,
    },
    Event(ExecutionEvent),
    /// Events came faster than they were taken: some are missing.
    Missed,
    /// A script asks the person something.
    Ask {
        from: ScriptOrigin,
        q: Interaction,
        reply: oneshot::Sender<Answer>,
    },
    /// A script reaches for something that wasn't approved before it ran.
    Approve {
        q: RuntimeQuestion,
        reply: oneshot::Sender<Decision>,
    },
}

/// The window was told there is something to take in, and hasn't taken it yet.
static POKED: AtomicBool = AtomicBool::new(false);

fn tell(tx: &Sender<Msg>, msg: Msg) {
    if tx.send(msg).is_ok() && !POKED.swap(true, Ordering::SeqCst) {
        // No window's loop runs in a test: there the test takes in what arrived.
        let _ = slint::invoke_from_event_loop(|| with_ui(|ui| ui.scripts_take_in()));
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The organisation's and the person's settings, read again each time the engine asks.
struct AppPolicy(shellglow_core::settings::Settings);

impl PolicySource for AppPolicy {
    fn current(&self) -> ScriptPolicy {
        ScriptPolicy::read(&self.0)
    }
}

/// What a script asks of the person goes to the window, and waits there for an answer.
struct Bridge {
    tx: Sender<Msg>,
}

impl Interact for Bridge {
    fn ask<'a>(&'a self, from: &'a ScriptOrigin, q: &'a Interaction) -> BoxFuture<'a, PResult<Answer>> {
        let (reply, answer) = oneshot::channel();
        tell(&self.tx, Msg::Ask { from: from.clone(), q: q.clone(), reply });
        // A window that is gone answers nothing: the question was closed.
        Box::pin(async move { Ok(answer.await.unwrap_or(Answer::Dismissed)) })
    }
    // Both also come as events of the run, which is where the window shows them.
    fn notify(&self, _: &ScriptOrigin, _: &str) {}
    fn show_report(&self, _: &ScriptOrigin, _: &ReportData) {}
}

impl RuntimeApprover for Bridge {
    fn ask<'a>(&'a self, q: &'a RuntimeQuestion) -> BoxFuture<'a, Decision> {
        let (reply, answer) = oneshot::channel();
        tell(&self.tx, Msg::Approve { q: q.clone(), reply });
        Box::pin(async move { answer.await.unwrap_or(Decision::Deny) })
    }
}

/// The worker's program, when it was installed beside Shellglow (ADR 0049 D3): then every script runs in it,
/// shut in by the system (ADR 0056). Without it only a person's own scripts run, in Shellglow itself.
fn worker() -> Option<WorkerCommand> {
    if !cfg!(any(windows, target_os = "linux")) {
        // No other system can shut the worker in yet, and it never runs otherwise.
        return None;
    }
    let name = if cfg!(windows) { "shellglow-script-worker.exe" } else { "shellglow-script-worker" };
    let program = std::env::current_exe().ok()?.parent()?.join(name);
    program.is_file().then(|| {
        let_contained_run(&program);
        WorkerCommand { program, args: Vec::new() }
    })
}

/// Windows starts the worker as a restricted app package, which must be allowed to read and run the worker's
/// file (ADR 0056 D4). Folders under Program Files allow it. A folder of the person's own doesn't (an install
/// for one account, the portable folder), and no setup ran that could: the grant is made here, on that one
/// file, to read and run it and nothing more. Where it can't be made the worker says why when it is started.
#[cfg(windows)]
fn let_contained_run(program: &Path) {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const NO_WINDOW: u32 = 0x0800_0000;
    let inside =
        |var: &str| std::env::var_os(var).is_some_and(|root| program.starts_with(PathBuf::from(root)));
    if inside("ProgramFiles") || inside("ProgramFiles(x86)") || inside("ProgramW6432") {
        return;
    }
    let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into()));
    let _ = Command::new(system.join("System32").join("icacls.exe"))
        .arg(program)
        .args(["/grant", "*S-1-15-2-2:(RX)"])
        .creation_flags(NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

#[cfg(not(windows))]
fn let_contained_run(_: &Path) {}

/// The part of scripting that is used off the window's thread: the library and the engine, made when first
/// needed.
pub struct Shared {
    core: Arc<Core>,
    tx: Sender<Msg>,
    library: Mutex<Option<Arc<ScriptLibrary>>>,
    engine: Mutex<Option<ScriptEngine>>,
}

impl Shared {
    /// Where everything of scripts is kept: in the profile, like the rest of what Shellglow keeps.
    fn dir(&self) -> PathBuf {
        self.core.profile().join("scripts")
    }

    /// The folder the scripts' own files are in.
    pub fn folder(&self) -> PathBuf {
        self.dir().join("library")
    }

    fn tell(&self, msg: Msg) {
        tell(&self.tx, msg);
    }

    /// The library, opened the first time it is asked for. It reads the folder: never on the window's thread.
    pub fn library(&self) -> Result<Arc<ScriptLibrary>, String> {
        let mut kept = lock(&self.library);
        if let Some(library) = kept.as_ref() {
            return Ok(library.clone());
        }
        let policy: Arc<dyn PolicySource> = Arc::new(AppPolicy(self.core.settings.clone()));
        let library = Arc::new(ScriptLibrary::open(self.dir(), policy).map_err(|e| e.to_string())?);
        *kept = Some(library.clone());
        Ok(library)
    }

    /// The engine, when a run made it already. Asking never makes it.
    pub fn made(&self) -> Option<ScriptEngine> {
        lock(&self.engine).clone()
    }

    /// The engine, made the first time something is to run. Never on the window's thread.
    pub fn engine(&self) -> Result<ScriptEngine, String> {
        let library = self.library()?;
        let mut kept = lock(&self.engine);
        if let Some(engine) = kept.as_ref() {
            return Ok(engine.clone());
        }
        let engine = self.build(library).map_err(|e| e.to_string())?;
        *kept = Some(engine.clone());
        Ok(engine)
    }

    fn build(&self, library: Arc<ScriptLibrary>) -> shellglow_script::Result<ScriptEngine> {
        let (profile, dir) = (self.core.profile().to_path_buf(), self.dir());
        let bridge = Arc::new(Bridge { tx: self.tx.clone() });
        // No approval reaches into Shellglow's own folders: the profile, and where the vault is.
        let mut forbidden = vec![profile];
        forbidden.extend(shellglow_osbind::vault_folder().ok());
        let sink = FileSink::open(dir.join("audit.jsonl")).map_err(|e| Error::Store(e.to_string()))?;
        let engine = ScriptEngine::new(EngineParts {
            library,
            providers: CoreProviders::new(self.core.clone()).providers(bridge.clone(), None),
            policy: Arc::new(AppPolicy(self.core.settings.clone())),
            approvals: ApprovalStore::open(dir.join("approvals.json"))?,
            history: History::open(dir.join("history.jsonl"))?,
            audit: ScriptAudit::new(Arc::new(sink)),
            scrub: self.core.secrets.clone(),
            forbidden: Forbidden(forbidden),
            limits: Limits::default(),
            worker: worker(),
            approver: Some(bridge),
            app_version: env!("CARGO_PKG_VERSION").into(),
            runtime: self.core.runtime.clone(),
            max_running: 8,
        });
        // What is older than the history is kept goes. A list that can't be cut now is cut the next time.
        let _ = engine.prune_history();
        self.listen(engine.subscribe());
        Ok(engine)
    }

    /// Hands every event of every run to the window. It waits for the next one: nothing is asked in between.
    fn listen(&self, mut events: broadcast::Receiver<ExecutionEvent>) {
        let tx = self.tx.clone();
        self.core.runtime.spawn(async move {
            loop {
                let msg = match events.recv().await {
                    Ok(e) => Msg::Event(e),
                    Err(broadcast::error::RecvError::Lagged(_)) => Msg::Missed,
                    Err(broadcast::error::RecvError::Closed) => break,
                };
                tell(&tx, msg);
            }
        });
    }

    /// Whether a document's place is that of a script of the library.
    fn is_script(&self, place: &str) -> bool {
        place.starts_with(SHIPPED) || Path::new(place).starts_with(self.folder())
    }

    /// Stops every run and waits a moment for them to end: Shellglow is closing.
    pub async fn close(&self) {
        if let Some(engine) = self.made() {
            engine.shutdown(AT_CLOSE).await;
        }
    }
}

// ---- a script as a document ----

/// Reads and saves a script of the library for the editor. Saving goes through the library, so the text before
/// is kept as a version, a change made elsewhere meanwhile is never written over, and the organisation's rule
/// about changing scripts holds.
pub struct ScriptFile {
    shared: Arc<Shared>,
    id: String,
}

impl ScriptFile {
    fn library(&self) -> Result<Arc<ScriptLibrary>, ProviderError> {
        self.shared.library().map_err(ProviderError::Other)
    }
    /// Where a script is, as the editor shows it.
    fn place(library: &ScriptLibrary, info: &ScriptInfo) -> String {
        if info.origin == Origin::Builtin {
            return format!("{SHIPPED}{}/{}", info.folder, info.file_name);
        }
        let folder = info.folder.split('/').filter(|part| !part.is_empty());
        let path = folder.fold(library.root().join("library"), |path, part| path.join(part));
        path.join(&info.file_name).to_string_lossy().into_owned()
    }
}

fn provider_error(e: Error) -> ProviderError {
    match e {
        Error::NotFound(_) => ProviderError::NotFound,
        Error::Conflict(_) => ProviderError::Conflict { current: None },
        Error::Policy(_) => ProviderError::Other(words::say("Changing scripts is turned off")),
        Error::Io(e) => ProviderError::from_io(e),
        e => ProviderError::Other(e.to_string()),
    }
}

impl DocumentProvider for ScriptFile {
    fn metadata(&self) -> Result<Metadata, ProviderError> {
        let library = self.library()?;
        let script = library.get(&self.id).map_err(provider_error)?;
        let policy = ScriptPolicy::read(&self.shared.core.settings);
        Ok(Metadata {
            name: script.info.file_name.clone(),
            location: Self::place(&library, &script.info),
            size: Some(script.source.len() as u64),
            modified: None,
            read_only: script.info.origin == Origin::Builtin || !policy.enabled || !policy.allow_edit,
            sensitivity: Sensitivity::Ordinary,
        })
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            save: !self.id.starts_with(BUILTIN),
            save_as: false,
            detect_changes: true,
            read_range: false,
            follow: false,
        }
    }

    fn load(&self) -> Result<Loaded, ProviderError> {
        let script = self.library()?.get(&self.id).map_err(provider_error)?;
        let version = Some(VersionToken(script.info.content_hash));
        Ok(Loaded { bytes: script.source.into_bytes(), version })
    }

    fn save(
        &self,
        bytes: &[u8],
        expected: Option<&VersionToken>,
    ) -> Result<Option<VersionToken>, ProviderError> {
        let library = self.library()?;
        let text = std::str::from_utf8(bytes)
            .map_err(|_| ProviderError::Other(words::say("A script is saved as UTF-8 text")))?;
        // Without a version to hold it to, the person chose to write over whatever is there now.
        let expected = match expected {
            Some(version) => version.0.clone(),
            None => library.get(&self.id).map_err(provider_error)?.info.content_hash,
        };
        let saved = library.save(&self.id, text, &expected).map_err(provider_error)?;
        Ok(Some(VersionToken(saved.content_hash)))
    }

    fn check_external_changes(&self, known: Option<&VersionToken>) -> Result<ExternalChange, ProviderError> {
        match self.library()?.get(&self.id) {
            Err(Error::NotFound(_)) => Ok(ExternalChange::Deleted),
            // Its file was deleted outside Shellglow, which the library hasn't looked for yet.
            Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => Ok(ExternalChange::Deleted),
            Err(e) => Err(provider_error(e)),
            Ok(script) if known.is_some_and(|k| k.0 == script.info.content_hash) => {
                Ok(ExternalChange::Unchanged)
            }
            Ok(script) => Ok(ExternalChange::Modified(Some(VersionToken(script.info.content_hash)))),
        }
    }
}

/// What is wrong with a Lua document, found by reading it: nothing of it runs. Any Lua file is told of a mistake
/// in its syntax; a script of the library is also held to what Shellglow asks of a script.
pub struct LuaProblems(pub Arc<Shared>);

impl DiagnosticsProvider for LuaProblems {
    fn diagnostics(&self, ctx: &DocumentContext<'_>) -> Vec<Diagnostic> {
        let text = ctx.text.to_string();
        let ours = ctx.uri.is_some_and(|place| self.0.is_script(place));
        let found = match self.0.library().ok().filter(|_| ours) {
            Some(library) => {
                shellglow_script::execution::check_source(&library, env!("CARGO_PKG_VERSION"), &text)
            }
            None => match shellglow_script::vm::check_syntax(&text, "script") {
                Ok(()) => Vec::new(),
                Err((line, message)) => vec![Found::error(line, "syntax", message)],
            },
        };
        found.iter().map(|d| problem(ctx.text, d)).collect()
    }
}

/// A problem of a script at its line, as the editor marks it. Line 0 is the whole script: its first line.
fn problem(text: &shellglow_editor::text::Text, d: &Found) -> Diagnostic {
    let line = (d.line as usize).saturating_sub(1).min(text.len_lines().saturating_sub(1));
    Diagnostic {
        range: text.line_start(line)..text.line_end(line),
        severity: match d.severity {
            Severity::Error => Shown::Error,
            Severity::Warning => Shown::Warning,
            Severity::Info => Shown::Information,
        },
        message: d.message.clone(),
        source: Some("Shellglow".into()),
        code: Some(d.code.clone()),
    }
}

/// What a script can call, for the editor to offer, explain and complete: `shellglow.` and what follows. Read
/// the first time a script asks, and only in scripts of the library.
pub struct LuaApi {
    shared: Arc<Shared>,
    catalog: OnceLock<Option<CatalogProvider>>,
}

impl LuaApi {
    pub fn new(shared: Arc<Shared>) -> Self {
        Self { shared, catalog: OnceLock::new() }
    }
    fn of(&self, ctx: &DocumentContext<'_>) -> Option<&CatalogProvider> {
        if !ctx.uri.is_some_and(|place| self.shared.is_script(place)) {
            return None;
        }
        let read = || ApiCatalog::from_json(&shellglow_script::documentation::editor_catalog()).ok();
        self.catalog.get_or_init(|| read().map(CatalogProvider::with)).as_ref()
    }
}

impl CompletionProvider for LuaApi {
    fn trigger_characters(&self) -> &[char] {
        &['.', ':']
    }
    fn completions(&self, ctx: &DocumentContext<'_>, pos: usize) -> Vec<CompletionItem> {
        self.of(ctx).map(|c| c.completions(ctx, pos)).unwrap_or_default()
    }
}

impl SignatureProvider for LuaApi {
    fn signature_trigger_characters(&self) -> &[char] {
        &['(', ',']
    }
    fn signature_help(&self, ctx: &DocumentContext<'_>, pos: usize) -> Option<SignatureHelp> {
        self.of(ctx)?.signature_help(ctx, pos)
    }
}

impl HoverProvider for LuaApi {
    fn hover(&self, ctx: &DocumentContext<'_>, pos: usize) -> Option<Hover> {
        self.of(ctx)?.hover(ctx, pos)
    }
}

// ---- the form ----

/// What a line of the form is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Words only.
    Words = 0,
    Text = 1,
    Number = 2,
    YesNo = 3,
    OneOf = 4,
    File = 5,
    Folder = 6,
    SeveralOf = 7,
}

/// One line of the form: something said, or something asked.
#[derive(Clone, Debug)]
pub struct Field {
    pub kind: Kind,
    /// What the answer is for: a parameter's name, a capability's.
    pub name: String,
    pub label: String,
    pub note: String,
    pub text: String,
    pub on: bool,
    pub options: Vec<String>,
    /// What each option stands for, where that isn't what it says (a host's id for its name).
    pub values: Vec<String>,
    pub index: usize,
    pub picked: Vec<bool>,
    pub problem: String,
    /// It says something to look at twice.
    pub strong: bool,
}

impl Field {
    fn new(kind: Kind, name: &str, label: &str) -> Self {
        Self {
            kind,
            name: name.into(),
            label: label.into(),
            note: String::new(),
            text: String::new(),
            on: false,
            options: Vec::new(),
            values: Vec::new(),
            index: 0,
            picked: Vec::new(),
            problem: String::new(),
            strong: false,
        }
    }
    fn words(text: &str) -> Self {
        Self::new(Kind::Words, "", text)
    }
    fn noted(mut self, note: &str) -> Self {
        self.note = note.into();
        self
    }
    /// What was chosen of the options, as what it stands for.
    fn choice(&self) -> String {
        let from = if self.values.is_empty() { &self.options } else { &self.values };
        from.get(self.index).cloned().unwrap_or_default()
    }
    fn row(&self) -> ScriptField {
        let options: Vec<slint::SharedString> = self.options.iter().map(Into::into).collect();
        ScriptField {
            kind: self.kind as i32,
            name: self.name.as_str().into(),
            label: self.label.as_str().into(),
            note: self.note.as_str().into(),
            text: self.text.as_str().into(),
            on: self.on,
            options: model(options),
            index: i32::try_from(self.index).unwrap_or(0),
            picked: model(self.picked.clone()),
            problem: self.problem.as_str().into(),
            strong: self.strong,
        }
    }
}

/// How a form was answered.
pub struct Answered {
    /// 0: closed without an answer. 1: its first button. 2: its second.
    pub how: i32,
    pub fields: Vec<Field>,
    /// The hosts chosen, by id, when it asked for hosts.
    pub hosts: Vec<String>,
}

/// What is wrong with an answer: the line it is about (none: the whole form), and what to say.
type Wrong = Vec<(Option<usize>, String)>;
type Check = Box<dyn Fn(&Ui, &[Field], &[String]) -> Wrong>;
/// What becomes of a form's answer.
type Answering = Box<dyn FnOnce(&Rc<Ui>, Answered)>;

/// A dialog of the app that a script's run fills: what it needs before it starts, what it may do, what it asks
/// while it runs. Its title says which script it is about, and nothing of it is a script's to draw.
pub struct Form {
    title: String,
    note: String,
    fields: Vec<Field>,
    /// The hosts are chosen in it too, starting from these.
    hosts: Option<Chosen>,
    yes: String,
    other: String,
    no: String,
    danger: bool,
    /// The execution it belongs to: it goes when that ends.
    exec: Option<String>,
    /// The document it belongs to: it goes when that closes.
    doc: Option<Id>,
    check: Option<Check>,
    then: Answering,
}

/// The scripts as the window keeps them.
pub struct Scripts {
    pub shared: Arc<Shared>,
    arriving: Receiver<Msg>,
    /// The document each execution writes to.
    runs: RefCell<HashMap<String, Id>>,
    /// What the page lists, as the library last gave it.
    listed: RefCell<Vec<ScriptInfo>>,
    /// The form on screen, and those that wait for it to be answered.
    form: RefCell<Option<Form>>,
    waiting: RefCell<VecDeque<Form>>,
    /// The hosts and values each script was last run with, until Shellglow closes.
    last: RefCell<HashMap<String, (Chosen, Values)>>,
}

impl Scripts {
    pub fn new(core: &Arc<Core>) -> Self {
        let (tx, arriving) = channel();
        let shared =
            Arc::new(Shared { core: core.clone(), tx, library: Mutex::default(), engine: Mutex::default() });
        Self {
            shared,
            arriving,
            runs: RefCell::default(),
            listed: RefCell::default(),
            form: RefCell::default(),
            waiting: RefCell::default(),
            last: RefCell::default(),
        }
    }

    /// Whether a form is on screen.
    pub fn asking(&self) -> bool {
        self.form.borrow().is_some()
    }
}

/// What a run needs before it starts, read from its text.
struct Checked {
    found: Vec<Found>,
    meta: ScriptMeta,
}

/// What launching a run came to.
struct Launched {
    exec: String,
    validation: Validation,
    /// It was approved and still couldn't start.
    failed: Option<ScriptError>,
}

/// A script's text under another name: the `@name` line of its header says the new one. A script without
/// that line is called as its file is, and its text stays as it is.
fn with_name(source: &str, name: &str) -> String {
    let name: String = name.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let mut out = String::with_capacity(source.len() + name.len());
    let mut header = true;
    for (at, line) in source.split_inclusive('\n').enumerate() {
        let said = line.trim();
        let comment = said.strip_prefix("--");
        // The header is the comments at the top (after a `#!` line, if there is one), as the engine reads it.
        if header && !said.is_empty() && comment.is_none() && !(at == 0 && said.starts_with("#!")) {
            header = false;
        }
        let key = comment.and_then(|c| c.trim_start().strip_prefix("@name"));
        if header && key.is_some_and(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace)) {
            let end = &line[line.trim_end_matches(['\n', '\r']).len()..];
            out.push_str(&format!("-- @name {}{end}", name.trim()));
            header = false;
        } else {
            out.push_str(line);
        }
    }
    out
}

/// Gives a script of the library the name the person typed in its header too, where the list reads it from.
/// Where changing scripts is turned off it keeps the name its text gives it.
fn named(library: &ScriptLibrary, info: ScriptInfo, name: &str) -> ScriptInfo {
    let Ok(script) = library.get(&info.id) else { return info };
    let text = with_name(&script.source, name);
    if text == script.source {
        return info;
    }
    library.save(&info.id, &text, &script.info.content_hash).unwrap_or(info)
}

fn elapsed(ms: u64) -> String {
    match ms {
        0..10_000 => format!("{}.{} s", ms / 1000, (ms % 1000) / 100),
        10_000..60_000 => format!("{} s", ms / 1000),
        _ => format!("{} min {} s", ms / 60_000, (ms % 60_000) / 1000),
    }
}

/// The line a Lua message is about, such as `name.lua:12: attempt to call a nil value`.
fn line_in(message: &str) -> Option<usize> {
    message.split(':').skip(1).take(2).find_map(|part| part.trim().parse().ok()).filter(|line| *line > 0)
}

/// A table as lines of text, its columns under one another.
fn table(report: &ReportData) -> Vec<String> {
    let cell = |v: Option<&serde_json::Value>| {
        let text = match v {
            Some(serde_json::Value::String(s)) => s.replace(['\n', '\r'], " "),
            Some(serde_json::Value::Null) | None => String::new(),
            Some(other) => other.to_string(),
        };
        match text.char_indices().nth(CELL) {
            Some((cut, _)) => format!("{}…", text.get(..cut).unwrap_or_default()),
            None => text,
        }
    };
    let rows: Vec<Vec<String>> = report
        .rows
        .iter()
        .take(TABLE_ROWS)
        .map(|row| report.columns.iter().map(|c| cell(row.get(c))).collect())
        .collect();
    let wide = |i: usize, name: &String| {
        let cells = rows.iter().filter_map(|r| r.get(i)).map(|c| c.chars().count());
        cells.max().unwrap_or(0).max(name.chars().count())
    };
    let widths: Vec<usize> = report.columns.iter().enumerate().map(|(i, c)| wide(i, c)).collect();
    let line = |cells: &[String]| {
        let padded = cells.iter().zip(&widths).map(|(c, w)| format!("{c:<w$}"));
        padded.collect::<Vec<_>>().join("  ").trim_end().to_string()
    };
    let mut out = vec![line(&report.columns)];
    out.push(widths.iter().map(|w| "─".repeat(*w)).collect::<Vec<_>>().join("  "));
    out.extend(rows.iter().map(|r| line(r)));
    out
}

/// Whether a script works on hosts the person chooses: it asks for something on a host, or reads the choice.
fn wants_hosts(meta: &ScriptMeta, text: &str) -> bool {
    meta.requested().iter().any(on_a_host) || text.contains("hosts.selected")
}

fn on_a_host(c: &Capability) -> bool {
    matches!(c.scope(), ScopeKind::Host | ScopeKind::HostAndLocalRead | ScopeKind::HostAndLocalWrite)
}

/// The values the form holds, as the engine takes them. A line left empty gives nothing, so the script's own
/// default counts.
fn values_of(declared: &[Parameter], fields: &[Field]) -> Values {
    use serde_json::Value;
    let mut out = Values::new();
    for p in declared {
        let Some(f) = fields.iter().find(|f| f.name == p.name) else { continue };
        let text = f.text.trim();
        let ticked = f.options.iter().zip(&f.picked).filter(|(_, on)| **on);
        let value = match f.kind {
            Kind::YesNo => Some(Value::Bool(f.on)),
            Kind::OneOf => Some(f.choice()).filter(|c| !c.is_empty()).map(Value::String),
            Kind::SeveralOf => Some(Value::Array(ticked.map(|(o, _)| Value::String(o.clone())).collect())),
            _ if text.is_empty() => None,
            Kind::Number if p.kind == ParamKind::Integer => {
                Some(text.parse::<i64>().map_or_else(|_| Value::String(text.into()), Value::from))
            }
            Kind::Number if p.kind == ParamKind::Number => {
                Some(text.parse::<f64>().map_or_else(|_| Value::String(text.into()), Value::from))
            }
            _ => Some(Value::String(text.into())),
        };
        if let Some(value) = value {
            out.insert(p.name.clone(), value);
        }
    }
    out
}

impl Ui {
    /// Words about scripts, in the person's language.
    pub fn script_word(&self, id: &str, a: &str, b: &str) -> String {
        self.app.global::<crate::ScriptWords>().invoke_say(id.into(), a.into(), b.into()).into()
    }

    /// Scripts are turned off by the organisation.
    pub fn scripts_off(&self) -> bool {
        !self.core.settings.bool("scripts.enabled")
    }

    fn script_may(&self, key: &str) -> bool {
        !self.scripts_off() && self.core.settings.bool(key)
    }

    // ---- between the threads ----

    /// Does something with the scripts off the window's thread, then comes back with what it came to.
    fn script_work<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Shared) -> T + Send + 'static,
        then: impl FnOnce(&Rc<Ui>, T) + Send + 'static,
    ) {
        let (shared, win) = (self.scripts.shared.clone(), self.win.get());
        self.core.runtime.spawn_blocking(move || {
            let done = work(&shared);
            shared.tell(Msg::Then(win, Box::new(move |ui| then(ui, done))));
        });
    }

    /// Takes in what the scripts' threads sent: work that ended, what a run said, what a script asks.
    pub fn scripts_take_in(self: &Rc<Self>) {
        POKED.store(false, Ordering::SeqCst);
        while let Ok(msg) = self.scripts.arriving.try_recv() {
            match msg {
                Msg::Then(win, then) => {
                    // A window that closed meanwhile has nobody to tell: the main one takes it.
                    let gone = win != 0 && !self.wins.borrow().contains_key(&win);
                    self.within(if gone { 0 } else { win }, || then(self));
                }
                Msg::Bound { doc, exec } => self.script_bound(&doc, exec),
                Msg::Event(event) => self.script_event(event),
                Msg::Missed => self.script_missed(),
                Msg::Ask { from, q, reply } => self.script_asks(&from, q, reply),
                Msg::Approve { q, reply } => self.script_reaches(&q, reply),
            }
        }
    }

    // ---- the page ----

    /// Reads the library again and lists it. Nothing is read when scripts are turned off.
    pub fn refresh_scripts(self: &Rc<Self>) {
        let a = self.in_main(|| self.api());
        a.set_scripts_off(self.scripts_off());
        a.set_scripts_may_create(self.script_may("scripts.allow_create"));
        a.set_scripts_may_import(self.script_may("scripts.allow_import"));
        if self.scripts_off() {
            self.scripts.listed.borrow_mut().clear();
            a.set_scripts(model(Vec::new()));
            return;
        }
        let (search, run) = (a.get_script_search().to_string(), self.begin_run("scripts"));
        self.script_work(
            move |shared| {
                let library = shared.library()?;
                let found = if search.trim().is_empty() { library.list() } else { library.search(&search) };
                found.map_err(|e| e.to_string())
            },
            move |ui, found| {
                if ui.is_newest("scripts", run) {
                    ui.scripts_listed(found);
                }
            },
        );
    }

    fn scripts_listed(&self, found: Result<Vec<ScriptInfo>, String>) {
        let a = self.in_main(|| self.api());
        let listed = match found {
            Ok(listed) => {
                a.set_scripts_problem("".into());
                listed
            }
            Err(e) => {
                a.set_scripts_problem(self.script_word("library-failed", &e, "").into());
                Vec::new()
            }
        };
        *self.scripts.listed.borrow_mut() = listed;
        self.show_scripts();
    }

    /// The rows of the page: the person's scripts first, then what came with Shellglow, each under its heading.
    fn show_scripts(&self) {
        let listed = self.scripts.listed.borrow();
        let busy: Vec<String> = self.script_documents().iter().filter_map(|d| d.busy_script()).collect();
        let (may_edit, may_create, may_export) = (
            self.script_may("scripts.allow_edit"),
            self.script_may("scripts.allow_create"),
            self.script_may("scripts.allow_export"),
        );
        let mut rows = Vec::new();
        let mut group = None::<String>;
        for info in listed.iter() {
            let builtin = info.origin == Origin::Builtin;
            let heading = match (builtin, info.folder.as_str()) {
                (true, folder) => self.script_word(&format!("folder-{folder}"), "", ""),
                (false, "") => self.script_word("yours", "", ""),
                (false, folder) => self.script_word("yours-in", folder, ""),
            };
            if group.as_ref() != Some(&heading) {
                rows.push(ScriptRow { head: true, title: heading.as_str().into(), ..ScriptRow::default() });
                group = Some(heading);
            }
            let from = match info.origin {
                Origin::Imported => self.script_word("from-import", "", ""),
                Origin::Found => self.script_word("from-folder", "", ""),
                Origin::Builtin | Origin::Created => String::new(),
            };
            let version = Some(info.meta.version.as_str()).filter(|v| !v.is_empty()).map(|v| format!("v{v}"));
            let detail = [Some(info.meta.description.clone()), version, Some(from)]
                .into_iter()
                .flatten()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            rows.push(ScriptRow {
                id: info.id.as_str().into(),
                title: info.name.as_str().into(),
                detail: detail.into(),
                head: false,
                kind: match info.origin {
                    Origin::Builtin => 1,
                    Origin::Created => 0,
                    Origin::Imported | Origin::Found => 2,
                },
                running: busy.contains(&info.id),
                may_change: !builtin && may_edit,
                may_copy: may_create,
                may_export,
            });
        }
        let a = self.in_main(|| self.api());
        a.set_scripts(model(rows));
        a.set_scripts_running(i32::try_from(busy.len()).unwrap_or(i32::MAX));
    }

    /// What the palette offers about scripts: the page's own actions, and each script the page has listed.
    /// Nothing is read for it, and nothing when scripts are turned off: it would only be refused.
    pub fn script_palette(&self) -> Vec<(String, String, String, &'static str, Option<i64>)> {
        if self.scripts_off() {
            return Vec::new();
        }
        let page = self.say("page-scripts", "", "");
        let mut items = Vec::new();
        let mut offer = |what: &str, icon: &'static str| {
            let title = self.script_word(&format!("do-{what}"), "", "");
            items.push((format!("scripts:{what}"), title, page.clone(), icon, None));
        };
        if self.script_may("scripts.allow_create") {
            offer("new", "plus");
        }
        if self.script_may("scripts.allow_import") {
            offer("import", "script");
        }
        if self.scripts_running() > 0 {
            offer("stop-all", "stop");
        }
        offer("guide", "script");
        offer("folder", "folder");
        for s in self.scripts.listed.borrow().iter() {
            items.push((format!("script:{}", s.id), s.name.clone(), page.clone(), "script", None));
        }
        items
    }

    /// The documents that show a script.
    fn script_documents(&self) -> Vec<Rc<Doc>> {
        self.documents_open().into_iter().filter(|d| d.script.borrow().is_some()).collect()
    }

    /// The document a script is open in.
    pub fn script_document(&self, script: &str) -> Option<Rc<Doc>> {
        let shows = |d: &Rc<Doc>| d.script.borrow().as_ref().is_some_and(|l| l.id == script);
        self.script_documents().into_iter().find(shows)
    }

    /// How many scripts run now.
    pub fn scripts_running(&self) -> usize {
        self.script_documents().iter().filter(|d| d.busy_script().is_some()).count()
    }

    /// Something a script's row, or the page, offers.
    pub fn script_do(self: &Rc<Self>, what: &str, id: &str) {
        if self.is_locked() {
            return;
        }
        if what == "guide" {
            return self.help_open();
        }
        if self.scripts_off() {
            return self.say_off("scripts");
        }
        match what {
            "open" => {
                self.script_open(id);
            }
            "run" => self.script_run_listed(id),
            "new" => self.script_new(),
            "import" => self.script_pick_import(),
            "rename" => self.script_rename(id),
            "duplicate" => self.script_duplicate(id),
            "export" => self.script_export(id),
            "remove" => self.script_remove(id),
            "stop-all" => self.scripts_stop_all(),
            "folder" => {
                let folder = self.scripts.shared.folder();
                self.script_work(
                    move |shared| shared.library().map(|_| folder),
                    |ui, made| match made {
                        Ok(folder) => ui.open_file(&folder),
                        Err(e) => ui.toast(&ui.script_word("library-failed", &e, ""), 2),
                    },
                );
            }
            _ => {}
        }
    }

    fn script_name(&self, id: &str) -> String {
        let listed = self.scripts.listed.borrow();
        listed.iter().find(|s| s.id == id).map(|s| s.name.clone()).unwrap_or_default()
    }

    /// Says that something with the library didn't work, and why.
    fn script_failed(&self, e: &Error) {
        let text = match e {
            Error::Policy(_) => self.say("turned-off", "scripts-change", ""),
            Error::Conflict(why) => self.script_word("conflict", why, ""),
            Error::NotFound(_) => self.script_word("gone", "", ""),
            Error::Invalid(why) => self.script_word("invalid", why, ""),
            other => self.say("fail", &other.to_string(), ""),
        };
        self.toast(&text, 2);
    }

    /// Changes the library off the window's thread, then lists it again and goes on with what was made.
    fn script_change<T: Send + 'static>(
        self: &Rc<Self>,
        change: impl FnOnce(&ScriptLibrary) -> shellglow_script::Result<T> + Send + 'static,
        then: impl FnOnce(&Rc<Ui>, T) + Send + 'static,
    ) {
        self.script_work(
            move |shared| {
                let library = shared.library().map_err(Error::Store)?;
                change(&library)
            },
            move |ui, changed| {
                match changed {
                    Ok(made) => then(ui, made),
                    Err(e) => ui.script_failed(&e),
                }
                ui.refresh_scripts();
            },
        );
    }

    /// A script the library just made is known by its name at once, before the list is read again.
    fn script_made(self: &Rc<Self>, made: &ScriptInfo) {
        self.scripts.listed.borrow_mut().push(made.clone());
        self.script_open(&made.id);
    }

    /// Opens a script in a tab, or shows the tab it is in. Nothing of it runs.
    pub fn script_open(self: &Rc<Self>, id: &str) -> Option<Rc<Doc>> {
        if self.is_locked() {
            return None;
        }
        if self.scripts_off() {
            self.say_off("scripts");
            return None;
        }
        if let Some(open) = self.script_document(id) {
            self.show_pane(open.id());
            return Some(open);
        }
        let title = self.script_name(id);
        let doc = self.script_document_for(id, &title);
        match &doc {
            Some(doc) => self.in_main(|| self.add_content_tab(doc.clone())),
            None => self.toast(&self.say("doc-not-opened", &title, ""), 2),
        }
        doc
    }

    /// A document for a script, not yet in a tab.
    pub fn script_document_for(&self, id: &str, title: &str) -> Option<Rc<Doc>> {
        let builtin = id.starts_with(BUILTIN);
        let provider = Arc::new(ScriptFile { shared: self.scripts.shared.clone(), id: id.into() });
        let doc = self.document_through(title, provider, builtin, true)?;
        *doc.script.borrow_mut() =
            Some(Link { id: id.into(), title: title.into(), builtin, ..Link::default() });
        doc.with_editor_kept(self, |e| {
            e.set_flag("script", true);
            e.set_flag("builtin", builtin);
        });
        Some(doc)
    }

    fn script_new(self: &Rc<Self>) {
        if !self.script_may("scripts.allow_create") {
            return self.say_off("scripts-change");
        }
        let mut name = Field::new(Kind::Text, "name", &self.script_word("name", "", ""));
        name.text = self.script_word("new-name", "", "");
        let mut from = Field::new(Kind::OneOf, "from", &self.script_word("start-from", "", ""));
        from.options = TEMPLATES
            .iter()
            .map(|(title, _)| self.script_word(&format!("template-{title}"), "", ""))
            .collect();
        let missing = self.script_word("name-needed", "", "");
        self.form_open(Form {
            title: self.script_word("new", "", ""),
            note: self.script_word("new-note", "", ""),
            fields: vec![name, from],
            hosts: None,
            yes: self.script_word("create", "", ""),
            other: String::new(),
            no: self.script_word("cancel", "", ""),
            danger: false,
            exec: None,
            doc: None,
            check: Some(Box::new(move |_, fields, _| {
                let empty = fields.first().is_some_and(|f| f.text.trim().is_empty());
                if empty { vec![(Some(0), missing.clone())] } else { Vec::new() }
            })),
            then: Box::new(|ui, answer| {
                if answer.how == 0 {
                    return;
                }
                let name = answer.fields.first().map(|f| f.text.trim().to_string()).unwrap_or_default();
                let at = answer.fields.get(1).map_or(0, |f| f.index);
                let template = TEMPLATES.get(at).or(TEMPLATES.first()).map_or("", |(_, text)| text);
                // The header carries the name the person gave, not the template's.
                let source = with_name(template, &name);
                ui.script_change(
                    move |library| library.create(&name, "", &source),
                    |ui, made| ui.script_made(&made),
                );
            }),
        });
    }

    fn script_rename(self: &Rc<Self>, id: &str) {
        let (id, name) = (id.to_string(), self.script_name(id));
        // Its name is a line of its text: what is typed and not saved would be in the way of writing it.
        if self.script_document(&id).is_some_and(|d| d.dirty()) {
            return self.toast(&self.script_word("save-first", &name, ""), 1);
        }
        let folder = {
            let listed = self.scripts.listed.borrow();
            listed.iter().find(|s| s.id == id).map(|s| s.folder.clone()).unwrap_or_default()
        };
        self.prompt(
            &self.script_word("rename", &name, ""),
            &self.script_word("rename-note", "", ""),
            Some(&name),
            &self.script_word("rename-yes", "", ""),
            false,
            Box::new(move |ui, yes, to| {
                let to = to.trim().to_string();
                if !yes || to.is_empty() {
                    return;
                }
                ui.script_change(
                    move |library| library.rename(&id, &to, &folder).map(|info| named(library, info, &to)),
                    |ui, renamed| ui.script_renamed(&renamed),
                );
            }),
        );
    }

    /// A script open in a tab has another name: its tab says so, and its text is read again where nothing was
    /// changed in it.
    fn script_renamed(&self, info: &ScriptInfo) {
        let Some(doc) = self.script_document(&info.id) else { return };
        if let Some(link) = doc.script.borrow_mut().as_mut() {
            link.title = info.name.clone();
        }
        if !doc.dirty() {
            doc.with_editor_kept(self, EditorSession::reload);
        }
        self.content_renamed(doc.id());
    }

    fn script_duplicate(self: &Rc<Self>, id: &str) {
        if !self.script_may("scripts.allow_create") {
            return self.say_off("scripts-change");
        }
        let (id, name) = (id.to_string(), self.script_name(id));
        self.prompt(
            &self.script_word("duplicate", &name, ""),
            &self.script_word("duplicate-note", "", ""),
            Some(&self.script_word("copy-of", &name, "")),
            &self.script_word("duplicate-yes", "", ""),
            false,
            Box::new(move |ui, yes, to| {
                let to = to.trim().to_string();
                if !yes || to.is_empty() {
                    return;
                }
                ui.script_change(
                    move |library| library.duplicate(&id, &to, "").map(|info| named(library, info, &to)),
                    |ui, made| ui.script_made(&made),
                );
            }),
        );
    }

    fn script_remove(self: &Rc<Self>, id: &str) {
        let (id, name) = (id.to_string(), self.script_name(id));
        if self.script_document(&id).is_some_and(|d| d.busy_script().is_some()) {
            return self.toast(&self.script_word("busy", &name, ""), 1);
        }
        self.prompt(
            &self.script_word("remove", &name, ""),
            &self.script_word("remove-note", "", ""),
            None,
            &self.script_word("remove-yes", "", ""),
            true,
            Box::new(move |ui, yes, _| {
                if !yes {
                    return;
                }
                let gone = id.clone();
                ui.script_work(
                    // Through the engine: what was approved for the script goes with it.
                    move |shared| shared.engine().map_err(Error::Store)?.delete_script(&id),
                    move |ui, removed| {
                        match removed {
                            Ok(()) => ui.script_removed(&gone),
                            Err(e) => ui.script_failed(&e),
                        }
                        ui.refresh_scripts();
                    },
                );
            }),
        );
    }

    /// A script is gone from the library: a tab that showed it unchanged closes; one with changes keeps them,
    /// and says the script is gone when they are saved.
    fn script_removed(self: &Rc<Self>, id: &str) {
        self.scripts.last.borrow_mut().remove(id);
        if let Some(doc) = self.script_document(id).filter(|d| !d.dirty()) {
            self.close_pane_now(doc.id());
        }
    }

    fn script_pick_import(self: &Rc<Self>) {
        if !self.script_may("scripts.allow_import") {
            return self.say_off("scripts-import");
        }
        // A test has no person to answer the system's window: it says which file itself.
        if cfg!(test) {
            return;
        }
        self.spawn(crate::outside::pick_kind("Lua", &["lua"]), |ui, chosen| {
            if let Some(path) = chosen {
                ui.script_import(&path, OnConflict::Stop);
            }
        });
    }

    /// Adds a file of this computer to the library. It is read and kept, never run: it runs when the person
    /// runs it, and then only shut in a process of its own (ADR 0056).
    pub fn script_import(self: &Rc<Self>, path: &Path, on_conflict: OnConflict) {
        if !self.script_may("scripts.allow_import") {
            return self.say_off("scripts-import");
        }
        let path = path.to_path_buf();
        let again = path.clone();
        self.script_work(
            move |shared| {
                let library = shared.library().map_err(Error::Store)?;
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let size = std::fs::metadata(&path)?.len();
                if size > shellglow_script::registry::MAX_SOURCE as u64 {
                    return Err(Error::Invalid("a script may be at most 1 MiB".into()));
                }
                let source = String::from_utf8(std::fs::read(&path)?)
                    .map_err(|_| Error::Invalid("that file isn't text".into()))?;
                library.import(&name, "", &source, None, &on_conflict)
            },
            move |ui, imported| {
                match imported {
                    Ok(made) => {
                        ui.toast(&ui.script_word("imported", &made.name, ""), 0);
                        ui.script_made(&made);
                    }
                    Err(Error::Conflict(_)) => ui.script_import_twice(&again),
                    Err(e) => ui.script_failed(&e),
                }
                ui.refresh_scripts();
            },
        );
    }

    /// The library has a script of that name already: both are kept only when the person says so.
    fn script_import_twice(self: &Rc<Self>, path: &Path) {
        let path = path.to_path_buf();
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.prompt(
            &self.script_word("import-twice", &name, ""),
            &self.script_word("import-twice-note", "", ""),
            None,
            &self.script_word("keep-both", "", ""),
            false,
            Box::new(move |ui, yes, _| {
                if yes {
                    ui.script_import(&path, OnConflict::KeepBoth);
                }
            }),
        );
    }

    fn script_export(self: &Rc<Self>, id: &str) {
        if !self.script_may("scripts.allow_export") {
            return self.say_off("scripts-export");
        }
        // A test has no person to answer the system's window: it says where itself.
        if cfg!(test) {
            return;
        }
        let (id, name) = (id.to_string(), self.script_name(id));
        let file = if name.is_empty() { "script.lua".to_string() } else { format!("{name}.lua") };
        self.spawn(async move { crate::outside::pick_save(&file).await }, move |ui, chosen| {
            if let Some(path) = chosen {
                ui.script_export_to(&id, &path);
            }
        });
    }

    /// Writes a script's text to a file of this computer.
    pub fn script_export_to(self: &Rc<Self>, id: &str, path: &Path) {
        let (id, path) = (id.to_string(), path.to_path_buf());
        let shown = path.to_string_lossy().into_owned();
        self.script_work(
            move |shared| {
                let exported = shared.library().map_err(Error::Store)?.export(&id)?;
                std::fs::write(&path, exported.source)?;
                Ok::<_, Error>(())
            },
            move |ui, written| match written {
                Ok(()) => ui.toast(&ui.script_word("exported", &shown, ""), 0),
                Err(e) => ui.script_failed(&e),
            },
        );
    }

    // ---- a script's document ----

    /// What a script's document does by itself: one of [`RUN`], [`STOP`] and [`COPY`].
    pub fn script_asked(self: &Rc<Self>, doc: &Rc<Doc>, action: &str) -> bool {
        let Some(id) = doc.script.borrow().as_ref().map(|l| l.id.clone()) else { return false };
        match action {
            RUN => self.script_run(doc),
            STOP => self.script_stop(doc),
            COPY if self.scripts_off() => self.say_off("scripts"),
            COPY => {
                // The list may not have been read yet: the copy is offered under what the tab calls the script.
                if self.script_name(&id).is_empty() {
                    let known = self.scripts.shared.library().ok().and_then(|l| l.get(&id).ok());
                    self.scripts.listed.borrow_mut().extend(known.map(|s| s.info));
                }
                self.script_duplicate(&id);
            }
            _ => return false,
        }
        true
    }

    /// A script's text arrived in its document: the tab is called what the script is, and a run asked for from
    /// the list starts.
    pub fn script_read(self: &Rc<Self>, doc: &Rc<Doc>) {
        let name = doc.with_editor_kept(self, |e| {
            let (meta, _) = shellglow_script::metadata::parse(&e.document().snapshot().text.to_string());
            let file = e.document().name();
            if meta.name.is_empty() {
                file.strip_suffix(".lua").unwrap_or(file).to_string()
            } else {
                meta.name
            }
        });
        let run = {
            let mut link = doc.script.borrow_mut();
            let Some(link) = link.as_mut() else { return };
            if let Some(name) = name.filter(|n| !n.is_empty()) {
                link.title = name;
            }
            std::mem::take(&mut link.run_when_read)
        };
        self.content_renamed(doc.id());
        if run {
            self.script_run(doc);
        }
    }

    /// "Save as" in a script's document: the text as it is here becomes another script of the library, and
    /// that one opens. This one stays as it was saved.
    pub fn script_save_as(self: &Rc<Self>, doc: &Rc<Doc>) {
        if !self.script_may("scripts.allow_create") {
            return self.say_off("scripts-change");
        }
        let Some(text) = doc.with_editor(self, |e| e.document().snapshot().text.to_string()) else { return };
        let title = self.script_title(doc);
        let from = doc.script.borrow().as_ref().map(|l| l.id.clone());
        self.prompt(
            &self.script_word("save-as", "", ""),
            &self.script_word("save-as-note", "", ""),
            Some(&self.script_word("copy-of", &title, "")),
            &self.script_word("save", "", ""),
            false,
            Box::new(move |ui, yes, name| {
                let name = name.trim().to_string();
                if !yes || name.is_empty() {
                    return;
                }
                ui.script_change(
                    move |library| {
                        let text = with_name(&text, &name);
                        let theirs = from.as_deref().and_then(|id| library.get(id).ok()).map(|s| s.info);
                        match theirs.filter(|info| !info.origin.is_own()) {
                            // Someone else's script stays theirs under another name: it is asked about and
                            // held as before, whatever was changed in it.
                            Some(info) => {
                                let made = library.duplicate(&info.id, &name, "")?;
                                let saved = library.save(&made.id, &text, &made.content_hash);
                                if saved.is_err() {
                                    let _ = library.delete(&made.id);
                                }
                                saved
                            }
                            None => library.create(&name, "", &text),
                        }
                    },
                    |ui, made| ui.script_made(&made),
                );
            }),
        );
    }

    /// Runs a script from the list: in its own tab, where its output goes and where it is stopped.
    fn script_run_listed(self: &Rc<Self>, id: &str) {
        let was_open = self.script_document(id);
        let Some(doc) = self.script_open(id) else { return };
        match was_open {
            Some(_) => self.script_run(&doc),
            // Its text is still being read: it runs once that is there.
            None => {
                if let Some(link) = doc.script.borrow_mut().as_mut() {
                    link.run_when_read = true;
                }
            }
        }
    }

    fn script_title(&self, doc: &Doc) -> String {
        let title = doc.script.borrow().as_ref().map(|l| l.title.clone()).unwrap_or_default();
        if title.is_empty() { self.script_word("a-script", "", "") } else { title }
    }

    /// Writes a line to the panel under a script's document.
    fn script_say(&self, doc: &Doc, kind: OutputKind, text: &str) {
        doc.with_editor_kept(self, |e| {
            e.panel.output.line(kind, text);
            e.changed();
        });
    }

    /// Says how the run stands, in the line the panel keeps for that.
    fn script_stands(&self, doc: &Doc, text: &str, kind: OutputKind) {
        doc.with_editor_kept(self, |e| {
            e.panel.status = Some((text.into(), kind));
            e.changed();
        });
    }

    /// A run begins, or is over: the document's buttons, its tab and the page's row follow.
    fn script_busy(&self, doc: &Doc, busy: bool) {
        if let Some(link) = doc.script.borrow_mut().as_mut() {
            link.busy = busy;
            if busy {
                link.runs += 1;
            } else {
                link.stop = false;
            }
        }
        doc.with_editor_kept(self, |e| {
            e.set_flag("running", busy);
            e.changed();
        });
        self.content_renamed(doc.id());
        self.show_scripts();
    }

    /// Runs the script as its document has it now, saved or not. What runs is what is on screen: the text is
    /// taken here, and nothing typed afterwards is part of this run.
    pub fn script_run(self: &Rc<Self>, doc: &Rc<Doc>) {
        if self.is_locked() {
            return;
        }
        if self.scripts_off() {
            return self.say_off("scripts");
        }
        let Some(link) = doc.script.borrow().clone() else { return };
        if link.busy {
            return self.toast(&self.script_word("busy", &self.script_title(doc), ""), 1);
        }
        let Some(text) = doc.with_editor(self, |e| e.document().snapshot().text.to_string()) else { return };
        self.script_busy(doc, true);
        if let Some(link) = doc.script.borrow_mut().as_mut() {
            link.exec = None;
            link.report = None;
        }
        doc.with_editor_kept(self, |e| {
            e.panel.output.clear();
            e.show_panel(PanelTab::Output);
        });
        self.script_stands(doc, &self.script_word("checking", "", ""), OutputKind::Status);
        let (id, source) = (doc.id().to_string(), text.clone());
        self.script_work(
            move |shared| {
                let library = shared.library()?;
                let found =
                    shellglow_script::execution::check_source(&library, env!("CARGO_PKG_VERSION"), &source);
                let (meta, _) = shellglow_script::metadata::parse(&source);
                Ok(Checked { found, meta })
            },
            move |ui, checked: Result<Checked, String>| {
                let Some(doc) = ui.document(&id) else { return };
                match checked {
                    Ok(checked) => ui.script_checked(&doc, text, &checked),
                    Err(e) => ui.script_not_run(&doc, &ui.script_word("library-failed", &e, "")),
                }
            },
        );
    }

    /// The run ended before anything of the script ran.
    fn script_not_run(&self, doc: &Doc, why: &str) {
        self.script_say(doc, OutputKind::Error, why);
        self.script_stands(doc, &self.script_word("not-run", "", ""), OutputKind::Error);
        self.script_busy(doc, false);
    }

    /// Marks what was found in a script's text at its lines, and lists it in the panel.
    fn script_mark(&self, doc: &Doc, found: &[Found]) {
        doc.with_editor_kept(self, |e| {
            let marks: Vec<Diagnostic> = found.iter().map(|d| problem(e.document().text(), d)).collect();
            e.set_diagnostics(marks);
            e.changed();
        });
    }

    fn script_checked(self: &Rc<Self>, doc: &Rc<Doc>, text: String, checked: &Checked) {
        let stopped = doc.script.borrow().as_ref().is_none_or(|l| l.stop);
        if stopped {
            self.script_stands(doc, &self.script_word("not-run", "", ""), OutputKind::Status);
            return self.script_busy(doc, false);
        }
        self.script_mark(doc, &checked.found);
        let errors: Vec<&Found> = checked.found.iter().filter(|d| d.severity == Severity::Error).collect();
        if let Some(first) = errors.first() {
            // Nothing runs with a mistake in it: each is said, and the first is shown where it is.
            for d in &errors {
                let at = match d.line {
                    0 => String::new(),
                    line => self.script_word("at-line", &line.to_string(), ""),
                };
                self.script_say(doc, OutputKind::Error, format!("{at}{}", d.message).trim());
            }
            let line = (first.line as usize).max(1);
            doc.with_editor_kept(self, |e| {
                e.show_panel(PanelTab::Problems);
                e.editor_mut().go_to(line, 1);
                e.changed();
            });
            let count = errors.len().to_string();
            self.script_stands(doc, &self.script_word("not-run-problems", &count, ""), OutputKind::Error);
            return self.script_busy(doc, false);
        }
        let hosts = wants_hosts(&checked.meta, &text);
        if checked.meta.parameters.is_empty() && !hosts {
            return self.script_launch(doc, text, Values::new(), Vec::new());
        }
        self.script_setup(doc, text, &checked.meta, hosts);
    }

    /// Asks for what a script needs before it runs: its parameters, and the hosts it works on. The hosts are
    /// the ones ticked here, never the one whose tab happens to be in front.
    fn script_setup(self: &Rc<Self>, doc: &Rc<Doc>, text: String, meta: &ScriptMeta, hosts: bool) {
        let script = doc.script.borrow().as_ref().map(|l| l.id.clone()).unwrap_or_default();
        let (chosen, given) = self.scripts.last.borrow().get(&script).cloned().unwrap_or_default();
        let fields: Vec<Field> =
            meta.parameters.iter().map(|p| self.script_field(p, given.get(&p.name))).collect();
        // A script that only reads which hosts were chosen runs with none; one that connects needs one.
        let needs_hosts = meta.permissions.iter().any(on_a_host);
        let (declared, no_host) = (meta.parameters.clone(), self.script_word("host-needed", "", ""));
        let (id, parameters) = (doc.id().to_string(), meta.parameters.clone());
        self.form_open(Form {
            title: self.script_word("run-title", &self.script_title(doc), ""),
            note: self.script_word(if hosts { "run-note-hosts" } else { "run-note" }, "", ""),
            fields,
            hosts: hosts.then_some(chosen),
            yes: self.script_word("run", "", ""),
            other: String::new(),
            no: self.script_word("cancel", "", ""),
            danger: false,
            exec: None,
            doc: Some(doc.id().to_string()),
            check: Some(Box::new(move |_, fields, hosts| {
                let given = values_of(&declared, fields);
                let mut wrong: Wrong = match shellglow_script::parameters::resolve(&declared, &given) {
                    Ok(_) => Vec::new(),
                    Err(problems) => problems
                        .into_iter()
                        .map(|p| match p.split_once(": ") {
                            Some((name, why)) => {
                                (fields.iter().position(|f| f.name == name), why.to_string())
                            }
                            None => (None, p),
                        })
                        .collect(),
                };
                if needs_hosts && hosts.is_empty() {
                    wrong.push((None, no_host.clone()));
                }
                wrong
            })),
            then: Box::new(move |ui, answer| {
                let Some(doc) = ui.document(&id) else { return };
                if answer.how == 0 {
                    ui.script_stands(&doc, &ui.script_word("not-run", "", ""), OutputKind::Status);
                    return ui.script_busy(&doc, false);
                }
                let values = values_of(&parameters, &answer.fields);
                let mut chosen = Chosen::default();
                chosen.add(answer.hosts.iter().map(String::as_str));
                ui.scripts.last.borrow_mut().insert(script, (chosen, values.clone()));
                ui.script_launch(&doc, text, values, answer.hosts);
            }),
        });
    }

    /// The line of the form that asks for one parameter, with what it was last given.
    fn script_field(&self, p: &Parameter, last: Option<&serde_json::Value>) -> Field {
        use serde_json::Value;
        let label = if p.label.is_empty() { p.name.as_str() } else { p.label.as_str() };
        let start = last.or(p.default.as_ref());
        let as_text = |v: Option<&Value>| match v {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Null) | None => String::new(),
            Some(other) => other.to_string(),
        };
        let kind = match p.kind {
            ParamKind::String | ParamKind::Group => Kind::Text,
            ParamKind::Integer | ParamKind::Number | ParamKind::Duration => Kind::Number,
            ParamKind::Boolean => Kind::YesNo,
            ParamKind::Choice | ParamKind::Host => Kind::OneOf,
            ParamKind::Multi => Kind::SeveralOf,
            ParamKind::File => Kind::File,
            ParamKind::Directory => Kind::Folder,
        };
        let mut field = Field::new(kind, &p.name, label).noted(&p.description);
        field.text = as_text(start);
        field.on = start.and_then(Value::as_bool).unwrap_or(false);
        match p.kind {
            ParamKind::Choice | ParamKind::Multi => field.options.clone_from(&p.options),
            ParamKind::Host => {
                let cache = self.host_cache();
                field.options = cache.hosts.iter().map(|h| h.label.clone()).collect();
                field.values = cache.hosts.iter().map(|h| h.id.clone()).collect();
            }
            _ => {}
        }
        let from = if field.values.is_empty() { &field.options } else { &field.values };
        field.index = from.iter().position(|o| *o == field.text).unwrap_or(0);
        if p.kind == ParamKind::Multi {
            let on: Vec<String> = match start {
                Some(Value::Array(all)) => all.iter().map(|v| as_text(Some(v))).collect(),
                _ => Vec::new(),
            };
            field.picked = field.options.iter().map(|o| on.contains(o)).collect();
        }
        field
    }

    /// Starts the run: the engine checks everything again, asks what has to be asked and runs it. The document
    /// hears of its execution before a line of it can arrive.
    fn script_launch(self: &Rc<Self>, doc: &Rc<Doc>, text: String, params: Values, hosts: Vec<String>) {
        let Some(link) = doc.script.borrow().clone() else { return };
        self.script_stands(doc, &self.script_word("starting", "", ""), OutputKind::Status);
        let (id, title) = (doc.id().to_string(), self.script_title(doc));
        let bound = id.clone();
        self.script_work(
            move |shared| {
                let engine = shared.engine()?;
                // What is saved runs as the library's script, so an approval of this version can be kept and
                // found again. Anything else runs as the text it is.
                let saved = engine.library().get(&link.id).is_ok_and(|s| s.source == text);
                let source = if saved {
                    ScriptSource::Library(link.id.clone())
                } else {
                    ScriptSource::Text { id: Some(link.id.clone()), name: title, source: text }
                };
                let mut request = ExecutionRequest::new(source);
                request.params = params;
                request.hosts = hosts;
                request.interactive = true;
                let exec = engine.create(request).map_err(|e| e.to_string())?;
                shared.tell(Msg::Bound { doc: bound, exec: exec.clone() });
                let validation = engine.validate(&exec).map_err(|e| e.to_string())?;
                let mut failed = None;
                if validation.status == Status::Pending
                    && let Err(e) = engine.start(&exec)
                {
                    // It was never started: it ends here, and says why.
                    let _ = engine.cancel(&exec);
                    failed = Some(ScriptError::from(e));
                }
                Ok(Launched { exec, validation, failed })
            },
            move |ui, launched: Result<Launched, String>| {
                let Some(doc) = ui.document(&id) else { return };
                match launched {
                    Ok(launched) => ui.script_launched(&doc, launched),
                    Err(e) => ui.script_not_run(&doc, &ui.say("fail", &e, "")),
                }
            },
        );
    }

    fn script_launched(self: &Rc<Self>, doc: &Rc<Doc>, launched: Launched) {
        // Another run of this document since: this answer is about one that is over.
        if doc.script.borrow().as_ref().and_then(|l| l.exec.as_deref()) != Some(launched.exec.as_str()) {
            return;
        }
        if !launched.validation.diagnostics.is_empty() {
            self.script_mark(doc, &launched.validation.diagnostics);
        }
        if let Some(e) = launched.failed {
            self.script_say(doc, OutputKind::Error, &self.script_error(&e));
        }
        if let Some(request) = launched.validation.request {
            self.script_permission(doc, &launched.exec, &request);
        }
    }

    /// The engine named the execution: from here on what it says is this document's.
    fn script_bound(self: &Rc<Self>, doc: &str, exec: String) {
        let stop = {
            let Some(doc) = self.document(doc) else {
                // Its tab closed meanwhile: nobody is left to see the run.
                return self.script_cancel(&exec);
            };
            let mut link = doc.script.borrow_mut();
            let Some(link) = link.as_mut() else { return };
            link.exec = Some(exec.clone());
            link.stop
        };
        self.scripts.runs.borrow_mut().insert(exec.clone(), doc.to_string());
        if stop {
            self.script_cancel(&exec);
        }
    }

    fn script_cancel(&self, exec: &str) {
        if let Some(engine) = self.scripts.shared.made() {
            let _ = engine.cancel(exec);
        }
    }

    /// Stops a document's run. What a server already did stays done.
    pub fn script_stop(self: &Rc<Self>, doc: &Rc<Doc>) {
        let exec = {
            let mut link = doc.script.borrow_mut();
            let Some(link) = link.as_mut().filter(|l| l.busy) else { return };
            link.stop = true;
            link.exec.clone()
        };
        self.script_stands(doc, &self.script_word("stopping", "", ""), OutputKind::Status);
        // A question of this run goes with it, answered as closed: nothing starts from it any more.
        let id = doc.id().to_string();
        self.form_drop(|f| f.doc.as_deref() == Some(id.as_str()));
        if let Some(exec) = exec {
            self.script_cancel(&exec);
        }
    }

    /// The emergency stop: every script that runs, now.
    pub fn scripts_stop_all(self: &Rc<Self>) {
        for doc in self.script_documents() {
            self.script_stop(&doc);
        }
        if let Some(engine) = self.scripts.shared.made() {
            engine.cancel_all();
        }
    }

    /// A script's tab is closing: its run stops, and nothing it still says is shown anywhere.
    pub fn script_closed(self: &Rc<Self>, doc: &str, link: &Link) {
        self.form_drop(|f| f.doc.as_deref() == Some(doc));
        if let Some(exec) = &link.exec {
            self.scripts.runs.borrow_mut().remove(exec);
            if link.busy {
                self.script_cancel(exec);
            }
        }
    }

    // ---- what a run says ----

    fn script_event(self: &Rc<Self>, event: ExecutionEvent) {
        let Some(doc) = self.scripts.runs.borrow().get(&event.execution_id).cloned() else { return };
        let Some(doc) = self.document(&doc) else { return };
        // A run before the one the document shows now has nothing more to say here.
        if doc.script.borrow().as_ref().and_then(|l| l.exec.as_deref()) != Some(event.execution_id.as_str()) {
            return;
        }
        match event.kind {
            EventKind::Status { status } if status.is_final() => self.script_ended(&doc, &event.execution_id),
            EventKind::Status { status } => {
                let word = match status {
                    Status::Running => "running",
                    Status::Cancelling => "stopping",
                    Status::Pending => "waiting-turn",
                    Status::AwaitingPermission => "waiting-answer",
                    _ => "checking",
                };
                self.script_stands(&doc, &self.script_word(word, "", ""), OutputKind::Status);
            }
            EventKind::Log(entry) => self.script_logged(&doc, &entry),
            EventKind::Progress { done, total, message } => {
                let count = match total {
                    Some(total) => self.script_word("progress-of", &done.to_string(), &total.to_string()),
                    None => done.to_string(),
                };
                let text = [Some(self.script_word("running", "", "")), Some(count), message]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" · ");
                self.script_stands(&doc, &text, OutputKind::Status);
            }
            EventKind::Report { report } => {
                if !report.title.is_empty() {
                    self.script_say(&doc, OutputKind::Status, &report.title);
                }
                for line in table(&report) {
                    self.script_say(&doc, OutputKind::Normal, &line);
                }
                if let Some(more) = report.rows.len().checked_sub(TABLE_ROWS).filter(|more| *more > 0) {
                    let more = self.script_word("table-more", &more.to_string(), "");
                    self.script_say(&doc, OutputKind::Status, &more);
                }
                if let Some(link) = doc.script.borrow_mut().as_mut() {
                    link.report = Some(report);
                }
            }
            EventKind::Notification { message } => {
                // Under the script's name, so nobody takes it for something Shellglow says.
                self.script_say(&doc, OutputKind::Status, &message);
                self.toast(&self.script_word("says", &self.script_title(&doc), &message), 0);
            }
            EventKind::PermissionRequired { .. }
            | EventKind::Permission { .. }
            | EventKind::TerminalControl { .. } => {}
        }
    }

    fn script_logged(&self, doc: &Doc, entry: &LogEntry) {
        let host = entry.host.as_ref().map(|h| format!("[{h}] ")).unwrap_or_default();
        let (kind, level) = match entry.level {
            Level::Error => (OutputKind::Error, self.script_word("level-error", "", "")),
            Level::Warn => (OutputKind::Normal, self.script_word("level-warn", "", "")),
            Level::Debug => (OutputKind::Normal, self.script_word("level-debug", "", "")),
            Level::Info => (OutputKind::Normal, String::new()),
        };
        self.script_say(doc, kind, &format!("{host}{level}{}", entry.message));
    }

    /// Events were lost: every run on show is asked how it stands, so none stays "running" for ever.
    fn script_missed(self: &Rc<Self>) {
        let Some(engine) = self.scripts.shared.made() else { return };
        let runs: Vec<(String, Id)> =
            self.scripts.runs.borrow().iter().map(|(e, d)| (e.clone(), d.clone())).collect();
        for (exec, doc) in runs {
            let Some(doc) = self.document(&doc) else { continue };
            self.script_say(&doc, OutputKind::Status, &self.script_word("missed", "", ""));
            if engine.get(&exec).is_ok_and(|r| r.status.is_final()) {
                self.script_ended(&doc, &exec);
            }
        }
    }

    /// A run is over: how it ended is said in the panel, an error is shown at its line, and the document can be
    /// run again.
    fn script_ended(self: &Rc<Self>, doc: &Rc<Doc>, exec: &str) {
        self.scripts.runs.borrow_mut().remove(exec);
        self.form_drop(|f| f.exec.as_deref() == Some(exec));
        let record = self.scripts.shared.made().and_then(|e| e.get(exec).ok());
        if let Some(record) = record {
            self.script_outcome(doc, &record);
        }
        self.script_busy(doc, false);
    }

    fn script_outcome(&self, doc: &Doc, record: &ExecutionRecord) {
        use shellglow_script::error::code;
        let took = elapsed(record.elapsed_ms);
        if record.dropped_lines > 0 {
            let dropped = record.dropped_lines.to_string();
            self.script_say(doc, OutputKind::Status, &self.script_word("lines-dropped", &dropped, ""));
        }
        if let Some(result) = record.result.as_ref().filter(|r| !r.is_null()) {
            let shown = match result {
                serde_json::Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            self.script_say(doc, OutputKind::Normal, &self.script_word("result", &shown, ""));
        }
        if let Some(e) = record.error.as_ref().filter(|_| record.status != Status::Completed) {
            self.script_say(doc, OutputKind::Error, &self.script_error(e));
            // Where the script itself went wrong, its line is marked and shown.
            if let Some(line) = line_in(&e.message).filter(|_| record.status == Status::Failed) {
                let found = Found::error(u32::try_from(line).unwrap_or(0), &e.code, e.message.clone());
                self.script_mark(doc, &[found]);
                doc.with_editor_kept(self, |e| {
                    e.editor_mut().go_to(line, 1);
                    e.changed();
                });
            }
        }
        let refused = record.error.as_ref().is_some_and(|e| e.code == code::PERMISSION_DENIED);
        let never_ran = record.started_at.is_none();
        let (word, kind) = match record.status {
            Status::Completed => ("done", OutputKind::Status),
            Status::Cancelled if refused || never_ran => ("not-run", OutputKind::Status),
            Status::Cancelled => ("stopped", OutputKind::Status),
            Status::TimedOut => ("timed-out", OutputKind::Error),
            Status::PolicyDenied => ("not-allowed", OutputKind::Error),
            _ if never_ran => ("not-run", OutputKind::Error),
            _ => ("failed", OutputKind::Error),
        };
        self.script_stands(doc, &self.script_word(word, &took, ""), kind);
    }

    /// Why a run failed, said by its kind: a mistake in the script, a value that isn't right, something not
    /// allowed, a limit, a server. The engine's own words follow.
    fn script_error(&self, e: &ScriptError) -> String {
        use shellglow_script::error::code;
        let kind = match e.code.as_str() {
            code::SYNTAX | code::INVALID_SCRIPT => "error-syntax",
            code::RUNTIME => "error-runtime",
            code::INVALID_ARGUMENT => "error-value",
            code::PERMISSION_DENIED | code::APPROVAL_REQUIRED => "error-permission",
            code::POLICY_DENIED | code::SIGNATURE => "error-policy",
            code::CANCELLED => "error-stopped",
            code::TIMED_OUT => "error-time",
            code::VAULT_LOCKED => "error-locked",
            code::UNSUPPORTED => "error-unsupported",
            code::INTERNAL => "error-internal",
            limit if limit.starts_with("limit.") || limit == code::LIMIT_SIZE => "error-limit",
            _ => "error-other",
        };
        self.script_word(kind, &e.message, &e.code)
    }

    /// Writes the table a script's last run showed to a file of this computer, as CSV.
    pub fn script_export_report(self: &Rc<Self>, doc: &Rc<Doc>) {
        let Some(report) = doc.script.borrow().as_ref().and_then(|l| l.report.clone()) else {
            return self.toast(&self.script_word("no-table", "", ""), 1);
        };
        // A test has no person to answer the system's window: it says where itself.
        if cfg!(test) {
            return;
        }
        let name =
            if report.title.is_empty() { "report.csv".to_string() } else { format!("{}.csv", report.title) };
        self.spawn(async move { crate::outside::pick_save(&name).await }, move |ui, chosen| {
            if let Some(path) = chosen {
                ui.script_report_to(&report, &path);
            }
        });
    }

    pub fn script_report_to(self: &Rc<Self>, report: &ReportData, path: &Path) {
        let (report, path) = (report.clone(), path.to_path_buf());
        let shown = path.to_string_lossy().into_owned();
        self.script_work(
            move |_| {
                let text = shellglow_script::report::to_csv(&report, usize::MAX)
                    .map_err(|_| "the table is too large".to_string())?;
                std::fs::write(&path, text).map_err(|e| e.to_string())
            },
            move |ui, written| match written {
                Ok(()) => ui.toast(&ui.script_word("exported", &shown, ""), 0),
                Err(e) => ui.toast(&ui.say("fail", &e, ""), 2),
            },
        );
    }

    // ---- what is asked ----

    /// What a capability lets a script do, in the person's language.
    fn script_capability(&self, c: &CapabilityInfo) -> Field {
        let id = format!("cap-{}", c.capability.name());
        let said = self.script_word(&id, "", "");
        // One the words don't know yet is said as the engine says it.
        let mut field = Field::words(if said == id { &c.description } else { &said });
        field.name = c.capability.name().into();
        field.strong = c.authority == Authority::High;
        field
    }

    /// Asks whether the script may do what it asks for, before anything of it runs. Everything the engine says
    /// about the request is shown: each thing it may do, on which hosts and in which folders.
    fn script_permission(self: &Rc<Self>, doc: &Rc<Doc>, exec: &str, request: &PermissionRequest) {
        let mut fields = vec![Field::words(&self.script_word("asks-for", "", ""))];
        fields.extend(request.required.iter().map(|c| self.script_capability(c)));
        for c in &request.optional {
            let mut field = self.script_capability(c);
            field.kind = Kind::YesNo;
            field.note = self.script_word("optional", "", "");
            fields.push(field);
        }
        let listed = |all: Vec<String>| {
            let more = all.len().saturating_sub(12);
            let mut text = all.into_iter().take(12).collect::<Vec<_>>().join(", ");
            if more > 0 {
                text.push_str(&format!(" {}", self.say("run-more", &more.to_string(), "")));
            }
            text
        };
        let paths =
            |all: &[PathBuf]| all.iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>();
        for (word, all) in [
            ("on-hosts", request.hosts.iter().map(|h| h.label.clone()).collect()),
            ("on-terminals", request.terminals.clone()),
            ("reads", paths(&request.local_read)),
            ("writes", paths(&request.local_write)),
        ] {
            if !all.is_empty() {
                fields.push(Field::words(&self.script_word(word, &listed(all), "")));
            }
        }
        fields.extend(request.notes.iter().map(|note| Field::words(note)));
        if let Some(signer) = &request.signed_by {
            fields.push(Field::words(&self.script_word("signed-by", signer, "")));
        }
        let hash: String = request.content_hash.chars().take(12).collect();
        fields.push(Field::words(&self.script_word("version-of", &request.script_version, &hash)));
        let (id, exec) = (doc.id().to_string(), exec.to_string());
        let keep =
            if request.can_persist { self.script_word("allow-version", "", "") } else { String::new() };
        self.form_open(Form {
            title: self.script_word("allow-title", &self.script_title(doc), ""),
            note: self.script_word("allow-note", "", ""),
            fields,
            hosts: None,
            yes: self.script_word("allow-once", "", ""),
            other: keep,
            no: self.script_word("allow-no", "", ""),
            danger: request.high_authority(),
            exec: Some(exec.clone()),
            doc: Some(id.clone()),
            check: None,
            then: Box::new(move |ui, answer| {
                let decision = match answer.how {
                    1 => Decision::AllowExecution,
                    2 => Decision::AllowVersion,
                    _ => Decision::Deny,
                };
                let optional: Vec<Capability> = answer
                    .fields
                    .iter()
                    .filter(|f| f.kind == Kind::YesNo && f.on)
                    .filter_map(|f| Capability::parse(&f.name))
                    .collect();
                let told = exec.clone();
                ui.script_work(
                    move |shared| {
                        let engine = shared.engine()?;
                        let status = engine.decide(&exec, decision, &optional).map_err(|e| e.to_string())?;
                        if status == Status::Pending
                            && let Err(e) = engine.start(&exec)
                        {
                            let _ = engine.cancel(&exec);
                            return Err(ScriptError::from(e).message);
                        }
                        Ok(())
                    },
                    move |ui, decided: Result<(), String>| {
                        let (Err(e), Some(doc)) = (decided, ui.document(&id)) else { return };
                        // Stopped meanwhile, or a newer run took its place: the answer came too late to matter.
                        let still =
                            doc.script.borrow().as_ref().is_some_and(|l| {
                                l.busy && !l.stop && l.exec.as_deref() == Some(told.as_str())
                            });
                        if still {
                            ui.script_say(&doc, OutputKind::Error, &ui.say("fail", &e, ""));
                        }
                    },
                );
            }),
        });
    }

    /// A script asks the person something while it runs. The dialog is Shellglow's and names the script, so
    /// what a script writes is never taken for something Shellglow asks. Behind the lock nothing is asked.
    fn script_asks(self: &Rc<Self>, from: &ScriptOrigin, q: Interaction, reply: oneshot::Sender<Answer>) {
        if self.is_locked() || reply.is_closed() {
            let _ = reply.send(Answer::Dismissed);
            return;
        }
        let field = |kind: Kind, prompt: &str| Field::new(kind, "answer", prompt);
        let (asked, yes) = match &q {
            Interaction::OpenFile { .. } | Interaction::SaveFile { .. } | Interaction::Directory { .. } => {
                return self.script_asks_for_path(q, reply);
            }
            Interaction::Text { prompt, default } => {
                let mut f = field(Kind::Text, prompt);
                f.text = default.clone().unwrap_or_default();
                (f, "answer")
            }
            Interaction::Number { prompt, default, .. } => {
                let mut f = field(Kind::Number, prompt);
                f.text = default.map(|n| n.to_string()).unwrap_or_default();
                (f, "answer")
            }
            Interaction::Select { prompt, options, default } => {
                let mut f = field(Kind::OneOf, prompt);
                f.index = options.iter().position(|o| Some(o) == default.as_ref()).unwrap_or(0);
                f.options.clone_from(options);
                (f, "answer")
            }
            Interaction::MultiSelect { prompt, options, default } => {
                let mut f = field(Kind::SeveralOf, prompt);
                f.picked = options.iter().map(|o| default.contains(o)).collect();
                f.options.clone_from(options);
                (f, "answer")
            }
            Interaction::Checkbox { prompt, default } => {
                let mut f = field(Kind::YesNo, prompt);
                f.on = *default;
                (f, "answer")
            }
            Interaction::Confirm { prompt } => (Field::words(prompt), "yes"),
        };
        let range = match &q {
            Interaction::Number { min, max, .. } => Some((*min, *max)),
            _ => None,
        };
        let not_a_number = self.script_word("number-needed", "", "");
        let confirm = matches!(q, Interaction::Confirm { .. });
        let check = range.map(|(min, max)| -> Check {
            Box::new(move |_, fields, _| {
                let n = fields.first().and_then(|f| f.text.trim().parse::<f64>().ok());
                let fits = n.is_some_and(|n| min.is_none_or(|m| n >= m) && max.is_none_or(|m| n <= m));
                if fits { Vec::new() } else { vec![(Some(0), not_a_number.clone())] }
            })
        });
        self.form_open(Form {
            title: self.script_word("asks-title", &from.script_name, ""),
            note: self.script_word("asks-note", "", ""),
            fields: vec![asked],
            hosts: None,
            yes: self.script_word(yes, "", ""),
            other: String::new(),
            no: self.script_word(if confirm { "no" } else { "cancel" }, "", ""),
            danger: false,
            exec: Some(from.execution_id.clone()),
            doc: self.scripts.runs.borrow().get(&from.execution_id).cloned(),
            check,
            then: Box::new(move |_, answer| {
                let Some(f) = answer.fields.first().filter(|_| answer.how != 0) else {
                    let _ = reply.send(if confirm { Answer::Bool(false) } else { Answer::Dismissed });
                    return;
                };
                let ticked = f.options.iter().zip(&f.picked).filter(|(_, on)| **on);
                let _ = reply.send(match f.kind {
                    Kind::Words => Answer::Bool(true),
                    Kind::Number => f.text.trim().parse().map_or(Answer::Dismissed, Answer::Number),
                    Kind::YesNo => Answer::Bool(f.on),
                    Kind::OneOf => Answer::Choice(f.choice()),
                    Kind::SeveralOf => Answer::Choices(ticked.map(|(o, _)| o.clone()).collect()),
                    Kind::Text | Kind::File | Kind::Folder => Answer::Text(f.text.clone()),
                });
            }),
        });
    }

    /// A script asks for a file or a folder: the system's own window chooses it, and only what was chosen is
    /// the script's to use.
    fn script_asks_for_path(self: &Rc<Self>, q: Interaction, reply: oneshot::Sender<Answer>) {
        // A test has no person to answer the system's window.
        if cfg!(test) {
            let _ = reply.send(Answer::Dismissed);
            return;
        }
        self.spawn_kept(
            async move {
                match q {
                    Interaction::SaveFile { suggested, .. } => crate::outside::pick_save(&suggested).await,
                    Interaction::Directory { .. } => crate::outside::pick_folder().await,
                    _ => crate::outside::pick_file().await,
                }
            },
            move |_, chosen| {
                let _ = reply.send(match chosen {
                    Some(path) => Answer::Path(path.to_string_lossy().into_owned()),
                    None => Answer::Dismissed,
                });
            },
        );
    }

    /// A script reaches for a host or a folder that wasn't part of what was approved before it ran.
    fn script_reaches(self: &Rc<Self>, q: &RuntimeQuestion, reply: oneshot::Sender<Decision>) {
        if self.is_locked() || reply.is_closed() {
            let _ = reply.send(Decision::Deny);
            return;
        }
        let mut fields = vec![self.script_capability(&q.capability)];
        fields.push(Field::words(&self.script_word("reaches-what", &q.resource, "")));
        if !q.reason.is_empty() {
            fields.push(Field::words(&q.reason));
        }
        self.form_open(Form {
            title: self.script_word("reaches-title", &q.origin.script_name, ""),
            note: self.script_word("reaches-note", "", ""),
            fields,
            hosts: None,
            yes: self.script_word("allow-run", "", ""),
            other: self.script_word("allow-this", "", ""),
            no: self.script_word("allow-no", "", ""),
            danger: q.capability.authority == Authority::High,
            exec: Some(q.origin.execution_id.clone()),
            doc: self.scripts.runs.borrow().get(&q.origin.execution_id).cloned(),
            check: None,
            then: Box::new(move |_, answer| {
                let _ = reply.send(match answer.how {
                    1 => Decision::AllowExecution,
                    2 => Decision::AllowOnce,
                    _ => Decision::Deny,
                });
            }),
        });
    }

    // ---- the form on screen ----

    /// Shows a form, or keeps it until the one on screen is answered.
    fn form_open(self: &Rc<Self>, form: Form) {
        if self.scripts.form.borrow().is_some() {
            return self.scripts.waiting.borrow_mut().push_back(form);
        }
        self.form_show(form);
    }

    fn form_show(self: &Rc<Self>, form: Form) {
        self.in_main(|| {
            let a = self.api();
            a.set_script_form_title(form.title.as_str().into());
            a.set_script_form_note(form.note.as_str().into());
            a.set_script_form_problem("".into());
            a.set_script_form_yes(form.yes.as_str().into());
            a.set_script_form_other(form.other.as_str().into());
            a.set_script_form_no(form.no.as_str().into());
            a.set_script_form_danger(form.danger);
            a.set_script_form_hosts(form.hosts.is_some());
            let first = form.fields.iter().position(|f| matches!(f.kind, Kind::Text | Kind::Number));
            a.set_script_form_first(first.and_then(|at| i32::try_from(at).ok()).unwrap_or(-1));
            a.set_script_form(model(form.fields.iter().map(Field::row).collect::<Vec<_>>()));
            if let Some(chosen) = &form.hosts {
                // The picker is the one snippets use; while the form is up it ticks this run's hosts.
                self.state.borrow_mut().snippets.lent = Some(chosen.clone());
                a.set_target_search("".into());
                self.refresh_targets();
            }
            a.set_script_form_open(true);
        });
        *self.scripts.form.borrow_mut() = Some(form);
    }

    /// Takes the form off the screen and gives the picker back to the Snippets page. The hosts it had ticked.
    fn form_hide(self: &Rc<Self>, form: &Form) -> Vec<String> {
        self.in_main(|| {
            self.api().set_script_form_open(false);
            if form.hosts.is_none() {
                return Vec::new();
            }
            let chosen = self.state.borrow_mut().snippets.lent.take().unwrap_or_default();
            self.api().set_target_search("".into());
            self.refresh_targets();
            chosen.ids().map(str::to_string).collect()
        })
    }

    fn form_next(self: &Rc<Self>) {
        let next = self.scripts.waiting.borrow_mut().pop_front();
        if let Some(next) = next {
            self.form_show(next);
        }
    }

    /// Takes away every form something is true of, each answered as closed. Whether the one on screen went.
    fn form_drop(self: &Rc<Self>, gone: impl Fn(&Form) -> bool) -> bool {
        let mut dropped: Vec<Form> = {
            let mut waiting = self.scripts.waiting.borrow_mut();
            let (out, keep): (Vec<Form>, Vec<Form>) =
                std::mem::take(&mut *waiting).into_iter().partition(|f| gone(f));
            *waiting = keep.into();
            out
        };
        let shown = self.scripts.form.borrow().as_ref().is_some_and(&gone);
        if shown && let Some(form) = self.scripts.form.borrow_mut().take() {
            self.form_hide(&form);
            dropped.insert(0, form);
        }
        for form in dropped {
            (form.then)(self, Answered { how: 0, fields: form.fields, hosts: Vec::new() });
        }
        if shown && self.scripts.form.borrow().is_none() {
            self.form_next();
        }
        shown
    }

    /// Something was typed, ticked or chosen in a line of the form.
    pub fn script_form_set(&self, at: i32, text: &str, on: bool, index: i32) {
        let at = usize::try_from(at).unwrap_or(usize::MAX);
        let row = {
            let mut form = self.scripts.form.borrow_mut();
            let Some(field) = form.as_mut().and_then(|f| f.fields.get_mut(at)) else { return };
            field.text = text.into();
            field.on = on;
            field.index = usize::try_from(index).unwrap_or(0);
            // Ticks and choices are drawn from the row; what is typed is already where it was typed.
            matches!(field.kind, Kind::YesNo | Kind::OneOf).then(|| field.row())
        };
        if let Some(row) = row {
            self.in_main(|| self.api().get_script_form().set_row_data(at, row));
        }
    }

    /// One of several options of a line was ticked or cleared.
    pub fn script_form_pick(&self, at: i32, option: i32, on: bool) {
        let at = usize::try_from(at).unwrap_or(usize::MAX);
        let row = {
            let mut form = self.scripts.form.borrow_mut();
            let Some(field) = form.as_mut().and_then(|f| f.fields.get_mut(at)) else { return };
            let Some(picked) = field.picked.get_mut(usize::try_from(option).unwrap_or(usize::MAX)) else {
                return;
            };
            *picked = on;
            field.row()
        };
        self.in_main(|| self.api().get_script_form().set_row_data(at, row));
    }

    /// A line asks for a file or a folder: the system's own window chooses it.
    pub fn script_form_browse(self: &Rc<Self>, at: i32) {
        // A test has no person to answer the system's window.
        if cfg!(test) {
            return;
        }
        let at = usize::try_from(at).unwrap_or(usize::MAX);
        let folder = {
            let form = self.scripts.form.borrow();
            let Some(field) = form.as_ref().and_then(|f| f.fields.get(at)) else { return };
            field.kind == Kind::Folder
        };
        self.spawn(
            async move {
                if folder { crate::outside::pick_folder().await } else { crate::outside::pick_file().await }
            },
            move |ui, chosen| {
                let Some(path) = chosen else { return };
                let row = {
                    let mut form = ui.scripts.form.borrow_mut();
                    let Some(field) = form.as_mut().and_then(|f| f.fields.get_mut(at)) else { return };
                    field.text = path.to_string_lossy().into_owned();
                    field.row()
                };
                ui.in_main(|| ui.api().get_script_form().set_row_data(at, row));
            },
        );
    }

    /// The form was answered: 0 closes it, 1 is its first button, 2 its second. An answer that isn't right
    /// keeps it open and says what is wrong, at the line it is wrong in.
    pub fn script_form_answer(self: &Rc<Self>, how: i32) {
        let Some(mut form) = self.scripts.form.borrow_mut().take() else { return };
        let hosts: Vec<String> = match (&form.hosts, &self.state.borrow().snippets.lent) {
            (Some(_), Some(chosen)) => chosen.ids().map(str::to_string).collect(),
            _ => Vec::new(),
        };
        let wrong = match (&form.check, how) {
            (Some(check), 1 | 2) => check(self, &form.fields, &hosts),
            _ => Vec::new(),
        };
        if !wrong.is_empty() {
            for field in &mut form.fields {
                field.problem.clear();
            }
            let mut general = Vec::new();
            for (at, why) in wrong {
                match at.and_then(|at| form.fields.get_mut(at)) {
                    Some(field) => field.problem = why,
                    None => general.push(why),
                }
            }
            let rows: Vec<ScriptField> = form.fields.iter().map(Field::row).collect();
            self.in_main(|| {
                let a = self.api();
                a.set_script_form_problem(general.join(" ").into());
                let shown = a.get_script_form();
                for (at, row) in rows.into_iter().enumerate() {
                    shown.set_row_data(at, row);
                }
            });
            *self.scripts.form.borrow_mut() = Some(form);
            return;
        }
        let chosen = self.form_hide(&form);
        let hosts = if how == 0 { Vec::new() } else { chosen };
        (form.then)(self, Answered { how, fields: form.fields, hosts });
        if self.scripts.form.borrow().is_none() {
            self.form_next();
        }
    }

    /// Shellglow is being locked: nothing a script asks stays on screen, and each question is answered as
    /// closed. Runs go on with what they may still do; nothing new starts until the person is back.
    pub fn scripts_locked(self: &Rc<Self>) {
        self.form_drop(|_| true);
    }
}
