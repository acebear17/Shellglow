// SPDX-License-Identifier: GPL-3.0-only
//! The terminal: escape sequences in, a grid of cells and painted rows out.

mod archive;
pub mod fonts;
pub mod highlight;
pub mod input;
pub mod paste;
pub mod render;
mod select;
pub mod theme;

use alacritty_terminal::event::{Event as AEvent, EventListener, WindowSize};
use alacritty_terminal::grid::{Dimensions, Row, Scroll};
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::search::RegexSearch;
use alacritty_terminal::term::{Config, Osc52, Term, TermDamage, TermMode};
use alacritty_terminal::vte::ansi::{CursorShape, CursorStyle, Handler, Processor};
use archive::{Archive, Packer};
use std::ops::Range;
use std::sync::{Arc, Mutex};

/// Something the program in the terminal asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TermEvent {
    Title(String),
    ResetTitle,
    Bell,
    /// The program wants this text on the clipboard (OSC 52).
    Copy(String),
    /// Bytes the terminal must send back (answers to queries).
    Reply(Vec<u8>),
    /// The folder the shell is in (OSC 7).
    Folder(String),
    /// The same, with the code that shows who says it ([`crate::session::folder`]).
    FolderWithCode {
        code: String,
        folder: String,
    },
    /// A command finished, with its exit code when known (OSC 133;D).
    CommandDone(Option<i32>),
    /// A progress or status report (OSC 9;4): state and percent.
    Progress(u8, u8),
    /// The program tried to put more than [`MAX_CLIPBOARD`] on the clipboard; nothing was copied.
    CopyRefused,
}

/// The same request many times over comes down to what is left at the end, so a program that asks in a loop can't
/// bury the window in work: one bell, and the last title, folder, progress and copy. A reset of the title is a kind of
/// its own, so the last title set is never lost to one: the title shown is the same however the bytes arrive. Each
/// answer, and each folder that brings a code, is checked on its own and kept. Of the commands that ended, the first
/// and the last are kept: the first closes what Assist ran, the last says how things stand now.
pub(crate) fn collapse(events: Vec<TermEvent>) -> Vec<TermEvent> {
    let first_done = events.iter().position(|e| matches!(e, TermEvent::CommandDone(_)));
    let mut seen = 0u8;
    let mut kept = Vec::with_capacity(events.len().min(16));
    for (i, e) in events.into_iter().enumerate().rev() {
        let kind = match e {
            TermEvent::Title(_) => Some(0),
            TermEvent::ResetTitle => Some(7),
            TermEvent::Bell => Some(1),
            TermEvent::Folder(_) => Some(2),
            TermEvent::Progress(..) => Some(3),
            TermEvent::Copy(_) => Some(4),
            TermEvent::CopyRefused => Some(5),
            TermEvent::CommandDone(_) if Some(i) == first_done => None,
            TermEvent::CommandDone(_) => Some(6),
            TermEvent::Reply(_) | TermEvent::FolderWithCode { .. } => None,
        };
        let new = kind.is_none_or(|k| {
            let bit = 1u8 << k;
            let first = seen & bit == 0;
            seen |= bit;
            first
        });
        if new {
            kept.push(e);
        }
    }
    kept.reverse();
    kept
}

#[derive(Clone)]
struct Proxy(Arc<Mutex<Vec<AEvent>>>);
impl EventListener for Proxy {
    fn send_event(&self, event: AEvent) {
        if let Ok(mut q) = self.0.lock() {
            q.push(event);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub cols: usize,
    pub rows: usize,
}
impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TermOptions {
    pub scrollback: usize,
    pub word_delimiters: String,
    pub allow_clipboard: bool,
    pub cursor: Cursor,
    pub cursor_blink: bool,
    pub answerback: String,
    pub lock_title: bool,
}
impl Default for TermOptions {
    fn default() -> Self {
        Self {
            scrollback: 100_000,
            word_delimiters: ",│`|:\"' ()[]{}<>\t".into(),
            allow_clipboard: true,
            cursor: Cursor::Block,
            cursor_blink: false,
            answerback: String::new(),
            lock_title: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cursor {
    Block,
    Underline,
    Bar,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectKind {
    Character,
    Word,
    Line,
    Block,
}

/// A link under the pointer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub target: String,
    /// True when the shown text differs from the target, so a click must be confirmed.
    pub disguised: bool,
}

/// The most a window title may hold, in bytes.
const MAX_TITLE: usize = 1024;
/// The most a program may put on the clipboard at once (OSC 52), in bytes of base64. More is refused whole.
pub const MAX_CLIPBOARD: usize = 1 << 20;
/// The most any other OSC may hold, in bytes.
const MAX_OSC: usize = 8192;
/// The most titles a program may keep to come back to (CSI 22 t); each one is a copy of a title.
const MAX_TITLES: usize = 32;
/// The most numbers vte keeps in a CSI (its MAX_PARAMS). Each `;` or `:` starts one more; with this many
/// separators the list is full and the parser drops the whole sequence.
const MAX_PARAMS: u8 = 32;
/// How much of an OSC is kept here, for the ones this reads itself.
const KEPT: usize = 4096;

/// Where the parser is, as far as this needs to know. Any state not named here waits for an ESC, as vte's do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Stage {
    #[default]
    Ground,
    Escape,
    EscapeIntermediate,
    /// A CSI: its first number, whether that number is complete, whether it has only numbers so far (no
    /// private marker or intermediate, and few enough for the parser to keep), whether anything came after
    /// the `[`, and how many `;` and `:` came.
    Csi {
        first: u16,
        done: bool,
        plain: bool,
        started: bool,
        separators: u8,
    },
    Osc,
}

/// What happens to one byte on its way to the parser.
enum Pass {
    Keep,
    Drop,
    /// Send this byte instead.
    Swap(u8),
    /// Send this byte before it.
    Before(u8),
}

/// Watches the byte stream ahead of the parser, in step with it (vte's state machine): reads the sequences
/// the grid does not report (OSC 7, 133, 9;4), and keeps a program from filling the memory with endless OSCs
/// or saved titles.
#[derive(Default)]
struct Osc {
    stage: Stage,
    buf: Vec<u8>,
    /// Bytes of this OSC the parser was given.
    len: usize,
    /// Its number, once its first `;` came.
    kind: Option<u16>,
    /// The last byte went through, so a letter cut at the limit may still be finished.
    kept_last: bool,
    over: bool,
    titles: usize,
    /// What the sequence just finished was, when the place it ended at counts: a shell mark (OSC 133 A, B, C or D, but
    /// `S` where the prompt for a further line starts, `s` where that or a further row of the first one does, and `p`
    /// where a prompt may be the one it had already), `J` for clearing the scrollback (CSI 3 J), `c` for a full reset
    /// (ESC c).
    new_mark: Option<u8>,
    /// Those marks in the bytes given back, each with where in them it ended, so the cursor can be read there.
    marks: Vec<(usize, u8)>,
    /// The last of the shell's marks.
    last: Option<u8>,
    /// The last mark of where a prompt starts says how to tell the shell of a click there.
    clicks: bool,
    /// A right prompt started since, and didn't end.
    right: bool,
    /// The shell says that typing starts only once it has drawn the line, as Zsh does from version 5.10 on.
    late: bool,
    /// Whether the cursor went on by a line break since a prompt started (133;A), typing could start (133;B) or Enter
    /// was sent. Not if it was put in the top left corner first: so Windows' console starts when it shows the whole
    /// screen again, line by line.
    line_broke: Option<bool>,
}

/// Where the shell says it is, by its OSC 133 marks: for Assist (ADR 0032 §4) and for changing its folder (ADR 0065).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ShellMark {
    /// The shell sent no mark yet.
    #[default]
    None,
    /// A prompt is being drawn (133;A). `clicks`: its mark says how to tell the shell of a click there.
    Prompt { clicks: bool },
    /// What is typed starts here (133;B), after this prompt text on its line. Kept as text, not as a row, so
    /// it still holds when the screen scrolls under a long command.
    Input { prompt: String },
    /// A command runs (133;C).
    Running,
    /// A command finished (133;D).
    Done,
}

/// The line being typed at, as Assist (ADR 0032 §4) and changing its folder (ADR 0065) read it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InputArea {
    /// The cursor's row on the screen and its column.
    pub row: usize,
    pub col: usize,
    /// The text from where the cursor's line starts (wrapped rows joined) up to the cursor.
    pub before: String,
    /// How much of `before` are rows up to the last that a shell may have filled with blanks, so that its prompt starts
    /// on the next, in bytes. What a person types may end a row like that too.
    pub filled: usize,
    /// Where in `before` the shell said what is typed starts (133;B), in characters.
    pub input_at: Option<usize>,
    /// It said so only once it had drawn the line, as Zsh does from version 5.10 on. What it put there itself, such as
    /// the command that `!!` stands for, is before that place too.
    pub marked_late: bool,
    /// Nothing is shown after the cursor on its line, nor on rows it wraps into.
    pub after_blank: bool,
    /// What is shown after the cursor is apart from it, at the window's edge, as a shell's right prompt is.
    pub after_at_edge: bool,
    /// Nothing is shown on the screen's rows under the cursor's line.
    pub below_blank: bool,
    /// The line above ends in a backslash, as one does that a shell reads on after. A right prompt may be behind that.
    pub after_backslash: bool,
    /// The first row of the line above. Empty if there is none.
    pub above: String,
    /// By the shell's marks this is a further line of a command, whatever its prompt looks like: that is marked as one
    /// for such a line, or it isn't marked, and after the one that is came an Enter, a line break or a lower row.
    pub goes_on: bool,
}

/// The line the cursor is on, for whether what was typed shows there.
#[derive(Clone, Debug, Default)]
pub struct CursorLine {
    /// What is before the cursor, with the rows that run on into that one.
    pub before: String,
    /// Where in `before` the cursor's own row starts, in bytes.
    pub row: usize,
    /// What is after the cursor in its row.
    pub after: String,
}

impl InputArea {
    /// The prompt and what is typed after it, where the shell marked its end.
    pub fn at_mark(&self) -> Option<(&str, &str)> {
        let at = self.before.char_indices().nth(self.input_at?).map_or(self.before.len(), |(i, _)| i);
        self.before.split_at_checked(at)
    }
    /// Whether the line ends at the cursor: only a shell's right prompt may be shown after it.
    pub fn ends_at_cursor(&self) -> bool {
        self.after_blank || self.after_at_edge
    }
}

impl Osc {
    /// The bytes to give the parser: these, or a copy with what goes too far taken out.
    fn feed<'b>(&mut self, bytes: &'b [u8], out: &mut Vec<TermEvent>) -> std::borrow::Cow<'b, [u8]> {
        use std::borrow::Cow;
        let mut changed: Option<Vec<u8>> = None;
        let mut i = 0;
        while i < bytes.len() {
            if self.stage == Stage::Ground {
                // Most output has no escape at all: skip to the next one.
                let rest = bytes.get(i..).unwrap_or_default();
                let next = rest.iter().position(|b| *b == 0x1b).unwrap_or(rest.len());
                let plain = rest.get(..next).unwrap_or_default();
                if self.line_broke.is_none() && plain.contains(&b'\n') {
                    self.line_broke = Some(true);
                }
                if let Some(c) = &mut changed {
                    c.extend_from_slice(plain);
                }
                i += next;
            }
            let Some(&b) = bytes.get(i) else { break };
            let pass = self.step(b, out);
            if !matches!(pass, Pass::Keep) && changed.is_none() {
                changed = Some(bytes.get(..i).unwrap_or_default().to_vec());
            }
            if let Some(c) = &mut changed {
                match pass {
                    Pass::Keep => c.push(b),
                    Pass::Drop => {}
                    Pass::Swap(x) => c.push(x),
                    Pass::Before(x) => c.extend_from_slice(&[x, b]),
                }
            }
            if let Some(m) = self.new_mark.take() {
                // Where the parser will have read up to, the mark's last byte included.
                let at = changed.as_ref().map_or(i + 1, Vec::len);
                self.marks.push((at, m));
            }
            i += 1;
        }
        changed.map_or(Cow::Borrowed(bytes), Cow::Owned)
    }

    fn step(&mut self, b: u8, out: &mut Vec<TermEvent>) -> Pass {
        match self.stage {
            Stage::Ground => {
                if b == 0x1b {
                    self.stage = Stage::Escape;
                }
            }
            Stage::Escape => match b {
                b'[' => {
                    self.stage =
                        Stage::Csi { first: 0, done: false, plain: true, started: false, separators: 0 };
                }
                b']' => self.start(),
                b'c' => {
                    // A full reset forgets the saved titles too.
                    self.titles = 0;
                    self.new_mark = Some(b'c');
                    self.stage = Stage::Ground;
                }
                0x20..=0x2f => self.stage = Stage::EscapeIntermediate,
                0x30..=0x7e | 0x18 | 0x1a => self.stage = Stage::Ground,
                _ => {}
            },
            Stage::EscapeIntermediate => match b {
                0x30..=0x7e | 0x18 | 0x1a => self.stage = Stage::Ground,
                0x1b => self.stage = Stage::Escape,
                _ => {}
            },
            Stage::Csi { .. } => return self.csi(b),
            Stage::Osc => return self.osc(b, out),
        }
        Pass::Keep
    }

    fn start(&mut self) {
        self.stage = Stage::Osc;
        self.buf.clear();
        (self.len, self.kind, self.kept_last, self.over) = (0, None, false, false);
    }

