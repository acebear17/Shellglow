// SPDX-License-Identifier: GPL-3.0-only
//! The real AI apps (ADR 0032 §2): Claude Code, Codex, Gemini CLI and Ollama. Each runs as the person, signed
//! in with their own account; Shellglow never sees or keeps their credentials. Requests go on stdin, never on the
//! command line, and every app runs with its tools off.

use super::context::instruction_for;
use super::provider::{
    AssistProvider, CLAUDE_CODE, CODEX, Call, GEMINI, Kind, Models, OLLAMA, OLLAMA_CLOUD, Providers, Reply,
    Status, failed,
};
use crate::fs::BoxFuture;
use crate::secrets::runner::{AppTree, app_command, find_program, finish, spawn_app};
use crate::transfer::http::{Endpoint, HttpClient, Request};
use crate::{Error, Result};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWriteExt, BufReader};
use zeroize::Zeroizing;

/// The longest an answer may take before it is given up.
const ANSWER_TIME: Duration = Duration::from_secs(60);
/// The longest a detection may take.
const CHECK_TIME: Duration = Duration::from_secs(15);
/// The most one line of an app's output may hold (its events carry the answer and some facts about it).
const MAX_LINE: usize = 256 << 10;
/// The most an app may print for one request, all lines together.
const MAX_OUTPUT: usize = 1 << 20;
/// The most an answer may hold, from any app (ADR 0032 §7). A suggestion is one line and a remark a short one.
pub const MAX_REPLY: usize = 64 << 10;
/// The long-lived Claude Code process is started again after this many requests (ADR 0032 §2).
const RECYCLE_AFTER: u32 = 20;
/// The names Gemini CLI is told to allow for MCP servers and built-in tools: none has them, so none is allowed.
const NO_MCP_SERVER: &str = "shellglow-no-server";
const NO_TOOL: &str = "shellglow_no_tool";

/// The environment variable that names Gemini CLI's system settings file: read whether or not the folder is
/// trusted, and above every other settings file (ADR 0032 §2).
const GEMINI_SYSTEM_SETTINGS: &str = "GEMINI_CLI_SYSTEM_SETTINGS_PATH";

/// The environment variable that starts Claude Code without the person's hooks, plugins, skills and CLAUDE.md, with
/// their sign-in, their settings' environment (a proxy) and their organisation's settings kept (ADR 0032 §2). The
/// same as `--safe-mode`, but a Claude Code too old to know it still starts.
const CLAUDE_SAFE_MODE: &str = "CLAUDE_CODE_SAFE_MODE";

/// Every real app, each started in `folder` (an empty folder of Shellglow's own).
pub fn system(folder: &Path) -> Providers {
    Providers::default()
        .with(Arc::new(Claude::new(folder, "claude")))
        .with(Arc::new(Codex::new(folder, "codex")))
        .with(Arc::new(Gemini::new(folder, "gemini")))
        .with(Arc::new(Ollama::new(false)))
        .with(Arc::new(Ollama::new(true)))
}

/// The folder ready: there, and empty of anything Shellglow didn't put there. The one thing it puts there is
/// Gemini CLI's settings (`.gemini/settings.json`, a plain file in a plain folder); anything else, or a link,
/// and nothing is started there.
fn ready(folder: &Path) -> Result<()> {
    std::fs::create_dir_all(folder)?;
    let unexpected =
        || Error::Invalid("Shellglow's AI Assist folder holds files Shellglow didn't put there".into());
    for e in std::fs::read_dir(folder)? {
        let e = e?;
        if e.file_name() != ".gemini" || !e.file_type()?.is_dir() {
            return Err(unexpected());
        }
        for inner in std::fs::read_dir(e.path())? {
            let inner = inner?;
            // The settings, or a copy of them left half-written (it is written again before use).
            let ours =
                inner.file_name() == "settings.json" || inner.file_name() == "settings.json.shellglow-new";
            if !ours || !inner.file_type()?.is_file() {
                return Err(unexpected());
            }
        }
    }
    Ok(())
}

fn stopped() -> Error {
    failed("AI Assist was stopped")
}

/// An app's requests in flight, and how many times it was stopped: [`Requests::stop`] ends every one at once,
/// with everything it started, and no request from before it starts anything afterwards.
#[derive(Default)]
struct Requests {
    stops: AtomicU64,
    trees: Mutex<Vec<Arc<AppTree>>>,
}

impl Requests {
    /// How many times it was stopped: a request takes this when it begins, and goes no further once it moved on.
    fn now(&self) -> u64 {
        self.stops.load(Ordering::SeqCst)
    }
    fn stop(&self) {
        // Counted first: a request that adds its app after this sees it moved on, and one added before is here.
        self.stops.fetch_add(1, Ordering::SeqCst);
        let all = std::mem::take(&mut *self.trees.lock().unwrap_or_else(PoisonError::into_inner));
        for t in all {
            t.stop();
        }
    }
    /// The app of a request in flight, kept until the guard goes.
    fn keep(&self, tree: Arc<AppTree>) -> Kept<'_> {
        self.trees.lock().unwrap_or_else(PoisonError::into_inner).push(tree.clone());
        Kept { requests: self, tree }
    }
}

/// A request's app, among those [`Requests::stop`] ends, while the request runs.
struct Kept<'a> {
    requests: &'a Requests,
    tree: Arc<AppTree>,
}

impl Drop for Kept<'_> {
    fn drop(&mut self) {
        self.requests
            .trees
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|t| !Arc::ptr_eq(t, &self.tree));
    }
}

fn too_long() -> Error {
    failed("the answer is too long")
}

/// One line of an app's output, without its line end; None at the end. A line longer than [`MAX_LINE`], or more
/// than `left` bytes in all, is refused before it is all read: what is read counts against `left`.
async fn next_line<R: AsyncBufRead + Unpin>(r: &mut R, left: &mut usize) -> Result<Option<String>> {
    next_line_kept(r, left, &mut Vec::new()).await
}

/// [`next_line`], with the part of a line read so far kept in `line`: given up halfway (its request was), the
/// next read carries on from there, so no byte of the stream is lost.
async fn next_line_kept<R: AsyncBufRead + Unpin>(
    r: &mut R,
    left: &mut usize,
    line: &mut Vec<u8>,
) -> Result<Option<String>> {
    loop {
        let buf = r.fill_buf().await?;
        if buf.is_empty() {
            let rest = std::mem::take(line);
            return Ok((!rest.is_empty()).then(|| String::from_utf8_lossy(&rest).into_owned()));
        }
        let (take, done) = match buf.iter().position(|b| *b == b'\n') {
            Some(i) => (i + 1, true),
            None => (buf.len(), false),
        };
        if take > *left || line.len() + take > MAX_LINE + 1 {
            return Err(too_long());
        }
        line.extend_from_slice(buf.get(..take).unwrap_or_default());
        r.consume(take);
        *left -= take;
        if done {
            let mut whole = std::mem::take(line);
            while whole.last().is_some_and(|b| *b == b'\n' || *b == b'\r') {
                whole.pop();
            }
            return Ok(Some(String::from_utf8_lossy(&whole).into_owned()));
        }
    }
}

/// Add to an answer, refusing one that grows past [`MAX_REPLY`].
fn add_reply(text: &mut String, more: &str) -> Result<()> {
    if text.len() + more.len() > MAX_REPLY {
        return Err(too_long());
    }
    text.push_str(more);
    Ok(())
}

