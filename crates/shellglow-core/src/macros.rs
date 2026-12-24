// SPDX-License-Identifier: GPL-3.0-only
//! Macros: record what someone types, play it back, and share it.

use crate::fs::BoxFuture;
use crate::model::{Id, Macro, MacroStep, new_id};
use crate::terminal::CursorLine;
use crate::tools::Cancel;
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::time::Duration;
use tokio::sync::mpsc::Receiver;
use zeroize::Zeroizing;

const VARIABLES: [&str; 3] = ["${HOST}", "${USER}", "${DATE}"];
/// Keys that can end or stop a program: Ctrl+C, Ctrl+D, Ctrl+Z and Ctrl+\.
const ENDING: [char; 4] = ['\x03', '\x04', '\x1a', '\x1c'];
/// Keys that only erase: Backspace, which has two codes, Ctrl+U and Ctrl+W.
const ERASING: [char; 4] = ['\x08', '\x15', '\x17', '\x7f'];

// ---- Recording ----

#[derive(Clone, Copy, Debug)]
pub struct RecorderOptions {
    /// Shorter pauses are left out. After a key that can end a program, only those of less than 50 ms are.
    pub shortest_wait_ms: u64,
    /// Longer pauses are cut to this.
    pub longest_wait_ms: u64,
    /// Leave out letters that were typed and then deleted.
    pub apply_backspace: bool,
}

impl Default for RecorderOptions {
    fn default() -> Self {
        Self { shortest_wait_ms: 1000, longest_wait_ms: 30_000, apply_backspace: true }
    }
}

/// Turns typing into steps: text up to each Enter is one step, and long pauses are kept as waits.
#[derive(Clone, Debug)]
pub struct Recorder {
    options: RecorderOptions,
    steps: Vec<MacroStep>,
    /// When the last input came.
    last: Option<u64>,
    hidden: bool,
    /// The line of the last Enter: what was before the cursor when typing began there, and at the Enter.
    entered: (String, String),
    /// What was before the cursor when typing began after that, less what was erased of it since: empty if that isn't
    /// known, and none until then.
    prompt: Option<String>,
}

impl Recorder {
    pub fn new(options: RecorderOptions) -> Self {
        Self {
            options,
            steps: Vec::new(),
            last: None,
            hidden: false,
            entered: Default::default(),
            prompt: None,
        }
    }

    /// While the terminal hides what is typed (a password), nothing is recorded.
    pub fn set_hidden(&mut self, hidden: bool) {
        self.hidden = hidden;
    }

    /// What was typed since the last Enter doesn't show on the line it was typed on: it was a password,
    /// whatever the question said, so it is forgotten. Returns whether that was so.
    pub fn drop_unseen(&mut self, line: &CursorLine) -> bool {
        let typed = self.typed_since_enter();
        let typed = typed.trim_start_matches(ERASING);
        // Plain letters up to the first key that does something else. The last ones may not be drawn yet.
        let start: String = typed.chars().take_while(|c| !c.is_control()).take(4).collect();
        let start = start.trim();
        // A question may hold the first letters of its answer, so only what the line got since typing began counts. All
        // of it does where that can't be told, as when the prompt was drawn anew. For up to three letters the whole row
        // of the cursor does: these may not be drawn yet, and many a question names them, such as "[y/N]". A line that
        // ends in all that was typed shows it, though the same stood there before: its erasing may have been missed.
        let before = if typed.chars().count() > 3 {
            line.before.strip_prefix(self.prompt.as_deref().unwrap_or_default()).unwrap_or(&line.before)
        } else {
            line.before.get(line.row..).unwrap_or_default()
        };
        let new = format!("{before}{}", line.after);
        if start.is_empty() || new.contains(start) || line.before.ends_with(typed) {
            return false;
        }
        self.forget_since_enter();
        true
    }

    /// Add typed or pasted text. `line` is the terminal line the cursor was on when it was sent, and `hidden`
    /// whether the terminal hides what is typed there. Each line the text ends is checked on its own: what
    /// was typed before must show on the line, and text sent together with its Enter never showed at all,
    /// so it is kept only at a shell prompt. Further lines in the same chunk answer something nobody saw
    /// yet, so they and everything after them are left out.
    pub fn type_chunk(&mut self, chunk: &str, at_ms: u64, line: &CursorLine, hidden: bool) {
        self.set_hidden(hidden);
        let prompt = self.prompt.get_or_insert_with(|| line.before.clone());
        let (last, entered) = &self.entered;
        // Whether that can be the line of the last Enter, not answered yet. If it had more on it by then, and still
        // has, that is part of the answer: another question in the same row, for one.
        let unanswered = !entered.is_empty()
            && prompt.starts_with(entered)
            && (prompt == entered || !line.before.starts_with(&**prompt));
        if unanswered && *prompt != line.before {
            // The next line has the same prompt, or another, and then all of it counts.
            prompt.clone_from(last);
        }
        if prompt.starts_with(&line.before) {
            // What was erased of it may be typed again.
            prompt.clone_from(&line.before);
        }
        for (n, piece) in lines(chunk).enumerate() {
            let text = piece.trim_end_matches(['\r', '\n']);
            let keep = if text.len() == piece.len() {
                // No Enter yet: it is checked when it comes.
                true
            } else if n == 0 {
                let typed = self.typed_since_enter();
                !self.drop_unseen(line) && (text.is_empty() || at_shell_prompt(line, &typed))
            } else {
                text.is_empty()
            };
            if !keep {
                self.forget_since_enter();
                break;
            }
            self.push(piece, at_ms);
        }
        self.sent(chunk, line);
    }

    /// Add what was typed on a line that had only its prompt: what there is since the last Enter was cleared there, or
    /// never shown, as a password isn't.
    pub(crate) fn type_on_empty(&mut self, text: &str, at_ms: u64, line: &CursorLine) {
        self.forget_cleared();
        self.set_hidden(false);
        self.prompt = Some(line.before.clone());
        self.push(text, at_ms);
        self.sent(text, line);
    }

    /// After an Enter typing begins anew, on a line that isn't known yet if more was sent with it.
    fn sent(&mut self, text: &str, line: &CursorLine) {
        if let Some((_, more)) = text.rsplit_once(['\r', '\n']) {
            self.entered = (self.prompt.take().unwrap_or_default(), line.before.clone());
            self.prompt = (!more.is_empty()).then(String::new);
        }
    }

    /// Where the steps since the last Enter start.
    fn since_enter(&self) -> usize {
        let last = self
            .steps
            .iter()
            .rposition(|s| matches!(s, MacroStep::Type { text } if text.ends_with(['\r', '\n'])));
        last.map_or(0, |i| i + 1)
    }

    /// What was typed since the last Enter.
    fn typed_since_enter(&self) -> Zeroizing<String> {
        let steps = self.steps.iter().skip(self.since_enter());
        let typed = steps.filter_map(|s| match s {
            MacroStep::Type { text } => Some(text.as_str()),
            _ => None,
        });
        Zeroizing::new(typed.collect())
    }