    fn csi(&mut self, b: u8) -> Pass {
        let Stage::Csi { first, done, plain, started, separators } = self.stage else { return Pass::Keep };
        let mut next = self.stage;
        match b {
            0x18 | 0x1a => next = Stage::Ground,
            0x1b => next = Stage::Escape,
            b'0'..=b'9' if !done => {
                let digit = u16::from(b - b'0');
                next = Stage::Csi {
                    first: first.saturating_mul(10).saturating_add(digit),
                    done,
                    plain,
                    started: true,
                    separators,
                };
            }
            b':' | b';' => {
                let separators = separators.saturating_add(1);
                // As many as the parser keeps: from here on it ignores the sequence.
                let plain = plain && separators < MAX_PARAMS;
                next = Stage::Csi { first, done: true, plain, started: true, separators };
            }
            // A private marker comes first; anywhere else it makes vte drop the whole sequence.
            0x3c..=0x3f if !started => {
                next = Stage::Csi { first, done, plain: false, started: true, separators };
            }
            0x3c..=0x3f => next = Stage::Ground,
            0x20..=0x2f => next = Stage::Csi { first, done: true, plain: false, started: true, separators },
            0x40..=0x7e => {
                self.stage = Stage::Ground;
                if b == b't' && plain && first == 22 {
                    if self.titles >= MAX_TITLES {
                        // Enough saved titles: a marker before the end makes the parser drop this one.
                        return Pass::Before(b'?');
                    }
                    self.titles += 1;
                } else if b == b't' && plain && first == 23 {
                    self.titles = self.titles.saturating_sub(1);
                } else if b == b'J' && plain && first == 3 {
                    self.new_mark = Some(b'J');
                } else if b == b'H' && !started {
                    self.line_broke.get_or_insert(false);
                }
                return Pass::Keep;
            }
            _ => {}
        }
        self.stage = next;
        Pass::Keep
    }

    fn osc(&mut self, b: u8, out: &mut Vec<TermEvent>) -> Pass {
        match b {
            // The parser ends an OSC at BEL, CAN and SUB, and at any ESC (which then starts what follows).
            0x07 | 0x18 | 0x1a => {
                self.finish(out);
                self.stage = Stage::Ground;
                Pass::Keep
            }
            0x1b => {
                self.finish(out);
                self.stage = Stage::Escape;
                Pass::Keep
            }
            // The parser ignores these inside an OSC.
            0x00..=0x06 | 0x08..=0x17 | 0x19 | 0x1c..=0x1f => Pass::Keep,
            _ => {
                if self.kind.is_none() && b == b';' {
                    let number = std::str::from_utf8(&self.buf).ok().and_then(|n| n.parse().ok());
                    self.kind = Some(number.unwrap_or(u16::MAX));
                }
                let limit = match self.kind {
                    Some(0..=2) => MAX_TITLE,
                    Some(52) => MAX_CLIPBOARD.saturating_add(16),
                    _ => MAX_OSC,
                };
                // A letter cut at the limit is finished, so the text stays readable.
                let finishing = self.kept_last && b & 0xc0 == 0x80 && self.len < limit.saturating_add(3);
                if !self.over && (self.len < limit || finishing) {
                    self.len += 1;
                    self.kept_last = true;
                    if self.buf.len() < KEPT {
                        self.buf.push(b);
                    }
                    return Pass::Keep;
                }
                self.kept_last = false;
                if self.over {
                    return Pass::Drop;
                }
                self.over = true;
                // Cut short, a clipboard text would be wrong: a letter base64 does not have makes the parser
                // drop it whole.
                if self.kind == Some(52) { Pass::Swap(b'!') } else { Pass::Drop }
            }
        }
    }

    fn finish(&mut self, out: &mut Vec<TermEvent>) {
        if self.over && self.kind == Some(52) {
            out.push(TermEvent::CopyRefused);
        }
        if self.over || self.len > KEPT {
            return;
        }
        let s = String::from_utf8_lossy(&self.buf).into_owned();
        if let Some(url) = s.strip_prefix("7;") {
            let path = url
                .strip_prefix("file://")
                .map_or(url, |r| r.find('/').and_then(|i| r.get(i..)).unwrap_or("/"));
            out.push(TermEvent::Folder(percent_decode(path)));
        } else if let Some(p) = s.strip_prefix("9;9;") {
            out.push(TermEvent::Folder(p.trim_matches('"').replace('\\', "/")));
        } else if let Some((code, p)) =
            s.strip_prefix("1337;ShellglowFolder=").and_then(|r| r.split_once(';'))
        {
            out.push(TermEvent::FolderWithCode { code: code.into(), folder: p.replace('\\', "/") });
        } else if let Some(r) = s.strip_prefix("133;D") {
            self.marked(b'D');
            out.push(TermEvent::CommandDone(
                r.strip_prefix(';').and_then(|c| c.split(';').next()?.parse().ok()),
            ));
        } else if let Some(r) = s.strip_prefix("133;") {
            // A prompt starts, what is typed starts, a command runs (ADR 0032 §4). `P` starts a prompt too, and both
            // may say which kind (ADR 0065).
            let (mark, options) = r.split_once(';').unwrap_or((r, ""));
            let kind = options.split(';').find_map(|o| o.strip_prefix("k="));
            if matches!(mark, "A" | "P") && kind != Some("r") {
                self.clicks = options.split(';').any(|o| matches!(o, "special_key=1" | "click_events=1"));
            }
            // Zsh's own marks have this letter before the number of the shell.
            self.late |= mark == "A" && options.split(';').any(|o| o.starts_with("aid=z"));
            // Without a line break before it this may be the same one: for a new size of the window a shell shows its
            // prompt again, Bash its last line alone, and Git Bash only once the next key comes.
            let same = self.line_broke != Some(true);
            match (mark, kind) {
                ("P", Some("s" | "c")) if same && self.last == Some(b'B') => self.marked(b'p'),
                // Zsh from version 5.10 on starts every prompt alike, and only then says which kind it is.
                ("P", Some("s" | "c")) if self.line_broke.is_none() && self.last == Some(b'A') => {
                    self.marked(b'S');
                }
                ("A" | "P", Some("s" | "c")) => self.marked(b's'),
                ("A" | "P", Some("r")) => self.right = self.last == Some(b'B'),
                // After a marked end this counts as the next one: PowerShell shows that without a line break.
                ("A" | "P", _) if same && matches!(self.last, Some(b'A' | b's' | b'S' | b'p')) => {
                    self.marked(b'p');
                }
                ("A" | "P", _) => self.marked(b'A'),
                ("B", _) => self.marked(b'B'),
                ("C", _) => self.marked(b'C'),
                _ => {}
            }
        } else if let Some(r) = s.strip_prefix("9;4;") {
            let mut it = r.split(';');
            let state = it.next().and_then(|x| x.parse().ok()).unwrap_or(0);
            let percent = it.next().and_then(|x| x.parse::<u8>().ok()).unwrap_or(0).min(100);
            out.push(TermEvent::Progress(state, percent));
        }
    }

    /// The shell marked this place, one of those [`new_mark`](Self::new_mark) tells apart.
    fn marked(&mut self, mark: u8) {
        // Where a right prompt ends no typing starts. Nushell shows its own first, and marks one end for both.
        if std::mem::take(&mut self.right) && mark == b'B' {
            return;
        }
        if matches!(mark, b'A' | b'B') {
            self.line_broke = None;
        }
        self.last = Some(mark);
        self.new_mark = Some(mark);
    }
}

