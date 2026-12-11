// SPDX-License-Identifier: GPL-3.0-only
//! The engine's narrow doors to OpenSSH configurations (ADR 0045): reading the person's own file with what it
//! includes, the policy that bears on it, and a live source when settings allow one. Nothing here writes a
//! configuration file or changes a saved host.

use super::Core;
use crate::openssh::{Config, Context, LoadError, LoadOptions, LocalSource, Restrictions};
use crate::{Error, Result};

/// How the person's own configuration is used: `off`, `manual` (read when asked) or `watch`.
pub const SOURCE: &str = "ssh_config.local_source";

impl Core {
    /// What policy decides about OpenSSH configurations.
    pub fn openssh_restrictions(&self) -> Restrictions {
        Restrictions::from_settings(&self.settings)
    }

    /// `~/.ssh/config` and what it includes from `~/.ssh` and the system SSH folder.
    pub fn openssh_user_config(&self) -> Result<Config> {
        let home = dirs::home_dir().ok_or_else(|| Error::NotFound("a home folder".into()))?;
        let path = home.join(".ssh").join("config");
        Config::load(&path, &LoadOptions::user(&home)).map_err(|e| match e {
            LoadError::Missing(_) => Error::NotFound("an SSH config file on this computer".into()),
            other => Error::Invalid(other.to_string()),
        })
    }

    /// The person's own configuration as a live host inventory, not yet read; `None` when
    /// `ssh_config.local_source` is off. Whoever holds it decides when to refresh or watch it.
    pub fn openssh_user_source(&self) -> Option<LocalSource> {
        if self.settings.text(SOURCE) == "off" {
            return None;
        }
        let home = dirs::home_dir()?;
        let mut source = LocalSource::user(&home, Context::from_system());
        source.set_restrictions(self.openssh_restrictions());
        Some(source)
    }

    /// Whether the person's own configuration should be watched for changes.
    pub fn openssh_watch(&self) -> bool {
        self.settings.text(SOURCE) == "watch"
    }
}