/// An answer, if it isn't longer than [`MAX_REPLY`].
fn reply_text(text: &str) -> Result<Reply> {
    let mut t = String::new();
    add_reply(&mut t, text)?;
    Ok(Reply::Text(t))
}

/// One run of an app: what it is, where, and what it is told.
struct Job<'a> {
    folder: &'a Path,
    program: &'a str,
    args: &'a [&'a str],
    /// Added to its environment (never a secret).
    env: &'a [(&'a str, &'a std::ffi::OsStr)],
    input: &'a str,
}

/// Run a program to its end, with `input` on its stdin; its output, line by line. Dropping the future stops it,
/// and everything it started; so does `requests` being stopped, and nothing is started once it was stopped
/// after `since`.
async fn run(job: &Job<'_>, requests: &Requests, since: u64) -> Result<(bool, Vec<String>)> {
    ready(job.folder)?;
    if requests.now() != since {
        return Err(stopped());
    }
    let mut c = app_command(job.program, job.args, job.folder)?;
    for (name, value) in job.env {
        c.env(name, value);
    }
    c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    let (mut child, tree) = spawn_app(&mut c)?;
    let tree = Arc::new(tree);
    let _kept = requests.keep(tree.clone());
    // Stopped while it started: it ends now, before it is waited for.
    if requests.now() != since {
        finish(&mut child, &tree).await;
        return Err(stopped());
    }
    let (Some(mut stdin), Some(out)) = (child.stdin.take(), child.stdout.take()) else {
        finish(&mut child, &tree).await;
        return Err(failed("no input or output"));
    };
    let input = Zeroizing::new(job.input.as_bytes().to_vec());
    let read = async move {
        // A program may answer without reading all it was given and close its input: that is no failure, and
        // what it printed and how it ended decide, as for any other.
        match stdin.write_all(&input).await {
            Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => {}
            other => other?,
        }
        drop(stdin);
        let mut lines = Vec::new();
        let mut r = BufReader::new(out);
        let mut left = MAX_OUTPUT;
        while let Some(l) = next_line(&mut r, &mut left).await? {
            lines.push(l);
        }
        Ok::<_, Error>(lines)
    };
    let read = tokio::time::timeout(ANSWER_TIME, read).await;
    // Whatever it left running is stopped with it, before it is waited for (its id still its own).
    let ok = finish(&mut child, &tree).await;
    let lines = read.map_err(|_| failed("the AI app took too long"))??;
    // Its output ended because it was stopped: what it said so far isn't an answer.
    if requests.now() != since {
        return Err(stopped());
    }
    Ok((ok, lines))
}

/// The first line a program prints, and whether it ended well.
async fn check(folder: &Path, program: &str, args: &[&str]) -> Option<(bool, String)> {
    let job = Job { folder, program, args, env: &[], input: "" };
    let r = tokio::time::timeout(CHECK_TIME, run(&job, &Requests::default(), 0)).await.ok()?.ok()?;
    Some((r.0, r.1.into_iter().find(|l| !l.trim().is_empty()).unwrap_or_default()))
}

/// Whether the app is on this computer, found as it is started ([`find_program`], the search AI access uses
/// too). Apart from whether it is signed in: one that is there but signed out is never "not found".
fn present(program: &str) -> bool {
    if program.contains(['/', '\\']) { Path::new(program).is_file() } else { find_program(program).is_some() }
}

/// The app, there, with the version its `version_args` print, and whether `signed_in_args` end well: one
/// whose sign-in check fails or can't run is there but not signed in. None for `signed_in_args`: it can't say.
async fn detected(
    folder: &Path,
    program: &str,
    version_args: &[&str],
    signed_in_args: Option<&[&str]>,
) -> Status {
    if !present(program) {
        return Status::default();
    }
    let line = check(folder, program, version_args).await.map(|(_, l)| l).unwrap_or_default();
    let signed_in = match signed_in_args {
        Some(args) => Some(check(folder, program, args).await.is_some_and(|(ok, _)| ok)),
        None => None,
    };
    Status { installed: true, version: version(&line), signed_in }
}

/// The version number in a line such as `2.1.3 (Claude Code)`.
fn version(line: &str) -> String {
    line.split_whitespace()
        .find(|w| w.chars().next().is_some_and(|c| c.is_ascii_digit()))
        .unwrap_or_default()
        .chars()
        .take(40)
        .collect()
}

/// Claude Code's stream-JSON answer: the result text, or that a tool was tried.
fn claude_line(v: &Value) -> Option<Result<Reply>> {
    match v.get("type").and_then(Value::as_str)? {
        "assistant" => {
            let content = v.pointer("/message/content")?.as_array()?;
            content
                .iter()
                .any(|c| c.get("type").and_then(Value::as_str) == Some("tool_use"))
                .then_some(Ok(Reply::UsedTool))
        }
        "result" => Some(if v.get("is_error").and_then(Value::as_bool).unwrap_or(false) {
            Err(failed(v.get("result").and_then(Value::as_str).unwrap_or_default()))
        } else {
            reply_text(v.get("result").and_then(Value::as_str).unwrap_or_default())
        }),
        _ => None,
    }
}

/// Every instruction in one: the long-lived process is told which task each message is.
fn claude_instruction(quick: bool) -> String {
    format!(
        "Each message starts with Task: both, Task: complete or Task: remark. For Task: both: {} For Task: \
         complete: {} For Task: remark: {}",
        instruction_for(Kind::Both, quick),
        instruction_for(Kind::Complete, quick),
        instruction_for(Kind::Remark, quick)
    )
}

/// Tells the long-lived process to leave the request it is on, so the next one needn't wait for an answer nobody
/// wants. A Claude Code that doesn't know it goes on as before, and its answer is read past.
const INTERRUPT: &str = "{\"type\":\"control_request\",\"request_id\":\"shellglow-stop\",\"request\":{\"subtype\":\"interrupt\"}}\n";

fn task(kind: Kind) -> &'static str {
    match kind {
        Kind::Complete => "Task: complete\n",
        Kind::Remark => "Task: remark\n",
        Kind::Both => "Task: both\n",
    }
}

/// One long-lived `claude -p` in stream-JSON mode.
struct Running {
    child: tokio::process::Child,
    /// The app and what it started, stopped together.
    tree: Arc<AppTree>,
    stdin: tokio::process::ChildStdin,
    out: BufReader<tokio::process::ChildStdout>,
    /// The part of a line read when its request was given up: the next read carries on from it.
    partial: Vec<u8>,
    model: String,
    effort: String,
    quick: bool,
    used: u32,
    /// Whether it answered a request to the end.
    answered: bool,
    /// Answers to requests given up, still to be read past.
    owed: u32,
    /// A message was being written when its request was given up: the stream can't be trusted.
    torn: bool,
    /// How many times [`Claude::requests`] was stopped when it was started: once that moves on, it isn't used
    /// again.
    stops: u64,
}

impl Running {
    /// Whether it can't take another request made this way: another choice since, enough asked of it, or broken.
    fn stale(&self, model: &str, effort: &str, quick: bool, stops: u64) -> bool {
        self.model != model
            || self.effort != effort
            || self.quick != quick
            || self.used >= RECYCLE_AFTER
            || self.torn
            || self.stops != stops
    }
    /// Ended, with everything it started.
    fn end(mut self) {
        self.tree.stop();
        let _ = self.child.start_kill();
    }
}

