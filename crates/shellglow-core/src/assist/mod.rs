// SPDX-License-Identifier: GPL-3.0-only
//! Assist (ADR 0032): suggestions after the cursor and remarks under the line, from an AI app the person
//! chose. It only suggests: what it shows is never in the terminal's text, and nothing it says runs unless the
//! person presses Enter. The engine wires it in (`engine::assist`); this module holds its state and rules.

pub mod apps;
pub mod context;
pub mod provider;
pub mod screen;

use provider::Providers;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

/// How a remark reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Level {
    #[default]
    Info,
    Warning,
    Error,
}

/// A short note under the line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remark {
    pub level: Level,
    pub text: String,
}

impl Remark {
    /// As shown: `// tip`, `//WARNING: risk`, `//ERROR: mistake`.
    pub fn shown(&self) -> String {
        match self.level {
            Level::Info => format!("// {}", self.text),
            Level::Warning => format!("//WARNING: {}", self.text),
            Level::Error => format!("//ERROR: {}", self.text),
        }
    }
}

/// A suggestion where it shows: from the cursor cell, on the view's rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GhostAt {
    pub text: String,
    pub col: usize,
    pub row: usize,
}

/// A remark where it shows: the view row under the line it is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemarkAt {
    pub remark: Remark,
    pub row: usize,
}

/// What a pane shows of Assist now. None of it is in the terminal's text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct View {
    pub ghost: Option<GhostAt>,
    pub remark: Option<RemarkAt>,
    /// The remark is under the last row: the view moves up one row while it shows (the terminal's size stays).
    pub lift: bool,
}

impl View {
    /// What a screen reader is told about the line (ADR 0032 §5).
    pub fn description(&self) -> String {
        let mut parts = Vec::new();
        if let Some(g) = &self.ghost {
            parts.push(format!("Suggestion: {}", g.text));
        }
        if let Some(r) = &self.remark {
            parts.push(r.remark.shown());
        }
        parts.join(". ")
    }
}

/// What a tab would show of Assist, before it is placed on the screen. Placed with [`Overlay::place`] on the
/// terminal the rows are drawn from, in the same hold of it, so the cursor's row and what is drawn over the rows
/// never come from two moments of the terminal.
#[derive(Clone, Debug, Default)]
pub struct Overlay {
    ghost: Option<Ghost>,
    remark: Option<Shown>,
}

impl Overlay {
    pub(crate) fn new(ghost: Option<Ghost>, remark: Option<Shown>) -> Self {
        Self { ghost, remark }
    }
    /// Where it shows on the terminal as it is now: nothing that no longer belongs to the line typed at.
    pub fn place(&self, t: &crate::terminal::Terminal) -> View {
        let mut v = View::default();
        if self.ghost.is_none() && self.remark.is_none() {
            return v;
        }
        let (rows, cols) = (t.size().rows, t.size().cols);
        let Some(area) = t.input_area() else { return v };
        let scrolled = t.offset() != 0;
        if let Some(g) = &self.ghost
            && !scrolled
            && area.before == g.before
            && area.col == g.col
            && area.row == g.row
            && area.after_blank
            && area.below_blank
            // A narrower terminal since: it would run past the edge.
            && fits_row(&g.text, g.col, cols)
        {
            v.ghost = Some(GhostAt { text: g.text.clone(), col: g.col, row: g.row });
        }
        if let Some(s) = &self.remark
            && area.before == s.before
            && let Some(at) = t.cursor_view_row()
        {
            let row = at + 1;
            if row < rows {
                v.remark = Some(RemarkAt { remark: s.remark.clone(), row });
            } else if !scrolled {
                v.remark = Some(RemarkAt { remark: s.remark.clone(), row });
                v.lift = true;
            }
        }
        v
    }
}

/// The robot button's state for one tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Toggle {
    Off,
    On,
    /// It can't be on here, and why (shown as the button's tooltip).
    Unavailable(Why),
}

