// SPDX-License-Identifier: GPL-3.0-only
//! The view of what an AI program's commands print (ADR 0021 R14). A command an AI program runs goes over a
//! channel of its own, apart from every terminal, and comes back as text and an exit code. Where the person
//! wants to watch, that same output is also shown here as it arrives. It is not a shell: nothing can be typed
//! there, the command isn't run a second time for it, and nothing is shown that the server didn't send, apart
//! from the lines Shellglow adds about each command, which look unlike a prompt on purpose.

use super::Core;
use crate::access::Holder;
use crate::live::{Held, HeldAs, Live};
use crate::words::{fill, say};
use crate::{Error, Result};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

/// The most views one program has open at once: past that, the one that has been quiet longest makes room.
const MOST_VIEWS: usize = 8;
/// The size a view starts with, until the window gives it its own.
const SIZE: (usize, usize) = (100, 30);
/// How long after its last command a view closes, where the person doesn't want them kept: five minutes.
pub(super) const IDLE_MS: u64 = 5 * 60 * 1000;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum At {
    #[default]
    Text,
    /// After the escape character.
    Escape,
    /// In a sequence that starts with `ESC [`.
    Control,
    /// In such a sequence that is too long to be a colour: left out up to its end.
    Skipped,
    /// In a string (a title, a clipboard request and the like), which is left out: up to its end, or to the
    /// end of the line or [`MOST_STRING`] bytes where it has none, so one that never ends hides no output.
    String,
    /// In such a string, after an escape character that may end it.
    StringEscape,
    /// After the byte that starts a two-byte control character.
    High,
}

/// Makes what a command printed safe to show in a view. A command run this way has no terminal, so it has no
/// business moving the cursor, setting a title or asking for the clipboard: only text and colours are let
/// through. Lines end the way a terminal needs. Pieces can be cut anywhere; what is unfinished is kept for the
/// next one.
#[derive(Default)]
pub(crate) struct Plain {
    at: At,
    /// The sequence being read, to be let through whole or not at all.
    kept: Vec<u8>,
    /// Whether the last byte let through was a carriage return.
    returned: bool,
    /// How much of the string being read was left out so far.
    left_out: usize,
}

/// The longest colour sequence that is let through.
const MOST_KEPT: usize = 64;
/// The longest string that is left out. A title or a clipboard request with no end is over here.
const MOST_STRING: usize = 1024;

/// The leading numeric parameter of an SGR item (before any `:` subparameters), ignoring leading zeros.
fn sgr_code(part: &[u8]) -> Option<u16> {
    let head = part.split(|b| *b == b':').next()?;
    std::str::from_utf8(head).ok()?.parse::<u16>().ok()
}

/// Whether a colour sequence also hides the text that follows (SGR 8). The numbers after 38, 48 and 58 name a
/// colour and are not looked at.
fn conceals(sgr: &[u8]) -> bool {
    let mut parts = sgr.split(|b| *b == b';');
    while let Some(part) = parts.next() {
        match sgr_code(part) {
            Some(8) => return true,
            Some(38 | 48 | 58) if !part.contains(&b':') => match parts.next() {
                Some(next) if !next.contains(&b':') && sgr_code(next) == Some(5) => drop(parts.next()),
                Some(next) if !next.contains(&b':') && sgr_code(next) == Some(2) => drop(parts.nth(2)),
                Some(next) if sgr_code(next) == Some(8) => return true,
                _ => {}
            },
            _ => {}
        }
    }
    false
}

