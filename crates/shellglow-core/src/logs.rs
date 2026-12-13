// SPDX-License-Identifier: GPL-3.0-only
//! Session logs: what appeared on a terminal, kept per host. What was typed is never recorded.

use crate::Result;
use crate::store::Store;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LogEntry {
    pub id: String,
    pub host: String,
    pub label: String,
    pub started: i64,
    pub ended: i64,
    pub path: String,
    pub bookmarked: bool,
    pub comment: String,
}

/// Fill in a log file name: `{host} {date} {time} {label}`. The result is safe as a file name.
pub fn file_name(pattern: &str, label: &str, host: &str, date: &str, time: &str) -> String {
    let s = pattern
        .replace("{label}", label)
        .replace("{host}", host)
        .replace("{date}", date)
        .replace("{time}", time);
    let clean: String = s
        .chars()
        .map(|c| if c.is_alphanumeric() || " ._-".contains(c) { c } else { '_' })
        .take(120)
        .collect();
    let t = clean.trim_matches([' ', '.']).to_string();
    if t.is_empty() { "session".into() } else { t }
}

/// Writes a terminal's output to a file as it arrives.
pub struct Recorder {
    path: std::path::PathBuf,
    file: std::io::BufWriter<std::fs::File>,
    timestamps: bool,
    line_start: bool,
    left: u64,
    pub(crate) failure: Option<std::io::ErrorKind>,
}

/// A log stops growing at this size unless told otherwise.
pub const MAX_LOG: u64 = 64 << 20;

impl Recorder {
    /// `most` bytes at most; `None` for no limit.
    pub fn create(path: &Path, timestamps: bool, most: Option<u64>) -> Result<Self> {
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p)?;
        }
        // Always a new file, and from the start only for the person: the folder may be shared.
        let mut options = std::fs::OpenOptions::new();
        options.create_new(true).append(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options.open(path)?;
        Ok(Self {
            path: path.to_path_buf(),
            file: std::io::BufWriter::new(file),
            timestamps,
            line_start: true,
            failure: None,
            left: most.unwrap_or(u64::MAX),
        })
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    /// Write nothing more: the space for logs is full.
    pub fn stop(&mut self) {
        self.flush();
        self.left = 0;
    }
    /// Record output. `now` is the time to write before a line when time stamps are on.
    pub fn write(&mut self, bytes: &[u8], now: &str) {
        if self.left == 0 {
            return;
        }
        self.left = self.left.saturating_sub(bytes.len() as u64);
        if let Err(e) = self.write_output(bytes, now) {
            self.fail(e);
        }
    }
    fn write_output(&mut self, bytes: &[u8], now: &str) -> std::io::Result<()> {
        if !self.timestamps {
            return self.file.write_all(bytes);
        }
        for part in bytes.split_inclusive(|b| *b == b'\n') {
            if self.line_start {
                write!(self.file, "[{now}] ")?;
            }
            self.file.write_all(part)?;
            self.line_start = part.ends_with(b"\n");
        }
        Ok(())
    }
    fn fail(&mut self, e: std::io::Error) {
        self.left = 0;
        self.failure = Some(e.kind());
    }
    pub fn flush(&mut self) {
        if self.failure.is_none()
            && let Err(e) = self.file.flush()
        {
            self.fail(e);
        }
    }
}

/// Keep the newest log of each host plus every bookmarked one; drop what is older than `days`.
/// Returns the files to delete.
pub fn expired(all: &[LogEntry], now: i64, days: i64) -> Vec<LogEntry> {
    let mut newest = std::collections::HashSet::new();
    let mut sorted: Vec<_> = all.iter().collect();
    sorted.sort_by_key(|l| std::cmp::Reverse(l.started));
    sorted
        .into_iter()
        .filter(|l| {
            let first = newest.insert(l.host.clone());
            !l.bookmarked && !first && days > 0 && l.started < now - days * 86_400
        })
        .cloned()
        .collect()
}

/// Delete logs older than `days` (never ones younger than `keep` days). 0 days deletes nothing.
pub fn clean_up(store: &Store, now: i64, days: i64, keep: i64) -> Result<usize> {
    if days <= 0 {
        return Ok(0);
    }
    let old = expired(&store.logs()?, now, days.max(keep));
    for l in &old {
        let _ = std::fs::remove_file(&l.path);
        store.remove_log(&l.id)?;
    }
    Ok(old.len())
}

/// Escape codes in a raw log. Built once: `search` reads every log.
static ESCAPES: LazyLock<Option<regex::Regex>> = LazyLock::new(|| {
    regex::Regex::new(
        r"\x1b\][^\x07\x1b]*(\x07|\x1b\\)|\x1b\[[0-?]*[ -/]*[@-~]|\x1b[()][0-9A-Za-z]|\x1b[=>78MDEHc]",
    )
    .ok()
});