pub(crate) fn percent_decode(s: &str) -> String {
    let mut out = Vec::with_capacity(s.len());
    let b = s.as_bytes();
    let mut i = 0;
    while let Some(&c) = b.get(i) {
        let hex = s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok());
        match (c, hex) {
            (b'%', Some(v)) => {
                out.push(v);
                i += 3;
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The most rows a resize walks to keep the same text at the top of the view.
const ANCHOR_WALK: usize = 10_000;

/// What stays at the top of the view through a resize.
#[derive(Clone, Copy, Debug)]
enum Anchor {
    /// This many lines above the cursor's line, this many characters into its line.
    Lines(usize, usize),
    /// Too far back to walk to: this share of the history stays below the view.
    Share(f64),
}

/// One terminal screen with its scrollback.
pub struct Terminal {
    term: Term<Proxy>,
    parser: Processor,
    queue: Arc<Mutex<Vec<AEvent>>>,
    osc: Osc,
    size: Size,
    /// The rows there is room for: one more than the screen has while the last is kept free of it.
    room: usize,
    keeps_row: bool,
    cell_px: (u16, u16),
    options: TermOptions,
    /// The match the search is on.
    focus: Option<(Point, Point)>,
    matches: Vec<(Point, Point)>,
    force_full: bool,
    extra: Vec<TermEvent>,
    /// The colours on the screen, for programs that ask.
    theme: theme::TermTheme,
    /// Output arrived since the last paint, for the activity marker.
    pub unseen: bool,
    /// Where the shell last said it is (OSC 133).
    mark: ShellMark,
    /// By the same marks a command started and didn't end, whatever was marked since.
    in_command: bool,
    /// By the same marks the prompt is one for a further line of a command.
    further: bool,
    /// Enter was sent since the shell marked where its prompt starts.
    entered: bool,
    /// The row where it last marked that typing starts. Once the screen got another size, one that tells the same:
    /// whether the cursor's line is lower than it.
    input_row: Option<Line>,
    /// The oldest lines, kept compactly, in front of the grid's history (ADR 0059).
    archive: Archive,
    /// How far the view is scrolled back beyond the grid's history.
    back: usize,
    /// What is selected, as it was marked.
    pick: Option<select::Pick>,
    /// Lines of the grid's history, also while a full-screen program hides them.
    grid_history: usize,
    was_alt: bool,
    /// A held-back update holds a clearing of the scrollback (`J`) or a reset (`c`).
    wipe: Option<u8>,
    let_go: bool,
}

/// Lines of the newest output that stay in the grid while there is anything else to compact.
pub const FRESH: usize = 5_000;
/// Rows in a block, about: whole lines up to at least this many.
const BLOCK: usize = 1_000;
/// A line that takes more rows than this is cut, so that one step stays short.
const LONGEST: usize = 4_000;
/// Rows `alacritty_terminal` may keep ready beyond those in use.
const SPARE: usize = 1_000;

/// One row, wherever it is kept.
enum Seen<'a> {
    Grid(&'a Row<Cell>),
    Archive(Arc<Row<Cell>>),
}
impl std::ops::Deref for Seen<'_> {
    type Target = Row<Cell>;
    fn deref(&self) -> &Row<Cell> {
        match self {
            Seen::Grid(r) => r,
            Seen::Archive(r) => r,
        }
    }
}

impl Terminal {
    pub fn new(cols: usize, rows: usize, options: TermOptions) -> Self {
        let size = Size { cols: cols.max(2), rows: rows.max(1) };
        let queue = Arc::new(Mutex::new(Vec::new()));
        let term = Term::new(Self::config(&options), &size, Proxy(queue.clone()));
        Self {
            term,
            parser: Processor::new(),
            queue,
            osc: Osc::default(),
            size,
            room: size.rows,
            keeps_row: false,
            cell_px: (8, 16),
            options,
            focus: None,
            matches: Vec::new(),
            force_full: true,
            extra: Vec::new(),
            theme: theme::default_theme(),
            unseen: false,
            mark: ShellMark::None,
            in_command: false,
            further: false,
            entered: false,
            input_row: None,
            archive: Archive::new(size.cols),
            back: 0,
            pick: None,
            grid_history: 0,
            was_alt: false,
            wipe: None,
            let_go: false,
        }
    }

    fn config(o: &TermOptions) -> Config {
        Config {
            scrolling_history: o.scrollback,
            default_cursor_style: CursorStyle {
                shape: match o.cursor {
                    Cursor::Block => CursorShape::Block,
                    Cursor::Underline => CursorShape::Underline,
                    Cursor::Bar => CursorShape::Beam,
                },
                blinking: o.cursor_blink,
            },
            vi_mode_cursor_style: None,
            semantic_escape_chars: o.word_delimiters.clone(),
            kitty_keyboard: true,
            osc52: if o.allow_clipboard { Osc52::OnlyCopy } else { Osc52::Disabled },
        }
    }

    /// The colours on the screen; a program that asks for one is told these.
    pub fn set_theme(&mut self, theme: theme::TermTheme) {
        if self.theme != theme {
            self.theme = theme;
            self.force_full = true;
        }
    }
    pub fn theme(&self) -> &theme::TermTheme {
        &self.theme
    }

    pub fn set_options(&mut self, options: TermOptions) {
        self.term.set_options(Self::config(&options));
        self.options = options;
        self.settle();
        self.force_full = true;
    }

    /// Show bytes that came from the program.
    pub fn feed(&mut self, bytes: &[u8]) {
        self.end_held_update();
        let bytes = self.osc.feed(bytes, &mut self.extra);
        if !self.options.answerback.is_empty() && bytes.contains(&0x05) {
            self.extra.push(TermEvent::Reply(self.options.answerback.clone().into_bytes()));
        }
        let marks = std::mem::take(&mut self.osc.marks);
        let mut from = 0;
        for (at, m) in marks {
            // Shown up to the mark, so the cursor is where the shell put it when it sent the mark.
            let at = at.clamp(from, bytes.len());
            self.parser.advance(&mut self.term, bytes.get(from..at).unwrap_or_default());
            from = at;
            if matches!(m, b'J' | b'c') {
                self.wiped(m);
                continue;
            }
            if m == b'B' {
                if self.holding() {
                    // The prompt is held back too: the cursor is after it only once it is shown.
                    self.show_held();
                }
                self.input_row = Some(self.term.grid().cursor.point.line);
            }
            if m == b'A' {
                self.entered = false;
            }
            self.further = match m {
                b'S' => true,
                // The first prompt's own further lines are marked like that too, and its end may not be marked.
                b's' => self.further || self.entered || !matches!(self.mark, ShellMark::Prompt { .. }),
                b'p' | b'B' => self.further,
                _ => false,
            };
            self.mark = match m {
                b'A' | b's' | b'S' | b'p' => ShellMark::Prompt { clicks: self.osc.clicks },
                b'B' => ShellMark::Input { prompt: self.text_before_cursor().0 },
                b'C' => ShellMark::Running,
                _ => ShellMark::Done,
            };
            if matches!(m, b'C' | b'D') {
                self.in_command = m == b'C';
            }
        }
        self.parser.advance(&mut self.term, bytes.get(from..).unwrap_or_default());
        self.settle();
        self.unseen = true;
    }

    /// Whether what came is held back, as part of an update that isn't whole yet.
    pub(crate) fn holding(&self) -> bool {
        self.parser.sync_timeout().sync_timeout().is_some()
    }
    fn show_held(&mut self) {
        self.parser.stop_sync(&mut self.term);
        self.settle();
        self.force_full = true;
    }
    /// The program cleared the scrollback or reset the terminal: that goes for the archive too.
    fn wiped(&mut self, how: u8) {
        if self.holding() {
            // Not carried out yet.
            self.wipe = if self.wipe == Some(b'c') { self.wipe } else { Some(how) };
        } else if how == b'c' || !self.alt_screen() {
            self.forget_archive();
        }
    }
    fn forget_archive(&mut self) {
        self.archive = Archive::new(self.size.cols);
        self.back = 0;
        self.let_go = false;
        if self.pick.as_ref().is_some_and(|p| p.far) {
            self.pick = None;
        }
        self.force_full = true;
    }
    /// Bring what is kept beside the grid in line with it, after anything that may have changed it.
    fn settle(&mut self) {
        let alt = self.alt_screen();
        if let Some(how) = self.wipe.filter(|_| !self.holding()) {
            self.wipe = None;
            // A full-screen program has no scrollback to clear.
            if how == b'c' || !(alt && self.was_alt) {
                self.forget_archive();
            }
        }
        if alt != self.was_alt {
            self.was_alt = alt;
            self.pick = None;
        }
        if alt {
            return;
        }
        self.grid_history = self.term.grid().history_size();
        if self.archive.is_empty() && self.back == 0 {
            return;
        }
        self.archive.trim(self.options.scrollback.saturating_sub(self.grid_history));
        if self.term.grid().display_offset() < self.grid_history {
            self.back = 0;
        }
        self.back = self.back.min(self.kept());
        if self.archive.is_empty() && self.pick.as_ref().is_some_and(|p| p.far) {
            self.pick = None;
        }
    }
    /// Rows of the archive that count: with the grid's history no more than the terminal may keep.
    fn kept(&self) -> usize {
        if self.alt_screen() {
            return 0;
        }
        self.archive.rows().min(self.options.scrollback.saturating_sub(self.term.grid().history_size()))
    }
    /// The first line that is in the grid.
    fn grid_top(&self) -> i32 {
        -(self.term.grid().history_size() as i32)
    }
    /// A row by its line number: 0 is the first on the screen, those before it are history.
    fn row(&self, line: Line) -> Seen<'_> {
        let above = self.grid_top() - line.0;
        if above <= 0 {
            return Seen::Grid(&self.term.grid()[line]);
        }
        Seen::Archive(self.archive.row(self.archive.rows().saturating_sub(above as usize)))
    }

    /// About how much memory its lines take, in bytes.
    pub fn weight(&self) -> usize {
        let spare = if self.grid_history > 0 { SPARE } else { 0 };
        let rows = (self.grid_history + spare).min(self.options.scrollback.max(self.grid_history));
        (rows + 2 * self.size.rows) * archive::row_bytes(self.size.cols) + self.archive.bytes()
    }
    /// Move about a thousand of the oldest rows from the grid to the archive, but none of the newest `fresh`.
    /// False when there is nothing to move. Nothing that can be seen or read changes.
    pub fn compact(&mut self, fresh: usize) -> bool {
        if self.grid_history < fresh.saturating_add(BLOCK) {
            return false;
        }
        if !self.alt_screen() {
            return self.compact_main(fresh);
        }
        // The lines are behind a full-screen program's screen, which swapping away would lose.
        let screen = self.term.grid().clone();
        let selection = self.term.selection.take();
        self.term.swap_alt();
        let moved = self.compact_main(fresh);
        self.term.swap_alt();
        *self.term.grid_mut() = screen;
        self.term.selection = selection;
        self.force_full = true;
        moved
    }
    fn compact_main(&mut self, fresh: usize) -> bool {
        let history = self.term.grid().history_size();
        let most = history.saturating_sub(fresh);
        let grid = self.term.grid();
        let line = |n: usize| Line(n as i32 - history as i32);
        let on = |n: usize| grid[line(n)].last().is_some_and(|c| c.flags.contains(Flags::WRAPLINE));
        let mut packer = Packer::new(self.size.cols);
        let mut rows = 0;
        while rows < BLOCK.min(most) {
            let mut end = rows + 1;
            while on(end - 1) && end < most && end - rows < LONGEST {
                end += 1;
            }
            let open = on(end - 1);
            if open && end - rows < LONGEST {
                // It ends in what stays.
                break;
            }
            packer.line((rows..end).map(|n| &grid[line(n)]), open);
            rows = end;
        }
        if rows == 0 {
            return false;
        }
        if self.term.selection.as_ref().is_some_and(|s| s.intersects_range(..line(rows))) {
            self.keep_selection();
        }
        let shown = self.term.grid().display_offset();
        self.term.grid_mut().update_history(history - rows);
        self.term.grid_mut().update_history(self.options.scrollback);
        self.back += shown - self.term.grid().display_offset();
        self.archive.push(packer);
        self.grid_history = history - rows;
        true
    }
    /// Let about a thousand of the oldest compacted rows go, for good. False when there are none.
    pub fn let_oldest_go(&mut self) -> bool {
        if !self.archive.drop_oldest() {
            return false;
        }
        self.let_go = true;
        if !self.alt_screen() {
            self.settle();
            let oldest = self.oldest();
            self.matches.retain(|m| m.0.line >= oldest);
            self.focus = self.focus.filter(|m| m.0.line >= oldest);
            self.force_full = true;
        }
        true
    }
    /// Older lines were let go to save memory, and the view is at the oldest that are left.
    pub fn shows_cut(&self) -> bool {
        self.let_go && !self.alt_screen() && self.offset() == self.history()
    }
    fn oldest(&self) -> Line {
        Line(-(self.history() as i32))
    }

    /// Where the shell last said it is, by its OSC 133 marks.
    pub fn shell_mark(&self) -> &ShellMark {
        &self.mark
    }
    /// Whether by the same marks a command runs. It may have marked a prompt since: that of a question it asks.
    pub fn in_command(&self) -> bool {
        self.in_command
    }
    /// Enter was sent since anything was shown: until the shell marks where another prompt starts, what looks like one
    /// is for a further line of the command.
    pub(crate) fn after_enter(&mut self) {
        self.entered = true;
        self.osc.line_broke = None;
    }

    /// The text of the cursor's line, wrapped rows joined, from its start up to the cursor (blanks kept), and how much
    /// of it are rows up to the last [`filled`](InputArea::filled) one.
    fn text_before_cursor(&self) -> (String, usize) {
        let cursor = self.term.grid().cursor.point;
        let cursor_line = cursor.line.min(Line(self.size.rows as i32 - 1));
        let mut l = self.line_start(cursor_line);
        let (mut s, mut filled) = (String::new(), 0);
        while l <= cursor_line {
            let end = if l == cursor_line { cursor.column.0.min(self.size.cols) } else { self.size.cols };
            self.push_cells(l, 0..end, &mut s);
            if l < cursor_line && self.filled(l) {
                filled = s.len();
            }
            l += 1;
        }
        (s, filled)
    }
    /// Whether a shell may have filled this row up to the edge with blanks, so that its prompt starts on the next:
    /// after output without an end of line, or before a right prompt that a narrower window has no room for. Zsh marks
    /// such output with an inverse `%` (`#` for root), which may leave no room for blanks.
    fn filled(&self, line: Line) -> bool {
        let row = self.row(line);
        // Where a wide character didn't fit, the last column was left free for typed text.
        let shown = |cell: &Cell| cell.c != ' ' || cell.flags.contains(Flags::LEADING_WIDE_CHAR_SPACER);
        (0..self.size.cols).rfind(|c| shown(&row[Column(*c)])).is_none_or(|last| {
            let cell = &row[Column(last)];
            // A single blank at the edge may be typed.
            last + 2 < self.size.cols || (matches!(cell.c, '%' | '#') && cell.flags.contains(Flags::INVERSE))
        })
    }

    /// Whether something is shown at the right edge of a row, as a right prompt is. Zsh leaves the last column free,
    /// and such a prompt may end in blanks of its own or a wide character.
    fn shown_at_edge(&self, line: Line) -> bool {
        let row = self.row(line);
        let last = (0..self.size.cols).rfind(|c| !matches!(row[Column(*c)].c, ' ' | '\0'));
        last.is_some_and(|last| last + 4 >= self.size.cols)
    }

    /// The line being typed at: what is before the cursor, where the shell said typing starts, and whether anything is
    /// shown after the cursor or under its line. None on the alternate screen.
    pub fn input_area(&self) -> Option<InputArea> {
        if self.alt_screen() {
            return None;
        }
        let cursor = self.term.grid().cursor.point;
        let row = cursor.line.0.clamp(0, self.size.rows as i32 - 1);
        let line = Line(row);
        let (before, filled) = self.text_before_cursor();
        let input_at = match &self.mark {
            ShellMark::Input { prompt } if before.starts_with(prompt.as_str()) => {
                Some(prompt.chars().count())
            }
            _ => None,
        };
        let next = match &self.mark {
            ShellMark::Input { prompt } if !prompt.trim().is_empty() => {
                let lower = self.input_row.is_some_and(|row| self.cursor_start() > row);
                self.entered || self.osc.line_broke.unwrap_or(lower)
            }
            // Only its start is marked, or its end before anything is shown, and it may take more lines. PowerShell
            // shows its next one without a line break on Linux and macOS, so that may still be taken for this one.
            ShellMark::Prompt { .. } | ShellMark::Input { .. } => {
                self.entered && self.osc.line_broke == Some(true)
            }
            _ => false,
        };
        // After the cursor on its row, and on the rows its line wraps into.
        let (mut after_blank, mut after_at_edge) = (true, false);
        let mut l = line;
        let mut first_col = cursor.column.0;
        loop {
            let r = &self.term.grid()[l];
            let shown = (first_col..self.size.cols).find(|c| !matches!(r[Column(*c)].c, ' ' | '\0'));
            if let Some(first) = shown {
                after_blank = false;
                after_at_edge = l == line && first > cursor.column.0 + 1 && self.shown_at_edge(l);
                break;
            }
            if !self.wraps(l) || l.0 >= self.size.rows as i32 - 1 {
                break;
            }
            l += 1;
            first_col = 0;
        }
        let mut below_blank = true;
        let mut b: Line = l + 1;
        while b.0 < self.size.rows as i32 {
            if !self.line_text(b).is_empty() {
                below_blank = false;
                break;
            }
            b += 1;
        }
        let mut above = self.line_start(line) - 1;
        // Zsh goes on to the next row as soon as one is full, and may leave that empty.
        if above > self.oldest() && self.wraps(above - 1) && self.line_text(above).is_empty() {
            above -= 1;
        }
        let has_above = above >= self.oldest();
        let after_backslash = has_above && {
            let text = self.line_text(above);
            // A right prompt may be behind it, one blank or more away. A blank in a name has the rest of that behind
            // it, which begins with a quote in what this app types, and then more blanks before such a prompt.
            let right = |(_, rest): (&str, &str)| {
                rest.starts_with(' ') || !(rest.starts_with('\'') || rest.contains("  "))
            };
            text.ends_with('\\') || (text.rsplit_once("\\ ").is_some_and(right) && self.shown_at_edge(above))
        };
        Some(InputArea {
            row: row as usize,
            col: cursor.column.0,
            before,
            filled,
            input_at,
            marked_late: self.osc.late,
            after_blank,
            after_at_edge,
            below_blank,
            after_backslash,
            above: if has_above { self.line_text(self.line_start(above)) } else { String::new() },
            goes_on: self.further || next,
        })
    }

    /// Up to `n` lines of text above the cursor's line (wrapped rows joined, trailing blanks cut), oldest first.
    pub fn lines_above(&self, n: usize) -> Vec<String> {
        let cursor_line = self.term.grid().cursor.point.line.min(Line(self.size.rows as i32 - 1));
        let oldest = self.oldest();
        let mut out = Vec::new();
        let mut l = self.line_start(cursor_line);
        while out.len() < n && l > oldest {
            let start = self.line_start(l - 1);
            let mut s = String::new();
            let mut r = start;
            while r < l {
                s.push_str(&self.line_text(r));
                r += 1;
            }
            out.push(s);
            l = start;
        }
        out.reverse();
        out
    }

    /// The cursor's row in the view, when the view shows it.
    pub fn cursor_view_row(&self) -> Option<usize> {
        let r = self.term.grid().cursor.point.line.0 + self.offset() as i32;
        (0..self.size.rows as i32).contains(&r).then_some(r as usize)
    }

    /// A program may hold the screen still while it draws, but not for ever. True when something was shown.
    pub fn end_held_update(&mut self) -> bool {
        let over = self.parser.sync_timeout().sync_timeout().is_some_and(|t| t <= std::time::Instant::now());
        if over {
            self.show_held();
        }
        over
    }

    /// What the program asked for since the last call.
    pub fn take_events(&mut self) -> Vec<TermEvent> {
        let mut out = std::mem::take(&mut self.extra);
        if !self.options.allow_clipboard {
            out.retain(|e| *e != TermEvent::CopyRefused);
        }
        let queued = self.queue.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default();
        for e in queued {
            match e {
                AEvent::Title(t) if !self.options.lock_title => out.push(TermEvent::Title(t)),
                AEvent::ResetTitle if !self.options.lock_title => out.push(TermEvent::ResetTitle),
                AEvent::Bell => out.push(TermEvent::Bell),
                AEvent::ClipboardStore(_, t) => out.push(TermEvent::Copy(t)),
                AEvent::PtyWrite(t) => out.push(TermEvent::Reply(t.into_bytes())),
                AEvent::TextAreaSizeRequest(f) => {
                    let s = f(WindowSize {
                        num_lines: self.size.rows as u16,
                        num_cols: self.size.cols as u16,
                        cell_width: self.cell_px.0,
                        cell_height: self.cell_px.1,
                    });
                    out.push(TermEvent::Reply(s.into_bytes()));
                }
                AEvent::ColorRequest(i, f) => {
                    // What the program set, or else what is on the screen.
                    let set =
                        (i < alacritty_terminal::term::color::COUNT).then(|| self.term.colors()[i]).flatten();
                    let c = set.map_or_else(|| self.theme.color(i), |c| (c.r, c.g, c.b));
                    let s = f(alacritty_terminal::vte::ansi::Rgb { r: c.0, g: c.1, b: c.2 });
                    out.push(TermEvent::Reply(s.into_bytes()));
                }
                _ => {}
            }
        }
        out
    }

    pub fn size(&self) -> Size {
        self.size
    }
    /// The rows there is room for.
    pub fn room(&self) -> usize {
        self.room
    }
    /// Fit the screen to this room.
    pub fn resize(&mut self, cols: usize, rows: usize) {
        self.room = rows.max(1);
        self.fit(cols);
    }
    /// Make the screen a row shorter than there is room for, so that a remark fits under its last row (ADR 0032 §5),
    /// or give that row back. Where there is room for one row only, the screen has it.
    pub fn keep_row(&mut self, keep: bool) {
        self.keeps_row = keep;
        self.fit(self.size.cols);
    }
    fn fit(&mut self, cols: usize) {
        let kept = usize::from(self.keeps_row && self.room > 1);
        let s = Size { cols: cols.max(2), rows: self.room - kept };
        if s != self.size {
            let anchor = self.top_anchor();
            // A full-screen program has a cursor of its own.
            let lower = self.input_row.filter(|_| !self.alt_screen()).map(|row| self.cursor_start() > row);
            if s.cols != self.size.cols {
                self.pick = None;
            }
            self.size = s;
            self.term.resize(s);
            self.archive.resize(s.cols);
            self.settle();
            self.input_row = lower.map(|lower| self.cursor_start() - i32::from(lower));
            match anchor {
                Some(a) => self.restore_top(a),
                // At the bottom, it stays at the bottom: a resize is not a reason to look back.
                None => self.scroll_to_bottom(),
            }
            self.search_clear();
        }
    }

    /// Whether the row's text goes on in the row below it.
    fn wraps(&self, line: Line) -> bool {
        let last = Column(self.term.columns().saturating_sub(1));
        self.row(line)[last].flags.contains(Flags::WRAPLINE)
    }
    /// Where the line through `line` begins (stops at the oldest kept row, or [`ANCHOR_WALK`] rows up).
    fn line_start(&self, line: Line) -> Line {
        self.start_where(line, |row| self.wraps(row))
    }
    /// The same, given which rows go on in the row below them.
    fn start_where(&self, mut line: Line, goes_on: impl Fn(Line) -> bool) -> Line {
        let oldest = self.oldest();
        let mut walked = 0;
        while line > oldest && walked < ANCHOR_WALK && goes_on(line - 1) {
            line -= 1;
            walked += 1;
        }
        line
    }
    /// Where the cursor's line begins.
    fn cursor_start(&self) -> Line {
        self.line_start(self.term.grid().cursor.point.line)
    }
    /// Which text is at the top of the view while scrolled back: how many lines above the cursor's line it is,
    /// and how far into its line, in characters. Far back, only how far back in proportion, so a resize never
    /// walks the whole history. None at the bottom, or on the alternate screen.
    fn top_anchor(&self) -> Option<Anchor> {
        if self.offset() == 0 || self.alt_screen() {
            return None;
        }
        if self.offset() + self.size.rows > ANCHOR_WALK {
            return Some(Anchor::Share(self.offset() as f64 / self.history().max(1) as f64));
        }
        let top = Line(-(self.offset() as i32));
        let start = self.line_start(top);
        let into = (top.0 - start.0) as usize * self.term.columns();
        let cursor = self.term.grid().cursor.point.line.min(Line(self.size.rows as i32 - 1));
        let mut lines = 0;
        let mut l = start;
        while l < cursor {
            if !self.wraps(l) {
                lines += 1;
            }
            l += 1;
        }
        Some(Anchor::Lines(lines, into))
    }
    /// After a reflow, put the same text back at the top of the view, as other terminals do.
    fn restore_top(&mut self, anchor: Anchor) {
        let (lines, into) = match anchor {
            Anchor::Lines(lines, into) => (lines, into),
            Anchor::Share(share) => {
                let offset = (share * self.history() as f64).round().max(0.0) as usize;
                self.scroll_to_offset(offset.min(self.history()));
                return;
            }
        };
        let oldest = self.oldest();
        let cursor = self.term.grid().cursor.point.line.min(Line(self.size.rows as i32 - 1));
        let mut start = self.line_start(cursor);
        for _ in 0..lines {
            if start <= oldest {
                break;
            }
            start = self.line_start(start - 1);
        }
        // The row that now holds the character that was first on the top row, within that line.
        let mut top = start;
        for _ in 0..into / self.term.columns().max(1) {
            if !self.wraps(top) || top >= cursor {
                break;
            }
            top += 1;
        }
        self.scroll_to_offset((-top.0).max(0) as usize);
    }
    pub fn set_cell_px(&mut self, w: u16, h: u16) {
        self.cell_px = (w, h);
    }

    /// Scroll the view; positive is back in time.
    pub fn scroll(&mut self, lines: i32) {
        let to = (self.offset() as i64 + i64::from(lines)).clamp(0, self.history() as i64) as usize;
        self.scroll_to_offset(to);
    }
    pub fn scroll_to_bottom(&mut self) {
        self.scroll_to_offset(0);
    }
    pub fn scroll_to_top(&mut self) {
        self.scroll_to_offset(self.history());
    }
    /// Put the view so `offset` lines of history are hidden below it.
    pub fn scroll_to_offset(&mut self, offset: usize) {
        let offset = offset.min(self.history());
        let grid = offset.min(self.term.grid().history_size());
        let back = offset - grid;
        if back != self.back && !self.alt_screen() {
            self.back = back;
            self.force_full = true;
            if back == 0 {
                self.archive.close();
            }
        }
        let d = grid as i64 - self.term.grid().display_offset() as i64;
        self.term.scroll_display(Scroll::Delta(d.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32));
    }
    pub fn offset(&self) -> usize {
        self.term.grid().display_offset() + if self.alt_screen() { 0 } else { self.back }
    }
    pub fn history(&self) -> usize {
        self.term.grid().history_size() + self.kept()
    }
    pub fn clear_scrollback(&mut self) {
        self.term.grid_mut().clear_history();
        if !self.alt_screen() {
            self.forget_archive();
        }
        self.settle();
        self.force_full = true;
    }
    /// Forget everything, as if just opened.
    pub fn reset(&mut self) {
        self.parser = Processor::new();
        self.forget_marks();
        self.term = Term::new(Self::config(&self.options), &self.size, Proxy(self.queue.clone()));
        self.pick = None;
        self.wipe = None;
        self.was_alt = false;
        self.forget_archive();
        self.settle();
        self.search_clear();
    }
    /// Nothing was marked yet, nor is a sequence being read.
    fn forget_marks(&mut self) {
        self.osc = Osc::default();
        self.mark = ShellMark::None;
        (self.in_command, self.further, self.entered) = (false, false, false);
    }
    /// Another session starts here, after one that may have ended anywhere: in a line being typed, in a full-screen
    /// program, within a sequence. It finds a terminal as a new one is, under what is shown: a shell takes it that
    /// its prompt starts in the first column, and where it doesn't, goes to the wrong row once a line wraps. True
    /// when anything is shown.
    pub fn begin_again(&mut self) -> bool {
        if self.holding() {
            self.show_held();
        }
        if self.alt_screen() {
            self.term.swap_alt();
        }
        let mut new = Term::new(Self::config(&self.options), &self.size, Proxy(self.queue.clone()));
        std::mem::swap(new.grid_mut(), self.term.grid_mut());
        new.selection = self.term.selection.take();
        let was = std::mem::take(&mut new.grid_mut().cursor).point.line.0;
        new.grid_mut().saved_cursor = Default::default();
        self.term = new;
        self.parser = Processor::new();
        self.forget_marks();
        let rows = self.size.rows as i32;
        let last = (0..rows).rev().find(|l| !self.line_text(Line(*l)).is_empty());
        let next = last.map_or(0, |l| l + 1).max(was);
        self.term.goto(next, 0);
        if next == rows {
            self.term.linefeed();
        }
        self.settle();
        self.force_full = true;
        last.is_some() || self.history() > 0
    }

    pub fn mode(&self) -> TermMode {
        *self.term.mode()
    }
    pub fn alt_screen(&self) -> bool {
        self.mode().contains(TermMode::ALT_SCREEN)
    }
    pub fn bracketed_paste(&self) -> bool {
        self.mode().contains(TermMode::BRACKETED_PASTE)
    }
    pub fn wants_mouse(&self) -> bool {
        self.mode().intersects(TermMode::MOUSE_MODE)
    }
    /// The mouse report a program asked for; nothing when it asked for none. Past the last row or column, as on the
    /// row kept free, the pointer is reported on that one: a program knows no others.
    pub fn mouse(&self, m: input::Mouse, col: usize, row: usize, mods: input::Mods) -> Vec<u8> {
        let (col, row) = (col.min(self.size.cols - 1), row.min(self.size.rows - 1));
        input::encode_mouse(m, col, row, mods, self.mode())
    }

    fn bottom_right(&self) -> Point {
        Point::new(Line(self.size.rows as i32 - 1), Column(self.size.cols - 1))
    }

    /// The last `lines` lines of text, scrollback included, without trailing blanks.
    pub fn tail_text(&self, lines: usize) -> String {
        let oldest = self.oldest().0;
        let mut top = (self.size.rows as i64 - lines as i64).max(i64::from(oldest)) as i32;
        // From where the first line really begins: a row that only continues one would show a secret's end
        // without the name before it, which is what tells it is one.
        let mut back = 0;
        while top > oldest && back < 64 && self.wraps(Line(top - 1)) {
            top -= 1;
            back += 1;
        }
        let mut s = self.text_between(Point::new(Line(top), Column(0)), self.bottom_right());
        // Cut where it is, rather than copied: what a server printed may hold a secret.
        s.truncate(s.trim_end().len());
        s
    }
    pub fn all_text(&self) -> String {
        self.tail_text(self.history() + self.size.rows)
    }
    /// The text of one visible row.
    pub fn row_text(&self, row: usize) -> String {
        self.line_text(Line(row.min(self.size.rows - 1) as i32 - self.offset() as i32))
    }
    /// The text of the line the cursor is on, wherever the view is scrolled to.
    pub fn cursor_text(&self) -> String {
        self.line_text(self.term.grid().cursor.point.line)
    }
    /// The same with the rows before it that it wraps over: in a narrow window a question takes several.
    pub fn question_text(&self) -> String {
        let end = self.term.grid().cursor.point.line;
        let oldest = self.oldest();
        let mut start = end;
        while start > oldest && (end - start).0 < 64 && self.wraps(start - 1) {
            start -= 1;
        }
        let mut s = String::new();
        while start <= end {
            self.push_row(start, &mut s);
            start += 1;
        }
        s.truncate(s.trim_end().len());
        s
    }
    /// The line typed at. A row that is full runs on into the next one, also where it isn't marked as wrapped: some
    /// line editors break a long line themselves.
    pub fn cursor_line(&self) -> CursorLine {
        let cursor = self.term.grid().cursor.point;
        let (line, col) = (cursor.line, cursor.column.0.min(self.size.cols));
        let mut l = self.start_where(line, |row| self.wraps(row) || !self.filled(row));
        let (mut before, mut after) = (String::new(), String::new());
        while l < line {
            self.push_row(l, &mut before);
            l += 1;
        }
        let row = before.len();
        self.push_cells(line, 0..col, &mut before);
        self.push_cells(line, col..self.size.cols, &mut after);
        CursorLine { before, row, after }
    }
    fn line_text(&self, line: Line) -> String {
        let mut s = String::with_capacity(self.size.cols);
        self.push_row(line, &mut s);
        s.truncate(s.trim_end().len());
        s
    }
    /// A row's characters, one for each cell a character starts in (as the renderer counts them).
    fn push_row(&self, line: Line, s: &mut String) {
        self.push_cells(line, 0..self.size.cols, s);
    }
    /// The same of some of its columns.
    fn push_cells(&self, line: Line, cols: Range<usize>, s: &mut String) {
        let r = self.row(line);
        for c in cols {
            let cell = &r[Column(c)];
            if !cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                s.push(cell.c);
            }
        }
    }
    /// Whether a visible row's text goes on in the row below it.
    pub fn goes_on(&self, row: usize) -> bool {
        self.wraps(Line(row as i32 - self.offset() as i32))
    }
    /// The whole line a visible row is part of, the rows it wraps over included, for highlighting a word cut by
    /// the edge of the window: where the line starts (as a row number, which may be above the view), its text,
    /// and how many characters into it the row begins. Reads at most `most` bytes, and a few rows up.
    pub fn wrapped_row_text(&self, row: usize, most: usize) -> (i32, String, usize) {
        let rows = self.size.rows;
        let line = Line(row.min(rows - 1) as i32 - self.offset() as i32);
        let oldest = self.oldest();
        let mut start = line;
        for _ in 0..(most / self.size.cols.max(1) + 1) {
            if start <= oldest || !self.wraps(start - 1) {
                break;
            }
            start -= 1;
        }
        let mut text = String::with_capacity(self.size.cols * 2);
        let mut at = 0;
        let mut l = start;
        loop {
            if l == line {
                at = text.chars().count();
            }
            self.push_row(l, &mut text);
            let last = Line(rows as i32 - 1);
            if !self.wraps(l) || l >= last || (l >= line && text.len() > most) {
                break;
            }
            l += 1;
        }
        text.truncate(text.trim_end().len());
        (start.0, text, at)
    }
    /// Cursor column and row on the screen.
    pub fn cursor(&self) -> (usize, usize) {
        let p = self.term.grid().cursor.point;
        (p.column.0, p.line.0.max(0) as usize)
    }

    /// Look for text (a plain phrase, or a pattern when `regex`). Returns how many matches there are.
    pub fn search(&mut self, text: &str, regex: bool, case_sensitive: bool) -> crate::Result<usize> {
        self.search_clear();
        if text.is_empty() {
            return Ok(0);
        }
        let mut p = if regex { text.to_string() } else { regex::escape(text) };
        if !case_sensitive {
            p = format!("(?i){p}");
        }
        let mut rx = RegexSearch::new(&p).map_err(|e| crate::Error::Invalid(e.to_string()))?;
        let mut found = Vec::new();
        // A block without the longest plain piece of a phrase can't hold the phrase. Letter case is left out of
        // it, and so is anything a cell may hold in another way than a block's text: blanks and wide characters.
        let piece = text.split(|c: char| !c.is_ascii_graphic()).max_by_key(|p| p.len()).unwrap_or_default();
        let piece = (!regex && !piece.is_empty())
            .then(|| regex::Regex::new(&format!("(?i){}", regex::escape(piece))).ok())
            .flatten();
        let wanted = |b: &archive::Block| piece.as_ref().is_none_or(|p| b.may_hold(p));
        self.archived_where(self.oldest().0, self.grid_top() - 1, wanted, |sheet, at, from, to| {
            let start = Point::new(Line(from), Column(0));
            let end = Point::new(Line(to), Column(self.size.cols - 1));
            let before = found.len();
            find_all(&sheet.term, &mut rx, start, end, &mut found);
            for m in found.iter_mut().skip(before) {
                m.0.line += at;
                m.1.line += at;
            }
            found.len() < MAX_MATCHES
        });
        let start = Point::new(Line(self.grid_top()), Column(0));
        find_all(&self.term, &mut rx, start, self.bottom_right(), &mut found);
        self.matches = found;
        Ok(self.matches.len())
    }
    /// Move to the next match (older when `back`). Returns its number, counted from 1.
    pub fn search_step(&mut self, back: bool) -> Option<usize> {
        if self.matches.is_empty() {
            return None;
        }
        let n = self.matches.len();
        let cur = self.focus.and_then(|f| self.matches.iter().position(|m| *m == f));
        let i = match (cur, back) {
            (None, _) => n - 1,
            (Some(i), true) => (i + n - 1) % n,
            (Some(i), false) => (i + 1) % n,
        };
        let m = *self.matches.get(i)?;
        self.focus = Some(m);
        let (line, offset) = (m.0.line.0, self.offset() as i32);
        let rows = self.size.rows as i32;
        if line < -offset {
            self.scroll_to_offset(line.unsigned_abs() as usize);
        } else if line >= rows - offset {
            self.scroll_to_offset((rows - 1 - line).max(0) as usize);
        }
        self.force_full = true;
        Some(i + 1)
    }
    pub fn search_clear(&mut self) {
        self.matches.clear();
        self.focus = None;
        self.force_full = true;
    }

    /// The link at a cell: one the program marked (OSC 8), or an address in the text.
    pub fn link_at(&self, col: usize, row: usize) -> Option<Link> {
        // The row kept free under the screen has none.
        if row >= self.size.rows {
            return None;
        }
        let p = self.at(col, row);
        let line = self.row(p.line);
        if let Some(h) = line[p.column].hyperlink() {
            let uri = h.uri().to_string();
            // Only what can be seen of this link counts: the address could be hidden beside it.
            let shown: String = line
                .into_iter()
                .filter(|c| c.hyperlink().is_some_and(|x| x.uri() == uri))
                .filter(|c| !c.flags.contains(Flags::HIDDEN) && c.fg != c.bg)
                .map(|c| c.c)
                .collect();
            // Letters of one look only: some of them could be as good as invisible.
            let mut looks = line
                .into_iter()
                .filter(|c| c.hyperlink().is_some_and(|x| x.uri() == uri) && c.c != ' ')
                .map(|c| (c.fg, c.bg, c.flags.contains(Flags::DIM)));
            let first = looks.next();
            let even = looks.all(|l| Some(l) == first);
            return Some(Link { disguised: !even || shown.trim() != uri, target: uri });
        }
        find_links(&self.row_text(row))
            .into_iter()
            .find(|(r, _)| r.contains(&col))
            .map(|(_, t)| Link { target: t, disguised: false })
    }

    /// The rows of the view that changed since the last call; `None` means all of them.
    fn take_damage(&mut self) -> Option<Vec<usize>> {
        let full = std::mem::take(&mut self.force_full);
        let rows = match self.term.damage() {
            TermDamage::Full => None,
            TermDamage::Partial(it) => Some(it.filter(|d| d.is_damaged()).map(|d| d.line).collect()),
        };
        self.term.reset_damage();
        if full || self.offset() > self.term.grid().display_offset() { None } else { rows }
    }
    pub fn mark_all_changed(&mut self) {
        self.force_full = true;
    }
}