impl Plain {
    pub(crate) fn pass(&mut self, raw: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(raw.len() + 8);
        for &b in raw {
            match self.at {
                At::Text => self.text(b, &mut out),
                At::Escape => match b {
                    b'[' => {
                        self.kept.clear();
                        self.at = At::Control;
                    }
                    b']' | b'P' | b'X' | b'^' | b'_' => {
                        self.left_out = 0;
                        self.at = At::String;
                    }
                    _ => self.at = At::Text,
                },
                At::Control => match b {
                    0x20..=0x3f if self.kept.len() < MOST_KEPT => self.kept.push(b),
                    0x20..=0x3f => self.at = At::Skipped,
                    b'm' if self.kept.iter().all(|k| k.is_ascii_digit() || matches!(k, b';' | b':')) => {
                        // Colours and weight, never hidden text: such a sequence is left out whole.
                        if !conceals(&self.kept) {
                            out.extend_from_slice(b"\x1b[");
                            out.append(&mut self.kept);
                            out.push(b'm');
                        }
                        self.at = At::Text;
                    }
                    0x40..=0x7e => self.at = At::Text,
                    // Not part of such a sequence: it is over, and this byte is looked at anew.
                    _ => {
                        self.at = At::Text;
                        self.text(b, &mut out);
                    }
                },
                At::Skipped => match b {
                    0x20..=0x3f => {}
                    0x40..=0x7e => self.at = At::Text,
                    _ => {
                        self.at = At::Text;
                        self.text(b, &mut out);
                    }
                },
                At::String => match b {
                    0x07 => self.at = At::Text,
                    0x1b => self.at = At::StringEscape,
                    // No such string spans lines: it is over, and the line end is shown.
                    b'\n' | b'\r' => {
                        self.at = At::Text;
                        self.text(b, &mut out);
                    }
                    _ => self.leave_out(),
                },
                At::StringEscape => match b {
                    b'\\' => self.at = At::Text,
                    0x1b => {}
                    b'\n' | b'\r' => {
                        self.at = At::Text;
                        self.text(b, &mut out);
                    }
                    _ => {
                        self.at = At::String;
                        self.leave_out();
                    }
                },
                At::High => {
                    self.at = At::Text;
                    // Control characters above the plain ones are left out; anything else is a letter.
                    if !(0x80..=0x9f).contains(&b) {
                        out.push(0xc2);
                        self.text(b, &mut out);
                    }
                }
            }
        }
        out
    }

    /// One more byte of a string is left out. Past the longest that is, what follows is text again.
    fn leave_out(&mut self) {
        self.left_out += 1;
        if self.left_out >= MOST_STRING {
            self.at = At::Text;
        }
    }

    fn text(&mut self, b: u8, out: &mut Vec<u8>) {
        match b {
            0x1b => self.at = At::Escape,
            0xc2 => self.at = At::High,
            b'\n' => {
                if !self.returned {
                    out.push(b'\r');
                }
                out.push(b'\n');
                self.returned = false;
            }
            b'\r' | b'\t' => {
                out.push(b);
                self.returned = b == b'\r';
            }
            0x00..=0x1f | 0x7f => {}
            _ => {
                out.push(b);
                self.returned = false;
            }
        }
    }
}

/// Text Shellglow shows as it is: control characters are written out, so a command can't draw over what is said
/// about it.
fn written_out(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\n' => out.push_str("\r\n"),
            c if c.is_control() => out.extend(c.escape_default()),
            c => out.push(c),
        }
    }
    out
}

/// A line of Shellglow's own in a view: dim, between rules, and never shaped like a prompt.
fn own_line(text: &str) -> Vec<u8> {
    format!("\x1b[0;2m\u{2500}\u{2500} {} \u{2500}\u{2500}\x1b[0m\r\n", written_out(text)).into_bytes()
}

/// One command being shown. However it ends, the view says so: also when it is stopped halfway.
pub(crate) struct Run {
    core: Weak<Core>,
    view: Arc<Live>,
    plain: Mutex<Plain>,
    over: bool,
}