struct Claude {
    folder: PathBuf,
    program: String,
    running: tokio::sync::Mutex<Option<Running>>,
    /// The running app's tree, outside the lock a request holds while it waits: `stop` ends it at once, however
    /// busy it is.
    tree: Mutex<Option<Arc<AppTree>>>,
    /// How many times it was stopped, and the apps of requests made one process each.
    requests: Requests,
    /// How many times a long-lived app was started (or tried to be).
    starts: AtomicU32,
    /// The long-lived mode failed twice in a row: one process per request from now on.
    per_request: AtomicBool,
}

impl Claude {
    fn new(folder: &Path, program: &str) -> Self {
        Self {
            folder: folder.to_path_buf(),
            program: program.into(),
            running: tokio::sync::Mutex::new(None),
            tree: Mutex::new(None),
            requests: Requests::default(),
            starts: AtomicU32::new(0),
            per_request: AtomicBool::new(false),
        }
    }
    /// The long-lived app, ended, if it is the one in `slot`.
    fn discard(&self, slot: &mut Option<Running>) {
        if let Some(r) = slot.take() {
            let mut kept = self.tree.lock().unwrap_or_else(PoisonError::into_inner);
            if kept.as_ref().is_some_and(|t| Arc::ptr_eq(t, &r.tree)) {
                *kept = None;
            }
            drop(kept);
            r.end();
        }
    }
    fn args<'a>(model: &'a str, effort: &'a str, system: &'a str, streaming_input: bool) -> Vec<&'a str> {
        let mut a = vec!["-p"];
        if streaming_input {
            a.extend(["--input-format", "stream-json"]);
        }
        a.extend(["--output-format", "stream-json", "--verbose"]);
        if !model.is_empty() {
            a.extend(["--model", model]);
        }
        if !effort.is_empty() {
            a.extend(["--effort", effort]);
        }
        a.extend([
            "--tools",
            "",
            "--disallowedTools",
            "mcp__*",
            "--strict-mcp-config",
            "--setting-sources",
            "user",
            "--no-session-persistence",
            "--max-turns",
            "1",
            "--system-prompt",
            system,
        ]);
        a
    }
    /// The long-lived app, started for a request that began when it had been stopped `stops` times.
    async fn start(&self, model: &str, effort: &str, quick: bool, stops: u64) -> Result<Running> {
        if self.requests.now() != stops {
            return Err(stopped());
        }
        self.starts.fetch_add(1, Ordering::SeqCst);
        ready(&self.folder)?;
        let system = claude_instruction(quick);
        let args = Self::args(model, effort, &system, true);
        let mut c = app_command(&self.program, &args, &self.folder)?;
        c.env(CLAUDE_SAFE_MODE, "1");
        c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        let (mut child, tree) = spawn_app(&mut c)?;
        let tree = Arc::new(tree);
        *self.tree.lock().unwrap_or_else(PoisonError::into_inner) = Some(tree.clone());
        // Stopped while it started: it ends now.
        if self.requests.now() != stops {
            tree.stop();
            let _ = child.start_kill();
            return Err(stopped());
        }
        let stdin = child.stdin.take().ok_or_else(|| failed("no input"))?;
        let out = child.stdout.take().ok_or_else(|| failed("no output"))?;
        Ok(Running {
            child,
            tree,
            stdin,
            out: BufReader::new(out),
            partial: Vec::new(),
            model: model.into(),
            effort: effort.into(),
            quick,
            used: 0,
            answered: false,
            owed: 0,
            torn: false,
            stops,
        })
    }
    /// `slot` holding an app that can take a request made this way: the one there, or one started now.
    async fn running(
        &self,
        slot: &mut Option<Running>,
        model: &str,
        effort: &str,
        quick: bool,
        stops: u64,
    ) -> Result<()> {
        if slot.as_ref().is_some_and(|r| r.stale(model, effort, quick, stops)) {
            self.discard(slot);
        }
        if slot.is_none() {
            *slot = Some(self.start(model, effort, quick, stops).await?);
        }
        Ok(())
    }
    /// A request to the long-lived app, for a request that began when it had been stopped `stops` times: one that
    /// waited its turn behind another and was stopped meanwhile goes no further.
    async fn ask_long(&self, call: &Call, stops: u64) -> Result<Reply> {
        let mut slot = self.running.lock().await;
        if self.requests.now() != stops {
            return Err(stopped());
        }
        self.running(&mut slot, &call.model, &call.effort, call.quick, stops).await?;
        let r = slot.as_mut().ok_or_else(|| failed("not started"))?;
        let reply = Self::exchange(r, call).await;
        if !matches!(reply, Ok(Reply::Text(_))) {
            // A tool tried, or a broken answer: this process isn't used again.
            self.discard(&mut slot);
        }
        reply
    }
    /// One request to the long-lived app, and its answer.
    async fn exchange(r: &mut Running, call: &Call) -> Result<Reply> {
        let mut left = MAX_OUTPUT;
        // Past the answers of requests given up earlier, which needn't be finished. Before its first answer it is
        // let finish: a conversation that holds nothing but a broken-off request made Haiku think for seconds.
        if r.owed > 0 && r.answered {
            r.torn = true;
            r.stdin.write_all(INTERRUPT.as_bytes()).await?;
            r.stdin.flush().await?;
            r.torn = false;
        }
        while r.owed > 0 {
            let line =
                tokio::time::timeout(ANSWER_TIME, next_line_kept(&mut r.out, &mut left, &mut r.partial))
                    .await
                    .map_err(|_| failed("the AI app took too long"))??
                    .ok_or_else(|| failed("the AI app ended"))?;
            if serde_json::from_str::<Value>(&line).is_ok_and(|v| v.get("type") == Some(&json!("result"))) {
                r.owed -= 1;
                r.answered = true;
            }
        }
        let text = Zeroizing::new(format!("{}{}", task(call.kind), call.text.as_str()));
        let message = json!({"type": "user", "message": {"role": "user", "content": text.as_str()}});
        let mut line = Zeroizing::new(message.to_string());
        line.push('\n');
        r.used += 1;
        r.owed += 1;
        r.torn = true;
        r.stdin.write_all(line.as_bytes()).await?;
        r.stdin.flush().await?;
        r.torn = false;
        let mut left = MAX_OUTPUT;
        let answer = async {
            while let Some(l) = next_line_kept(&mut r.out, &mut left, &mut r.partial).await? {
                let Ok(v) = serde_json::from_str::<Value>(&l) else { continue };
                if let Some(reply) = claude_line(&v) {
                    if v.get("type") == Some(&json!("result")) {
                        r.owed = r.owed.saturating_sub(1);
                        r.answered = true;
                    }
                    return reply;
                }
            }
            Err(failed("the AI app ended"))
        };
        tokio::time::timeout(ANSWER_TIME, answer).await.map_err(|_| failed("the AI app took too long"))?
    }
    async fn ask_once(&self, call: &Call, stops: u64) -> Result<Reply> {
        let system = claude_instruction(call.quick);
        let args = Self::args(&call.model, &call.effort, &system, false);
        let text = Zeroizing::new(format!("{}{}", task(call.kind), call.text.as_str()));
        let env = [(CLAUDE_SAFE_MODE, std::ffi::OsStr::new("1"))];
        let job = Job { folder: &self.folder, program: &self.program, args: &args, env: &env, input: &text };
        let (_, lines) = run(&job, &self.requests, stops).await?;
        lines
            .iter()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .find_map(|v| claude_line(&v))
            .unwrap_or_else(|| Err(failed("the AI app gave no answer")))
    }
}