/// Why Assist can't be on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// The organisation turned it off.
    Policy,
    /// The AI app chosen isn't allowed, or its model isn't.
    AppNotAllowed,
    /// The kill switch stopped AI use; turning AI access on again takes it back.
    Stopped,
}

/// What pressing the robot button (or its shortcut) did on a tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pressed {
    /// On for the tab's host: the host was added to the hosts Assist is on for, and Assist turned on if it was off.
    On,
    /// Off for the tab's host: the host left the list (or, without a list, Assist turned off).
    Off,
    /// The AI app can't answer: nothing changed, and what is missing.
    NeedsSetup(Missing),
    /// Policy decides: nothing changed, and why.
    Refused(Why),
}

/// Why the AI app can't answer yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Missing {
    /// None is chosen.
    NoApp,
    /// The one chosen isn't on this computer, or isn't running.
    NotFound,
    SignedOut,
    /// It has no model of its own choice, and none it has is chosen.
    NoModel,
}

/// What turning Assist on did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TurnOn {
    On,
    Off,
    /// No AI app is chosen (or the one chosen isn't allowed): Settings › AI Assist should open.
    NeedsSetup,
}

/// What a key did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyOutcome {
    /// Not Assist's: it goes to the terminal as always.
    Pass,
    /// Assist took it (a suggestion accepted, a remark closed).
    Taken,
}

/// A suggestion as shown, with the screen it belongs to.
#[derive(Clone, Debug)]
pub(crate) struct Ghost {
    pub text: String,
    /// The text before the cursor when it was asked for; shown only while it is still that.
    pub before: String,
    pub col: usize,
    pub row: usize,
}

#[derive(Clone, Debug)]
pub(crate) struct Shown {
    pub remark: Remark,
    pub before: String,
}

/// One tab's Assist state.
#[derive(Default)]
pub(crate) struct SlotState {
    pub ghost: Option<Ghost>,
    pub remark: Option<Shown>,
    /// The prompt seen when typing started on this line (shells without marks).
    pub learned: Option<String>,
    /// The shell showed nothing for a key, or asked for a secret: this line is off-limits until Enter.
    pub echo_off: bool,
    /// A printable key was typed: the text before the cursor and its column just before it.
    pub probe: Option<(String, usize)>,
    /// When Tab was last pressed: a completion list may follow.
    pub tab_at: Option<Instant>,
    /// The line Enter was pressed on, for a remark if its command fails.
    pub ran: Option<String>,
    /// A command failed: remark on it, with its exit code.
    pub failed: Option<(String, i32)>,
}

pub(crate) struct Slot {
    /// Changes with every key and every command's end: an answer for an older one is dropped.
    pub generation: AtomicU64,
    pub wake: tokio::sync::Notify,
    pub working: AtomicBool,
    pub state: Mutex<SlotState>,
    /// Whether the tab's host is a network device, read once for the tab: never again for each key.
    pub device: std::sync::OnceLock<bool>,
}

impl Slot {
    fn new() -> Self {
        Self {
            generation: AtomicU64::new(0),
            wake: tokio::sync::Notify::new(),
            working: AtomicBool::new(false),
            state: Mutex::new(SlotState::default()),
            device: std::sync::OnceLock::new(),
        }
    }
    pub fn touch(&self) -> u64 {
        self.generation.fetch_add(1, Ordering::AcqRel) + 1
    }
}

/// Requests per minute an app may get at most (ADR 0032 §7).
pub const PER_MINUTE: usize = 30;

/// Assist's part of the engine.
pub struct Assist {
    pub(crate) providers: RwLock<Providers>,
    pub(crate) slots: Mutex<HashMap<crate::model::Id, Arc<Slot>>>,
    /// Requests made recently, by app.
    pub(crate) recent: Mutex<HashMap<&'static str, VecDeque<Instant>>>,
    /// Numbers for the record's lines, apart from the AI door's own.
    pub(crate) calls: AtomicU64,
    /// Whether Assist may act at all: the one flag a key checks first (ADR 0032 §7).
    pub(crate) live: AtomicBool,
    /// Typing goes to several panes at once: Assist keeps quiet (ADR 0032 §4).
    pub(crate) broadcasting: AtomicBool,
    /// Told when Assist may no longer act (turned off, the kill switch, broadcast): every request waiting on an
    /// app ends.
    pub(crate) halted: tokio::sync::Notify,
    /// What went wrong with the last request, for Settings › Assist.
    pub(crate) problem: Mutex<Option<String>>,
}