/// The readable text of a raw log: escape codes removed.
pub fn plain(raw: &[u8]) -> String {
    let text = String::from_utf8_lossy(raw);
    let Some(rx) = ESCAPES.as_ref() else {
        return text.into_owned();
    };
    rx.replace_all(&text, "").chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect()
}

/// Lines of logs that contain `text`, in any case: (log, line number from 1, line).
pub fn search(logs: &[LogEntry], text: &str, limit: usize) -> Vec<(LogEntry, usize, String)> {
    let want = text.to_lowercase();
    let mut out = Vec::new();
    for l in logs {
        let Ok(raw) = std::fs::read(&l.path) else { continue };
        // Lowered once for the whole log. Lowering never makes or removes a line break, and looks no further
        // than the letters around it, so the lines pair up and each is what lowering it alone would give.
        let text = plain(&raw);
        let lower = text.to_lowercase();
        for (i, (line, low)) in text.lines().zip(lower.lines()).enumerate() {
            if low.contains(&want) {
                out.push((l.clone(), i + 1, line.trim_end().to_string()));
                if out.len() >= limit {
                    return out;
                }
            }
        }
    }
    out
}

pub fn folder(profile: &Path) -> PathBuf {
    profile.join("logs")
}

#[cfg(test)]
mod tests {
    use super::*;
    fn l(id: &str, host: &str, started: i64, bookmarked: bool) -> LogEntry {
        LogEntry { id: id.into(), host: host.into(), started, bookmarked, ..Default::default() }
    }
    #[test]
    fn names_are_safe() {
        assert_eq!(file_name("{host}-{date}", "x", "../../a:b", "2026-12-03", ""), "_.._a_b-2026-12-03");
        assert_eq!(file_name("..", "", "", "", ""), "session");
    }
    #[test]
    fn recording_reports_payload_and_flush_failures_once() {
        for size in [1, 65536] {
            let path = std::env::temp_dir().join(format!("sy-test-{}", crate::model::new_id()));
            let mut r = Recorder::create(&path, true, None).unwrap();
            // The read-only handle rejects both a direct write and a buffered flush on every platform.
            r.file = std::io::BufWriter::with_capacity(16, std::fs::File::open(&path).unwrap());
            r.write(&vec![b'x'; size], "1");
            assert_eq!(r.failure.is_some(), size > 16);
            r.flush();
            assert!(r.failure.is_some());
            assert_eq!(r.left, 0);
            drop(r);
            std::fs::remove_file(path).unwrap();
        }
    }
    #[test]
    fn records_with_times() {
        let p = std::env::temp_dir().join(format!("sy-log-{}", crate::model::new_id()));
        let mut r = Recorder::create(&p, true, Some(MAX_LOG)).unwrap();
        r.write(b"a\nb", "1");
        r.write(b"c\n", "2");
        r.flush();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "[1] a\n[1] bc\n");
        let e = LogEntry { path: p.to_string_lossy().into(), ..l("1", "h", 0, false) };
        assert_eq!(search(&[e], "BC", 5).first().unwrap().1, 2);
    }
    #[test]
    fn search_ignores_case_line_by_line() {
        let p = std::env::temp_dir().join(format!("sy-log-{}", crate::model::new_id()));
        // `İ` lowers to two characters, and a final `Σ` lowers by what is around it.
        std::fs::write(&p, "İSTANBUL\n\x1b[1mΟΔΟΣ\x1b[0m\r\nnone\nodos ΟΔΟΣ x\n").unwrap();
        let e = LogEntry { path: p.to_string_lossy().into(), ..l("1", "h", 0, false) };
        let found =
            |text: &str| search(std::slice::from_ref(&e), text, 9).iter().map(|f| f.1).collect::<Vec<_>>();
        assert_eq!(found("οδος"), [2, 4]);
        assert!(found("οδοσ").is_empty());
        assert_eq!(found("STANBUL"), [1]);
        assert_eq!(search(&[e], "o", 1).len(), 1, "stops at the limit");
        let _ = std::fs::remove_file(&p);
    }
    #[test]
    fn the_newest_and_bookmarked_stay() {
        let day = 86_400;
        let all = [
            l("new", "h", 99 * day, false),
            l("old", "h", 10 * day, false),
            l("kept", "h", 5 * day, true),
            l("only", "g", 0, false),
        ];
        let gone: Vec<_> = expired(&all, 100 * day, 30).into_iter().map(|l| l.id).collect();
        assert_eq!(gone, ["old"]);
        assert!(expired(&all, 100 * day, 0).is_empty());
    }
    #[test]
    fn escape_codes_are_removed() {
        assert_eq!(plain(b"\x1b]0;t\x07\x1b[1;31mhi\x1b[0m\r\n"), "hi\n");
    }
}