impl AssistProvider for Claude {
    fn id(&self) -> &'static str {
        CLAUDE_CODE
    }
    fn detect(&self) -> BoxFuture<'_, Status> {
        Box::pin(detected(&self.folder, &self.program, &["-v"], Some(&["auth", "status"])))
    }
    fn models(&self) -> BoxFuture<'_, Models> {
        Box::pin(async {
            Models::Free {
                presets: ["default", "sonnet", "opus", "haiku", "fable", "best"].map(String::from).to_vec(),
            }
        })
    }
    fn efforts<'a>(&'a self, _model: &'a str) -> BoxFuture<'a, Vec<String>> {
        Box::pin(async { ["low", "medium", "high", "xhigh", "max"].map(String::from).to_vec() })
    }
    fn together(&self) -> bool {
        true
    }
    fn warm<'a>(&'a self, model: &'a str, effort: &'a str, quick: bool) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            let stops = self.requests.now();
            if self.per_request.load(Ordering::Relaxed) {
                return;
            }
            // Busy: it is running already. One that can't start says so to the request that needs it.
            if let Ok(mut slot) = self.running.try_lock() {
                let _ = self.running(&mut slot, model, effort, quick, stops).await;
            }
        })
    }
    fn ask(&self, call: Call) -> BoxFuture<'_, Result<Reply>> {
        Box::pin(async move {
            let stops = self.requests.now();
            if !self.per_request.load(Ordering::Relaxed) {
                // A failure of the long-lived app's pipes or start: it is started again once, and only a second
                // failure in a row means one process per request from now on.
                for _ in 0..2 {
                    match self.ask_long(&call, stops).await {
                        // Stopped meanwhile: nothing is started again for this request.
                        Err(_) if self.requests.now() != stops => return Err(stopped()),
                        Err(Error::Io(_)) => {}
                        r => return r,
                    }
                }
                self.per_request.store(true, Ordering::Relaxed);
            }
            self.ask_once(&call, stops).await
        })
    }
    fn stop(&self) {
        // Never waits for a request in flight: the app and what it started end now, and the request waiting on
        // it ends with them, as does one waiting its turn. The next request starts a new one.
        self.requests.stop();
        if let Some(t) = self.tree.lock().unwrap_or_else(PoisonError::into_inner).take() {
            t.stop();
        }
        if let Ok(mut slot) = self.running.try_lock() {
            self.discard(&mut slot);
        }
    }
}

struct Codex {
    folder: PathBuf,
    program: String,
    /// Its requests in flight, which [`AssistProvider::stop`] ends.
    requests: Requests,
}

impl Codex {
    fn new(folder: &Path, program: &str) -> Self {
        Self { folder: folder.to_path_buf(), program: program.into(), requests: Requests::default() }
    }
}

/// Codex's JSONL events: the last agent message, or that a tool was tried.
fn codex_reply(lines: &[String]) -> Result<Reply> {
    let mut text = None;
    for v in lines.iter().filter_map(|l| serde_json::from_str::<Value>(l).ok()) {
        let kind = v.get("type").and_then(Value::as_str).unwrap_or_default();
        let item = v.pointer("/item/type").and_then(Value::as_str).unwrap_or_default();
        match (kind, item) {
            (_, "command_execution" | "mcp_tool_call" | "web_search" | "file_change") => {
                return Ok(Reply::UsedTool);
            }
            ("item.completed", "agent_message") => {
                text = v.pointer("/item/text").and_then(Value::as_str).map(reply_text).transpose()?;
            }
            ("error" | "turn.failed", _) => {
                let why = v.get("message").or_else(|| v.pointer("/error/message")).and_then(Value::as_str);
                return Err(failed(why.unwrap_or_default()));
            }
            _ => {}
        }
    }
    text.ok_or_else(|| failed("the AI app gave no answer"))
}

/// Codex's command line: read-only, no shell, no web search, and neither the person's own settings
/// (`--ignore-user-config`, `codex exec`'s own option: `$CODEX_HOME/config.toml` isn't read while the sign-in
/// still is, so none of their MCP servers start) nor any MCP server at all (`-c mcp_servers={}`).
fn codex_args<'a>(folder: &'a str, model: &'a str, effort: &'a str) -> Vec<&'a str> {
    let mut args = vec![
        "exec",
        "--json",
        "--ephemeral",
        "--skip-git-repo-check",
        "--ignore-user-config",
        "--sandbox",
        "read-only",
        "-C",
        folder,
    ];
    if !model.is_empty() {
        args.extend(["-m", model]);
    }
    if !effort.is_empty() {
        args.extend(["-c", effort]);
    }
    args.extend([
        "-c",
        "mcp_servers={}",
        "-c",
        "features.shell_tool=false",
        "-c",
        "web_search=disabled",
        "-",
    ]);
    args
}

impl AssistProvider for Codex {
    fn id(&self) -> &'static str {
        CODEX
    }
    fn detect(&self) -> BoxFuture<'_, Status> {
        // Found first, then asked: a `codex login status` that fails means signed out, never missing.
        Box::pin(detected(&self.folder, &self.program, &["--version"], Some(&["login", "status"])))
    }
    fn models(&self) -> BoxFuture<'_, Models> {
        Box::pin(async { Models::Free { presets: Vec::new() } })
    }
    fn efforts<'a>(&'a self, _model: &'a str) -> BoxFuture<'a, Vec<String>> {
        Box::pin(async { ["minimal", "low", "medium", "high"].map(String::from).to_vec() })
    }
    fn ask(&self, call: Call) -> BoxFuture<'_, Result<Reply>> {
        Box::pin(async move {
            let since = self.requests.now();
            let folder = self.folder.to_string_lossy().into_owned();
            let effort = if call.effort.is_empty() {
                String::new()
            } else {
                format!("model_reasoning_effort={}", call.effort)
            };
            let args = codex_args(&folder, &call.model, &effort);
            let text = Zeroizing::new(format!(
                "{}\n\n{}",
                instruction_for(call.kind, call.quick),
                call.text.as_str()
            ));
            let job =
                Job { folder: &self.folder, program: &self.program, args: &args, env: &[], input: &text };
            let (_, lines) = run(&job, &self.requests, since).await?;
            codex_reply(&lines)
        })
    }
    fn stop(&self) {
        // Every request in flight ends now, with everything its app started.
        self.requests.stop();
    }
}

struct Gemini {
    folder: PathBuf,
    program: String,
    /// Its requests in flight, which [`AssistProvider::stop`] ends.
    requests: Requests,
}

impl Gemini {
    fn new(folder: &Path, program: &str) -> Self {
        Self { folder: folder.to_path_buf(), program: program.into(), requests: Requests::default() }
    }
}

/// Gemini CLI's stream-JSON events: the assistant's text, or that a tool was tried.
fn gemini_reply(lines: &[String]) -> Result<Reply> {
    let mut text = String::new();
    for v in lines.iter().filter_map(|l| serde_json::from_str::<Value>(l).ok()) {
        match v.get("type").and_then(Value::as_str).unwrap_or_default() {
            "tool_use" | "tool_result" => return Ok(Reply::UsedTool),
            "message" if v.get("role").and_then(Value::as_str) == Some("assistant") => {
                add_reply(&mut text, v.get("content").and_then(Value::as_str).unwrap_or_default())?;
            }
            "error" => return Err(failed(v.get("message").and_then(Value::as_str).unwrap_or_default())),
            "result" if v.get("status").and_then(Value::as_str).is_some_and(|s| s != "success") => {
                return Err(failed(v.pointer("/error/message").and_then(Value::as_str).unwrap_or_default()));
            }
            _ => {}
        }
    }
    Ok(Reply::Text(text))
}