/// The most matches a search keeps.
const MAX_MATCHES: usize = 10_000;

fn find_all<T>(
    term: &Term<T>,
    rx: &mut RegexSearch,
    mut from: Point,
    end: Point,
    found: &mut Vec<(Point, Point)>,
) {
    while found.len() < MAX_MATCHES {
        let Some(m) = term.regex_search_right(rx, from, end) else { break };
        let (s, e) = (*m.start(), *m.end());
        found.push((s, e));
        let next = if e.column.0 + 1 < term.columns() {
            Point::new(e.line, Column(e.column.0 + 1))
        } else {
            Point::new(e.line + 1, Column(0))
        };
        if next > end || next <= from {
            break;
        }
        from = next;
    }
}

/// Addresses in a line of text, with the columns they cover.
pub fn find_links(line: &str) -> Vec<(std::ops::Range<usize>, String)> {
    let mut out: Vec<(std::ops::Range<usize>, String)> = Vec::new();
    // Only what the system may be asked to open.
    for scheme in ["https://", "http://", "ftp://", "mailto:"] {
        let mut from = 0;
        while let Some(i) = line.get(from..).and_then(|s| s.find(scheme)) {
            let start = from + i;
            let rest = line.get(start..).unwrap_or("");
            let mut len =
                rest.find(|c: char| c.is_whitespace() || "<>\"'`{}|^".contains(c)).unwrap_or(rest.len());
            // Closing punctuation belongs to the sentence, not the address.
            while let Some(c) = rest.get(..len).and_then(|s| s.chars().last()) {
                let body = rest.get(..len).unwrap_or("");
                let unbalanced = (c == ')' && body.matches('(').count() < body.matches(')').count())
                    || (c == ']' && body.matches('[').count() < body.matches(']').count());
                if !(".,;:!?".contains(c) || unbalanced) {
                    break;
                }
                len -= c.len_utf8();
            }
            if len > scheme.len() {
                let url = rest.get(..len).unwrap_or("").to_string();
                let col = line.get(..start).map_or(0, |s| s.chars().count());
                out.push((col..col + url.chars().count(), url));
            }
            from = start + len.max(scheme.len());
        }
    }
    out.sort_by_key(|(r, _)| r.start);
    out.dedup_by(|b, a| a.0.contains(&b.0.start));
    out
}