    fn forget_since_enter(&mut self) {
        let from = self.since_enter();
        for s in self.steps.drain(from..) {
            if let MacroStep::Type { mut text } = s {
                zeroize::Zeroize::zeroize(&mut text);
            }
        }
    }

    /// Forget the line typed since the last Enter, as it was cleared. What may have ended or stopped a program stays
    /// ([`ENDING`]), and so does Ctrl+L. In a line that was begun, that and Ctrl+D do something else, and go with it.
    fn forget_cleared(&mut self) {
        let from = self.since_enter();
        let mut begun = false;
        for s in self.steps.iter_mut().skip(from) {
            if let MacroStep::Type { text } = s {
                let keys = text.chars().filter(|c| {
                    begun = match c {
                        '\x03' => false,
                        '\x04' | '\x0c' | '\x1a' | '\x1c' => begun,
                        _ => true,
                    };
                    // These two stop or end a program whatever was typed before them.
                    !begun || matches!(c, '\x1a' | '\x1c')
                });
                let kept = keys.collect();
                zeroize::Zeroize::zeroize(text);
                *text = kept;
            }
        }
        self.steps.retain(|s| !matches!(s, MacroStep::Type { text } if text.is_empty()));
    }

    /// Add typed text. `at_ms` is a steadily growing clock.
    pub fn push(&mut self, chunk: &str, at_ms: u64) {
        if self.hidden || chunk.is_empty() {
            return;
        }
        let pause = self.last.map_or(0, |last| at_ms.saturating_sub(last));
        self.last = Some(at_ms);
        // Sent together with such a key, what comes next would go to the program that ends, or be lost with it. A key
        // that is held down comes again faster than this.
        let ended = matches!(self.steps.last(), Some(MacroStep::Type { text }) if text.ends_with(ENDING));
        let shortest = if ended { 50 } else { self.options.shortest_wait_ms.max(1) };
        if pause >= shortest {
            // To the nearest tenth of a second: nobody needs more.
            let ms = (pause.min(self.options.longest_wait_ms) + 50) / 100 * 100;
            self.steps.push(MacroStep::Wait { ms });
        }
        for c in chunk.chars() {
            self.add(c);
        }
    }

    fn add(&mut self, c: char) {
        if let Some(MacroStep::Type { text }) = self.steps.last_mut()
            && !text.ends_with(['\r', '\n'])
        {
            let erasable = text.chars().next_back().is_some_and(|last| !last.is_control());
            if self.options.apply_backspace && matches!(c, '\u{7f}' | '\u{8}') && erasable {
                text.pop();
                if text.is_empty() {
                    self.steps.pop();
                }
            } else {
                text.push(c);
            }
            return;
        }
        self.steps.push(MacroStep::Type { text: c.to_string() });
    }

    /// The steps so far. Text that happens to look like one of our variables is kept as typed.
    pub fn steps(&self) -> Vec<MacroStep> {
        let literal =
            |text: &str| VARIABLES.iter().fold(text.to_string(), |t, v| t.replace(v, &format!("${v}")));
        let steps = self.steps.iter().map(|step| match step {
            MacroStep::Type { text } => MacroStep::Type { text: literal(text) },
            step => step.clone(),
        });
        steps.collect()
    }

    /// A finished macro, named after its first command.
    pub fn finish(self) -> Macro {
        let steps = self.steps();
        Macro { id: new_id(), label: suggested_title(&steps), steps, ..Macro::default() }
    }
}

/// The text split after each line end, a CR LF pair counting as one.
fn lines(chunk: &str) -> impl Iterator<Item = &str> {
    let mut rest = chunk;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let end = match rest.find(['\r', '\n']) {
            Some(i) if rest.get(i..).is_some_and(|r| r.starts_with("\r\n")) => i + 2,
            Some(i) => i + 1,
            None => rest.len(),
        };
        let (piece, after) = rest.split_at_checked(end).unwrap_or((rest, ""));
        rest = after;
        Some(piece)
    })
}

/// Whether `line`, before what was `typed` on it, ends like a shell's prompt rather than a question. That may say after
/// the cursor what it asks for.
fn at_shell_prompt(line: &CursorLine, typed: &str) -> bool {
    let shown = format!("{}{}", line.before, line.after);
    let typed = Some(typed.trim_end()).filter(|typed| !typed.is_empty());
    let before = typed.and_then(|typed| shown.trim_end().strip_suffix(typed));
    // Unless what was typed ends the line, the prompt is in the cursor's row. A full one above it may be a frame's.
    let before = before.unwrap_or_else(|| shown.get(line.row..).unwrap_or_default());
    before.trim_end().ends_with(['$', '#', '>', '%', '❯', '➜', '»'])
}

// ---- Editing ----

/// Keys with a name of their own, and what a terminal sends for each.
const KEYS: [(&str, &str); 15] = [
    ("Enter", "\r"),
    ("Tab", "\t"),
    ("Esc", "\u{1b}"),
    ("Backspace", "\u{7f}"),
    ("Up", "\u{1b}[A"),
    ("Down", "\u{1b}[B"),
    ("Right", "\u{1b}[C"),
    ("Left", "\u{1b}[D"),
    ("Home", "\u{1b}[H"),
    ("End", "\u{1b}[F"),
    ("Insert", "\u{1b}[2~"),
    ("Delete", "\u{1b}[3~"),
    ("PageUp", "\u{1b}[5~"),
    ("PageDown", "\u{1b}[6~"),
    // For text that would read as a key.
    ("lt", "<"),
];

/// A step's text the way it is edited: on one line, each key that isn't a letter written as `<Enter>`,
/// `<Ctrl+C>` or `<U+200B>`. [`read_keys`] gives back exactly the same text.
pub fn show_keys(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        // The longest first: an arrow key starts with what Esc alone sends.
        let named = KEYS.iter().filter(|(_, sent)| *sent != "<" && rest.starts_with(sent));
        if let Some((name, sent)) = named.max_by_key(|(_, sent)| sent.len()) {
            out.push_str(&format!("<{name}>"));
            rest = rest.get(sent.len()..).unwrap_or_default();
            continue;
        }
        match c {
            '<' if key_at(rest).is_some() => out.push_str("<lt>"),
            '\0' => out.push_str("<Ctrl+Space>"),
            '\u{1}'..='\u{1f}' => out.push_str(&format!("<Ctrl+{}>", char::from(c as u8 + 0x40))),
            // Nothing unseen, or that puts the text after it in another order.
            c if c.is_control() || crate::access::command::is_invisible(c) => {
                out.push_str(&format!("<U+{:04X}>", u32::from(c)));
            }
            c => out.push(c),
        }
        rest = rest.get(c.len_utf8()..).unwrap_or_default();
    }
    out
}