/// Gemini CLI's settings for Shellglow's folder (`.gemini/settings.json`): no built-in tool (the allowlist names
/// only a tool that doesn't exist), every known one excluded besides, and no MCP server (the allowlist names only
/// a server that doesn't exist). The same file is its system settings file ([`GEMINI_SYSTEM_SETTINGS`]), which
/// Gemini reads whether or not it trusts the folder and puts above the person's own settings; it is also the
/// folder's workspace settings, read when the folder is trusted.
fn gemini_settings() -> Value {
    json!({
        "tools": {
            "core": [NO_TOOL],
            "exclude": [
                "run_shell_command", "glob", "grep_search", "list_directory", "read_file", "read_many_files",
                "write_file", "replace", "ask_user", "write_todos", "activate_skill", "get_internal_docs",
                "enter_plan_mode", "exit_plan_mode", "google_web_search", "web_fetch", "save_memory",
                "ShellTool", "ReadFileTool", "WriteFileTool", "EditTool", "GlobTool", "GrepTool", "LSTool",
                "ReadManyFilesTool", "WebFetchTool", "WebSearchTool", "MemoryTool"
            ]
        },
        "mcp": { "allowed": [NO_MCP_SERVER] }
    })
}

/// Gemini CLI's command line: no extension (`-e none`), no MCP server but one that doesn't exist, the
/// instruction as its prompt and the request on stdin.
fn gemini_args<'a>(instruction: &'a str, model: &'a str) -> Vec<&'a str> {
    let mut args = vec!["-e", "none", "--allowed-mcp-server-names", NO_MCP_SERVER, "-p", instruction];
    if !model.is_empty() {
        args.extend(["-m", model]);
    }
    args.extend(["-o", "stream-json"]);
    args
}

/// The folder ready for Gemini: its settings there, written each time (a changed file is put back). Where they
/// are, to name as its system settings.
fn gemini_ready(folder: &Path) -> Result<PathBuf> {
    // Nothing else there, and no link where the settings go.
    ready(folder)?;
    let dir = folder.join(".gemini");
    std::fs::create_dir_all(&dir)?;
    let text = serde_json::to_string_pretty(&gemini_settings()).map_err(|e| failed(&e.to_string()))?;
    let at = dir.join("settings.json");
    if std::fs::read_to_string(&at).ok().as_deref() != Some(text.as_str()) {
        // Written beside and moved over, so a Gemini starting meanwhile never reads half a file (and with it
        // fewer of the limits it is held to).
        let fresh = dir.join("settings.json.shellglow-new");
        let _ = std::fs::remove_file(&fresh);
        let written = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&fresh)
            .and_then(|mut f| {
                use std::io::Write;
                f.write_all(text.as_bytes())?;
                f.sync_all()
            })
            .and_then(|()| shellglow_osbind::rename_over(&fresh, &at));
        if let Err(e) = written {
            let _ = std::fs::remove_file(&fresh);
            return Err(e.into());
        }
    }
    Ok(at)
}

impl AssistProvider for Gemini {
    fn id(&self) -> &'static str {
        GEMINI
    }
    fn detect(&self) -> BoxFuture<'_, Status> {
        Box::pin(detected(&self.folder, &self.program, &["-v"], None))
    }
    fn models(&self) -> BoxFuture<'_, Models> {
        Box::pin(async {
            Models::Free { presets: ["auto", "pro", "flash", "flash-lite"].map(String::from).to_vec() }
        })
    }
    fn efforts<'a>(&'a self, _model: &'a str) -> BoxFuture<'a, Vec<String>> {
        Box::pin(async { Vec::new() })
    }
    fn ask(&self, call: Call) -> BoxFuture<'_, Result<Reply>> {
        Box::pin(async move {
            let since = self.requests.now();
            let settings = gemini_ready(&self.folder)?;
            let told = instruction_for(call.kind, call.quick);
            let args = gemini_args(&told, &call.model);
            let env = [(GEMINI_SYSTEM_SETTINGS, settings.as_os_str())];
            let job = Job {
                folder: &self.folder,
                program: &self.program,
                args: &args,
                env: &env,
                input: &call.text,
            };
            let (_, lines) = run(&job, &self.requests, since).await?;
            gemini_reply(&lines)
        })
    }
    fn stop(&self) {
        // Every request in flight ends now, with everything its app started.
        self.requests.stop();
    }
}

/// Ollama on this computer: its local models, or (`cloud`) the models it runs on ollama.com.
struct Ollama {
    cloud: bool,
    client: Option<HttpClient>,
}

const OLLAMA_AT: &str = "http://127.0.0.1:11434";