impl Default for Assist {
    fn default() -> Self {
        Self {
            providers: RwLock::new(Providers::default()),
            slots: Mutex::default(),
            recent: Mutex::default(),
            calls: AtomicU64::new(first_call()),
            live: AtomicBool::new(false),
            broadcasting: AtomicBool::new(false),
            halted: tokio::sync::Notify::new(),
            problem: Mutex::new(None),
        }
    }
}

/// Where this run's numbers for the record start: above the AI door's own (from 1), at a random place, so two
/// runs' lines don't share numbers.
fn first_call() -> u64 {
    let mut b = [0u8; 8];
    let r = if getrandom::fill(&mut b).is_ok() {
        u64::from_le_bytes(b)
    } else {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64)
    };
    (1 << 48) + r % (1 << 56)
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Assist {
    pub(crate) fn slot(&self, id: &str) -> Arc<Slot> {
        lock(&self.slots).entry(id.into()).or_insert_with(|| Arc::new(Slot::new())).clone()
    }
    pub(crate) fn existing(&self, id: &str) -> Option<Arc<Slot>> {
        lock(&self.slots).get(id).cloned()
    }
    pub(crate) fn forget(&self, id: &str) {
        if let Some(s) = lock(&self.slots).remove(id) {
            s.touch();
            s.wake.notify_one();
        }
    }
    /// What one tab shows goes, and its request in flight is given up.
    pub(crate) fn clear(&self, id: &str) {
        if let Some(s) = self.existing(id) {
            {
                let mut st = lock(&s.state);
                st.ghost = None;
                st.remark = None;
            }
            s.touch();
            s.wake.notify_one();
        }
    }
    /// Everything shown goes, and every request in flight is given up.
    pub(crate) fn clear_all(&self) {
        self.halted.notify_waiters();
        for s in lock(&self.slots).values() {
            {
                let mut st = lock(&s.state);
                st.ghost = None;
                st.remark = None;
            }
            s.touch();
            s.wake.notify_one();
        }
    }
    /// Whether another request may go to `app` now, counting it if so.
    pub(crate) fn may_ask(&self, app: &'static str, now: Instant) -> bool {
        let mut recent = lock(&self.recent);
        let q = recent.entry(app).or_default();
        while q.front().is_some_and(|t| now.duration_since(*t) > Duration::from_secs(60)) {
            q.pop_front();
        }
        if q.len() >= PER_MINUTE {
            return false;
        }
        q.push_back(now);
        true
    }
    pub(crate) fn state(slot: &Slot) -> std::sync::MutexGuard<'_, SlotState> {
        lock(&slot.state)
    }
}

/// What the app is told to reply when it has nothing to add (ADR 0032 §4): apps don't reliably send an empty
/// reply, so a fixed word stands for none. Plain ASCII without shell characters, as the instruction must be.
pub const NOTHING: &str = "NO_SUGGESTION";
/// The most cells a suggestion may take: anything longer is an explanation, not the rest of a command.
pub const LONGEST: usize = 80;
/// Labels a model puts before an answer, or echoes from its instruction: a reply starting with one is prose.
const LABELS: [&str; 18] = [
    "ask",
    "answer",
    "complete",
    "completion",
    "suggestion",
    "suggested",
    "reply",
    "response",
    "output",
    "result",
    "task",
    "typed",
    "prompt",
    "system",
    "remark",
    "note",
    "error",
    "warning",
];
/// Words of the instruction a reply that explains itself repeats.
const ECHOES: [&str; 3] = ["typed text", "characters that", "shell command"];