/// What [`show_keys`] wrote, or someone typed the same way, as the text to send.
pub fn read_keys(shown: &str) -> String {
    let mut out = String::new();
    let mut rest = shown;
    while let Some(c) = rest.chars().next() {
        let used = if let Some((sent, used)) = key_at(rest) {
            out.push_str(&sent);
            used
        } else {
            out.push(c);
            c.len_utf8()
        };
        rest = rest.get(used..).unwrap_or_default();
    }
    out
}

/// The key `text` starts with, as what it sends, and how much of `text` names it.
fn key_at(text: &str) -> Option<(String, usize)> {
    let (name, _) = text.strip_prefix('<')?.split_once('>')?;
    let used = name.len() + 2;
    if let Some((_, sent)) = KEYS.iter().find(|(known, _)| known.eq_ignore_ascii_case(name)) {
        return Some(((*sent).to_string(), used));
    }
    let (kind, what) = name.split_once('+')?;
    if kind.eq_ignore_ascii_case("u") {
        let hex = (4..=6).contains(&what.len()) && what.bytes().all(|b| b.is_ascii_hexdigit());
        let c = char::from_u32(u32::from_str_radix(what, 16).ok().filter(|_| hex)?)?;
        return Some((c.to_string(), used));
    }
    if !kind.eq_ignore_ascii_case("ctrl") {
        return None;
    }
    if what.eq_ignore_ascii_case("space") {
        return Some(("\0".into(), used));
    }
    let [letter] = what.as_bytes() else { return None };
    let letter = letter.to_ascii_uppercase();
    matches!(letter, b'A'..=b'_').then(|| (char::from(letter - 0x40).to_string(), used))
}

/// Milliseconds as seconds, with as many decimals as they need: `2`, `0.25`.
pub fn show_seconds(ms: u64) -> String {
    let (whole, part) = (ms / 1000, ms % 1000);
    if part == 0 {
        return whole.to_string();
    }
    format!("{whole}.{part:03}").trim_end_matches('0').to_string()
}

/// Seconds as typed, with a point or a comma, as milliseconds.
pub fn read_seconds(typed: &str) -> Option<u64> {
    let typed = typed.trim().replace(',', ".");
    let (whole, part) = typed.split_once('.').unwrap_or((&typed, ""));
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if !digits(whole) || !digits(part) || part.len() > 3 || (whole.is_empty() && part.is_empty()) {
        return None;
    }
    let whole: u64 = if whole.is_empty() { 0 } else { whole.parse().ok()? };
    let part: u64 = format!("{part:0<3}").parse().ok()?;
    whole.checked_mul(1000)?.checked_add(part)
}

/// Whether the macro `id`, once it has these steps, would get back to itself and never end.
pub fn plays_itself(id: &str, steps: &[MacroStep], library: &HashMap<Id, Macro>) -> bool {
    let runs = |steps: &[MacroStep]| -> Vec<Id> {
        let ids = steps.iter().filter_map(|s| match s {
            MacroStep::Run { macro_id } => Some(macro_id.clone()),
            _ => None,
        });
        ids.collect()
    };
    let mut seen = HashSet::new();
    let mut next = runs(steps);
    while let Some(at) = next.pop() {
        if at == id {
            return true;
        }
        if let Some(m) = library.get(&at).filter(|_| seen.insert(at.clone())) {
            next.extend(runs(&m.steps));
        }
    }
    false
}

/// The first command typed, shortened to 40 letters.
pub fn suggested_title(steps: &[MacroStep]) -> String {
    let first = steps.iter().find_map(|step| match step {
        MacroStep::Type { text } => {
            let line = text.split(['\r', '\n']).next().unwrap_or_default();
            let line: String = line.chars().filter(|c| !c.is_control()).collect();
            Some(line.trim().to_string()).filter(|l| !l.is_empty())
        }
        _ => None,
    });
    let Some(title) = first else { return "New macro".into() };
    if title.chars().count() <= 40 {
        return title;
    }
    let short: String = title.chars().take(39).collect();
    format!("{}\u{2026}", short.trim_end())
}

// ---- Playing ----

/// Where a macro types.
pub trait Sink: Send {
    fn send<'a>(&'a mut self, text: &'a str) -> BoxFuture<'a, Result<()>>;
}

/// Watches what the session prints.
pub trait OutputWatcher: Send {
    /// Wait for `text`; false means it did not come in time.
    fn wait_for<'a>(&'a mut self, text: &'a str, timeout: Duration) -> BoxFuture<'a, Result<bool>>;
}

/// Watches output arriving in pieces over a channel. Colours and other control codes are ignored, and each
/// piece of output counts for one wait only.
pub struct ChannelWatcher {
    pieces: Receiver<String>,
    seen: String,
    code: Code,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Code {
    None,
    /// After ESC.
    Start,
    /// Inside `ESC [`.
    Control,
    /// Inside `ESC ]` and the like, which last until BEL or `ESC \`.
    Text,
    TextEnd,
    /// One more letter belongs to the code.
    One,
}

impl ChannelWatcher {
    /// The most output that is remembered.
    const MEMORY: usize = 64 * 1024;

    pub fn new(pieces: Receiver<String>) -> Self {
        Self { pieces, seen: String::new(), code: Code::None }
    }

    fn add(&mut self, piece: &str) {
        for c in piece.chars() {
            self.code = match (self.code, c) {
                (Code::None, '\u{1b}') => Code::Start,
                (Code::None, c) => {
                    if !c.is_control() || matches!(c, '\n' | '\t') {
                        self.seen.push(c);
                    }
                    Code::None
                }
                (Code::Start, '[') => Code::Control,
                (Code::Start, ']' | 'P' | 'X' | '^' | '_') => Code::Text,
                (Code::Start, '(' | ')' | '*' | '+' | '#' | '%' | ' ') => Code::One,
                (Code::Start | Code::One, _) => Code::None,
                (Code::Control, '@'..='~') => Code::None,
                (Code::Control, _) => Code::Control,
                (Code::Text, '\u{7}') => Code::None,
                (Code::Text, '\u{1b}') => Code::TextEnd,
                (Code::Text, _) => Code::Text,
                (Code::TextEnd, '\\') => Code::None,
                (Code::TextEnd, _) => Code::Text,
            };
        }
        if self.seen.len() > Self::MEMORY {
            let cut = self.seen.len() - Self::MEMORY / 2;
            let cut = (cut..=self.seen.len()).find(|n| self.seen.is_char_boundary(*n)).unwrap_or_default();
            self.seen.drain(..cut);
        }
    }

    fn take(&mut self, text: &str) -> bool {
        match self.seen.find(text) {
            Some(at) => {
                self.seen.drain(..at + text.len());
                true
            }
            None => false,
        }
    }
}

impl OutputWatcher for ChannelWatcher {
    fn wait_for<'a>(&'a mut self, text: &'a str, timeout: Duration) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async move {
            let search = async {
                loop {
                    if self.take(text) {
                        return Ok(true);
                    }
                    match self.pieces.recv().await {
                        Some(piece) => self.add(&piece),
                        None => return Err(Error::Connect("the session ended".into())),
                    }
                }
            };
            tokio::time::timeout(timeout, search).await.unwrap_or(Ok(false))
        })
    }
}