#[cfg(test)]
mod archive_tests;
#[cfg(test)]
mod fixtures_tests;

#[cfg(test)]
mod tests {
    use super::*;
    fn t(s: &str) -> Terminal {
        let mut t = Terminal::new(40, 5, TermOptions::default());
        t.feed(s.as_bytes());
        t
    }
    #[test]
    fn zsh_marks_where_typing_starts_only_once_it_has_drawn_the_line() {
        for (shown, late) in [
            ("<A;cl=m;aid=17>$ <B>", false),
            ("<A;cl=m;aid=zB4cD2A>\r<P;k=i>$ <B>", true),
            // Also behind the marks that a person has in the prompt.
            ("<A;cl=m;aid=zB4cD2A>\r<P;k=i><A>$ <B>rm x<B>", true),
        ] {
            assert_eq!(t(&marks(shown)).input_area().unwrap().marked_late, late, "{shown:?}");
        }
    }
    #[test]
    fn shell_marks_say_where_typing_starts() {
        // The prompt and the B mark come in one batch: the mark is read where the cursor was when it came.
        let mut x = t("out\r\n\x1b]133;A\x07me@h:~$ \x1b]133;B\x07git st");
        assert_eq!(x.shell_mark(), &ShellMark::Input { prompt: "me@h:~$ ".into() });
        let a = x.input_area().unwrap_or_default();
        assert_eq!(a.before, "me@h:~$ git st");
        assert_eq!(a.input_at, Some(8));
        assert!(a.after_blank && a.below_blank);
        assert_eq!((a.row, a.col), (1, 14));
        assert_eq!(x.lines_above(5), vec!["out".to_string()]);
        // Something right of the cursor (a shell's own suggestion), and under it (a completion menu).
        x.feed(b"atus\x1b[s more\x1b[u");
        assert!(!x.input_area().unwrap_or_default().after_blank);
        x.feed(b"\x1b[K\r\n\r\nmenu\x1b[2A\x1b[19G");
        let a = x.input_area().unwrap_or_default();
        assert!(a.after_blank && !a.below_blank);
        // A command runs, then ends: no longer typing.
        x.feed(b"\x1b]133;C\x07");
        assert_eq!(x.shell_mark(), &ShellMark::Running);
        x.feed(b"\x1b]133;D;0\x07");
        assert_eq!(x.shell_mark(), &ShellMark::Done);
        // A line that no longer starts with the prompt has no typing start.
        x.feed(b"\x1b]133;B\x07\r\nother");
        assert_eq!(x.input_area().unwrap_or_default().input_at, None);
        // Nothing is read on the alternate screen; a reset forgets the mark.
        x.feed(b"\x1b[?1049h");
        assert!(x.input_area().is_none());
        x.reset();
        assert_eq!(x.shell_mark(), &ShellMark::None);
        // In an update that is held back until it is whole, the cursor is after the prompt too.
        x.feed(b"\x1b[?2026h\x1b]133;A\x07me@h:~$ \x1b]133;B\x07");
        assert_eq!(x.input_area().unwrap_or_default().at_mark(), Some(("me@h:~$ ", "")));
    }

    #[test]
    fn only_its_own_mark_ends_a_command() {
        // A command of Fish's own marks what it asks as Fish marks its prompt.
        let prompt = ShellMark::Prompt { clicks: false };
        let mut x = t("\x1b]133;A\x07~> read\r\n\x1b]133;C\x07\x1b]133;A\x07Name> ");
        assert_eq!((x.shell_mark(), x.in_command()), (&prompt, true));
        x.feed(b"ana\r\n\x1b]133;D;0\x07\x1b]133;A\x07~> ");
        assert_eq!((x.shell_mark(), x.in_command()), (&prompt, false));
        let begins_again = |x: &mut Terminal| assert!(x.begin_again());
        for over in [Terminal::reset, begins_again] {
            x.feed(b"\x1b]133;C\x07$ ");
            over(&mut x);
            assert_eq!((x.shell_mark(), x.in_command()), (&ShellMark::None, false));
        }
    }

