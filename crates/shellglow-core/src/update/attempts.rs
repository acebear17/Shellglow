// SPDX-License-Identifier: GPL-3.0-only
//! Attempts to update on Windows, from before the installer runs until the person was told how it went.
//!
//! A copy of Shellglow kept beside the download runs the installer (`super::finish_update`) and leaves its answer there.
//! Who will tell it isn't known then: the copy that opens next, one the person opened meanwhile, or one that starts much
//! later. So the profile keeps which attempts still wait to be told, and any window of that profile does it. What isn't on
//! that record is never told, whatever is left in the folder.

use super::{
    INSTALLER_RESULT, InstallerSaid, LONGEST_RESULT, installer_said, installer_told, is_attempt, read_start,
};
use crate::Result;
use crate::store::Store;
use std::io::ErrorKind;
use std::path::PathBuf;

/// The setting an attempt is kept under, with its name after this: when it began, in seconds since 1970.
const BEGUN: &str = "updates.attempt.";

/// The setting that says the answer without a name, as copies up to 0.3.1 leave it, was told or is older than an
/// attempt with one.
const UNNAMED: &str = "updates.unnamed";

/// How long an attempt waits for an answer that can be read. Its installer may be waiting for a password, not for longer
/// than this.
const PATIENCE: u64 = 24 * 60 * 60;

/// What the Windows installer answered to one attempt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Answer {
    /// None when a copy up to 0.3.1 left it.
    attempt: Option<String>,
    code: i32,
    /// What the person should hear about it.
    pub(crate) said: Option<InstallerSaid>,
}

impl Answer {
    fn of(attempt: &str, text: &str) -> Self {
        // Written whole or not at all, so anything else is damaged: nothing is known then, and nothing told.
        let code = text.split_whitespace().next().and_then(|c| c.parse().ok()).unwrap_or(0);
        Self { attempt: Some(attempt.into()), code, said: installer_told(text) }
    }

    /// The answer of a copy up to 0.3.1: its exit code and no more.
    fn unnamed(text: &str) -> Option<Self> {
        let code = text.trim().parse().ok()?;
        Some(Self { attempt: None, code, said: installer_said(code) })
    }

    /// It is the answer to this attempt, and the version that was there stayed.
    pub(crate) fn installed_nothing(&self, attempt: &str) -> bool {
        self.attempt.as_deref() == Some(attempt) && !matches!(self.code, 0 | 1641 | 3010)
    }
}

/// The attempts of one profile, and the folder their downloads and answers are in.
pub(crate) struct Attempts {
    store: Store,
    folder: PathBuf,
}

/// The file with the answer of one attempt.
pub(crate) fn result_of(attempt: &str) -> String {
    format!("{INSTALLER_RESULT}-{attempt}")
}

/// Where the installer writes its errors.
pub(super) fn errors_of(attempt: &str) -> String {
    format!("installer-errors-{attempt}.log")
}

/// The copy of Shellglow that runs the installer.
pub(crate) fn helper_of(attempt: &str) -> String {
    format!("shellglow-update-{attempt}.exe")
}

impl Attempts {
    pub(crate) fn new(store: Store, folder: PathBuf) -> Self {
        Self { store, folder }
    }

    /// Puts an attempt on record, before anything of it runs, and names it.
    pub(crate) fn begin(&self, now: u64) -> Result<String> {
        self.store.set_setting(UNNAMED, &true)?;
        let attempt = crate::model::new_id();
        self.store.set_setting(&format!("{BEGUN}{attempt}"), &now)?;
        Ok(attempt)
    }

    /// Takes an attempt off the record, and what is left of it out of the folder: nothing is told about it any more.
    pub(crate) fn forget(&self, attempt: &str) -> Result<()> {
        // The record first: a file that can't be removed isn't told again.
        self.store.clear_setting(&format!("{BEGUN}{attempt}"))?;
        let result = result_of(attempt);
        for name in [format!("{result}.part"), result, errors_of(attempt), helper_of(attempt)] {
            // What isn't there, or is still held, is no matter: nothing reads it any more, and `clear` comes by again.
            let _ = std::fs::remove_file(self.folder.join(name));
        }
        Ok(())
    }

    /// Takes an answer off the record, once the person was told it or there is nothing to tell.
    pub(crate) fn done(&self, answer: &Answer) -> Result<()> {
        match &answer.attempt {
            Some(attempt) => self.forget(attempt),
            None => {
                self.store.set_setting(UNNAMED, &true)?;
                let _ = std::fs::remove_file(self.folder.join(INSTALLER_RESULT));
                Ok(())
            }
        }
    }

    /// The first answer nobody was told yet, of the attempt that began first. It stays on record until it is `done`.
    pub(crate) fn next(&self, now: u64) -> Result<Option<Answer>> {
        for (attempt, begun) in self.on_record()? {
            match self.read(&result_of(&attempt)) {
                Ok(text) => return Ok(Some(Answer::of(&attempt, &text))),
                // None yet, or another program holds it for the moment: until it has waited long enough. A clock that was
                // set back doesn't make it wait for ever.
                Err(_) if now.abs_diff(begun) < PATIENCE => {}
                Err(e) => {
                    log::info!("an update that began a day ago or more left no answer: {e}");
                    self.forget(&attempt)?;
                }
            }
        }
        self.unnamed()
    }

    /// What a copy up to 0.3.1 left, unless it was told or is older than an attempt with a name.
    fn unnamed(&self) -> Result<Option<Answer>> {
        if self.store.setting(UNNAMED)? == Some(true) {
            return Ok(None);
        }
        Ok(self.read(INSTALLER_RESULT).ok().and_then(|text| Answer::unnamed(&text)))
    }

    /// Removes what earlier updates left in the folder, as far as nothing holds it. Not while an attempt has no answer
    /// yet: its installer may still have to open the download. An answer nobody was told yet stays.
    pub(crate) fn clear(&self) -> Result<()> {
        let mut kept = Vec::new();
        for (attempt, _) in self.on_record()? {
            let result = result_of(&attempt);
            if !self.folder.join(&result).exists() {
                return Ok(());
            }
            kept.push(result);
        }
        if self.unnamed()?.is_some() {
            kept.push(INSTALLER_RESULT.into());
        }
        let all = match std::fs::read_dir(&self.folder) {
            Ok(all) => all,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e.into()),
        };
        for entry in all {
            let entry = entry?;
            if kept.iter().any(|name| entry.file_name() == name.as_str()) {
                continue;
            }
            // What can't be removed now is tried again at the next start.
            let _ = if entry.file_type()?.is_dir() {
                std::fs::remove_dir_all(entry.path())
            } else {
                std::fs::remove_file(entry.path())
            };
        }
        // Only when it is empty.
        let _ = std::fs::remove_dir(&self.folder);
        Ok(())
    }

    /// The attempts nobody was told about yet, the one that began first in front.
    fn on_record(&self) -> Result<Vec<(String, u64)>> {
        let mut all: Vec<(String, u64)> = self
            .store
            .settings_under(BEGUN)?
            .into_iter()
            // The name becomes part of a file's name.
            .filter(|(attempt, _)| is_attempt(attempt))
            .map(|(attempt, begun)| (attempt, begun.as_u64().unwrap_or(0)))
            .collect();
        all.sort_by(|(a, first), (b, second)| (first, a).cmp(&(second, b)));
        Ok(all)
    }

    fn read(&self, name: &str) -> std::io::Result<String> {
        let start = read_start(&self.folder.join(name), LONGEST_RESULT)?;
        Ok(String::from_utf8_lossy(&start).into_owned())
    }
}