impl Run {
    /// Says which program runs what, where, and that this is not a shell. In a view from [`Core::ai_view`],
    /// which counted this command as begun.
    pub(crate) fn begin(core: &Core, view: Arc<Live>, by: &Holder, host: &str, command: &str) -> Self {
        let who = if by.name.is_empty() { say("An AI program") } else { by.name.clone() };
        let said = fill("{} runs this on {}, over a channel of its own (not in a shell)", &[&who, host]);
        let mut head = b"\r\n".to_vec();
        head.extend(own_line(&said));
        head.extend(format!("{}\r\n", written_out(command)).into_bytes());
        head.extend(own_line(&say("What it prints")));
        view.feed(&head);
        Self { core: core.me.clone(), view, plain: Mutex::default(), over: false }
    }
    /// A piece of what the command printed, as it arrived.
    pub(crate) fn show(&self, raw: &[u8]) {
        let safe = self.plain.lock().unwrap_or_else(PoisonError::into_inner).pass(raw);
        if !safe.is_empty() {
            self.view.feed(&safe);
        }
    }
    fn close(&mut self, text: &str) {
        self.over = true;
        let mut tail = b"\x1b[0m\r\n".to_vec();
        tail.extend(own_line(text));
        self.view.feed(&tail);
        self.view.view_runs.1.fetch_add(1, Ordering::AcqRel);
        if let Some(core) = self.core.upgrade() {
            core.ai_view_rests(&self.view);
        }
    }
    /// The command ended, with this exit code if the server said one.
    pub(crate) fn ended(&mut self, code: Option<u32>, cut: bool) {
        let mut text = match code {
            Some(code) => fill("Ended with exit code {}", &[&code.to_string()]),
            None => say("Ended; the server gave no exit code"),
        };
        if cut {
            text.push_str(". ");
            text.push_str(&say("The program was given only the first part of the output"));
        }
        self.close(&text);
    }
    /// It couldn't be run, or was cut off.
    pub(crate) fn failed(&mut self, why: &Error) {
        self.close(&fill("Did not finish: {}", &[&crate::words::error(why)]));
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        if !self.over {
            self.close(&say("Stopped here. What it already started on the server may still be running"));
        }
    }
}

impl Core {
    /// How long a view rests before it closes by itself, where views aren't kept. Five minutes; a test that
    /// can't wait that long makes it shorter. Counts for the views watched from then on.
    pub fn ai_views_rest_for(&self, time: Duration) {
        let ms = u64::try_from(time.as_millis()).unwrap_or(u64::MAX);
        self.ai_view_idle.store(ms, Ordering::Relaxed);
    }
    /// A command shown in a view ended. Where the person doesn't want views kept, it closes once nothing has
    /// run in it for a while. One watch for each view, however many commands it shows.
    pub(super) fn ai_view_rests(&self, view: &Arc<Live>) {
        const KEEP: &str = "ai_terminals.keep_open";
        if self.settings.bool(KEEP) || view.view_watched.swap(true, Ordering::AcqRel) {
            return;
        }
        let (me, view) = (self.me.clone(), view.clone());
        let idle = Duration::from_millis(self.ai_view_idle.load(Ordering::Relaxed));
        self.runtime.spawn(async move {
            loop {
                // What ends a command is written into the view, so its last output is when it last ended. While
                // one runs, the whole time is waited again.
                let running =
                    |v: &Live| v.view_runs.0.load(Ordering::Acquire) != v.view_runs.1.load(Ordering::Acquire);
                let wait = if running(&view) {
                    idle
                } else {
                    idle.saturating_sub(view.quiet_for()).max(idle.min(Duration::from_secs(1)))
                };
                tokio::time::sleep(wait).await;
                let Some(core) = me.upgrade() else { return };
                if view.is_closed() || core.settings.bool(KEEP) {
                    break;
                }
                // Looked at under the same lock a command takes to begin in a view, so none begins meanwhile.
                let _opening = core.ai_opening.lock().unwrap_or_else(PoisonError::into_inner);
                if !running(&view) && view.quiet_for() >= idle {
                    core.close_session(&view.id);
                    core.tell(super::Event::Closed(view.id.clone()));
                    break;
                }
            }
            view.view_watched.store(false, Ordering::Release);
            // Kept and then not kept again while this one was on its way out: the view is watched anew.
            if let Some(core) = me.upgrade()
                && !view.is_closed()
                && !core.settings.bool(KEEP)
            {
                core.ai_view_rests(&view);
            }
        });
    }