    /// Text with shell marks (OSC 133) written as `<A>`.
    fn marks(s: &str) -> String {
        s.replace('<', "\x1b]133;").replace('>', "\x07")
    }

    #[test]
    fn the_mark_of_a_prompt_says_whether_the_shell_takes_clicks_there() {
        for (shown, clicks) in [
            // Fish 4.0, and from 4.1 on.
            ("<A;special_key=1>~> ", true),
            ("<A;click_events=1>~> ", true),
            ("<P;k=i;click_events=1>~> ", true),
            ("<A>~> ", false),
            ("<A;aid=1;click_events=0>~> ", false),
            // The last one counts, but not that of a right prompt.
            ("<A;click_events=1>~> \r\n<A>~> ", false),
            ("<A>~> \r\n<A;click_events=1>~> ", true),
            ("<A;click_events=1>~> <P;k=r>web", true),
            ("<A;click_events=1>\r<P;k=s>~> ", false),
        ] {
            assert_eq!(t(&marks(shown)).shell_mark(), &ShellMark::Prompt { clicks }, "{shown:?}");
        }
    }

    #[test]
    fn a_further_line_of_a_command_is_known_by_the_marks_whatever_its_prompt() {
        let goes_on = |x: &Terminal| x.input_area().unwrap_or_default().goes_on;
        let feed = |x: &mut Terminal, s: &str| x.feed(marks(s).as_bytes());
        for (first, further) in [
            // The scripts of WezTerm and of iTerm2, and of kitty, which marks no end.
            ("<A;cl=m;aid=1><P;k=i>$ <B>", "\r\n<P;k=s>$ <B>"),
            ("<A>$ <B>", "\r\n<A;k=s>$ <B>"),
            ("<A>$ ", "\r\n<A;k=s>$ "),
            ("<A;k=i>$ <B>", "\r\n<P;cl=m;k=c>$ <B>"),
            // Zsh marks the start of each first, from version 5.10 on.
            (
                "<A;cl=m;aid=1>\r\x1b[0m\x1b[J<P;k=i>$ \x1b[K<B>",
                "\r\n<A;cl=m;aid=1>\r\x1b[0m\x1b[J<P;k=s>$ \x1b[K<B>",
            ),
            // The same with marks that a person has in both prompts.
            ("<A>\r<P;k=i><A>$ <B>", "\r\n<A>\r<P;k=s><A>$ <B>"),
            // Nushell goes there without a line break. Here its prompt takes two lines.
            ("<A;k=i;click_events=1>$ <B>", "\x1b[1B\x1b[1G<A;k=s>one\r\n<A;k=s>$ <B>"),
            // It isn't marked, and nothing else tells it from the first.
            ("<A>$ <B>", "\r\n$ "),
            ("<A>$ <B>", "\n\r\x1b[1m$ "),
            // Of its two prompts only the right one is, with an end of its own. So is that of the first.
            ("<A>$ <B>\x1b[30C<P;k=r>web<B>\x1b[33D", "\r\n$ \x1b[30C<P;k=r>web<B>\x1b[33D"),
            // PowerShell on Windows puts the cursor back on the line whenever it shows what is typed there, in the top
            // row too.
            ("<A>$ <B>", "\x1b[1;3Hif a\r\n$ "),
            // This puts the cursor nowhere.
            ("<A>$ <B>", "\x1b[?1H\r\n$ "),
            // The first one takes two lines, each marked.
            ("<A>one\r\n<P;k=s>$ <B>", "\r\n<P;k=s>$ <B>"),
            ("<A>one\r\n<A;k=s>$ ", "\r\n<A;k=s>$ "),
            // Windows' console shows its whole screen again before the Enter is answered.
            ("<A>$ ", "\x1b[Hout\r\n$ if a\r\n<P;k=s>$ "),
            // Only its start is marked, or both are before it.
            ("<A>$ ", "\r\n$ "),
            ("<A>one\r\n$ ", "\r\n$ "),
            ("<A><B>one\r\n$ ", "\r\n$ "),
        ] {
            // Where the end isn't marked, only the Enter before it tells.
            let enter = |x: &mut Terminal| {
                if !first.contains("$ <B>") {
                    x.after_enter();
                }
            };
            let mut x = t(&marks(&format!("out\r\n{first}")));
            assert!(!goes_on(&x), "{first:?}");
            feed(&mut x, "if a");
            assert!(!goes_on(&x), "{first:?}");
            for _ in 0..2 {
                enter(&mut x);
                feed(&mut x, further);
                let a = x.input_area().unwrap_or_default();
                assert_eq!((a.before.as_str(), a.goes_on), ("$ ", true), "{further:?}");
                feed(&mut x, "b");
                assert!(goes_on(&x), "{further:?}");
            }
            // The command runs or is given up.
            for next in ["\r\n<C>", "$ ", "\r\n<D;0>", "$ ", "\r\n", first] {
                feed(&mut x, next);
                assert!(!goes_on(&x), "{further:?} {next:?}");
            }
            for over in [Terminal::reset, |x: &mut Terminal| assert!(x.begin_again())] {
                feed(&mut x, first);
                enter(&mut x);
                feed(&mut x, further);
                assert!(goes_on(&x), "{further:?}");
                over(&mut x);
                feed(&mut x, "$ ");
                assert!(!goes_on(&x));
            }
        }
        // Windows' console shows its whole screen again, once the window has another size: first it goes to its top.
        let again = "\x1b[?25l\x1b[Hone\x1b[K\r\n$ \x1b[K\r\n\x1b[K\r\n\x1b[K\x1b[2;3H\x1b[?25h";
        let mut x = t(&marks("<A>$ <B>"));
        feed(&mut x, again);
        let a = x.input_area().unwrap_or_default();
        assert_eq!((a.at_mark(), a.goes_on), (Some(("$ ", "")), false));
        // The command goes on after that. Then it does so on a screen that is shown again, too.
        x.after_enter();
        for more in ["if a\r\n$ ", again] {
            feed(&mut x, more);
            x.after_enter();
            assert!(goes_on(&x), "{more:?}");
        }
        // PowerShell on Linux and macOS puts the cursor on the next row without one: there the Enter tells, or that row
        // if it was sent before the prompt was shown.
        for sent_before in [false, true] {
            let mut x = t(&marks("<A>$ <B>if a"));
            if !sent_before {
                x.after_enter();
            }
            feed(&mut x, "\x1b[2;1H$ ");
            assert!(goes_on(&x), "{sent_before}");
            x.after_enter();
            feed(&mut x, "\x1b[3;1H<A>$ <B>");
            assert!(!goes_on(&x), "{sent_before}");
        }
        // Its next prompt comes the same way, though only the start may be marked.
        let mut x = t(&marks("<A>$ "));
        x.after_enter();
        feed(&mut x, "\x1b[2;1H<A>$ ");
        assert!(!goes_on(&x));
        // What is typed may take more rows by itself. Both marks come before a prompt that takes two lines.
        for shown in [&*format!("<A>$ <B>{}", "a".repeat(50)), "<A><B>one\r\n$ "] {
            assert!(!goes_on(&t(&marks(shown))), "{shown:?}");
        }
    }

    #[test]
    fn a_prompt_that_is_shown_again_stays_what_it_was() {
        let goes_on = |x: &Terminal| x.input_area().unwrap_or_default().goes_on;
        let feed = |x: &mut Terminal, s: &str| x.feed(marks(s).as_bytes());
        // For a new size of the window Bash shows only the last line of its prompt again, which Ghostty's script marks
        // like one for a further line of a command.
        let (first, again) = ("<A>one\r\n<P;k=s>$ <B>", "\r\x1b[K\r<P;k=s>$ <B>");
        let mut x = t(&marks(first));
        // Windows' console shows its whole screen again before that.
        for console in ["", "\x1b[?25l\x1b[Hone\x1b[K\r\n$ \x1b[K\r\n\x1b[K\x1b[2;3H\x1b[?25h"] {
            feed(&mut x, console);
            feed(&mut x, again);
            assert!(!goes_on(&x), "{console:?}");
        }
        // A higher window has room for lines from before, and the prompt goes down with them.
        let mut x = t(&marks(&format!("{}{first}", "out\r\n".repeat(9))));
        x.resize(40, 9);
        assert!(!goes_on(&x));
        // After Enter it is another one, also where the cursor goes down without a line break.
        x.after_enter();
        for shown in ["if a\x1b[1B\x1b[1G<P;k=s>$ <B>", again] {
            feed(&mut x, shown);
            assert!(goes_on(&x), "{shown:?}");
        }
        // And so it is after a line break, if Enter was sent before the first one was shown.
        feed(&mut x, &format!("\r\n<D>{first}"));
        assert!(!goes_on(&x));
        for shown in ["if a\r\n<P;k=s>$ <B>", again] {
            feed(&mut x, shown);
            assert!(goes_on(&x), "{shown:?}");
        }
        // Zsh marks neither the start nor the end when it shows one again.
        for (shown, again, further) in [
            ("<A>\r<P;k=i>$ <B>", "\r\x1b[J<P;k=i>$ ", false),
            ("<A>\r<P;k=i>$ <B>if a\r\n<A>\r<P;k=s>$ <B>", "\r\x1b[J<P;k=s>$ ", true),
            (first, "\r\x1b[J<P;k=s>$ ", false),
        ] {
            let mut x = t(&marks(shown));
            for _ in 0..3 {
                assert_eq!(goes_on(&x), further, "{shown:?}");
                feed(&mut x, again);
            }
        }
        // Where no end is marked only the Enter tells, and a shell may show its prompt again before it answers that.
        let (one, two) = ("<A>$ ", "<A>one\r\n<A;k=s>$ ");
        let (one_again, two_again) = (format!("\r\x1b[J{one}"), format!("\r\x1b[1A\x1b[J{two}"));
        for (first, again) in [(one, one_again.repeat(2)), (two, two_again)] {
            let mut x = t(&marks(&format!("out\r\n{first}")));
            x.after_enter();
            feed(&mut x, &format!("{again}if a\r\n<A;k=s>$ "));
            assert!(goes_on(&x), "{first:?}");
            // The command is given up.
            feed(&mut x, &format!("^C\r\n{first}"));
            assert!(!goes_on(&x), "{first:?}");
        }
        // What a session shows first counts as the answer to an Enter, and a command may show nothing (`read -s`).
        for before in ["", "<A>$ read -s a\r\n<C>"] {
            let mut x = t(&marks(before));
            x.after_enter();
            feed(&mut x, two);
            assert!(!goes_on(&x), "{before:?}");
        }
    }

    /// PowerShell on Linux and macOS goes there without a line break: only the lower row tells it if Enter was sent
    /// before the prompt was shown.
    #[test]
    fn a_further_line_stays_one_when_the_screen_gets_another_size() {
        let goes_on = |x: &Terminal| x.input_area().unwrap_or_default().goes_on;
        // In the middle of the screen, under lines that a higher one has room for.
        let prompt = marks(&format!("{}\x1b[3;1H\x1b[J<A>$ <B>if a", "out\r\n".repeat(9)));
        // The last leaves room for three letters in a row.
        for (cols, rows) in [(40, 9), (40, 4), (3, 5)] {
            // Before that line is shown, or after.
            for before in [true, false] {
                let mut x = t(&prompt);
                if before {
                    x.resize(cols, rows);
                    assert!(!goes_on(&x), "{cols} {rows}");
                }
                x.feed(b"\x1b[1E$ ");
                if !before {
                    assert!(goes_on(&x));
                    x.resize(cols, rows);
                }
                assert!(goes_on(&x), "{cols} {rows} {before}");
                x.feed(marks("^C\r\n<A>$ <B>").as_bytes());
                assert!(!goes_on(&x), "{cols} {rows} {before}");
            }
        }
        // The cursor of a full-screen program says nothing of it.
        let mut x = t(&prompt);
        x.feed(b"\x1b[?1049h\x1b[5;1H");
        x.resize(40, 9);
        x.feed(b"\x1b[?1049l");
        assert!(!goes_on(&x));
    }

    #[test]
    fn a_right_prompt_with_marks_of_its_own_leaves_those_of_the_prompt() {
        for shown in [
            // iTerm2's script for Zsh, which shows it once typing can start.
            "<A>web$ <B>\x1b[36G<P;k=r>~/s<B>\x1b[6G",
            "<A>web$ <B>\x1b[36G<A;k=r>~/s\x1b[6G",
            // Nushell shows it first, and marks where typing starts after it.
            "<A;k=i>web$ \x1b[36G<P;k=r>~/s\x1b[6G<B>",
        ] {
            let mut x = t(&marks(shown));
            let at_mark = |x: &Terminal| {
                let a = x.input_area().unwrap_or_default();
                a.at_mark().map(|(prompt, typed)| (prompt.to_string(), typed.to_string()))
            };
            assert_eq!(at_mark(&x), Some(("web$ ".into(), String::new())), "{shown:?}");
            x.feed(b"ls");
            assert_eq!(at_mark(&x), Some(("web$ ".into(), "ls".into())), "{shown:?}");
            x.feed(marks("\r\n<C>").as_bytes());
            assert_eq!(x.shell_mark(), &ShellMark::Running, "{shown:?}");
            // The next prompt has its own end, with a right prompt and without.
            for (next, prompt) in [(shown, "web$ "), ("<A>db$ <B>", "db$ ")] {
                x.feed(marks(&format!("<D>\r\n{next}")).as_bytes());
                assert_eq!(at_mark(&x), Some((prompt.into(), String::new())), "{shown:?}");
            }
            // And so has one after a session that ended in a right prompt.
            x.feed(marks("<P;k=r>").as_bytes());
            x.reset();
            x.feed(marks("$ <B>").as_bytes());
            assert_eq!(at_mark(&x), Some(("$ ".into(), String::new())), "{shown:?}");
        }
    }

