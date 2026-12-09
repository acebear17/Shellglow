// SPDX-License-Identifier: GPL-3.0-only
//! The keyboard shortcuts as the window and Assist read them, and changing them (ADR 0033).

use super::Core;
use crate::shortcuts::{self, Problem, Shortcuts};
use crate::{Error, Result};
use std::sync::{Arc, PoisonError};

/// Why a change to the shortcuts wasn't made.
#[derive(Debug)]
pub enum ShortcutChange {
    /// The change itself can't be made (keys taken, kept by the system...): nothing was written.
    Refused(Problem),
    /// It couldn't be kept (the organisation manages the list, or the settings couldn't be written).
    NotKept(Error),
}

impl Core {
    /// Every action's keys now. Cheap: read on every key.
    #[must_use]
    pub fn shortcuts(&self) -> Arc<Shortcuts> {
        self.shortcuts.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Whether the organisation manages the whole list of shortcuts.
    #[must_use]
    pub fn shortcuts_managed(&self) -> bool {
        self.settings.get(shortcuts::SETTING).locked
    }

    /// Change the shortcuts: `change` works on a copy, which is kept (only its changes) and used from then on
    /// when it succeeds. Nothing changes otherwise.
    ///
    /// # Errors
    /// What `change` refused, or why it couldn't be kept.
    pub fn change_shortcuts(
        &self,
        change: impl FnOnce(&mut Shortcuts) -> std::result::Result<(), Problem>,
    ) -> std::result::Result<(), ShortcutChange> {
        let mut next = (*self.shortcuts()).clone();
        change(&mut next).map_err(ShortcutChange::Refused)?;
        self.keep_shortcuts(&next).map_err(ShortcutChange::NotKept)
    }

    fn keep_shortcuts(&self, next: &Shortcuts) -> Result<()> {
        shortcuts::save(&self.settings, next)?;
        // Read back as the settings now say, the organisation's choices included.
        let fresh = shortcuts::from_settings(&self.settings, next.os());
        *self.shortcuts.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(fresh);
        Ok(())
    }
}
