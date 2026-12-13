// SPDX-License-Identifier: GPL-3.0-only
//! The seam between Assist and the AI apps it asks (ADR 0032 §2): one adapter per app, and a fake for tests.

use crate::fs::BoxFuture;
use crate::{Error, Result};
use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use zeroize::Zeroizing;

/// The apps Assist knows, by their setting value.
pub const CLAUDE_CODE: &str = "claude_code";
pub const CODEX: &str = "codex";
pub const GEMINI: &str = "gemini";
pub const OLLAMA: &str = "ollama";
pub const OLLAMA_CLOUD: &str = "ollama_cloud";

/// What a person runs in a terminal to sign an app in, for an app that was found but isn't signed in.
pub fn sign_in_command(app: &str) -> &'static str {
    match app {
        CLAUDE_CODE => "claude auth login",
        CODEX => "codex login",
        GEMINI => "gemini",
        _ => "",
    }
}
pub const ALL: [&str; 5] = [CLAUDE_CODE, CODEX, GEMINI, OLLAMA, OLLAMA_CLOUD];

/// What a request asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// How the line typed so far could go on.
    Complete,
    /// A short note on the line, or on a command that failed.
    Remark,
    /// Both for the line typed so far, in one answer: only for an app that takes them
    /// [together](AssistProvider::together).
    Both,
}

impl Kind {
    /// Its name in the record of AI use.
    pub fn tool(self) -> &'static str {
        match self {
            Self::Complete => "assist.complete",
            Self::Remark => "assist.remark",
            Self::Both => "assist.both",
        }
    }
}

/// One request. The text is wiped when it is dropped.
pub struct Call {
    pub kind: Kind,
    /// Empty: the app's own choice.
    pub model: String,
    /// Empty: the app's own choice.
    pub effort: String,
    /// Told to answer without thinking first (`ai_assist.answer_quickly`).
    pub quick: bool,
    /// What is sent, already cleaned of secrets and names (ADR 0032 §3).
    pub text: Zeroizing<String>,
}

/// What an app answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    Text(String),
    /// The app tried to use a tool: the request is given up (ADR 0032 §1).
    UsedTool,
}

/// Whether an app is there and ready, as far as can be told without using it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub installed: bool,
    pub version: String,
    /// None when the app can't say.
    pub signed_in: Option<bool>,
}

/// The models an app offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Models {
    /// The app says which it has.
    Listed(Vec<String>),
    /// The app can't list them: any name, with some it is known to take.
    Free { presets: Vec<String> },
}

/// One AI app. Dropping the future `ask` returns gives the request up (ADR 0032 §7).
pub trait AssistProvider: Send + Sync {
    fn id(&self) -> &'static str;
    /// Whether it is installed and signed in. Never at start-up: only when the person turns Assist on or opens
    /// its settings.
    fn detect(&self) -> BoxFuture<'_, Status>;
    fn models(&self) -> BoxFuture<'_, Models>;
    /// The reasoning efforts the model can be given; empty when the app or the model has no such choice.
    fn efforts<'a>(&'a self, model: &'a str) -> BoxFuture<'a, Vec<String>>;
    /// Whether it is asked for a suggestion and a remark in one request ([`Kind::Both`]), after a short pause: an
    /// app that keeps running between requests, so one given up costs little.
    fn together(&self) -> bool {
        false
    }
    /// Get it running before it is asked, so the first answer doesn't wait for its start. Sends it nothing.
    fn warm<'a>(&'a self, _model: &'a str, _effort: &'a str, _quick: bool) -> BoxFuture<'a, ()> {
        Box::pin(async {})
    }
    fn ask(&self, call: Call) -> BoxFuture<'_, Result<Reply>>;
    /// End whatever it keeps running (the kill switch, Assist turned off, the model changed).
    fn stop(&self);
}

/// The apps Assist may use, by id.
#[derive(Clone, Default)]
pub struct Providers(BTreeMap<&'static str, Arc<dyn AssistProvider>>);

impl Providers {
    pub fn with(mut self, p: Arc<dyn AssistProvider>) -> Self {
        self.0.insert(p.id(), p);
        self
    }
    pub fn get(&self, id: &str) -> Option<Arc<dyn AssistProvider>> {
        self.0.get(id).cloned()
    }
    pub fn all(&self) -> impl Iterator<Item = &Arc<dyn AssistProvider>> {
        self.0.values()
    }
}

/// What a fake app was asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    pub kind: Kind,
    pub model: String,
    pub effort: String,
    pub quick: bool,
    pub text: String,
}