/// What the variables in a macro stand for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Variables {
    pub host: String,
    pub user: String,
    /// Already written the way it should appear, such as `2026-01-31`.
    pub date: String,
}

/// Why [`Variables::check`] refused `${HOST}`; the window says it in the person's words.
pub const UNSAFE_HOST: &str = "${HOST} stands for the saved address, which has characters that can't be \
     typed safely into a shell (only letters, digits and . _ : @ - can); change the host's saved address, or \
     type the value into the macro instead";
/// The same for `${USER}`.
pub const UNSAFE_USER: &str = "${USER} stands for the user, which has characters that can't be typed safely \
     into a shell (only letters, digits and . _ : @ - can); change the host's saved user name, or type the \
     value into the macro instead";

impl Variables {
    /// Replace `${HOST}`, `${USER}` and `${DATE}`. Others belong to the shell and stay; `$${HOST}` gives
    /// `${HOST}` itself.
    pub fn fill(&self, text: &str) -> String {
        self.fill_noting(text, &mut [false; 3])
    }

    /// Refuse when `text` uses `${HOST}` or `${USER}` and the value isn't host-like
    /// ([`crate::snippets::host_like`]): typed into a shell, a newline or `;` in a saved address would run as a
    /// command of its own. An empty value types nothing and is allowed.
    pub fn check(&self, text: &str) -> Result<()> {
        let mut used = [false; 3];
        self.fill_noting(text, &mut used);
        let named = [(&self.host, UNSAFE_HOST), (&self.user, UNSAFE_USER)];
        for ((value, why), used) in named.into_iter().zip(used) {
            if used && !value.is_empty() && !crate::snippets::host_like(value) {
                return Err(Error::Invalid(why.into()));
            }
        }
        Ok(())
    }