    #[test]
    fn what_a_shell_shows_before_and_after_its_prompt_is_not_part_of_it() {
        let whole = |x: &Terminal| x.input_area().unwrap_or_default().before;
        let before = |x: &Terminal| whole(x)[x.input_area().unwrap_or_default().filled..].to_string();
        // Output without an end of line: a mark, and blanks up to the edge, so the prompt starts on the next row.
        let zsh = |mark: &str| format!("\x1b[1m\x1b[7m{mark}\x1b[27m\x1b[1m\x1b[0m");
        for (output, mark, own) in [
            (14, zsh("%"), "web% "),
            (14, zsh("#"), "web# "),
            (38, zsh("%"), "web% "),
            (39, zsh("%"), "web% "),
            (14, "\x1b[2m\u{23ce}\x1b[m".into(), "~> "),
        ] {
            let mut x = t(&format!("{}{mark}{}\r \r{own}", "x".repeat(output), " ".repeat(39)));
            assert_eq!(before(&x), own, "{output} {mark:?}");
            // What is typed wraps as ever.
            let long = "x".repeat(60);
            x.feed(long.as_bytes());
            assert_eq!(before(&x), format!("{own}{long}"));
        }
        // The window gets narrower than the row of a right prompt, and the shell shows its prompt again.
        let mut x = t("web% \x1b[36G~/src\x1b[6G");
        x.resize(30, 5);
        x.feed(b"\r\x1b[Jweb% \x1b[26G~/src\x1b[6G");
        assert_eq!(before(&x), "web% ");
        // A row that typed text fills is part of it, whatever is at the edge.
        let x39 = "x".repeat(39);
        for typed in [
            format!("{x39}%yz"),
            format!("{x39}#yz"),
            format!("{x39} yz"),
            format!("{x39}\u{65e5}yz"),
            format!("{} \u{65e5}yz", "x".repeat(38)),
        ] {
            assert_eq!(before(&t(&typed)), typed);
        }
        assert_eq!(before(&t(&format!("{x39}\x1b[7mx\x1b[myz"))), format!("{x39}xyz"));
        // Nothing tells such a row from one where blanks were typed at the edge, so it is still there.
        let typed = format!("web% {}  y", "x".repeat(33));
        assert_eq!((whole(&t(&typed)), before(&t(&typed))), (typed, "y".into()));
        let after = |shown: &str| {
            let a = t(&format!("web% \x1b7{shown}\x1b8")).input_area().unwrap_or_default();
            (a.after_blank, a.after_at_edge && a.below_blank)
        };
        assert_eq!(after(""), (true, false));
        // Its right prompt leaves the last column free; Fish's doesn't. Some end in coloured blanks or a wide letter.
        for right in ["\x1b[35G~/src", "\x1b[36G~/src", "\x1b[33G~/src\x1b[44m  \x1b[m", "\x1b[36G~/\u{65e5}"]
        {
            assert_eq!(after(right), (false, true), "{right}");
        }
        // A suggestion right after the cursor or one blank on, up to the edge, text that ends before the edge or goes
        // on below, and text at the edge of the row that the line goes on in.
        let next_row = format!("{}\x1b[35G~/src", " ".repeat(36));
        for other in [
            "ls -l /srv/files/of/ana/and/others/",
            " ls -l /srv/files/of/ana/and/others",
            "\x1b[20Glater",
            "\x1b[35G~/src and more",
            &next_row,
        ] {
            assert_eq!(after(other), (false, false), "{other}");
        }
    }

    #[test]
    fn a_line_after_a_backslash_is_known() {
        let x39 = "x".repeat(39);
        for (shown, is) in [
            ("$ rm x \\\r\n> ".to_string(), true),
            // Before a right prompt, however near that is, but not in the line itself.
            (format!("$ rm \\{}web \r\n> ", " ".repeat(30)), true),
            (format!("$ rm {}\\ web \r\n> ", "x".repeat(29)), true),
            (format!("$ 日 \\{}日 \r\n> ", " ".repeat(30)), true),
            ("$ rm a\\  b\r\n> ".into(), false),
            (format!("$ rm a\\b{}web \r\n> ", " ".repeat(28)), false),
            (format!("$ rm a\\ b{}web \r\n$ ", " ".repeat(27)), false),
            (format!("$ cd /'{}'\\ 'b/' web \r\n$ ", "x".repeat(21)), false),
            // In a further row of the line above, at the end of a full one as Zsh leaves it, and before a line that
            // takes several.
            (format!("$ {x39} \\\r\n> "), true),
            (format!("$ {}\\ \r\r\n> ", "x".repeat(37)), true),
            (format!("$ {}y \r\r\n> ", "x".repeat(37)), false),
            (format!("$ rm x \\\r\n> {x39} y"), true),
            // Not in the line itself, nor in one further up.
            ("$ rm x\r\n> \\".into(), false),
            ("$ rm x \\\r\n> y\r\n$ ".into(), false),
            (format!("$ {x39}\\y"), false),
            ("$ a\\b\r\n$ ".into(), false),
            ("$ ".into(), false),
        ] {
            assert_eq!(t(&shown).input_area().unwrap().after_backslash, is, "{shown:?}");
        }
        // It may be out of the window, but not gone.
        let mut x = t("$ rm x \\\r\n> ");
        x.resize(40, 1);
        assert!(x.input_area().unwrap().after_backslash);
        // Nothing is above the oldest line, also where some of its own rows are compacted already.
        let mut x = t(&format!("{x39}\\{}", "x".repeat(40 * (LONGEST + 100))));
        while x.compact(20) {}
        assert!(!x.archive.is_empty() && !x.input_area().unwrap().after_backslash);
    }

    #[test]
    fn the_line_above_is_told_by_its_first_row() {
        let long = format!("└> echo '{}", "x".repeat(39));
        for (shown, above) in [
            ("└> echo 'a\r\n└> ".to_string(), "└> echo 'a"),
            // Either line may take more rows.
            (format!("{long}\r\n└> "), &long[..42]),
            (format!("$ a\r\n{long}"), "$ a"),
            ("└> true\r\n┌ web\r\n└> ".into(), "┌ web"),
            ("$ a\r\n\r\n$ ".into(), ""),
            ("└> ".into(), ""),
        ] {
            assert_eq!(t(&shown).input_area().unwrap().above, above, "{shown:?}");
        }
    }

    #[test]
    fn the_line_typed_at_goes_on_from_rows_that_are_full() {
        let x39 = "x".repeat(39);
        for (above, joined) in [
            // Marked as wrapped, broken by a line editor, and the same where a blank or a wide letter was next.
            (format!("{x39}yz"), format!("{x39}yz")),
            (format!("{}   yz", "x".repeat(37)), format!("{}   yz", "x".repeat(37))),
            (format!("{x39}y\r\nz"), format!("{x39}yz")),
            (format!("{x39}\r\nz"), format!("{x39} z")),
            (format!("{x39}\u{65e5}z"), format!("{x39}\u{65e5}z")),
            // Far more rows than the screen has.
            ("x".repeat(4000), "x".repeat(4000)),
            // A line that ends before the edge.
            (format!("{}\r\nz", "x".repeat(38)), "z".into()),
        ] {
            let x = t(&format!("one\r\n{above} & more\x1b[7D"));
            let line = x.cursor_line();
            let row = format!("{}{}", &line.before[line.row..], line.after);
            assert_eq!(row.trim_end(), x.cursor_text(), "{above:?}");
            assert_eq!((line.before, line.after.trim_end()), (joined, " & more"), "{above:?}");
        }
    }

    /// A session can end anywhere, and the next one starts on the same screen.
    #[test]
    fn a_session_that_begins_again_finds_a_new_terminal_under_what_is_shown() {
        // As a shell draws it: a prompt, a line typed over the edge, and changed on one of its first rows.
        let next = format!("$ {}\x1b[3A\x1b[9D\x1b[Kq\tq", "0123456789".repeat(19));
        let screen = |x: &Terminal| {
            let g = x.term.grid();
            let rows: Vec<_> = (0..5).map(|l| g[Line(l)].clone()).collect();
            let looks = (x.term.cursor_style(), x.term.colors()[1], x.shell_mark().clone());
            (rows, g.cursor.clone(), g.saved_cursor.clone(), x.mode(), looks)
        };
        let mut new = t("");
        new.feed(next.as_bytes());
        let typed = format!("\x1b]133;A\x07$ \x1b]133;B\x07{}", "x".repeat(45));
        let left: [&[u8]; 20] = [
            // The cursor at the end of that line, in it, and on its first row.
            b"",
            b"\x1b[5D",
            b"\x1b[A",
            // What a program set: no wrapping, part of the screen to scroll and to count in, typing that pushes on.
            b"\x1b[?7l",
            b"\x1b[2;3r",
            b"\x1b[2;3r\x1b[?6h",
            b"\x1b[4h",
            b"\x1b[20h",
            // Its colours and letters, and the cursor's looks.
            b"\x1b[7;41m",
            b"\x1b(0",
            b"\x1b)0\x0e",
            b"\x1b[?25l\x1b[5 q",
            b"\x1b]4;1;#123456\x07\x1b[3g\x1b7",
            // What it wanted to hear of keys, pastes and the mouse.
            b"\x1b[?1h\x1b=\x1b[>1u\x1b[?2004h",
            b"\x1b[?1000h\x1b[?1003h\x1b[?1006h\x1b[?1004h\x1b[?1007l",
            // A screen of its own, and one it was still drawing.
            b"\x1b[?1049h\x1b[Hone\r\ntwo\r\nthree\r\nfour\r\nfive\x1b[>5u",
            b"\x1b[?2026h held",
            // The middle of a sequence, of a title and of a letter.
            b"\x1b[12",
            b"\x1b]2;half a ti",
            b"\xe2\x82",
        ];
        for left in left {
            let mut x = t(&typed);
            x.feed(left);
            let what = String::from_utf8_lossy(left);
            assert!(x.begin_again(), "{what:?}");
            assert_eq!(x.cursor(), (0, 2), "{what:?}");
            x.feed(next.as_bytes());
            assert_eq!(screen(&x), screen(&new), "{what:?}");
            assert!(x.all_text().starts_with("$ xxxxx"), "{what:?}");
            assert!(x.all_text().ends_with(&format!("\n{}", new.all_text())), "{what:?}");
        }
        // What it was still drawing is shown, and what comes next is no part of a message it broke off.
        let mut x = t("\x1b[?2026hlate");
        x.begin_again();
        assert_eq!(x.row_text(0), "late");
        let mut x = t("\x1b]7;file://h/etc");
        x.begin_again();
        x.take_events();
        x.feed(b"\x07");
        assert_eq!(x.take_events(), [TermEvent::Bell]);
        // The first one, on a screen nothing was shown on.
        let mut x = t("");
        assert!(!x.begin_again());
        x.feed(next.as_bytes());
        assert_eq!((screen(&x), x.history()), (screen(&new), new.history()));
    }
    #[test]
    fn a_session_begins_again_on_the_next_row_and_no_further() {
        // After a line that was ended, right there.
        let mut x = t("$ exit\r\nlogout\r\n");
        x.begin_again();
        assert_eq!((x.cursor(), x.history()), ((0, 2), 0));
        // On the last row, what is shown moves up by one.
        let mut x = t("1\r\n2\r\n3\r\n4\r\n$ ls");
        x.begin_again();
        assert_eq!((x.cursor(), x.history(), x.row_text(3)), ((0, 4), 1, "$ ls".into()));
        // But not what is being looked at further back.
        x.feed(b"$ \r\n$ \r\n$ vi");
        x.scroll(2);
        let shown = |x: &Terminal| (0..5).map(|r| x.row_text(r)).collect::<Vec<_>>();
        let before = shown(&x);
        x.begin_again();
        assert_eq!(shown(&x), before);
    }