impl Ollama {
    fn new(cloud: bool) -> Self {
        let client = crate::transfer::net::Tls::new(None)
            .ok()
            .map(|tls| HttpClient::new(crate::transfer::net::direct_dial(), tls, ANSWER_TIME));
        Self { cloud, client }
    }
    async fn call(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<crate::transfer::http::Response> {
        let client = self.client.as_ref().ok_or_else(|| failed("no connection"))?;
        let to = Endpoint::parse(OLLAMA_AT)?;
        let body = Zeroizing::new(body.map(Value::to_string).unwrap_or_default().into_bytes());
        let headers = [("Content-Type".to_string(), "application/json".to_string())];
        let r = client.send(&to, &Request { method, target: path, headers: &headers, body: &body }).await?;
        if r.status != 200 {
            return Err(failed(&format!("Ollama answered {}", r.status)));
        }
        Ok(r)
    }
    async fn json(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value> {
        let mut r = self.call(method, path, body).await?;
        let all = r.body.all(4 << 20).await?;
        serde_json::from_slice(&all).map_err(|e| failed(&e.to_string()))
    }
}

impl AssistProvider for Ollama {
    fn id(&self) -> &'static str {
        if self.cloud { OLLAMA_CLOUD } else { OLLAMA }
    }
    fn detect(&self) -> BoxFuture<'_, Status> {
        Box::pin(async move {
            let Ok(Ok(v)) = tokio::time::timeout(CHECK_TIME, self.json("GET", "/api/version", None)).await
            else {
                return Status::default();
            };
            let version =
                v.get("version").and_then(Value::as_str).unwrap_or_default().chars().take(40).collect();
            Status { installed: true, version, signed_in: None }
        })
    }
    fn models(&self) -> BoxFuture<'_, Models> {
        Box::pin(async move {
            let tags = self.json("GET", "/api/tags", None).await.unwrap_or(Value::Null);
            let names = tags
                .get("models")
                .and_then(Value::as_array)
                .map(|all| {
                    all.iter()
                        .filter(|m| m.get("remote_host").is_some() == self.cloud)
                        .filter_map(|m| m.get("name").and_then(Value::as_str).map(str::to_string))
                        .take(500)
                        .collect()
                })
                .unwrap_or_default();
            Models::Listed(names)
        })
    }
    fn efforts<'a>(&'a self, model: &'a str) -> BoxFuture<'a, Vec<String>> {
        Box::pin(async move {
            let shown =
                self.json("POST", "/api/show", Some(&json!({"model": model}))).await.unwrap_or(Value::Null);
            let thinks = shown
                .get("capabilities")
                .and_then(Value::as_array)
                .is_some_and(|c| c.iter().any(|x| x.as_str() == Some("thinking")));
            if thinks { ["low", "medium", "high"].map(String::from).to_vec() } else { Vec::new() }
        })
    }
    fn ask(&self, call: Call) -> BoxFuture<'_, Result<Reply>> {
        Box::pin(async move {
            if call.model.is_empty() {
                return Err(Error::Invalid("choose a model in Settings › AI Assist".into()));
            }
            let mut body = json!({
                "model": call.model,
                "system": instruction_for(call.kind, call.quick),
                "prompt": call.text.as_str(),
                "stream": true,
                "keep_alive": "10m",
                "options": {"num_predict": 96, "temperature": 0.2},
            });
            if !call.effort.is_empty()
                && let Some(o) = body.as_object_mut()
            {
                o.insert("think".into(), json!(call.effort));
            }
            let mut r = self.call("POST", "/api/generate", Some(&body)).await?;
            let mut text = String::new();
            let mut pending = Vec::new();
            let mut total = 0;
            loop {
                let more = r.body.chunk(64 * 1024).await?;
                if more.is_empty() {
                    break;
                }
                total += more.len();
                pending.extend_from_slice(&more);
                if pending.len() > MAX_LINE || total > MAX_OUTPUT {
                    return Err(too_long());
                }
                while let Some(end) = pending.iter().position(|b| *b == b'\n') {
                    let line: Vec<u8> = pending.drain(..=end).collect();
                    let Ok(v) = serde_json::from_slice::<Value>(&line) else { continue };
                    if let Some(e) = v.get("error").and_then(Value::as_str) {
                        return Err(failed(e));
                    }
                    add_reply(&mut text, v.get("response").and_then(Value::as_str).unwrap_or_default())?;
                    if v.get("done").and_then(Value::as_bool).unwrap_or(false) {
                        return Ok(Reply::Text(text));
                    }
                }
            }
            Ok(Reply::Text(text))
        })
    }
    fn stop(&self) {
        if let Some(c) = &self.client {
            c.let_go_idle();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn lines(s: &[&str]) -> Vec<String> {
        s.iter().map(|l| (*l).to_string()).collect()
    }
    #[test]
    fn reads_each_apps_answer_and_tool_use() {
        let v: Value = serde_json::from_str(r#"{"type":"result","is_error":false,"result":"tus"}"#).unwrap();
        assert_eq!(claude_line(&v).unwrap().unwrap(), Reply::Text("tus".into()));
        let v: Value = serde_json::from_str(
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Bash"}]}}"#,
        )
        .unwrap();
        assert_eq!(claude_line(&v).unwrap().unwrap(), Reply::UsedTool);
        let codex = lines(&[
            r#"{"type":"thread.started"}"#,
            r#"{"type":"item.completed","item":{"type":"agent_message","text":"tus"}}"#,
        ]);
        assert_eq!(codex_reply(&codex).unwrap(), Reply::Text("tus".into()));
        let codex = lines(&[r#"{"type":"item.started","item":{"type":"command_execution","command":"ls"}}"#]);
        assert_eq!(codex_reply(&codex).unwrap(), Reply::UsedTool);
        let gemini = lines(&[
            r#"{"type":"message","role":"user","content":"x"}"#,
            r#"{"type":"message","role":"assistant","content":"tu","delta":true}"#,
            r#"{"type":"message","role":"assistant","content":"s","delta":true}"#,
            r#"{"type":"result","status":"success"}"#,
        ]);
        assert_eq!(gemini_reply(&gemini).unwrap(), Reply::Text("tus".into()));
        assert_eq!(
            gemini_reply(&lines(&[r#"{"type":"tool_use","tool_name":"x"}"#])).unwrap(),
            Reply::UsedTool
        );
        assert_eq!(version("2.1.3 (Claude Code)"), "2.1.3");
        // No answer past the bound, from any app.
        let big = "x".repeat(MAX_REPLY + 1);
        let v = json!({"type": "result", "is_error": false, "result": big});
        assert!(claude_line(&v).unwrap().is_err());
        let line =
            json!({"type": "item.completed", "item": {"type": "agent_message", "text": big}}).to_string();
        assert!(codex_reply(&lines(&[&line])).is_err());
        let half = "x".repeat(MAX_REPLY / 2 + 1);
        let line = json!({"type": "message", "role": "assistant", "content": half}).to_string();
        assert!(gemini_reply(&lines(&[&line, &line])).is_err());
        let mut text = String::new();
        assert!(add_reply(&mut text, &half).is_ok());
        assert!(add_reply(&mut text, &half).is_err());
        // The instruction goes on command lines: nothing a command interpreter would read as its own.
        for k in [Kind::Complete, Kind::Remark, Kind::Both] {
            assert!(!instruction_for(k, true).contains(['"', '%', '^', '&', '|', '<', '>', '\n', '!']));
        }
    }

    #[tokio::test]
    async fn a_line_read_halfway_when_given_up_is_finished_by_the_next_read() {
        let (mut tx, rx) = tokio::io::duplex(64);
        let mut r = BufReader::new(rx);
        let mut partial = Vec::new();
        let mut left = MAX_OUTPUT;
        tx.write_all(br#"{"type":"res"#).await.unwrap();
        // Given up while the rest of the line hasn't come.
        let first = next_line_kept(&mut r, &mut left, &mut partial);
        assert!(tokio::time::timeout(std::time::Duration::from_millis(100), first).await.is_err());
        tx.write_all(b"ult\"}\nnext\n").await.unwrap();
        let line = next_line_kept(&mut r, &mut left, &mut partial).await.unwrap();
        assert_eq!(line.as_deref(), Some(r#"{"type":"result"}"#));
        assert_eq!(next_line_kept(&mut r, &mut left, &mut partial).await.unwrap().as_deref(), Some("next"));
        assert!(partial.is_empty());
    }

    #[tokio::test]
    async fn output_is_read_a_bounded_line_at_a_time() {
        let mut r = BufReader::new(&b"one\r\ntwo\nthree"[..]);
        let mut left = MAX_OUTPUT;
        assert_eq!(next_line(&mut r, &mut left).await.unwrap().as_deref(), Some("one"));
        assert_eq!(next_line(&mut r, &mut left).await.unwrap().as_deref(), Some("two"));
        assert_eq!(next_line(&mut r, &mut left).await.unwrap().as_deref(), Some("three"));
        assert_eq!(next_line(&mut r, &mut left).await.unwrap(), None);
        // A line with no end in sight is refused before it is all read.
        let long = vec![b'x'; MAX_LINE * 3];
        let mut r = BufReader::new(&long[..]);
        let mut left = MAX_OUTPUT;
        assert!(next_line(&mut r, &mut left).await.is_err());
        // Short lines, too many of them.
        let many = "y\n".repeat(MAX_OUTPUT);
        let mut r = BufReader::new(many.as_bytes());
        let mut left = MAX_OUTPUT;
        let mut n = 0;
        let ended = loop {
            match next_line(&mut r, &mut left).await {
                Ok(Some(_)) => n += 1,
                other => break other,
            }
        };
        assert!(ended.is_err() && n <= MAX_OUTPUT / 2, "{n}");
    }

    #[test]
    fn gemini_and_codex_start_with_no_tools_and_no_mcp_servers() {
        let a = gemini_args("Be brief.", "flash");
        assert!(a.windows(2).any(|w| w == ["-e", "none"]), "{a:?}");
        assert!(a.windows(2).any(|w| w == ["--allowed-mcp-server-names", NO_MCP_SERVER]), "{a:?}");
        let s = gemini_settings();
        assert_eq!(s.pointer("/tools/core"), Some(&json!([NO_TOOL])));
        assert_eq!(s.pointer("/mcp/allowed"), Some(&json!([NO_MCP_SERVER])));
        let excluded = s.pointer("/tools/exclude").and_then(Value::as_array).unwrap();
        for t in ["run_shell_command", "read_file", "web_fetch", "google_web_search", "write_file"] {
            assert!(excluded.contains(&json!(t)), "{t}");
        }
        let dir = std::env::temp_dir().join(format!("sg-gemini-{}", crate::model::new_id()));
        // A changed file is put back whole, by a copy written beside it and moved over: nothing else is left.
        std::fs::create_dir_all(dir.join(".gemini")).unwrap();
        std::fs::write(dir.join(".gemini").join("settings.json"), "{}").unwrap();
        let at = gemini_ready(&dir).unwrap();
        assert_eq!(at, dir.join(".gemini").join("settings.json"));
        let kept: Value = serde_json::from_str(
            &std::fs::read_to_string(dir.join(".gemini").join("settings.json")).unwrap(),
        )
        .unwrap();
        let left: Vec<_> =
            std::fs::read_dir(dir.join(".gemini")).unwrap().flatten().map(|e| e.file_name()).collect();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(kept, s);
        assert_eq!(left, ["settings.json"]);
        let c = codex_args("/f", "", "");
        assert!(c.contains(&"--ignore-user-config"), "{c:?}");
        assert!(c.windows(2).any(|w| w == ["-c", "mcp_servers={}"]), "{c:?}");
        assert!(c.windows(2).any(|w| w == ["--sandbox", "read-only"]), "{c:?}");
        assert_eq!(c.last(), Some(&"-"));
    }

    /// A stand-in app in `dir`, named `name`, running `windows` (a command file's lines) or `unix` (a shell
    /// script's).
    fn fake_app(dir: &Path, name: &str, windows: &str, unix: &str) -> String {
        std::fs::create_dir_all(dir).unwrap();
        if cfg!(windows) {
            let at = dir.join(format!("{name}.cmd"));
            std::fs::write(&at, windows).unwrap();
            at.to_string_lossy().into_owned()
        } else {
            let at = dir.join(name);
            std::fs::write(&at, format!("#!/bin/sh\n{unix}")).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&at, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
            at.to_string_lossy().into_owned()
        }
    }

    /// A stand-in for `claude` that never answers, and holds its output open.
    fn silent_app(dir: &Path) -> String {
        fake_app(dir, "sg-silent", "@ping -n 30 127.0.0.1\r\n", "sleep 30\n")
    }

    /// A stand-in that never answers, and starts a helper that leaves `mark` after a few seconds.
    fn app_with_helper(dir: &Path, mark: &Path) -> String {
        let inner = dir.join("sg-inner.cmd");
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(&inner, format!("@ping -n 6 127.0.0.1 >nul\r\n@echo x>\"{}\"\r\n", mark.display()))
            .unwrap();
        fake_app(
            dir,
            "sg-helper",
            &format!("@start /b \"\" \"{}\"\r\n@ping -n 30 127.0.0.1 >nul\r\n", inner.display()),
            &format!("(sleep 5; touch '{}') &\nsleep 30\n", mark.display()),
        )
    }

    fn call() -> Call {
        Call {
            kind: Kind::Complete,
            model: String::new(),
            effort: String::new(),
            quick: false,
            text: Zeroizing::new("x".into()),
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn stopping_ends_a_busy_long_lived_app_at_once() {
        let dir = std::env::temp_dir().join(format!("sg-claude-{}", crate::model::new_id()));
        let app = Arc::new(Claude::new(&dir.join("work"), &silent_app(&dir)));
        let asking = {
            let app = app.clone();
            tokio::spawn(async move { app.ask(call()).await })
        };
        // It is waiting for an answer, holding the long-lived app.
        tokio::time::sleep(Duration::from_millis(1500)).await;
        assert!(!asking.is_finished());
        let began = std::time::Instant::now();
        app.stop();
        let r = tokio::time::timeout(Duration::from_secs(10), asking).await;
        let _ = std::fs::remove_dir_all(&dir);
        assert!(matches!(r, Ok(Ok(Err(_)))), "{r:?}");
        assert!(began.elapsed() < Duration::from_secs(10));
        assert_eq!(app.starts.load(Ordering::SeqCst), 1, "nothing started again after a stop");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_long_lived_app_that_fails_to_start_is_tried_again_once() {
        let dir = std::env::temp_dir().join(format!("sg-claude-{}", crate::model::new_id()));
        let app = Claude::new(&dir, "sg-no-such-claude-app");
        assert!(app.ask(call()).await.is_err());
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(app.starts.load(Ordering::SeqCst), 2);
        assert!(app.per_request.load(Ordering::SeqCst));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_request_waiting_its_turn_when_stopped_never_starts_the_app() {
        let dir = std::env::temp_dir().join(format!("sg-claude-{}", crate::model::new_id()));
        let app = Arc::new(Claude::new(&dir.join("work"), &silent_app(&dir)));
        let ask = || {
            let app = app.clone();
            tokio::spawn(async move { app.ask(call()).await })
        };
        let busy = ask();
        tokio::time::sleep(Duration::from_millis(1500)).await;
        // Queued behind the busy one, which holds the long-lived app.
        let queued = ask();
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(!busy.is_finished() && !queued.is_finished());
        app.stop();
        let busy = tokio::time::timeout(Duration::from_secs(10), busy).await;
        let queued = tokio::time::timeout(Duration::from_secs(10), queued).await;
        // Whatever it might have started is ended before the folder goes.
        app.stop();
        tokio::time::sleep(Duration::from_millis(300)).await;
        let _ = std::fs::remove_dir_all(&dir);
        assert!(matches!(busy, Ok(Ok(Err(_)))), "{busy:?}");
        assert!(matches!(queued, Ok(Ok(Err(_)))), "{queued:?}");
        assert_eq!(app.starts.load(Ordering::SeqCst), 1, "the queued request started the app again");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn stopping_codex_or_gemini_ends_a_running_request_and_what_it_started() {
        for gemini in [false, true] {
            let dir = std::env::temp_dir().join(format!("sg-oneshot-{}", crate::model::new_id()));
            let mark = dir.join("mark.txt");
            let program = app_with_helper(&dir, &mark);
            let work = dir.join("work");
            let app: Arc<dyn AssistProvider> = if gemini {
                Arc::new(Gemini::new(&work, &program))
            } else {
                Arc::new(Codex::new(&work, &program))
            };
            let asking = {
                let app = app.clone();
                tokio::spawn(async move { app.ask(call()).await })
            };
            tokio::time::sleep(Duration::from_millis(1500)).await;
            assert!(!asking.is_finished());
            let began = std::time::Instant::now();
            app.stop();
            let r = tokio::time::timeout(Duration::from_secs(10), asking).await;
            let took = began.elapsed();
            // The helper would have left its mark by now.
            tokio::time::sleep(Duration::from_secs(7)).await;
            let marked = mark.exists();
            let _ = std::fs::remove_dir_all(&dir);
            assert!(matches!(r, Ok(Ok(Err(_)))), "gemini {gemini}: {r:?}");
            assert!(took < Duration::from_secs(5), "gemini {gemini}: {took:?}");
            assert!(!marked, "gemini {gemini}: what the app started is still running");
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_app_that_is_there_but_not_signed_in_is_found_not_missing() {
        let dir = std::env::temp_dir().join(format!("sg-detect-{}", crate::model::new_id()));
        let version = (
            "@if \"%1\"==\"--version\" (echo codex-cli 0.171.0& exit /b 0)\r\n",
            "if [ \"$1\" = --version ]; then echo codex-cli 0.171.0; exit 0; fi\n",
        );
        let signed_out = fake_app(
            &dir,
            "codex",
            &format!("{}@exit /b 1\r\n", version.0),
            &format!("{}exit 1\n", version.1),
        );
        let signed_in = fake_app(
            &dir,
            "codex-in",
            &format!("{}@if \"%1 %2\"==\"login status\" exit /b 0\r\n@exit /b 1\r\n", version.0),
            &format!("{}[ \"$1 $2\" = \"login status\" ]\n", version.1),
        );
        // Signed in another way and its check can't even run: still there.
        let broken = fake_app(&dir, "codex-broken", "@exit /b 3\r\n", "exit 3\n");
        let work = dir.join("work");
        let out = Codex::new(&work, &signed_out).detect().await;
        let ok = Codex::new(&work, &signed_in).detect().await;
        let unsure = Codex::new(&work, &broken).detect().await;
        let missing = Codex::new(&work, "sg-no-such-codex-app").detect().await;
        let claude_missing = Claude::new(&work, "sg-no-such-claude-app").detect().await;
        let gemini = Gemini::new(&work, &signed_out).detect().await;
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(out, Status { installed: true, version: "0.171.0".into(), signed_in: Some(false) });
        assert_eq!(ok, Status { installed: true, version: "0.171.0".into(), signed_in: Some(true) });
        assert_eq!(unsure, Status { installed: true, version: String::new(), signed_in: Some(false) });
        assert_eq!(missing, Status::default());
        assert_eq!(claude_missing, Status::default());
        assert_eq!((gemini.installed, gemini.signed_in), (true, None), "Gemini can't say");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_program_that_answers_without_reading_its_input_still_answers() {
        let dir = std::env::temp_dir().join(format!("sg-deaf-{}", crate::model::new_id()));
        let program = fake_app(&dir, "sg-deaf", "@echo hello\r\n", "echo hello\n");
        // Far more than a pipe holds, so writing it meets the closed end.
        let input = "x".repeat(4 << 20);
        let work = dir.join("work");
        let job = Job { folder: &work, program: &program, args: &[], env: &[], input: &input };
        let r = run(&job, &Requests::default(), 0).await;
        let _ = std::fs::remove_dir_all(&dir);
        let (ok, lines) = r.unwrap();
        assert!(ok);
        assert_eq!(lines, ["hello"]);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn gemini_is_told_shellglow_s_settings_are_its_system_settings() {
        let dir = std::env::temp_dir().join(format!("sg-gemini-env-{}", crate::model::new_id()));
        let said = dir.join("said.txt");
        let program = fake_app(
            &dir,
            "sg-gemini",
            &format!("@echo %{GEMINI_SYSTEM_SETTINGS}%>\"{}\"\r\n", said.display()),
            &format!("printf '%s' \"${GEMINI_SYSTEM_SETTINGS}\" > '{}'\n", said.display()),
        );
        let work = dir.join("work");
        let r = Gemini::new(&work, &program).ask(call()).await;
        let told = std::fs::read_to_string(&said).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(Path::new(told.trim()), work.join(".gemini").join("settings.json"));
    }

    /// Their hooks could read the terminal's text, and they and their plugins hold the answer back.
    #[tokio::test(flavor = "multi_thread")]
    async fn claude_starts_without_the_person_s_hooks_and_plugins_both_ways() {
        let dir = std::env::temp_dir().join(format!("sg-claude-env-{}", crate::model::new_id()));
        let said = dir.join("said.txt");
        let answer = r#"{"type":"result","is_error":false,"result":"tus"}"#;
        let program = fake_app(
            &dir,
            "sg-claude",
            // It reads the request before it answers: gone before that is written, it would be started again.
            // The file first: `echo 1>>file` would take the 1 as a handle.
            &format!(
                "@>>\"{}\" echo %{CLAUDE_SAFE_MODE}%\r\n@set /p _=\r\n@echo {answer}\r\n",
                said.display()
            ),
            &format!("echo \"${CLAUDE_SAFE_MODE}\" >> '{}'\nread -r _\necho '{answer}'\n", said.display()),
        );
        let app = Claude::new(&dir.join("work"), &program);
        let long = app.ask(call()).await;
        app.stop();
        app.per_request.store(true, Ordering::SeqCst);
        let once = app.ask(call()).await;
        let told = std::fs::read_to_string(&said).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(long.is_ok() && once.is_ok(), "{long:?} {once:?}");
        assert_eq!(told.lines().map(str::trim).collect::<Vec<_>>(), ["1", "1"]);
    }

    /// Got ready first, the request starts nothing; told to be quick, it is started again with that.
    #[tokio::test(flavor = "multi_thread")]
    async fn claude_is_started_before_it_is_asked_and_again_when_told_to_be_quick() {
        let dir = std::env::temp_dir().join(format!("sg-claude-warm-{}", crate::model::new_id()));
        let app = Claude::new(&dir.join("work"), &silent_app(&dir));
        app.warm("", "", false).await;
        app.warm("", "", false).await;
        let once = app.starts.load(Ordering::SeqCst);
        app.warm("", "", true).await;
        let again = app.starts.load(Ordering::SeqCst);
        app.stop();
        tokio::time::sleep(Duration::from_millis(300)).await;
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!((once, again), (1, 2));
        let told = |quick| claude_instruction(quick).matches(super::super::context::QUICKLY).count();
        assert_eq!((told(true), told(false)), (3, 0), "after each task's own words");
    }

    #[test]
    fn nothing_starts_in_a_folder_holding_what_shellglow_didn_t_put_there() {
        let dir = std::env::temp_dir().join(format!("sg-ready-{}", crate::model::new_id()));
        // Made when missing; Gemini's settings are Shellglow's own.
        let fresh = ready(&dir).is_ok();
        let with_settings = gemini_ready(&dir).is_ok() && ready(&dir).is_ok();
        std::fs::write(dir.join("planted.json"), "{}").unwrap();
        let planted_top = ready(&dir).is_err() && gemini_ready(&dir).is_err();
        std::fs::remove_file(dir.join("planted.json")).unwrap();
        std::fs::write(dir.join(".gemini").join(".env"), "X=1").unwrap();
        let planted_inner = ready(&dir).is_err();
        std::fs::remove_file(dir.join(".gemini").join(".env")).unwrap();
        std::fs::create_dir_all(dir.join(".claude")).unwrap();
        let planted_folder = ready(&dir).is_err();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(fresh && with_settings);
        assert!(planted_top, "a file beside");
        assert!(planted_inner, "a file among Gemini's settings");
        assert!(planted_folder, "a folder");
    }
}