/// The suggestion's line and the remark's in an answer that gives both ([`provider::Kind::Both`]). A model that
/// explained itself first still ends with the two, so the last two lines count; one alone is a remark when it
/// reads as one.
pub fn both(answer: &str) -> (&str, &str) {
    let mut lines =
        answer.lines().filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with("```")).rev();
    match (lines.next(), lines.next()) {
        (Some(note), Some(suggestion)) => (suggestion, note),
        (Some(l), None) if noted(l) => ("", l),
        (Some(l), None) => (l, ""),
        _ => ("", ""),
    }
}

/// Whether a line is a remark's: OK, or one with its level.
fn noted(line: &str) -> bool {
    let l = line.trim().to_ascii_uppercase();
    l.trim_end_matches('.') == "OK" || l.starts_with("ERROR:") || l.starts_with("WARNING:")
}

/// The suggestion in an answer: what follows the typed text, cleaned (ADR 0032 §4). Empty when the app had
/// nothing to add, or answered with something that isn't the rest of a command: then nothing is shown.
pub fn completion(answer: &str, input: &str, device: bool) -> String {
    if answer.to_ascii_uppercase().contains(NOTHING) {
        return String::new();
    }
    // A model that wrapped it in a code block, or repeated what was typed.
    let inner = answer
        .lines()
        .map(str::trim_end)
        .find(|l| !l.trim().is_empty() && !l.trim_start().starts_with("```"));
    let inner = inner.unwrap_or_default();
    // One pair of backticks around the whole reply is a code span: what is inside counts.
    let inner = match inner.trim().strip_prefix('`').and_then(|s| s.strip_suffix('`')) {
        Some(s) if !s.contains('`') => s,
        _ => inner,
    };
    // Cleaned first, so what was typed is recognised even with characters that don't show inside it.
    let mut line = screen::clean_suggestion(inner, false);
    if labelled(&line) {
        return String::new();
    }
    let typed = input.trim_start();
    if !typed.is_empty()
        && let Some(rest) = line.strip_prefix(typed)
    {
        line = rest.to_string();
    }
    let clean = screen::clean_suggestion(&line, device);
    if clean.trim().is_empty() || prose(&clean) { String::new() } else { clean }
}

/// Whether a reply starts with a label (`ask:`, `Suggestion:`...) rather than the rest of a command.
fn labelled(line: &str) -> bool {
    let Some((head, _)) = line.trim_start().split_once(':') else { return false };
    let head = head.trim().to_ascii_lowercase();
    LABELS.contains(&head.as_str())
}

/// Whether a suggestion reads as an explanation: too long, sentences, the instruction's words, or a quoted
/// sentence.
fn prose(s: &str) -> bool {
    if width(s) > LONGEST {
        return true;
    }
    let chars: Vec<char> = s.chars().collect();
    let sentences = chars.windows(3).any(|w| matches!(w, ['.' | '?' | '!', ' ', c] if c.is_uppercase()));
    let lower = s.to_lowercase();
    let quoted = s.trim();
    let quoted = [('"', '"'), ('\'', '\''), ('\u{201c}', '\u{201d}')].iter().any(|(a, b)| {
        quoted.strip_prefix(*a).and_then(|q| q.strip_suffix(*b)).is_some_and(|q| q.ends_with(['.', '?', '!']))
    });
    sentences || quoted || ECHOES.iter().any(|e| lower.contains(e))
}

/// Whether a suggestion from `col` fits on the row, up to the terminal's last column (`cols` wide). One that
/// doesn't is not shown at all (ADR 0032 §4): it is drawn on the cursor's row only, never past its edge.
pub fn fits_row(text: &str, col: usize, cols: usize) -> bool {
    col.saturating_add(width(text)) <= cols
}