type Answer = Box<dyn Fn(&Asked) -> Result<Reply> + Send + Sync>;

/// An app for tests and pictures: answers what it is told to, as slowly as it is told to, and keeps what it was
/// asked. It never runs anything.
pub struct Fake {
    id: &'static str,
    status: Mutex<Status>,
    models: Mutex<Models>,
    efforts: Mutex<Vec<String>>,
    delay: Mutex<Duration>,
    answer: Mutex<Answer>,
    asked: Mutex<VecDeque<Asked>>,
    stops: AtomicUsize,
    together: AtomicBool,
    warmed: AtomicUsize,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Fake {
    /// Installed, signed in, answering "tus" to completions and "OK" to remarks at once.
    pub fn new(id: &'static str) -> Arc<Self> {
        Arc::new(Self {
            id,
            status: Mutex::new(Status { installed: true, version: "1.0.0".into(), signed_in: Some(true) }),
            models: Mutex::new(Models::Free { presets: vec!["default".into()] }),
            efforts: Mutex::new(Vec::new()),
            delay: Mutex::new(Duration::ZERO),
            answer: Mutex::new(Box::new(|a: &Asked| {
                Ok(Reply::Text(if a.kind == Kind::Complete { "tus".into() } else { "OK".into() }))
            })),
            asked: Mutex::new(VecDeque::new()),
            stops: AtomicUsize::new(0),
            together: AtomicBool::new(false),
            warmed: AtomicUsize::new(0),
        })
    }
    pub fn answer(&self, f: impl Fn(&Asked) -> Result<Reply> + Send + Sync + 'static) {
        *lock(&self.answer) = Box::new(f);
    }
    pub fn set_delay(&self, d: Duration) {
        *lock(&self.delay) = d;
    }
    pub fn set_status(&self, s: Status) {
        *lock(&self.status) = s;
    }
    pub fn set_models(&self, m: Models, efforts: Vec<String>) {
        *lock(&self.models) = m;
        *lock(&self.efforts) = efforts;
    }
    /// What it was asked, oldest first.
    pub fn asked(&self) -> Vec<Asked> {
        lock(&self.asked).iter().cloned().collect()
    }
    /// Asked for suggestions and remarks together from now on.
    pub fn set_together(&self) {
        self.together.store(true, Ordering::SeqCst);
    }
    /// How many times it was told to get ready.
    pub fn warmed(&self) -> usize {
        self.warmed.load(Ordering::SeqCst)
    }
    pub fn stops(&self) -> usize {
        self.stops.load(Ordering::SeqCst)
    }
}

impl AssistProvider for Fake {
    fn id(&self) -> &'static str {
        self.id
    }
    fn detect(&self) -> BoxFuture<'_, Status> {
        let s = lock(&self.status).clone();
        Box::pin(async move { s })
    }
    fn models(&self) -> BoxFuture<'_, Models> {
        let m = lock(&self.models).clone();
        Box::pin(async move { m })
    }
    fn efforts<'a>(&'a self, _model: &'a str) -> BoxFuture<'a, Vec<String>> {
        let e = lock(&self.efforts).clone();
        Box::pin(async move { e })
    }
    fn together(&self) -> bool {
        self.together.load(Ordering::SeqCst)
    }
    fn warm<'a>(&'a self, _model: &'a str, _effort: &'a str, _quick: bool) -> BoxFuture<'a, ()> {
        self.warmed.fetch_add(1, Ordering::SeqCst);
        Box::pin(async {})
    }
    fn ask(&self, call: Call) -> BoxFuture<'_, Result<Reply>> {
        let asked = Asked {
            kind: call.kind,
            model: call.model.clone(),
            effort: call.effort.clone(),
            quick: call.quick,
            text: call.text.as_str().to_string(),
        };
        let delay = *lock(&self.delay);
        Box::pin(async move {
            {
                let mut all = lock(&self.asked);
                if all.len() >= 256 {
                    all.pop_front();
                }
                all.push_back(asked.clone());
            }
            if !delay.is_zero() {
                tokio::time::sleep(delay).await;
            }
            (lock(&self.answer))(&asked)
        })
    }
    fn stop(&self) {
        self.stops.fetch_add(1, Ordering::SeqCst);
    }
}

/// A request that can't be made: the app said why, in its own words, cut short.
pub(crate) fn failed(why: &str) -> Error {
    let short: String = why.chars().filter(|c| !c.is_control()).take(200).collect();
    Error::Invalid(if short.trim().is_empty() { "the AI app gave no answer".into() } else { short })
}
