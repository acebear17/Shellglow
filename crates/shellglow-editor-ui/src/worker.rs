// SPDX-License-Identifier: GPL-3.0-only
//! Work that must not hold the window up: one-off jobs (loading, saving), and the thread that asks language
//! providers. Each is given a snapshot of the text, which is cheap to make and unaffected by later typing.

use shellglow_editor::language::{
    CompletionItem, Diagnostic, DocumentContext, Hover, LanguageServices, Location, SignatureHelp, TextEdit,
};
use shellglow_editor::text::Text;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

/// A job running on its own thread. Dropping it forgets the result.
pub struct Job<T>(Receiver<T>);

impl<T: Send + 'static> Job<T> {
    pub fn spawn(name: &str, f: impl FnOnce() -> T + Send + 'static) -> Self {
        let (tx, rx) = channel();
        // With no thread to be had, the job reads as lost.
        let _ = std::thread::Builder::new().name(name.into()).spawn(move || {
            let _ = tx.send(f());
        });
        Self(rx)
    }

    /// `None` while it runs; `Some(None)` if it died without an answer.
    pub fn poll(&self) -> Option<Option<T>> {
        match self.0.try_recv() {
            Ok(v) => Some(Some(v)),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(None),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Ask {
    Complete,
    Signature,
    Hover,
    Definition,
    Diagnostics,
    Format,
}

pub struct Question {
    pub text: Text,
    pub language: String,
    pub uri: Option<String>,
    pub version: u64,
    /// Which document, and which reading of it: versions of two can be the same number.
    pub epoch: u64,
    pub pos: usize,
}

pub enum Answer {
    Complete(Vec<CompletionItem>),
    Signature(Option<SignatureHelp>),
    Hover(Option<Hover>),
    Definition(Vec<Location>),
    Diagnostics(Vec<Diagnostic>),
    Format(Option<Vec<TextEdit>>),
}

pub struct Reply {
    pub answer: Answer,
    /// What was asked about, so an answer about another text, language or document is dropped.
    pub version: u64,
    pub epoch: u64,
    pub language: String,
    pub pos: usize,
}

/// A question or its answer on the way, with its number. Without an answer: a newer question took its place.
struct Numbered<T> {
    ask: Ask,
    number: u64,
    what: T,
}

/// Asks the providers, one question at a time; of several waiting questions of a kind only the newest is asked.
pub struct Asker {
    to: Sender<Numbered<Question>>,
    from: Receiver<Numbered<Option<Reply>>>,
    waiting: usize,
    count: u64,
    /// The question of each kind whose answer is still wanted.
    wanted: HashMap<Ask, u64>,
}

impl Asker {
    pub fn new(services: Arc<LanguageServices>) -> Self {
        let (to, questions) = channel::<Numbered<Question>>();
        let (reply, from) = channel();
        let _ = std::thread::Builder::new().name("editor-language".into()).spawn(move || {
            while let Ok(q) = questions.recv() {
                let mut queue = vec![q];
                while let Ok(q) = questions.try_recv() {
                    queue.push(q);
                }
                for i in 0..queue.len() {
                    let Some(Numbered { ask: kind, number, what: q }) = queue.get(i) else { break };
                    let newer = queue.iter().skip(i + 1).any(|n| n.ask == *kind);
                    let answer = (!newer).then(|| Reply {
                        answer: ask(&services, *kind, q),
                        version: q.version,
                        epoch: q.epoch,
                        language: q.language.clone(),
                        pos: q.pos,
                    });
                    if reply.send(Numbered { ask: *kind, number: *number, what: answer }).is_err() {
                        return;
                    }
                }
            }
        });
        Self { to, from, waiting: 0, count: 0, wanted: HashMap::new() }
    }

    pub fn ask(&mut self, ask: Ask, q: Question) {
        self.count += 1;
        if self.to.send(Numbered { ask, number: self.count, what: q }).is_ok() {
            self.waiting += 1;
            self.wanted.insert(ask, self.count);
        }
    }

    /// The answer to the last question of this kind is no longer wanted.
    pub fn forget(&mut self, ask: Ask) {
        self.wanted.remove(&ask);
    }

    pub fn busy(&self) -> bool {
        self.waiting > 0
    }

    /// The next answer that is still wanted.
    pub fn poll(&mut self) -> Option<Reply> {
        loop {
            match self.from.try_recv() {
                Ok(r) => {
                    self.waiting = self.waiting.saturating_sub(1);
                    if self.wanted.get(&r.ask) == Some(&r.number) {
                        self.wanted.remove(&r.ask);
                        if r.what.is_some() {
                            return r.what;
                        }
                    }
                }
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => {
                    // A provider panicked: nothing more will come.
                    self.waiting = 0;
                    return None;
                }
            }
        }
    }
}

fn ask(s: &LanguageServices, ask: Ask, q: &Question) -> Answer {
    let ctx = DocumentContext {
        text: &q.text,
        language_id: &q.language,
        uri: q.uri.as_deref(),
        version: q.version,
    };
    match ask {
        Ask::Complete => Answer::Complete(s.completions(&ctx, q.pos)),
        Ask::Signature => Answer::Signature(s.signature_help(&ctx, q.pos)),
        Ask::Hover => Answer::Hover(s.hover(&ctx, q.pos)),
        Ask::Definition => Answer::Definition(s.definition(&ctx, q.pos)),
        Ask::Diagnostics => Answer::Diagnostics(s.diagnostics(&ctx)),
        Ask::Format => Answer::Format(s.format(&ctx)),
    }
}