/// The remark in an answer, or none when the app saw nothing to say.
pub fn remark(answer: &str) -> Option<Remark> {
    let line = answer.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with("```"))?;
    let line = line.trim_start_matches('/').trim();
    let upper = line.to_uppercase();
    if upper.trim_end_matches('.').is_empty() || upper.trim_end_matches('.') == "OK" {
        return None;
    }
    let (level, text) = if upper.starts_with("ERROR:") {
        (Level::Error, line.get(6..).unwrap_or_default())
    } else if upper.starts_with("WARNING:") {
        (Level::Warning, line.get(8..).unwrap_or_default())
    } else {
        (Level::Info, line)
    };
    let text: String = text.chars().filter(|c| screen::shows(*c)).collect::<String>();
    let text: String = text.trim().chars().take(120).collect();
    (!text.is_empty()).then_some(Remark { level, text })
}

/// How many terminal cells a character takes: two for the wide scripts and emoji, one otherwise. Close enough
/// for a suggestion's place, which is cleaned to one short line.
pub fn cells(c: char) -> usize {
    let n = c as u32;
    let wide = matches!(n,
        0x1100..=0x115f | 0x2e80..=0x303e | 0x3041..=0x33ff | 0x3400..=0x4dbf | 0x4e00..=0x9fff
        | 0xa000..=0xa4cf | 0xac00..=0xd7a3 | 0xf900..=0xfaff | 0xfe30..=0xfe4f | 0xff00..=0xff60
        | 0xffe0..=0xffe6 | 0x1f300..=0x1f64f | 0x1f900..=0x1f9ff | 0x20000..=0x3fffd);
    if wide { 2 } else { 1 }
}

/// Cells a text takes.
pub fn width(text: &str) -> usize {
    text.chars().map(cells).sum()
}