    /// [`Self::fill`], marking in `used` which of [`VARIABLES`] were filled in.
    fn fill_noting(&self, text: &str, used: &mut [bool; 3]) -> String {
        let values = [&self.host, &self.user, &self.date];
        let mut out = String::new();
        let mut rest = text;
        while let Some(at) = rest.find('$') {
            let (before, here) = rest.split_at_checked(at).unwrap_or((rest, ""));
            out.push_str(before);
            let known = |text: &str| {
                VARIABLES.iter().zip(values).enumerate().find(|(_, (name, _))| text.starts_with(**name))
            };
            let after_dollar = here.get(1..).unwrap_or_default();
            let used = if let Some((_, (name, _))) = known(after_dollar) {
                out.push_str(name);
                1 + name.len()
            } else if let Some((n, (name, value))) = known(here) {
                if let Some(seen) = used.get_mut(n) {
                    *seen = true;
                }
                out.push_str(value);
                name.len()
            } else {
                out.push('$');
                1
            };
            rest = here.get(used..).unwrap_or_default();
        }
        out + rest
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ending {
    Finished,
    /// The expected text did not come, so the rest was not played.
    Missing(String),
}

/// How deep macros may run other macros.
pub const DEEPEST: usize = 8;
/// The most steps one run may take.
pub const MOST_STEPS: usize = 10_000;

/// Play `start`. Macros it runs are looked up in `library`.
pub async fn play(
    start: &Macro,
    library: &HashMap<Id, Macro>,
    variables: &Variables,
    sink: &mut dyn Sink,
    watcher: &mut dyn OutputWatcher,
    cancel: &Cancel,
) -> Result<Ending> {
    // Nothing is typed when a step anywhere in the run would type an unsafe value.
    let mut seen = HashSet::new();
    let mut next = vec![start];
    while let Some(m) = next.pop() {
        if !seen.insert(&m.id) {
            continue;
        }
        for step in &m.steps {
            match step {
                MacroStep::Type { text } => variables.check(text)?,
                MacroStep::Run { macro_id } => next.extend(library.get(macro_id)),
                MacroStep::Wait { .. } | MacroStep::Expect { .. } => {}
            }
        }
    }
    // Where we are in each macro being played, innermost last.
    let mut stack = vec![(start, 0usize)];
    let mut played = 0;
    while let Some((current, at)) = stack.last_mut() {
        cancel.check()?;
        let current: &Macro = current;
        let Some(step) = current.steps.get(*at) else {
            stack.pop();
            continue;
        };
        *at += 1;
        played += 1;
        if played > MOST_STEPS {
            return Err(Error::Invalid(format!("the macro \"{}\" takes too many steps", start.label)));
        }
        if played > 1 && current.delay_ms > 0 {
            cancel.guard(tokio::time::sleep(Duration::from_millis(current.delay_ms))).await?;
        }
        match step {
            MacroStep::Type { text } => cancel.guard(sink.send(&variables.fill(text))).await??,
            MacroStep::Wait { ms } => cancel.guard(tokio::time::sleep(Duration::from_millis(*ms))).await?,
            MacroStep::Expect { text, timeout_ms } => {
                let text = variables.fill(text);
                let timeout = Duration::from_millis(*timeout_ms);
                if !cancel.guard(watcher.wait_for(&text, timeout)).await?? {
                    return Ok(Ending::Missing(text));
                }
            }
            MacroStep::Run { macro_id } => {
                let next = library.get(macro_id);
                let next = next.ok_or_else(|| Error::NotFound("a macro this one runs is gone".into()))?;
                if stack.len() >= DEEPEST {
                    let label = &next.label;
                    return Err(Error::Invalid(format!("macros run each other too deeply, at \"{label}\"")));
                }
                stack.push((next, 0));
            }
        }
    }
    Ok(Ending::Finished)
}

// ---- Sharing ----

#[derive(Serialize, Deserialize)]
struct Shared {
    format: String,
    version: u32,
    macros: Vec<Macro>,
}

const FORMAT: &str = "shellglow-macros";

pub fn export_json(macros: &[Macro]) -> Result<String> {
    let shared = Shared { format: FORMAT.into(), version: 1, macros: macros.to_vec() };
    Ok(serde_json::to_string_pretty(&shared)?)
}

/// Read exported macros. Ids that are missing or in `taken` get new ones, and macros that run each other still
/// find each other.
pub fn import_json(text: &str, taken: &HashSet<Id>) -> Result<Vec<Macro>> {
    let shared: Shared = serde_json::from_str(text)
        // Where, not what: serde's message quotes the file, and that could be anything.
        .map_err(|e| {
            Error::Invalid(format!(
                "that is not an exported macro file (line {}, column {})",
                e.line(),
                e.column()
            ))
        })?;
    if shared.format != FORMAT || shared.version != 1 {
        return Err(Error::Unsupported(
            "that macro file comes from another program or a newer version".into(),
        ));
    }
    let mut macros = shared.macros;
    let mut renamed = HashMap::new();
    let mut used = taken.clone();
    for m in &mut macros {
        if m.id.is_empty() || !used.insert(m.id.clone()) {
            let fresh = new_id();
            renamed.entry(std::mem::replace(&mut m.id, fresh.clone())).or_insert(fresh.clone());
            used.insert(fresh);
        }
        if m.label.trim().is_empty() {
            m.label = suggested_title(&m.steps);
        }
    }
    for step in macros.iter_mut().flat_map(|m| &mut m.steps) {
        if let MacroStep::Run { macro_id } = step
            && let Some(fresh) = renamed.get(macro_id)
        {
            macro_id.clone_from(fresh);
        }
    }
    Ok(macros)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The line that shows this, with the cursor at its end.
    fn line(before: &str) -> CursorLine {
        CursorLine { before: before.into(), ..CursorLine::default() }
    }

    #[test]
    fn what_never_showed_on_screen_is_forgotten() {
        let mut r = Recorder::new(RecorderOptions::default());
        r.push("ls", 0);
        assert!(!r.drop_unseen(&line("ana@web:~$ ls")));
        r.push("\r", 10);
        for (i, c) in "hunter2".chars().enumerate() {
            r.push(&c.to_string(), 2000 * (i as u64 + 1));
        }
        assert!(r.drop_unseen(&line("[sudo] senha para ana:")));
        // Nor does a short one, though a full row above the question holds the same.
        r.push("123", 98_000);
        assert!(r.drop_unseen(&CursorLine { row: 8, ..line("01234567PIN: ") }));
        assert_eq!(r.steps(), [MacroStep::Type { text: "ls\r".into() }]);
        // One that is typed across the edge does.
        r.push("id", 98_500);
        assert!(!r.drop_unseen(&CursorLine { row: 8, ..line("ana:/s$ id") }));
        r.push("\r", 98_600);
        // Keys that type nothing are left alone.
        r.push("\u{1b}[A", 99_000);
        assert!(!r.drop_unseen(&line("")));
    }

    #[test]
    fn a_line_is_kept_if_what_it_got_since_typing_began_holds_its_first_letters() {
        let (home, cd) = ("ana@web:~$ ", "cd '/srv/my logs'");
        let lodge = "Code of the hunters' lodge> ";
        // What is typed, what was before the cursor then, and before its Enter what is before the cursor and after it.
        for (typed, prompt, before, after, kept) in [
            // All of it, some letters not drawn yet, one that the shell suggests more for, and one that it completed.
            (cd, home, "ana@web:~$ cd '/srv/my logs'", "", true),
            (cd, home, "ana@web:~$ cd '/srv/m", "", true),
            (cd, home, "ana@web:~$ cd '/srv/my logs'", " && ls", true),
            ("cd '/srv/m\t", home, "ana@web:~$ cd '/srv/my logs/", "", true),
            // The cursor was moved back to its start.
            ("ls -l\x1b[H", home, home, "ls -l", true),
            // The prompt was drawn anew meanwhile, or wasn't there yet when typing began.
            ("cd '/srv/m\t", home, "ana@web:~ (main)$ cd '/srv/my logs/", "", true),
            ("cd '/srv/m\t", "", "ana@web:~$ cd '/srv/my logs/", "", true),
            // What was there before was erased first.
            ("\x15ls", "ana@web:~$ id", "ana@web:~$ ls", "", true),
            ("\x7f\x7fls", "ana@web:~$ id", "ana@web:~$ ls", "", true),
            // It began like what was typed then.
            ("\x15git status", "$ git", "$ git status", "", true),
            ("\x7f3-rc1", "Version: v1.2.3", "Version: v1.2.3-rc1", "", true),
            // An answer that isn't shown, or only as stars, to a question that holds its first letters.
            ("hunter2", lodge, lodge, "", false),
            ("hunter2", lodge, "Code of the hunters' lodge> *******", "", false),
            ("\x15hunter2", lodge, lodge, "", false),
            ("\x7f\x08\x17hunter2", lodge, lodge, "", false),
            // A short one counts as shown where the question names it: it may only not be drawn yet.
            ("y", "Go on? [y/N] ", "Go on? [y/N] ", "", true),
            ("yes", "Go on (yes/no)? ", "Go on (yes/no)? ", "", true),
            ("hunt", lodge, lodge, "", false),
        ] {
            let mut r = Recorder::new(RecorderOptions::default());
            let last = CursorLine { after: after.into(), ..line(before) };
            r.type_chunk(typed, 0, &line(prompt), false);
            assert_eq!(r.clone().drop_unseen(&last), !kept, "{typed:?} {before:?}");
            r.type_chunk("\r", 0, &last, false);
            let steps = kept.then(|| self::typed(&format!("{typed}\r")));
            assert_eq!(r.steps(), Vec::from_iter(steps), "{typed:?} {before:?}");
        }
    }

    #[test]
    fn after_each_enter_typing_begins_on_another_line() {
        let mut r = Recorder::new(RecorderOptions::default());
        // What is typed, and what was before the cursor then.
        for (text, before) in [
            // Before the first Enter: one Backspace too many, and the question loses its last sign.
            ("x\x7f\x7fhunter0", "The hunters' lodge> "),
            ("\r", "The hunters' lodge>"),
            ("ls", "$ "),
            ("\r", "$ ls"),
            // The same again, before anything came of the first.
            ("ls", "$ ls"),
            ("\r", "$ ls"),
            // One that begins the same, with its first key before that. It is completed. The last letter of the other
            // wasn't drawn yet at its Enter.
            ("echo foo", "$ "),
            ("\r", "$ echo fo"),
            ("e", "$ echo foo"),
            ("cho rea", "$ e"),
            ("\t", "$ echo rea"),
            ("\r", "$ echo readme.md "),
            // One that goes on like the last. Nothing came of its keys until all but the Enter were typed.
            ("ls", "$ "),
            ("\r", "$ ls"),
            ("ls no\t", "$ ls"),
            ("\r", "$ ls notes.txt "),
            // A question that holds the first letters of its answer, which isn't shown, is asked again: in a row that
            // looks the same, and right after the first.
            ("hunter1", "Hunters' code (hunt...): "),
            ("\r", "Hunters' code (hunt...): "),
            ("hunter2", "Hunters' code (hunt...): "),
            ("\r", "Hunters' code (hunt...): "),
            ("hunter3", "Hunters' code (hunt...): Again (hunt...): "),
            ("\r", "Hunters' code (hunt...): Again (hunt...): "),
            // There it may show stars, too.
            ("hunter3", "Hunters' code (hunt...): Again (hunt...): Again (hunt...): "),
            ("\r", "Hunters' code (hunt...): Again (hunt...): Again (hunt...): *******"),
            // One Backspace too many, and the question loses its last sign. The same when it is asked again.
            ("x\x7f\x7f", "The hunters' lodge> "),
            ("hunter4", "The hunters' lodge>"),
            ("\r", "The hunters' lodge>"),
            ("x\x7f\x7f", "The hunters' lodge> "),
            ("hunter5", "The hunters' lodge>"),
            ("\r", "The hunters' lodge>"),
            // An answer that is shown, and then one that begins the same, of which nothing is.
            ("hunter6", "Name: "),
            ("\r", "Name: hunter6"),
            ("hunter61", "Name: hunter6"),
            ("\r", "Name: hunter6"),
            // Asked again after an Enter alone, it shows stars for its answer.
            ("\r", "The hunters' lodge> "),
            ("hunter7", "The hunters' lodge> "),
            ("\r", "The hunters' lodge> *******"),
            // More than a line in one go, and the rest of the last. The first changes the prompt.
            ("cd /srv\rls no", "$ "),
            ("\t", "/srv$ ls no"),
            ("\r", "/srv$ ls notes.txt "),
            ("id\rcat fi", "/srv$ "),
            ("\t", "/srv$ cat fi"),
            ("\r", "/srv$ cat file "),
            // What was there is erased, and typed again and completed.
            ("\x15", "/srv$ git"),
            ("gi", "/srv$ "),
            ("t sta\t", "/srv$ gi"),
            ("\r", "/srv$ git status "),
            // The prompt is drawn anew.
            ("cat fi", "/srv$ "),
            ("\t", "/srv (main)$ cat fi"),
            ("\r", "/srv (main)$ cat file "),
        ] {
            r.type_chunk(text, 0, &line(before), false);
        }
        let kept = [
            "ls\r",
            "ls\r",
            "echo foo\r",
            "echo rea\t\r",
            "ls\r",
            "ls no\t\r",
            "hunter6\r",
            "\r",
            "cd /srv\r",
            "ls no\t\r",
            "id\r",
            "cat fi\t\r",
            "\x15git sta\t\r",
            "cat fi\t\r",
        ];
        assert_eq!(r.steps(), kept.map(typed));
        // One was typed for the person, who goes on with it and sends it. Git Bash may have lost its first blank.
        let mut r = Recorder::new(RecorderOptions::default());
        r.type_on_empty(" cd '/x y'", 0, &line("$ "));
        r.type_chunk("/s\t", 0, &line("$ cd '/x y'"), false);
        r.type_chunk("\r", 0, &line("$ cd '/x y'/sub/"), false);
        // One had its Enter, and that question comes right after it.
        r.type_on_empty(" cd '/x y'\r", 0, &line("$ "));
        for text in ["hunter2", "\r"] {
            r.type_chunk(text, 0, &line("Hunters' code (hunt...): "), false);
        }
        assert_eq!(r.steps(), [" cd '/x y'/s\t\r", " cd '/x y'\r"].map(typed));
    }

    #[test]
    fn a_line_that_was_cleared_is_forgotten_but_not_what_may_have_ended_a_program() {
        for (keys, kept) in [
            ("hunter2\x03", "\x03"),
            ("\x15hunter2", ""),
            ("\x04", "\x04"),
            ("\x1a\x0cls\x03\x04", "\x1a\x0c\x03\x04"),
            ("\x1c\x0c\x03", "\x1c\x0c\x03"),
            // `less` took the letter for a command, and was stopped.
            ("j\x1a\x03", "\x1a\x03"),
            // A line that was begun may still be there after Ctrl+Z and Ctrl+\.
            ("ls\x04\x1a\x0c\x1c\x04\x03", "\x1a\x1c\x03"),
        ] {
            // At once, or with a pause before each.
            for pause in [0, 2000] {
                let mut r = Recorder::new(RecorderOptions::default());
                r.push("cat\r", 0);
                for (n, key) in (1..).zip(keys.chars()) {
                    r.push(&key.to_string(), n * pause);
                }
                r.forget_cleared();
                assert_eq!(
                    (r.typed_since_enter().as_str(), &r.steps()[0]),
                    (kept, &typed("cat\r")),
                    "{keys:?}"
                );
                assert!(!r.steps().contains(&typed("")), "{keys:?}");
            }
        }
    }
    use std::sync::{Arc, Mutex};
    use tokio::sync::mpsc::channel;

    fn typed(text: &str) -> MacroStep {
        MacroStep::Type { text: text.into() }
    }
    fn record(chunks: &[(&str, u64)]) -> Vec<MacroStep> {
        let mut r = Recorder::new(RecorderOptions::default());
        for (chunk, at) in chunks {
            r.push(chunk, *at);
        }
        r.steps()
    }

    #[test]
    fn typing_becomes_one_step_per_command() {
        let steps = record(&[("l", 0), ("s", 90), ("\r", 200), ("df -h\r", 400), ("x", 500)]);
        assert_eq!(steps, [typed("ls\r"), typed("df -h\r"), typed("x")]);
        assert_eq!(record(&[("a\rb\r", 0)]), [typed("a\r"), typed("b\r")]);
    }

    #[test]
    fn long_pauses_become_waits() {
        let steps = record(&[("a\r", 0), ("b\r", 2034), ("c\r", 500_000)]);
        assert_eq!(
            steps,
            [
                typed("a\r"),
                MacroStep::Wait { ms: 2000 },
                typed("b\r"),
                MacroStep::Wait { ms: 30_000 },
                typed("c\r")
            ]
        );
    }

    #[test]
    fn a_short_pause_is_kept_after_a_key_that_can_end_a_program() {
        let wait = |ms| MacroStep::Wait { ms };
        for end in ["\x03", "\x04", "\x1a", "\x1c"] {
            let steps = record(&[("cat\r", 0), (end, 400), ("ls\r", 620), ("id\r", 900)]);
            assert_eq!(steps, [typed("cat\r"), typed(end), wait(200), typed("ls\r"), typed("id\r")]);
            // The next one may be for what the first gave back to.
            assert_eq!(record(&[(end, 0), ("\x04", 50)]), [typed(end), wait(100), typed("\x04")]);
            assert_eq!(record(&[(end, 0), (end, 33), (end, 66)]), [typed(&end.repeat(3))], "held down");
        }
        assert_eq!(record(&[("\x0c", 0), ("ls", 900)]), [typed("\x0cls")]);
    }

    #[test]
    fn deleted_letters_are_left_out() {
        assert_eq!(record(&[("lss", 0), ("\u{7f}", 1), ("\r", 2)]), [typed("ls\r")]);
        assert_eq!(record(&[("x\u{7f}", 0)]), []);
        // A backspace that deletes something else stays.
        assert_eq!(record(&[("\t\u{7f}", 0)]), [typed("\t\u{7f}")]);
        assert_eq!(record(&[("\u{7f}", 0)]), [typed("\u{7f}")]);
    }

    #[test]
    fn passwords_are_never_recorded() {
        let mut r = Recorder::new(RecorderOptions::default());
        r.push("sudo ls\r", 0);
        r.set_hidden(true);
        r.push("hunter2\r", 10);
        r.set_hidden(false);
        r.push("id\r", 20);
        let m = r.finish();
        assert_eq!(m.steps, [typed("sudo ls\r"), typed("id\r")]);
        assert_eq!(m.label, "sudo ls");
        assert!(!m.id.is_empty());
    }

    #[test]
    fn a_password_sent_with_its_enter_is_never_recorded() {
        let mut r = Recorder::new(RecorderOptions::default());
        r.type_chunk("sudo ls\r", 0, &line("ana@web:~$ "), false);
        // Pasted together with its Enter: it never showed, and this is no shell prompt.
        r.type_chunk("hunter2\r", 10, &line("[sudo] senha para ana: "), false);
        r.type_chunk("x\r\r", 20, &line("Enter code: "), false);
        // Nor is this one: it says after the cursor what it asks for.
        let asks = CursorLine { after: "Paste your key here".into(), ..line("> ") };
        r.type_chunk("hunter2\r", 25, &asks, false);
        // Nor is an empty row under one that is full, such as a frame's, whichever key came first.
        let frame = CursorLine { row: 4, ..line("####") };
        for key in ["", "\x15"] {
            r.type_chunk(key, 26, &frame, false);
            r.type_chunk("hunter2\r", 27, &frame, false);
        }
        // Pasted lines after the first never showed anywhere.
        r.type_chunk("id\rhunter2\r", 30, &line("ana@web:~$ "), false);
        // What is typed may go on in another row.
        r.type_chunk("u", 40, &line("ana@web:~$ "), false);
        r.type_chunk("ptime\r\n", 50, &CursorLine { row: 11, ..line("ana@web:~$ u") }, false);
        r.type_chunk("\r", 60, &line("ana@web:~$ "), false);
        r.type_chunk("hunter2\r", 70, &line(""), true);
        let steps = [typed("sudo ls\r"), typed("id\r"), typed("uptime\r"), typed("\n"), typed("\r")];
        assert_eq!(r.steps(), steps);
    }

    #[test]
    fn a_broken_macro_file_is_told_without_repeating_what_it_holds() {
        let Err(Error::Invalid(said)) = import_json(r#"{"version": "hunter2"}"#, &HashSet::new()) else {
            unreachable!("a broken file was read");
        };
        assert!(!said.contains("hunter2"), "{said}");
        assert!(said.contains("line 1"), "{said}");
    }

    #[test]
    fn titles_come_from_the_first_command() {
        assert_eq!(suggested_title(&[MacroStep::Wait { ms: 1 }, typed("\r"), typed(" df -h \r")]), "df -h");
        assert_eq!(suggested_title(&[]), "New macro");
        let long = suggested_title(&[typed(&"word ".repeat(20))]);
        assert!(long.chars().count() <= 40 && long.ends_with('\u{2026}'), "{long}");
    }

    #[test]
    fn variables_fill_and_the_shells_own_stay() {
        let v = Variables { host: "web1".into(), user: "ana".into(), date: "2026-01-31".into() };
        assert_eq!(v.fill("${USER}@${HOST} ${DATE} ${PATH} $HOME $"), "ana@web1 2026-01-31 ${PATH} $HOME $");
        assert_eq!(v.fill("$${HOST} é$$${USER}"), "${HOST} é$${USER}");
        for text in ["echo ${HOST}", "$${USER}", "$$${DATE}${HOST}"] {
            let steps = record(&[(text, 0)]);
            let MacroStep::Type { text: kept } = &steps[0] else { panic!() };
            assert_eq!(v.fill(kept), text, "typed text plays back as typed");
        }
    }

    #[derive(Clone, Default)]
    struct Typed(Arc<Mutex<Vec<String>>>);
    impl Sink for Typed {
        fn send<'a>(&'a mut self, text: &'a str) -> BoxFuture<'a, Result<()>> {
            self.0.lock().unwrap().push(text.into());
            Box::pin(std::future::ready(Ok(())))
        }
    }
    fn make(id: &str, steps: Vec<MacroStep>) -> Macro {
        Macro { id: id.into(), label: id.into(), steps, ..Macro::default() }
    }
    fn library(macros: &[Macro]) -> HashMap<Id, Macro> {
        macros.iter().map(|m| (m.id.clone(), m.clone())).collect()
    }
    async fn run(macros: &[Macro], output: &[&str]) -> (Result<Ending>, Vec<String>) {
        let (tx, rx) = channel(256);
        for piece in output {
            tx.try_send(piece.to_string()).unwrap();
        }
        let mut sink = Typed::default();
        let v = Variables { host: "web1".into(), ..Variables::default() };
        let mut watcher = ChannelWatcher::new(rx);
        let result = play(&macros[0], &library(macros), &v, &mut sink, &mut watcher, &Cancel::new()).await;
        drop(tx);
        let typed = sink.0.lock().unwrap().clone();
        (result, typed)
    }
    fn expect(text: &str, timeout_ms: u64) -> MacroStep {
        MacroStep::Expect { text: text.into(), timeout_ms }
    }
    fn run_step(id: &str) -> MacroStep {
        MacroStep::Run { macro_id: id.into() }
    }

    #[tokio::test]
    async fn plays_steps_waits_and_other_macros() {
        let a = make(
            "a",
            vec![
                typed("ssh ${HOST}\r"),
                expect("word:", 5000),
                run_step("b"),
                expect("$ ", 5000),
                typed("end"),
            ],
        );
        let b = make("b", vec![typed("in b"), MacroStep::Wait { ms: 1 }]);
        // The text is split over pieces, with colours in between.
        let output = ["\u{1b}]0;title word:\u{7}Pass\u{1b}[1;3", "1mwor\u{1b}[0md: ", "web1$ "];
        let (result, typed) = run(&[a, b], &output).await;
        assert_eq!(result.unwrap(), Ending::Finished);
        assert_eq!(typed, ["ssh web1\r", "in b", "end"]);
    }

    #[tokio::test]
    async fn a_saved_address_that_isnt_host_like_is_never_typed() {
        let none = HashMap::new();
        let inner = make("b", vec![typed("ssh ${USER}@${HOST}\r")]);
        let outer = make("a", vec![typed("echo first\r"), run_step("b")]);
        let both = library(&[outer.clone(), inner]);
        for address in ["x\ntouch pwned", "a;id", "$(id)", "-oProxyCommand=id"] {
            let v = Variables { host: address.into(), user: "ana".into(), ..Variables::default() };
            let (_tx, rx) = channel::<String>(1);
            let mut sink = Typed::default();
            let played =
                play(&outer, &both, &v, &mut sink, &mut ChannelWatcher::new(rx), &Cancel::new()).await;
            assert!(matches!(played, Err(Error::Invalid(_))), "{address:?}");
            assert!(sink.0.lock().unwrap().is_empty(), "nothing is typed, not even the steps before");
            // Escaped, or not used at all, it is fine.
            let quiet = make("q", vec![typed("echo $${HOST} ${DATE}")]);
            let (_tx, rx) = channel::<String>(1);
            let ok = play(&quiet, &none, &v, &mut sink, &mut ChannelWatcher::new(rx), &Cancel::new()).await;
            assert_eq!(ok.unwrap(), Ending::Finished);
        }
        let v = Variables { host: "web1".into(), user: "a b".into(), ..Variables::default() };
        assert!(matches!(v.check("${USER}"), Err(Error::Invalid(_))));
        assert!(v.check("${HOST}").is_ok());
        assert!(Variables::default().check("${HOST} ${USER}").is_ok(), "an empty value types nothing");
    }

    #[tokio::test]
    async fn stops_when_the_expected_text_does_not_come() {
        let a = make("a", vec![expect("one", 5000), expect("one", 30), typed("never")]);
        let (result, typed) = run(&[a], &["one two"]).await;
        assert_eq!(result.unwrap(), Ending::Missing("one".into()), "output counts for one wait only");
        assert!(typed.is_empty());
    }

    #[tokio::test]
    async fn endless_and_broken_macros_are_errors() {
        let loops = make("a", vec![run_step("a")]);
        assert!(matches!(run(&[loops], &[]).await.0, Err(Error::Invalid(_))));
        let gone = make("a", vec![run_step("zzz")]);
        assert!(matches!(run(&[gone], &[]).await.0, Err(Error::NotFound(_))));
        // Each level runs the next ten times: too many steps long before too deep.
        let mut tree: Vec<Macro> =
            (0..6).map(|n| make(&n.to_string(), vec![run_step(&(n + 1).to_string()); 10])).collect();
        tree.push(make("6", vec![typed("x")]));
        assert!(matches!(run(&tree, &[]).await.0, Err(Error::Invalid(_))));
    }

    #[tokio::test]
    async fn the_session_ending_and_cancelling_stop_it() {
        let wait = make("a", vec![expect("x", 60_000)]);
        let (tx, rx) = channel::<String>(256);
        drop(tx);
        let (mut sink, v) = (Typed::default(), Variables::default());
        let mut watcher = ChannelWatcher::new(rx);
        let none = HashMap::new();
        let ended = play(&wait, &none, &v, &mut sink, &mut watcher, &Cancel::new()).await;
        assert!(matches!(ended, Err(Error::Connect(_))));
        let (_tx, rx) = channel::<String>(256);
        let mut watcher = ChannelWatcher::new(rx);
        let cancel = Cancel::new();
        let stop = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(20)).await;
            stop.cancel();
        });
        let stopped = play(&wait, &none, &v, &mut sink, &mut watcher, &cancel).await;
        assert!(matches!(stopped, Err(Error::Cancelled)));
    }

    #[test]
    fn a_step_is_edited_as_text_and_comes_back_the_same() {
        for (sent, shown) in [
            ("ls\r", "ls<Enter>"),
            ("\u{1b}[A\r", "<Up><Enter>"),
            ("\u{1b}:wq\r", "<Esc>:wq<Enter>"),
            ("\u{1b}OA", "<Esc>OA"),
            ("a\tb\u{7f}\u{3}", "a<Tab>b<Backspace><Ctrl+C>"),
            ("\0\n\u{1c}\u{1f}", "<Ctrl+Space><Ctrl+J><Ctrl+\\><Ctrl+_>"),
            // What looks like a key and isn't one stays apart from a key.
            ("echo '<Enter>'", "echo '<lt>Enter>'"),
            ("<lt>", "<lt>lt>"),
            ("a < b > c <\t>", "a < b > c <<Tab>>"),
            ("<b>olá</b> 東京", "<b>olá</b> 東京"),
            ("a\u{202e}b\u{9b}", "a<U+202E>b<U+009B>"),
            ("${HOST} $${USER}", "${HOST} $${USER}"),
        ] {
            assert_eq!(show_keys(sent), shown);
            assert_eq!(read_keys(shown), sent);
        }
        // However someone writes them.
        assert_eq!(read_keys("x<enter><CTRL+d><u+41><Ctrl+é><U+110000><U+D800><Alt+X>"), {
            "x\r\u{4}<u+41><Ctrl+é><U+110000><U+D800><Alt+X>"
        });
        // Every short mix of the awkward pieces.
        let pieces = ["<", ">", "\u{1b}", "[A", "lt", "Enter", "Ctrl+", "C", "\r", "\u{200b}"];
        for n in 0..10_000usize {
            let text: String = [n % 10, n / 10 % 10, n / 100 % 10, n / 1000].map(|i| pieces[i]).concat();
            assert_eq!(read_keys(&show_keys(&text)), text);
        }
    }

    #[test]
    fn waits_are_edited_in_seconds() {
        for (ms, shown) in [(0, "0"), (2000, "2"), (250, "0.25"), (1050, "1.05"), (7, "0.007")] {
            assert_eq!(show_seconds(ms), shown);
            assert_eq!(read_seconds(shown), Some(ms));
        }
        assert_eq!(read_seconds(&show_seconds(u64::MAX)), Some(u64::MAX));
        assert_eq!((read_seconds(" 1,5 "), read_seconds(".5")), (Some(1500), Some(500)));
        for bad in ["", ".", "-1", "1e3", "1.2345", "two", "1.2.3", "99999999999999999999"] {
            assert_eq!(read_seconds(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_macro_that_would_play_itself_is_found() {
        let library: HashMap<Id, Macro> = [
            make("a", vec![typed("x")]),
            make("b", vec![run_step("a"), run_step("gone")]),
            make("c", vec![run_step("d")]),
            make("d", vec![run_step("c")]),
        ]
        .into_iter()
        .map(|m| (m.id.clone(), m))
        .collect();
        assert!(plays_itself("a", &[run_step("a")], &library));
        assert!(plays_itself("a", &[typed("x"), run_step("b")], &library));
        assert!(!plays_itself("b", &[run_step("a"), run_step("gone")], &library));
        // Others that go round don't hold it up.
        assert!(!plays_itself("a", &[run_step("c")], &library));
    }

    #[test]
    fn shared_macros_keep_working() {
        let a = make("a", vec![run_step("b"), typed("x")]);
        let b = make("b", vec![MacroStep::Wait { ms: 5 }]);
        let text = export_json(&[a, b]).unwrap();
        let same = import_json(&text, &HashSet::new()).unwrap();
        assert_eq!((same[0].id.as_str(), same[0].steps[0].clone()), ("a", run_step("b")));
        let fresh = import_json(&text, &HashSet::from(["b".to_string()])).unwrap();
        assert_ne!(fresh[1].id, "b");
        assert_eq!(fresh[0].steps[0], run_step(&fresh[1].id));
        assert!(matches!(import_json("{}", &HashSet::new()), Err(Error::Invalid(_))));
        // A file from when a macro could hold a shortcut still reads.
        let older = text.replace("\"folder\": \"\"", "\"folder\": \"\", \"shortcut\": \"Ctrl+1\"");
        assert_ne!(older, text);
        assert_eq!(import_json(&older, &HashSet::new()).unwrap(), same);
        let newer = text.replace("\"version\": 1", "\"version\": 2");
        assert!(matches!(import_json(&newer, &HashSet::new()), Err(Error::Unsupported(_))));
    }
}
