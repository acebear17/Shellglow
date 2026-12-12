// SPDX-License-Identifier: GPL-3.0-only
//! The record of everything an assistant tried. Lines are only ever added, and each one carries the
//! fingerprint of the line before it, so a line changed or taken out of the middle shows, and while Shellglow
//! runs, so does any change at its end. What it can't show: lines cut off the end while Shellglow was closed,
//! by someone with the person's own access to the file. Output and secrets never go in.

use super::clock::Clock;
use super::redact::{NoScrub, Scrub, plain, redact};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Event {
    /// A call came in; nothing has been done for it yet.
    Received,
    /// Allowed straight away; the call is about to run.
    Allowed,
    /// A person is being asked.
    Asked,
    /// A person said yes; the call is about to run.
    Approved,
    /// A person said no, or didn't answer in time.
    Refused,
    /// The rules said no.
    Denied,
    Finished,
    Failed,
    Cancelled,
    /// The kill switch, or AI access being turned on or off.
    Control,
}

/// One line of the record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditEntry {
    pub seq: u64,
    /// Seconds since 1970.
    pub time: i64,
    /// Ties the lines of one call together.
    pub call: u64,
    pub event: Event,
    /// The name the assistant gave itself, or the one the person knows it by.
    pub client: String,
    /// The program Shellglow knows the caller to be, by its key. None: it had no key, and only named itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program: Option<String>,
    pub tool: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    /// The command or path, with anything that looks like a secret hidden.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Size of the answer. Never the answer itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    /// Fingerprint of the line before this one.
    pub prev: String,
}

/// What a caller says about an event; the rest is filled in.
#[derive(Clone, Debug)]
pub struct NewEntry {
    pub call: u64,
    pub event: Event,
    pub client: String,
    pub program: Option<String>,
    pub tool: String,
    pub host: Option<String>,
    pub detail: Option<String>,
    pub reason: Option<String>,
    pub bytes: Option<u64>,
}

impl NewEntry {
    pub fn new(call: u64, event: Event, client: &str, tool: &str) -> Self {
        Self {
            call,
            event,
            client: client.into(),
            program: None,
            tool: tool.into(),
            host: None,
            detail: None,
            reason: None,
            bytes: None,
        }
    }
}

/// Which lines to show. Empty fields match everything.
#[derive(Clone, Debug, Default)]
pub struct AuditFilter {
    pub since: Option<i64>,
    pub until: Option<i64>,
    pub event: Option<Event>,
    /// Only lines of these events (none at all when empty); every event when `None`.
    pub events: Option<Vec<Event>>,
    pub tool: Option<String>,
    pub host: Option<String>,
    pub call: Option<u64>,
    /// Any text in the client, tool, host, detail or reason, in any case.
    pub text: Option<String>,
    /// At most this many, newest kept.
    pub limit: Option<usize>,
}

impl AuditFilter {
    /// `text` is the filter's text already in lower case, made once for every line.
    fn fits(&self, e: &AuditEntry, text: Option<&str>) -> bool {
        let has = |t: &str| {
            [Some(&e.client), Some(&e.tool), e.host.as_ref(), e.detail.as_ref(), e.reason.as_ref()]
                .into_iter()
                .flatten()
                .any(|f| f.to_lowercase().contains(t))
        };
        self.since.is_none_or(|t| e.time >= t)
            && self.until.is_none_or(|t| e.time <= t)
            && self.event.is_none_or(|v| e.event == v)
            && self.events.as_ref().is_none_or(|v| v.contains(&e.event))
            && self.tool.as_ref().is_none_or(|t| e.tool == *t)
            && self.host.as_ref().is_none_or(|h| e.host.as_ref() == Some(h))
            && self.call.is_none_or(|c| e.call == c)
            && text.is_none_or(has)
    }
}

/// Where lines are kept. Only ever added to.
pub trait AuditSink: Send + Sync {
    /// Add one line and make sure it is stored before returning.
    fn append(&self, line: &str) -> Result<()>;
    fn lines(&self) -> Result<Vec<String>>;
}

/// Keeps lines in memory, for tests.
#[derive(Default)]
pub struct MemorySink {
    lines: Mutex<Vec<String>>,
    full: std::sync::atomic::AtomicBool,
}

impl MemorySink {
    pub fn new() -> Self {
        Self::default()
    }
    /// Make every following write fail, like a full disk.
    pub fn fail(&self, fail: bool) {
        self.full.store(fail, std::sync::atomic::Ordering::SeqCst);
    }
    /// Change a stored line behind the record's back.
    pub fn tamper(&self, change: impl FnOnce(&mut Vec<String>)) {
        change(&mut self.lines.lock().unwrap_or_else(PoisonError::into_inner));
    }
}