/// Whether `text` fits `pattern`, where `*` stands for any text.
pub fn fits(pattern: &str, text: &str) -> bool {
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or_default();
    let Some(mut rest) = text.strip_prefix(first) else { return false };
    let parts: Vec<&str> = parts.collect();
    let Some((last, middle)) = parts.split_last() else { return rest.is_empty() };
    for p in middle {
        match rest.find(p) {
            Some(i) => rest = rest.get(i + p.len()..).unwrap_or_default(),
            None => return false,
        }
    }
    rest.ends_with(last)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn answers_become_clean_suggestions_and_remarks() {
        assert_eq!(completion("tus --short", "git sta", false), "tus --short");
        assert_eq!(completion("git status", "git sta", false), "tus");
        assert_eq!(completion("```bash\ngit status\n```", "git sta", false), "tus");
        assert_eq!(completion("tus\nrm -rf ~", "git sta", false), "tus");
        assert_eq!(completion("   ", "git sta", false), "");
        // What was typed is recognised once characters that don't show are out.
        assert_eq!(completion("git\u{200b} sta\u{2028}tus", "git sta", false), "tus");
        assert_eq!(remark("OK"), None);
        assert_eq!(remark("ok."), None);
        assert_eq!(
            remark("ERROR: grpe is not a command; did you mean grep?"),
            Some(Remark { level: Level::Error, text: "grpe is not a command; did you mean grep?".into() })
        );
        assert_eq!(
            remark("//WARNING: deletes everything").map(|r| r.shown()),
            Some("//WARNING: deletes everything".into())
        );
        assert_eq!(remark("use -h for help").map(|r| r.shown()), Some("// use -h for help".into()));
        assert_eq!(
            remark("WARNING: safe\u{202e}eteled\u{200b}\u{2067}x\u{feff}").map(|r| r.text),
            Some("safeeteledx".into())
        );
        assert!(fits("*", "claude_code:sonnet"));
        assert!(fits("ollama:*", "ollama:qwen"));
        assert!(!fits("ollama:*", "codex:gpt"));
        assert!(fits("codex:gpt-*-mini", "codex:gpt-5-mini"));
        assert!(!fits("codex:gpt", "codex:gpt-5"));
        let a = Assist::default();
        let now = Instant::now();
        assert!((0..PER_MINUTE).all(|_| a.may_ask("x", now)));
        assert!(!a.may_ask("x", now));
        assert!(a.may_ask("x", now + Duration::from_secs(61)));
    }
    #[test]
    fn an_answer_with_both_is_split_into_its_two_lines() {
        assert_eq!(both("ate\nOK"), ("ate", "OK"));
        assert_eq!(both(" -la\n\nOK\n"), (" -la", "OK"));
        assert_eq!(both("```\nNO_SUGGESTION\nERROR: a typo\n```"), ("NO_SUGGESTION", "ERROR: a typo"));
        // It explained itself first.
        assert_eq!(both("The flag is missing one.\n\nh\nOK"), ("h", "OK"));
        // Only one of them.
        assert_eq!(both("OK"), ("", "OK"));
        assert_eq!(both("WARNING: wipes the disk"), ("", "WARNING: wipes the disk"));
        assert_eq!(both("tus"), ("tus", ""));
        assert_eq!(both(""), ("", ""));
    }

    #[test]
    fn answers_that_arent_completions_show_nothing() {
        // The answer in the person's picture: an explanation echoing its instruction, not the rest of a command.
        let picture = "ask: complete asks for characters that follow the typed text, but the typed text has a \
                       typo (\"px\" is not a docker command). Nothing to add.";
        assert_eq!(completion(picture, "sudo docker px", false), "");
        // Nothing to add, said as told, however it comes.
        for none in ["NO_SUGGESTION", "no_suggestion.", "`NO_SUGGESTION`", "```\nNO_SUGGESTION\n```", ""] {
            assert_eq!(completion(none, "sudo docker px", false), "", "{none:?}");
        }
        // Labels, the model's own or echoed from the instruction.
        for labelled in ["ask: ps", "Suggestion: ps", "complete: -a", "ANSWER:ps", "Task: complete"] {
            assert_eq!(completion(labelled, "docker p", false), "", "{labelled:?}");
        }
        // Sentences, the instruction's words, too long, a quoted sentence.
        assert_eq!(completion("s -a. This lists containers", "docker p", false), "");
        assert_eq!(completion("the typed text is fine", "docker p", false), "");
        assert_eq!(completion(&"a".repeat(LONGEST + 1), "x", false), "");
        assert_eq!(completion("\"Did you mean ps?\"", "docker p", false), "");
        // Real completions pass, the long one at the limit too.
        assert_eq!(completion(" ps -a", "sudo docker", false), " ps -a");
        assert_eq!(completion("--format '{{.Names}}'", "docker ps ", false), "--format '{{.Names}}'");
        assert_eq!(completion("ker compose up -d", "doc", false), "ker compose up -d");
        assert_eq!(completion("`ker ps`", "doc", false), "ker ps");
        assert_eq!(completion("s -e \"a.b\" Content-Type: x", "grep", false), "s -e \"a.b\" Content-Type: x");
        assert_eq!(completion("echo \"hi\"", "", false), "echo \"hi\"");
        assert_eq!(completion(&"a".repeat(LONGEST), "x", false), "a".repeat(LONGEST));
        assert_eq!(completion("v -f e.Txt", "mv a", false), "v -f e.Txt");
        // The instruction tells every app how to say it has nothing.
        assert!(context::instruction(provider::Kind::Complete).contains(NOTHING));
    }
    #[test]
    fn a_suggestion_shows_only_when_it_fits_before_the_rows_end() {
        assert!(fits_row("tus", 77, 80));
        assert!(!fits_row("tus", 78, 80));
        assert!(fits_row("", 80, 80));
        // Wide characters take two cells each.
        assert_eq!(width("名前"), 4);
        assert_eq!(width("a😀"), 3);
        assert!(fits_row("名前", 76, 80));
        assert!(!fits_row("名前", 77, 80));
        assert!(!fits_row("x", usize::MAX, 80));
    }
    #[test]
    fn call_numbers_differ_from_one_run_to_the_next() {
        let (a, b) = (Assist::default(), Assist::default());
        let (a, b) = (a.calls.load(Ordering::Relaxed), b.calls.load(Ordering::Relaxed));
        assert!(a >= 1 << 48 && b >= 1 << 48);
        assert_ne!(a, b);
        assert!(a < u64::MAX / 2 && b < u64::MAX / 2, "room left to count up");
    }
}