    #[test]
    fn shows_text_colours_and_moves() {
        let x = t("hi \x1b[31mred\x1b[0m\r\nnext\x1b[1;1HH");
        assert_eq!(x.row_text(0), "Hi red");
        assert_eq!(x.row_text(1), "next");
    }
    #[test]
    fn scrollback_scrolls_searches_and_clears() {
        let mut x = t("");
        for i in 0..200 {
            x.feed(format!("line {i}\r\n").as_bytes());
        }
        assert!(x.history() >= 190);
        assert_eq!(x.search("LINE 1", false, false).unwrap(), 111);
        assert_eq!(x.search_step(true), Some(111));
        for _ in 0..20 {
            x.search_step(true);
        }
        assert!(x.offset() > 0);
        x.scroll_to_bottom();
        assert_eq!(x.offset(), 0);
        assert!(x.tail_text(3).contains("line 199"));
        x.clear_scrollback();
        assert_eq!(x.history(), 0);
    }
    /// Sixty lines of 33 characters, each starting with its number.
    fn numbered(cols: usize) -> Terminal {
        let mut x = Terminal::new(cols, 5, TermOptions::default());
        for i in 0..60 {
            x.feed(format!("L{i:02} {}\r\n", "x".repeat(29)).as_bytes());
        }
        x
    }
    /// Scroll until the top row shows the start of line `n`.
    fn top_at(x: &mut Terminal, n: usize) {
        x.scroll_to_top();
        while !x.row_text(0).starts_with(&format!("L{n:02} ")) {
            assert!(x.offset() > 0, "line {n} never reached the top");
            x.scroll(-1);
        }
    }
    #[test]
    fn at_the_bottom_a_resize_stays_at_the_bottom() {
        for (from, to) in [(40, 20), (20, 40), (40, 25)] {
            let mut x = numbered(from);
            x.resize(to, 7);
            assert_eq!(x.offset(), 0, "{from} to {to}");
            x.resize(from, 4);
            assert_eq!(x.offset(), 0, "{to} back to {from}");
        }
    }
    #[test]
    fn scrolled_up_a_resize_keeps_the_same_text_at_the_top() {
        for (from, to, rows) in [(40, 20, 5), (20, 40, 5), (40, 25, 8), (20, 33, 3)] {
            let mut x = numbered(from);
            top_at(&mut x, 10);
            x.resize(to, rows);
            assert!(x.row_text(0).starts_with("L10 "), "{from} to {to}: {:?}", x.row_text(0));
            assert!(x.offset() > 0);
        }
        // From the middle of a wrapped line, the view stays on that line.
        let mut x = numbered(20);
        top_at(&mut x, 10);
        x.scroll(-1);
        x.resize(15, 5);
        assert_eq!(x.row_text(0), "x".repeat(15));
        assert!(x.row_text(2).starts_with("L11 "), "{:?}", x.row_text(2));
    }
    #[test]
    fn far_back_a_resize_keeps_the_view_in_proportion_without_walking_the_whole_history() {
        let mut x = Terminal::new(40, 5, TermOptions::default());
        for i in 0..30_000 {
            x.feed(format!("line {i}\r\n").as_bytes());
        }
        // Near the bottom: the text at the top is found by walking.
        x.scroll(100);
        assert!(matches!(x.top_anchor(), Some(Anchor::Lines(..))));
        // Far back: no walk through tens of thousands of rows; the view keeps its place in proportion.
        x.scroll_to_offset(x.history() / 2);
        assert!(matches!(x.top_anchor(), Some(Anchor::Share(_))));
        let before = x.offset() as f64 / x.history() as f64;
        x.resize(20, 7);
        let after = x.offset() as f64 / x.history() as f64;
        assert!((before - after).abs() < 0.01, "{before} then {after}");
    }
    #[test]
    fn a_row_kept_free_is_no_part_of_the_screen_and_comes_back_with_what_it_had() {
        use input::{Mods, Mouse};
        let mut x = t("\x1b[?1000h\x1b[?1006hhttps://a.example\x1b[5;1Hhttps://b.example");
        let rows = |x: &Terminal| (0..5).map(|r| x.row_text(r)).collect::<Vec<_>>();
        let before = rows(&x);
        x.keep_row(true);
        assert_eq!((x.size().rows, x.room(), x.cursor()), (4, 5, (17, 3)));
        assert_eq!(x.link_at(2, 3).unwrap().target, "https://b.example");
        assert!(x.link_at(2, 4).is_none());
        // A program hears of no row or column it does not have.
        let press = |x: &Terminal, col, row| x.mouse(Mouse::Press(0), col, row, Mods::default());
        assert_eq!(press(&x, 2, 3), b"\x1b[<0;3;4M");
        assert_eq!(press(&x, 2, 4), b"\x1b[<0;3;4M");
        assert_eq!(press(&x, 99, 99), b"\x1b[<0;40;4M");
        x.keep_row(false);
        assert_eq!((x.size().rows, x.cursor(), rows(&x)), (5, (17, 4), before));
        // It follows the room there is. Where that is one row, the screen has it.
        x.keep_row(true);
        for (room, rows) in [(9, 8), (2, 1), (1, 1), (3, 2)] {
            x.resize(40, room);
            assert_eq!((x.size().rows, x.room()), (rows, room));
        }
    }
    #[test]
    fn the_last_lines_start_where_a_wrapped_line_begins() {
        let mut x = t("");
        let long = format!("DB_PASSWORD={}", "s".repeat(x.size.cols * 2));
        x.feed(format!("{long}\r\n").as_bytes());
        let rows = x.size.rows;
        // The last row of the long line, and the blank one under it, are asked for.
        let text = x.tail_text(rows - x.cursor().1 + 1);
        assert!(text.starts_with("DB_PASSWORD="), "{text}");
    }
    #[test]
    fn reports_title_folder_exit_clipboard_and_replies() {
        let mut x = t(
            "\x1b]2;build\x07\x1b]7;file://h/tmp/a%20b\x1b\\\x1b]133;D;2\x07\x1b]52;c;aGV5\x07\x1b[c\x1b]9;4;1;40\x07",
        );
        let e = x.take_events();
        for want in [
            TermEvent::Title("build".into()),
            TermEvent::Folder("/tmp/a b".into()),
            TermEvent::CommandDone(Some(2)),
            TermEvent::Copy("hey".into()),
            TermEvent::Progress(1, 40),
        ] {
            assert!(e.contains(&want), "{want:?} in {e:?}");
        }
        assert!(e.iter().any(|x| matches!(x, TermEvent::Reply(_))));
    }
    #[test]
    fn clipboard_can_be_turned_off_and_title_locked() {
        let o = TermOptions { allow_clipboard: false, lock_title: true, ..TermOptions::default() };
        let mut x = Terminal::new(20, 3, o);
        x.feed(b"\x1b]52;c;aGV5\x07\x1b]2;evil\x07");
        assert!(x.take_events().is_empty());
    }
    #[test]
    fn a_title_is_kept_short_and_whole() {
        let mut x = t("");
        x.feed(format!("\x1b]2;{}\x07", "é".repeat(3000)).as_bytes());
        let titles: Vec<String> = x
            .take_events()
            .into_iter()
            .filter_map(|e| if let TermEvent::Title(s) = e { Some(s) } else { None })
            .collect();
        let last = titles.last().unwrap();
        assert!(last.len() <= MAX_TITLE + 3 && last.len() >= MAX_TITLE - 3, "{}", last.len());
        assert!(!last.contains('\u{fffd}'));
        x.feed(b"ok");
        assert_eq!(x.row_text(0), "ok");
    }
    #[test]
    fn saved_titles_are_few() {
        let mut x = t("\x1b]2;t0\x07");
        for i in 1..=40 {
            x.feed(format!("\x1b[22t\x1b]2;t{i}\x07").as_bytes());
        }
        x.take_events();
        x.feed(b"\x1b[23t");
        assert_eq!(x.take_events().last(), Some(&TermEvent::Title("t31".into())));
        // A full reset forgets them, and saving works again.
        x.feed(b"\x1bc\x1b]2;a\x07\x1b[22t\x1b]2;b\x07\x1b[23t");
        assert_eq!(x.take_events().last(), Some(&TermEvent::Title("a".into())));
    }
    #[test]
    fn a_restore_the_parser_ignores_frees_no_room() {
        let mut x = t("\x1b]2;t0\x07");
        for i in 1..=32 {
            x.feed(format!("\x1b[22t\x1b]2;t{i}\x07").as_bytes());
        }
        // Too many numbers: the parser drops these, so nothing is restored and no room is made.
        for _ in 0..3 {
            x.feed(format!("\x1b[23{}t", ";".repeat(32)).as_bytes());
            x.feed(format!("\x1b[23{}t", ":".repeat(40)).as_bytes());
        }
        x.feed(b"\x1b[22t\x1b]2;extra\x07");
        x.take_events();
        // One number fewer is still a restore.
        x.feed(format!("\x1b[23{}t", ";".repeat(31)).as_bytes());
        assert_eq!(x.take_events().last(), Some(&TermEvent::Title("t31".into())));
        x.feed(b"\x1b[22t\x1b]2;again\x07\x1b[23t");
        assert_eq!(x.take_events().last(), Some(&TermEvent::Title("t31".into())));
    }
    #[test]
    fn too_much_for_the_clipboard_is_refused_whole() {
        let mut x = t("");
        x.feed(format!("\x1b]52;c;{}\x07after", "QUFB".repeat(MAX_CLIPBOARD / 4 + 100)).as_bytes());
        let e = x.take_events();
        assert!(!e.iter().any(|e| matches!(e, TermEvent::Copy(_))), "{}", e.len());
        assert!(e.contains(&TermEvent::CopyRefused));
        assert_eq!(x.row_text(0), "after");
        x.feed(b"\x1b]52;c;aGV5\x07");
        assert_eq!(x.take_events(), [TermEvent::Copy("hey".into())]);
        let o = TermOptions { allow_clipboard: false, ..TermOptions::default() };
        let mut y = Terminal::new(20, 3, o);
        y.feed(format!("\x1b]52;c;{}\x07", "QUFB".repeat(MAX_CLIPBOARD / 4 + 100)).as_bytes());
        assert!(y.take_events().is_empty());
    }
    #[test]
    fn sequences_end_where_the_parser_ends_them() {
        // ESC ends one and starts the next; CAN and SUB end one; ignored controls are left out.
        let mut x =
            t("\x1b]7;file://h/tmp/a\x1b]133;D;3\x07\x1b]133;D;4\x18\x1b]133;D;5\x1a\x1b]133;D;\x016\x07");
        let e = x.take_events();
        assert_eq!(
            e,
            [
                TermEvent::Folder("/tmp/a".into()),
                TermEvent::CommandDone(Some(3)),
                TermEvent::CommandDone(Some(4)),
                TermEvent::CommandDone(Some(5)),
                TermEvent::CommandDone(Some(6)),
            ]
        );
        // A long OSC of another kind is not read, and what follows still shows.
        x.feed(format!("\x1b]133;D;7{}\x07shown", " ".repeat(MAX_OSC)).as_bytes());
        assert!(x.take_events().is_empty());
        assert_eq!(x.row_text(0), "shown");
    }
    #[test]
    fn repeats_come_down_to_what_is_left_at_the_end() {
        use TermEvent::{
            Bell, CommandDone, Copy, CopyRefused, Folder, FolderWithCode, Progress, Reply, ResetTitle, Title,
        };
        let coded = |f: &str| FolderWithCode { code: "c".into(), folder: f.into() };
        let all = vec![
            Title("a".into()),
            Bell,
            CommandDone(Some(0)),
            Reply(b"1".to_vec()),
            coded("/x"),
            Folder("/a".into()),
            Copy("one".into()),
            CommandDone(Some(1)),
            Progress(1, 10),
            Bell,
            CopyRefused,
            ResetTitle,
            CommandDone(Some(2)),
            Reply(b"2".to_vec()),
            coded("/y"),
            Folder("/b".into()),
            Copy("two".into()),
            CopyRefused,
            Progress(1, 20),
            Title("b".into()),
        ];
        assert_eq!(
            collapse(all),
            [
                CommandDone(Some(0)),
                Reply(b"1".to_vec()),
                coded("/x"),
                Bell,
                ResetTitle,
                CommandDone(Some(2)),
                Reply(b"2".to_vec()),
                coded("/y"),
                Folder("/b".into()),
                Copy("two".into()),
                CopyRefused,
                Progress(1, 20),
                Title("b".into()),
            ]
        );
        assert_eq!(collapse(vec![CommandDone(None)]), [CommandDone(None)]);
        assert!(collapse(Vec::new()).is_empty());
    }
    #[test]
    fn colour_questions_are_answered_from_the_screen() {
        let mut x = t("");
        let mut theme = theme::default_theme();
        theme.background = (1, 2, 3);
        x.set_theme(theme);
        x.feed(b"\x1b]11;?\x07");
        let reply = |x: &mut Terminal| match x.take_events().pop() {
            Some(TermEvent::Reply(r)) => String::from_utf8(r).unwrap(),
            other => panic!("{other:?}"),
        };
        assert!(reply(&mut x).contains("rgb:0101/0202/0303"));
        x.feed(b"\x1b]4;1;rgb:aa/bb/cc\x07\x1b]4;1;?\x07");
        assert!(reply(&mut x).contains("rgb:aaaa/bbbb/cccc"));
    }
    #[test]
    fn selects_words_lines_blocks() {
        let mut x = t("alpha beta\r\ngamma delta");
        x.select_start(7, 0, false, SelectKind::Word);
        assert_eq!(x.selected_text().unwrap(), "beta");
        x.select_start(0, 0, false, SelectKind::Block);
        x.select_update(2, 1, true);
        assert_eq!(x.selected_text().unwrap(), "alp\ngam");
        assert!(x.has_selection());
        x.select_clear();
        assert!(x.selected_text().is_none());
        assert!(!x.has_selection());
        // Pressed but not yet dragged: nothing is selected.
        x.select_start(2, 0, false, SelectKind::Character);
        assert_eq!(x.has_selection(), x.selected_text().is_some());
    }
    #[test]
    fn finds_links_and_flags_disguised_ones() {
        assert_eq!(find_links("see (https://a.io/x_(1)), ok").first().unwrap().1, "https://a.io/x_(1)");
        let x = t("\x1b]8;;https://evil.example\x1b\\https://bank\x1b]8;;\x1b\\");
        assert!(x.link_at(2, 0).unwrap().disguised);
        assert!(find_links("ssh://a file:///etc/passwd").is_empty());
    }
}