    /// The view of this program's commands on this host: the one it has, or a new one in a tab of its own. A
    /// command is counted as begun in it in the same step, so it isn't closed to make room for another before
    /// [`Run::begin`] writes into it.
    pub(crate) fn ai_view(&self, host: &str, by: &Holder) -> Result<Arc<Live>> {
        // Counted and opened in one step, so two commands at the same moment share a view.
        let _one = self.ai_opening.lock().unwrap_or_else(PoisonError::into_inner);
        let mine = |s: &Arc<Live>| s.held().is_some_and(|h| h.kind == HeldAs::View && h.program == by.id);
        let views: Vec<Arc<Live>> = self.sessions().into_iter().filter(mine).collect();
        let here = views.iter().find(|s| s.host.as_deref() == Some(host) && !s.is_closed());
        if let Some(view) = here
            && (self.settings.bool("ai_terminals.reuse") || views.len() >= MOST_VIEWS)
        {
            view.view_runs.0.fetch_add(1, Ordering::AcqRel);
            return Ok(view.clone());
        }
        if views.len() >= MOST_VIEWS {
            // Room is made by closing the one that has been quiet longest. Never one a command runs in.
            let resting = |v: &&Arc<Live>| {
                v.view_runs.0.load(Ordering::Acquire) == v.view_runs.1.load(Ordering::Acquire)
            };
            let Some(oldest) = views.iter().filter(resting).max_by_key(|v| v.quiet_for()) else {
                return Err(Error::Busy(
                    "this program shows commands on as many hosts at once as it may; try again when one has ended"
                        .into(),
                ));
            };
            self.close_session(&oldest.id);
            self.tell(super::Event::Closed(oldest.id.clone()));
        }
        let h = self.host(host).ok_or_else(|| Error::NotFound("that host".into()))?;
        let name = if h.label.is_empty() { h.address.clone() } else { h.label.clone() };
        let title = if by.name.is_empty() { name } else { format!("{name} \u{b7} {}", by.name) };
        let view = self.new_live(&title, Some(&h), h.protocol, SIZE);
        view.read_only.store(true, Ordering::Relaxed);
        view.show_for(Held { program: by.id.clone(), name: by.name.clone(), kind: HeldAs::View });
        self.assist_fit(&view);
        view.set_shown();
        view.view_runs.0.fetch_add(1, Ordering::AcqRel);
        self.tell(super::Event::Opened(view.id.clone()));
        Ok(view)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(pieces: &[&[u8]]) -> String {
        let mut p = Plain::default();
        let out: Vec<u8> = pieces.iter().flat_map(|piece| p.pass(piece)).collect();
        String::from_utf8_lossy(&out).into_owned()
    }

    #[test]
    fn text_and_colours_are_shown_and_lines_end_as_a_terminal_needs() {
        assert_eq!(shown(&[b"one\ntwo\r\nthree\n"]), "one\r\ntwo\r\nthree\r\n");
        assert_eq!(shown(&[b"\x1b[1;31mred\x1b[0m\n"]), "\x1b[1;31mred\x1b[0m\r\n");
        assert_eq!(shown(&["caf\u{e9} \u{2713} \u{a0}x".as_bytes()]), "caf\u{e9} \u{2713} \u{a0}x");
        assert_eq!(shown(&[b"a\tb"]), "a\tb");
    }

    #[test]
    fn nothing_that_moves_the_cursor_names_the_tab_or_asks_for_the_clipboard_gets_through() {
        // Clear the screen, move home, set a title, ask for the clipboard, switch screens, ring the bell.
        let raw: &[u8] = b"a\x1b[2J\x1b[Hb\x1b]0;title\x07c\x1b]52;c;aGk=\x1b\\d\x1b[?1049he\x07f\x08g\x1bcZ";
        assert_eq!(shown(&[raw]), "abcdefgZ");
        // The same, however the pieces are cut.
        let cut: Vec<&[u8]> = raw.chunks(1).collect();
        assert_eq!(shown(&cut), "abcdefgZ");
        // The control characters above the plain ones, which some terminals read as the start of a sequence.
        assert_eq!(shown(&[b"x\xc2\x9b2Jy\xc2\x9d0;t\x07z"]), "x2Jy0;tz");
        // A sequence too long to be a colour is left out whole, and text after it is text again.
        let long = format!("\x1b[{}m", "1;".repeat(80));
        assert_eq!(shown(&[long.as_bytes(), b"ok"]), "ok");
    }

    #[test]
    fn a_string_that_never_ends_and_hidden_text_hide_nothing_of_what_a_command_prints() {
        // A title that is never closed ends with its line: what the command prints after it is shown.
        assert_eq!(
            shown(&[b"a\x1b]0;never closed\nsecret one\nsecret two\n"]),
            "a\r\nsecret one\r\nsecret two\r\n"
        );
        assert_eq!(shown(&[b"a\x1bPnever", b" closed\x1b", b"\r\nshown\n"]), "a\r\nshown\r\n");
        // One without a line end is over after its longest: the rest is text.
        let mut long = b"a\x1b]0;".to_vec();
        long.extend(std::iter::repeat_n(b'x', MOST_STRING - 2));
        long.extend_from_slice(b"shown");
        assert_eq!(shown(&[&long]), "ashown");
        // One that ends is left out whole, as ever, and the next starts its count anew.
        assert_eq!(shown(&[b"a\x1b]0;t\x07b\x1b]0;t\x1b\\c"]), "abc");
        // Hidden text is not a colour: the sequence is left out, alone or among colours (including leading zeros
        // and colon subparameters).
        assert_eq!(shown(&[b"\x1b[8mhidden\x1b[0m\n"]), "hidden\x1b[0m\r\n");
        assert_eq!(shown(&[b"\x1b[08mhidden\x1b[0m\n"]), "hidden\x1b[0m\r\n");
        assert_eq!(shown(&[b"\x1b[8:0mhidden\x1b[0m\n"]), "hidden\x1b[0m\r\n");
        assert_eq!(shown(&[b"\x1b[1;8;31mhidden\n"]), "hidden\r\n");
        // A colour whose number is 8 is a colour.
        assert_eq!(shown(&[b"\x1b[38;5;8mgrey\n"]), "\x1b[38;5;8mgrey\r\n");
        assert_eq!(shown(&[b"\x1b[38;05;8mgrey\n"]), "\x1b[38;05;8mgrey\r\n");
        assert_eq!(shown(&[b"\x1b[38:5:8mgrey\n"]), "\x1b[38:5:8mgrey\r\n");
        assert_eq!(shown(&[b"\x1b[38;2;8;8;8mgrey\n"]), "\x1b[38;2;8;8;8mgrey\r\n");
        assert_eq!(shown(&[b"\x1b[38;5;8;8mhidden\n"]), "hidden\r\n");
        assert_eq!(shown(&[b"\x1b[38;05;8;08mhidden\n"]), "hidden\r\n");
        assert_eq!(shown(&[b"\x1b[38:5:8;08mhidden\n"]), "hidden\r\n");
    }

    #[test]
    fn what_shellglow_says_itself_cannot_be_drawn_over() {
        let line = String::from_utf8(own_line("ran \x1b[2Jthis\r")).unwrap_or_default();
        assert!(!line.contains("\x1b[2J") && line.contains("\\u{1b}[2Jthis\\r"));
        assert_eq!(written_out("a\nb"), "a\r\nb");
    }
}
