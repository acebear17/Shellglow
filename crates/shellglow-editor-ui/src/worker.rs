// SPDX-License-Identifier: GPL-3.0-only
//! Work that must not hold the window up: one-off jobs (loading, saving), and the thread that asks language
//! providers. Each is given a snapshot of the text, which is cheap to make and unaffected by later typing.

use shellglow_editor::language::{
    CompletionItem, Diagnostic, DocumentContext, Hover, LanguageServices, Location, SignatureHelp, TextEdit,
};
use shellglow_editor::text::Text;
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    Complete,
    Signature,
    Hover,
    Definition,
    Diagnostics,
    Format,
}

pub struct Question {
    pub ask: Ask,
    pub text: Text,
    pub language: String,
    pub uri: Option<String>,
    pub version: u64,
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
    /// The document's version and the position asked about, so an answer about older text is dropped.
    pub version: u64,
    pub pos: usize,
}

/// Asks the providers, one question at a time; of several waiting questions of a kind only the newest is asked.
pub struct Asker {
    to: Sender<Question>,
    from: Receiver<Reply>,
    waiting: usize,
}

impl Asker {
    pub fn new(services: Arc<LanguageServices>) -> Self {
        let (to, questions) = channel::<Question>();
        let (reply, from) = channel();
        let _ = std::thread::Builder::new().name("editor-language".into()).spawn(move || {
            while let Ok(q) = questions.recv() {
                let mut queue = vec![q];
                while let Ok(q) = questions.try_recv() {
                    queue.push(q);
                }
                for i in 0..queue.len() {
                    let Some(q) = queue.get(i) else { break };
                    let newer = queue.iter().skip(i + 1).any(|n| n.ask == q.ask);
                    let answer = if newer { empty(q.ask) } else { ask(&services, q) };
                    if reply.send(Reply { answer, version: q.version, pos: q.pos }).is_err() {
                        return;
                    }
                }
            }
        });
        Self { to, from, waiting: 0 }
    }

    pub fn ask(&mut self, q: Question) {
        if self.to.send(q).is_ok() {
            self.waiting += 1;
        }
    }

    pub fn busy(&self) -> bool {
        self.waiting > 0
    }

    pub fn poll(&mut self) -> Option<Reply> {
        match self.from.try_recv() {
            Ok(r) => {
                self.waiting = self.waiting.saturating_sub(1);
                Some(r)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                // A provider panicked: nothing more will come.
                self.waiting = 0;
                None
            }
        }
    }
}

fn empty(ask: Ask) -> Answer {
    match ask {
        Ask::Complete => Answer::Complete(Vec::new()),
        Ask::Signature => Answer::Signature(None),
        Ask::Hover => Answer::Hover(None),
        Ask::Definition => Answer::Definition(Vec::new()),
        Ask::Diagnostics => Answer::Diagnostics(Vec::new()),
        Ask::Format => Answer::Format(None),
    }
}

fn ask(s: &LanguageServices, q: &Question) -> Answer {
    let ctx = DocumentContext {
        text: &q.text,
        language_id: &q.language,
        uri: q.uri.as_deref(),
        version: q.version,
    };
    match q.ask {
        Ask::Complete => Answer::Complete(s.completions(&ctx, q.pos)),
        Ask::Signature => Answer::Signature(s.signature_help(&ctx, q.pos)),
        Ask::Hover => Answer::Hover(s.hover(&ctx, q.pos)),
        Ask::Definition => Answer::Definition(s.definition(&ctx, q.pos)),
        Ask::Diagnostics => Answer::Diagnostics(s.diagnostics(&ctx)),
        Ask::Format => Answer::Format(s.format(&ctx)),
    }
}