impl AuditSink for MemorySink {
    fn append(&self, line: &str) -> Result<()> {
        if self.full.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(Error::Store("the disk is full".into()));
        }
        self.lines.lock().unwrap_or_else(PoisonError::into_inner).push(line.to_string());
        Ok(())
    }
    fn lines(&self) -> Result<Vec<String>> {
        Ok(self.lines.lock().unwrap_or_else(PoisonError::into_inner).clone())
    }
}

/// Keeps lines in a file only the owner can read.
pub struct FileSink {
    path: PathBuf,
    file: Mutex<File>,
}

impl FileSink {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        let mut options = OpenOptions::new();
        // Written at its end by hand rather than opened to add only: on Windows a file opened that way can't be
        // cut back, and a half-written line must be.
        options.read(true).write(true).create(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&path)?;
        // One writer only: a second copy of the app on the same profile would keep its own chain and write over
        // this one's lines. Where a disk can't lock files at all, the record is kept anyway.
        if let Err(std::fs::TryLockError::WouldBlock) = file.try_lock() {
            return Err(Error::Store("another copy of Shellglow is keeping the AI access record".into()));
        }
        // A crash can leave half a line; start the next one on its own line.
        if file.metadata()?.len() > 0 {
            file.seek(SeekFrom::End(-1))?;
            let mut last = [0u8; 1];
            file.read_exact(&mut last)?;
            if last != *b"\n" {
                file.write_all(b"\n")?;
                file.sync_data()?;
            }
        }
        Ok(Self { path, file: Mutex::new(file) })
    }
}

impl AuditSink for FileSink {
    fn append(&self, line: &str) -> Result<()> {
        let mut f = self.file.lock().unwrap_or_else(PoisonError::into_inner);
        let before = f.seek(SeekFrom::End(0))?;
        let written = f.write_all(format!("{line}\n").as_bytes()).and_then(|()| f.sync_data());
        if let Err(e) = written {
            // Half a line would look like tampering for ever.
            let _ = undo(&mut f, before);
            return Err(e.into());
        }
        // A file that was moved or deleted behind our back would keep taking lines nobody can find. The line is
        // taken back then too: the call it is about won't happen, and a line the chain didn't count would look
        // like tampering for ever.
        let here = std::fs::metadata(&self.path).ok().map(|m| m.len());
        let ours = f.metadata().ok().map(|m| m.len());
        if here.is_none() || here != ours {
            let _ = undo(&mut f, before);
            return Err(Error::Store("the AI access record was moved or changed".into()));
        }
        Ok(())
    }
    fn lines(&self) -> Result<Vec<String>> {
        // Through the locked file itself: on Windows no other handle may read it while it is locked.
        let mut bytes = Vec::new();
        {
            let mut f = self.file.lock().unwrap_or_else(PoisonError::into_inner);
            f.seek(SeekFrom::Start(0))?;
            f.read_to_end(&mut bytes)?;
        }
        // Split at line ends only, so a carriage return added to a line changes it.
        Ok(String::from_utf8_lossy(&bytes).split_terminator('\n').map(str::to_string).collect())
    }
}

/// Take back what a failed write left after `before`.
fn undo(f: &mut File, before: u64) -> std::io::Result<()> {
    f.set_len(before)
}

struct Head {
    seq: u64,
    prev: String,
}

/// The record itself.
pub struct Audit {
    sink: Arc<dyn AuditSink>,
    clock: Arc<dyn Clock>,
    scrub: Arc<dyn Scrub>,
    head: Mutex<Head>,
}

const START: &str = "start";
const MAX_FIELD: usize = 1024;
/// The command or path, in characters: the longest command the rules accept (16 KiB) with room for what is put
/// around it, so the record shows every command that was allowed as it was.
const MAX_DETAIL: usize = 20 * 1024;

