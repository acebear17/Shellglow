// SPDX-License-Identifier: GPL-3.0-only
//! Local crash reports (ADR 0004 #6): when Shellglow panics, a report goes into `crashes/` in the profile.
//! It holds the version, system and build, the panic's message and backtrace, and the last lines Shellglow
//! noted, all through the redactor. The newest ten are kept; nothing is sent anywhere.

use crate::access::redact;
use std::collections::VecDeque;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};

/// How many reports are kept.
pub const KEEP: usize = 10;
/// How many noted lines a report carries.
pub const LINES: usize = 200;
/// The folder in the profile.
pub const FOLDER: &str = "crashes";
/// Left beside the reports when the app itself went down; the next start shows a notice and removes it.
const UNSEEN: &str = "unseen";

static RECENT: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());
static PROFILE: OnceLock<PathBuf> = OnceLock::new();

/// Note one line for a later report. It is redacted now, so nothing secret waits in memory for a crash.
pub fn note(line: &str) {
    let line = redact::redact(line);
    let mut recent = RECENT.lock().unwrap_or_else(PoisonError::into_inner);
    if recent.len() == LINES {
        recent.pop_front();
    }
    recent.push_back(line.chars().take(1000).collect());
}

/// Write reports for panics from now on, into `profile/crashes`. The panic is still shown as before.
pub fn install(profile: &Path) {
    if PROFILE.set(profile.to_path_buf()).is_err() {
        return;
    }
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(profile) = PROFILE.get() {
            let trace = std::backtrace::Backtrace::force_capture().to_string();
            // The window's own thread going down closes Shellglow; a task elsewhere is only stopped.
            let closes = std::thread::current().name() == Some("main");
            let _ = write(profile, &info.to_string(), &trace, closes);
        }
        before(info);
    }));
}

/// Write one report now. Returns where it went.
///
/// # Errors
/// When the folder or file can't be written.
pub fn write(profile: &Path, message: &str, backtrace: &str, closes: bool) -> std::io::Result<PathBuf> {
    let folder = profile.join(FOLDER);
    std::fs::create_dir_all(&folder)?;
    let mut text = String::new();
    let _ = writeln!(text, "Shellglow {}", env!("CARGO_PKG_VERSION"));
    let _ = writeln!(text, "System: {} {}", std::env::consts::OS, std::env::consts::ARCH);
    let build = if cfg!(debug_assertions) { "debug" } else { "release" };
    let _ = writeln!(text, "Build: {build}");
    let _ = writeln!(text, "\nWhat happened:\n{message}\n\nWhere:\n{backtrace}\n\nLast lines:");
    for line in RECENT.lock().unwrap_or_else(PoisonError::into_inner).iter() {
        let _ = writeln!(text, "{line}");
    }
    let text = redact::redact(&text);
    let path = free_name(&folder);
    crate::store::write_private(&path, text.as_bytes()).map_err(std::io::Error::other)?;
    if closes {
        let _ = std::fs::write(folder.join(UNSEEN), b"");
    }
    prune(&folder);
    Ok(path)
}

/// A name from the time in UTC that no report has yet.
fn free_name(folder: &Path) -> PathBuf {
    let format = time::macros::format_description!("[year]-[month]-[day]T[hour]-[minute]-[second]Z");
    let stamp = time::OffsetDateTime::now_utc().format(&format).unwrap_or_else(|_| "report".into());
    let mut path = folder.join(format!("{stamp}.txt"));
    let mut n = 1;
    while path.exists() {
        n += 1;
        path = folder.join(format!("{stamp}-{n}.txt"));
    }
    path
}

/// The reports there, oldest first.
pub fn reports(profile: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(profile.join(FOLDER)) else { return Vec::new() };
    let mut all: Vec<(std::time::SystemTime, PathBuf)> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "txt"))
        .map(|p| (std::fs::metadata(&p).and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH), p))
        .collect();
    all.sort();
    all.into_iter().map(|(_, p)| p).collect()
}

fn prune(folder: &Path) {
    let Some(profile) = folder.parent() else { return };
    let all = reports(profile);
    for old in all.iter().take(all.len().saturating_sub(KEEP)) {
        let _ = std::fs::remove_file(old);
    }
}

/// Whether Shellglow went down last time and nobody was told yet. Telling once is enough: the mark goes.
pub fn closed_unexpectedly(profile: &Path) -> bool {
    std::fs::remove_file(profile.join(FOLDER).join(UNSEEN)).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_holds_what_happened_without_secrets_and_ten_are_kept() {
        let profile = std::env::temp_dir().join(format!("shellglow-crash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&profile);
        note("connecting to web with password=hunter2");
        let path =
            write(&profile, "boom token=ghp_abcdefghijklmnopqrstuvwxyz0123456789", "at main", true).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("Shellglow ") && text.contains("System: ") && text.contains("boom"), "{text}");
        assert!(text.contains("connecting to web"));
        for secret in ["hunter2", "ghp_abcdefghijklmnopqrstuvwxyz0123456789"] {
            assert!(!text.contains(secret), "{secret}");
        }
        assert!(closed_unexpectedly(&profile));
        assert!(!closed_unexpectedly(&profile), "said once");
        for _ in 0..KEEP {
            std::thread::sleep(std::time::Duration::from_millis(15));
            write(&profile, "again", "", false).unwrap();
        }
        let kept = reports(&profile);
        assert_eq!(kept.len(), KEEP);
        assert!(!kept.contains(&path), "the oldest went");
        assert!(!closed_unexpectedly(&profile), "a task that stopped doesn't close the app");
        let _ = std::fs::remove_dir_all(profile);
    }
}