fn fingerprint(line: &str) -> String {
    Sha256::digest(line.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

impl Audit {
    /// Continue the record kept in `sink`.
    pub fn open(sink: Arc<dyn AuditSink>, clock: Arc<dyn Clock>) -> Result<Self> {
        let lines = sink.lines()?;
        let seq = lines
            .iter()
            .filter_map(|l| serde_json::from_str::<AuditEntry>(l).ok())
            .map(|e| e.seq)
            .max()
            .unwrap_or(0);
        let prev = lines.last().map_or_else(|| START.to_string(), |l| fingerprint(l));
        Ok(Self { sink, clock, scrub: Arc::new(NoScrub), head: Mutex::new(Head { seq, prev }) })
    }

    /// Also hide the secret values the app knows about.
    #[must_use]
    pub fn with_scrub(mut self, scrub: Arc<dyn Scrub>) -> Self {
        self.scrub = scrub;
        self
    }

    fn clean(&self, text: &str) -> String {
        self.clean_to(text, MAX_FIELD)
    }

    /// Cleaned, and at most `max` characters of it kept as it was.
    fn clean_to(&self, text: &str, max: usize) -> String {
        // Known secrets first: cutting or rewriting the text could leave part of one behind.
        let plain = zeroize::Zeroizing::new(plain(text));
        let s = redact(&zeroize::Zeroizing::new(self.scrub.scrub(&plain)));
        match s.char_indices().nth(max) {
            // What was cut off can still be recognised.
            Some((i, _)) => format!(
                "{}... ({} characters, SHA-256 {})",
                s.get(..i).unwrap_or(""),
                s.chars().count(),
                fingerprint(&s)
            ),
            None => s,
        }
    }

    /// Add a line. When this fails, the call it is about must not go ahead.
    pub fn record(&self, e: NewEntry) -> Result<AuditEntry> {
        // Cleaning takes the longest; it is done before anyone else has to wait for the record.
        let mut entry = AuditEntry {
            seq: 0,
            time: 0,
            call: e.call,
            event: e.event,
            client: self.clean(&e.client),
            program: e.program.map(|t| self.clean(&t)),
            tool: self.clean(&e.tool),
            host: e.host.map(|t| self.clean(&t)),
            detail: e.detail.map(|t| self.clean_to(&t, MAX_DETAIL)),
            reason: e.reason.map(|t| self.clean(&t)),
            bytes: e.bytes,
            prev: String::new(),
        };
        let mut head = self.head.lock().unwrap_or_else(PoisonError::into_inner);
        entry.seq = head.seq + 1;
        entry.time = self.clock.unix();
        entry.prev = head.prev.clone();
        let line = serde_json::to_string(&entry)?;
        self.sink.append(&line)?;
        head.seq = entry.seq;
        head.prev = fingerprint(&line);
        Ok(entry)
    }

    /// Check that no line was changed, removed, added or moved. Returns how many lines there are.
    pub fn verify(&self) -> Result<u64> {
        let head = self.head.lock().unwrap_or_else(PoisonError::into_inner);
        let mut prev = START.to_string();
        let mut seq = 0;
        for (i, line) in self.sink.lines()?.iter().enumerate() {
            let broken = || Error::Store(format!("line {} of the AI access record was changed", i + 1));
            let e: AuditEntry = serde_json::from_str(line).map_err(|_| broken())?;
            if e.prev != prev || e.seq != seq + 1 {
                return Err(broken());
            }
            seq = e.seq;
            prev = fingerprint(line);
        }
        if prev != head.prev {
            return Err(Error::Store(
                "lines at the end of the AI access record are missing or changed".into(),
            ));
        }
        Ok(seq)
    }

    /// Lines that fit, oldest first.
    pub fn query(&self, filter: &AuditFilter) -> Result<Vec<AuditEntry>> {
        let text = filter.text.as_deref().map(str::to_lowercase);
        // Newest first, stopping once there are enough: older lines aren't read at all.
        let mut found: Vec<AuditEntry> = self
            .sink
            .lines()?
            .iter()
            .rev()
            .filter_map(|l| serde_json::from_str(l).ok())
            .filter(|e| filter.fits(e, text.as_deref()))
            .take(filter.limit.unwrap_or(usize::MAX))
            .collect();
        found.reverse();
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::super::clock::ManualClock;
    use super::*;

    fn audit() -> (Audit, Arc<MemorySink>, Arc<ManualClock>) {
        let sink = Arc::new(MemorySink::new());
        let clock = Arc::new(ManualClock::new(1000));
        (Audit::open(sink.clone(), clock.clone()).unwrap(), sink, clock)
    }
    fn entry(call: u64, detail: &str) -> NewEntry {
        NewEntry { detail: Some(detail.into()), ..NewEntry::new(call, Event::Allowed, "test", "run_command") }
    }

    /// The record opened again once its writer is gone. A child another test is starting holds a copy of every
    /// open file, its lock too, until it runs its program: on a busy machine that can outlast the drop.
    fn reopen(path: &std::path::Path) -> FileSink {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
        loop {
            match FileSink::open(path) {
                Ok(sink) => return sink,
                Err(e) if std::time::Instant::now() > until => panic!("the record stayed locked: {e}"),
                Err(_) => std::thread::sleep(std::time::Duration::from_millis(20)),
            }
        }
    }

    #[test]
    fn lines_chain_and_survive_reopening() {
        let (a, sink, clock) = audit();
        a.record(entry(1, "uptime")).unwrap();
        a.record(entry(2, "df")).unwrap();
        let a = Audit::open(sink, clock).unwrap();
        a.record(entry(3, "ls")).unwrap();
        assert_eq!(a.verify().unwrap(), 3);
    }

    #[test]
    fn any_change_is_noticed() {
        type Change = fn(&mut Vec<String>);
        let changes: [Change; 6] = [
            |l| l[0] = l[0].replace("uptime", "nothing"),
            |l| l[2] = l[2].replace("uptime", "nothing"),
            |l| drop(l.remove(1)),
            |l| drop(l.pop()),
            |l| l.swap(0, 1),
            |l| l.push("{}".into()),
        ];
        for (i, change) in changes.into_iter().enumerate() {
            let (a, sink, _) = audit();
            for n in 0..3 {
                a.record(entry(n, "uptime")).unwrap();
            }
            assert!(a.verify().is_ok());
            sink.tamper(change);
            assert!(a.verify().is_err(), "change {i}");
        }
    }

    #[test]
    fn secrets_are_hidden_everywhere() {
        struct Known;
        impl Scrub for Known {
            fn scrub(&self, t: &str) -> String {
                t.replace("correct horse", "[redacted]")
            }
        }
        let (a, sink, _) = audit();
        let a = a.with_scrub(Arc::new(Known));
        let mut e = entry(1, "mysql -phunter2 --token=abc123 'correct horse'");
        e.client = "AKIAIOSFODNN7EXAMPLE".into();
        e.reason = Some("password: hunter2 correct horse".into());
        e.host = Some("https://joe:hunter2@x".into());
        a.record(e).unwrap();
        let text = sink.lines().unwrap().join("\n");
        for secret in ["hunter2", "abc123", "AKIAIOSFODNN7EXAMPLE", "correct horse"] {
            assert!(!text.contains(secret), "{secret} in {text}");
        }
        a.record(entry(2, &"x".repeat(100_000))).unwrap();
        assert!(sink.lines().unwrap()[1].len() < MAX_DETAIL + 1000);
    }

    #[test]
    fn the_longest_command_the_rules_accept_is_kept_whole() {
        let (a, sink, _) = audit();
        let command = format!("echo {}", "x".repeat(16 * 1024 - 5));
        assert_eq!(command.len(), 16 * 1024);
        let line = |n: usize| serde_json::from_str::<AuditEntry>(&sink.lines().unwrap()[n]).unwrap();
        a.record(entry(1, &command)).unwrap();
        assert_eq!(line(0).detail.as_deref(), Some(command.as_str()));
        // With what the gate puts around it, too.
        let detail = format!("host: web, command: {command}");
        a.record(entry(2, &detail)).unwrap();
        assert_eq!(line(1).detail, Some(detail));
        // Other fields stay short.
        a.record(NewEntry { reason: Some("y".repeat(5000)), ..entry(3, "x") }).unwrap();
        assert!(line(2).reason.unwrap().len() < 1200);
    }

    #[test]
    fn a_line_written_but_not_confirmed_is_taken_back_so_the_chain_holds() {
        let dir = std::env::temp_dir().join(format!("shellglow-audit-{}", crate::model::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("audit.jsonl");
        let aside = dir.join("moved.jsonl");
        let a = Audit::open(Arc::new(FileSink::open(&path).unwrap()), Arc::new(ManualClock::new(1))).unwrap();
        a.record(entry(1, "uptime")).unwrap();
        // The file is moved behind its back: the line is written, then found not to be where it should be.
        std::fs::rename(&path, &aside).unwrap();
        std::fs::write(&path, "someone else's file\n").unwrap();
        assert!(a.record(entry(2, "df")).is_err());
        std::fs::remove_file(&path).unwrap();
        std::fs::rename(&aside, &path).unwrap();
        a.record(entry(3, "ls")).unwrap();
        assert_eq!(a.verify().unwrap(), 2);
        drop(a);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_failed_write_is_an_error_and_keeps_the_chain() {
        let (a, sink, _) = audit();
        a.record(entry(1, "x")).unwrap();
        sink.fail(true);
        assert!(a.record(entry(2, "x")).is_err());
        sink.fail(false);
        a.record(entry(3, "x")).unwrap();
        assert_eq!(a.verify().unwrap(), 2);
    }

    #[test]
    fn lines_can_be_filtered() {
        let (a, _, clock) = audit();
        a.record(entry(1, "Uptime")).unwrap();
        clock.advance(10);
        a.record(NewEntry { host: Some("web".into()), ..NewEntry::new(2, Event::Denied, "c", "read_file") })
            .unwrap();
        a.record(entry(3, "df")).unwrap();
        let calls = |f: AuditFilter| a.query(&f).unwrap().iter().map(|e| e.call).collect::<Vec<_>>();
        assert_eq!(calls(AuditFilter::default()), [1, 2, 3]);
        assert_eq!(calls(AuditFilter { since: Some(1005), ..Default::default() }), [2, 3]);
        assert_eq!(calls(AuditFilter { until: Some(1005), ..Default::default() }), [1]);
        assert_eq!(calls(AuditFilter { event: Some(Event::Denied), ..Default::default() }), [2]);
        assert_eq!(calls(AuditFilter { tool: Some("read_file".into()), ..Default::default() }), [2]);
        assert_eq!(calls(AuditFilter { host: Some("web".into()), ..Default::default() }), [2]);
        assert_eq!(calls(AuditFilter { text: Some("UPT".into()), ..Default::default() }), [1]);
        assert_eq!(calls(AuditFilter { limit: Some(2), ..Default::default() }), [2, 3]);
    }

    #[test]
    fn lines_can_be_filtered_by_several_events_and_the_newest_of_those_are_kept() {
        let (a, _, _) = audit();
        let line =
            |call: u64, event: Event| a.record(NewEntry::new(call, event, "c", "run_command")).unwrap();
        line(1, Event::Denied);
        line(2, Event::Allowed);
        line(3, Event::Failed);
        line(4, Event::Finished);
        line(5, Event::Refused);
        let calls = |f: AuditFilter| a.query(&f).unwrap().iter().map(|e| e.call).collect::<Vec<_>>();
        let some = |events: &[Event]| Some(events.to_vec());
        let bad = some(&[Event::Denied, Event::Refused, Event::Failed]);
        assert_eq!(calls(AuditFilter { events: bad.clone(), ..Default::default() }), [1, 3, 5]);
        // The limit counts only the lines that fit, so a narrow choice still fills the page.
        assert_eq!(calls(AuditFilter { events: bad, limit: Some(2), ..Default::default() }), [3, 5]);
        assert!(calls(AuditFilter { events: some(&[]), ..Default::default() }).is_empty(), "none chosen");
        assert_eq!(calls(AuditFilter { events: None, ..Default::default() }).len(), 5, "no choice: all");
    }

    #[test]
    fn a_half_written_line_can_be_taken_back() {
        let dir = std::env::temp_dir().join(format!("shellglow-audit-{}", crate::model::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("audit.jsonl");
        let sink = FileSink::open(&path).unwrap();
        sink.append("one").unwrap();
        // What append does when a write fails halfway: on Windows a file opened only to add to it can't be cut.
        let half = {
            let mut f = sink.file.lock().unwrap();
            f.write_all(b"{\"half").unwrap();
            undo(&mut f, 4)
        };
        assert!(half.is_ok(), "{half:?}");
        sink.append("two").unwrap();
        assert_eq!(sink.lines().unwrap(), ["one", "two"]);
        drop(sink);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn one_record_has_one_writer_and_a_carriage_return_is_a_change() {
        let dir = std::env::temp_dir().join(format!("shellglow-audit-{}", crate::model::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("audit.jsonl");
        let first = FileSink::open(&path).unwrap();
        assert!(FileSink::open(&path).is_err(), "a second writer would break the chain");
        first.append("one").unwrap();
        {
            let mut f = first.file.lock().unwrap();
            f.write_all(b"two\r\n").unwrap();
        }
        assert_eq!(first.lines().unwrap(), ["one", "two\r"]);
        drop(first);
        reopen(&path);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn files_are_added_to_and_half_lines_do_not_stop_the_record() {
        let dir = std::env::temp_dir().join(format!("shellglow-audit-{}", crate::model::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("audit.jsonl");
        let clock = Arc::new(ManualClock::new(1));
        let a = Audit::open(Arc::new(FileSink::open(&path).unwrap()), clock.clone()).unwrap();
        a.record(entry(1, "uptime")).unwrap();
        a.record(entry(2, "df")).unwrap();
        assert_eq!(a.verify().unwrap(), 2);
        drop(a);
        OpenOptions::new().append(true).open(&path).unwrap().write_all(b"{\"seq\":3,").unwrap();
        let a = Audit::open(Arc::new(reopen(&path)), clock).unwrap();
        a.record(entry(4, "ls")).unwrap();
        assert!(a.verify().is_err());
        assert_eq!(a.query(&AuditFilter::default()).unwrap().len(), 3);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
