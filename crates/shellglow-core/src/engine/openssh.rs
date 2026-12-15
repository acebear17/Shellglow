// SPDX-License-Identifier: GPL-3.0-only
//! The engine's narrow doors to OpenSSH configurations (ADR 0045): reading the person's own file with what it
//! includes, the policy that bears on it, and a live source when settings allow one. Nothing here writes a
//! configuration file. Only applying a reviewed preview changes saved hosts.

use super::{Core, Preview};
use crate::export::Bundle;
use crate::import::{self, MergeReport, MergedHost};
use crate::model::{Host, Protocol};
use crate::openssh::source::{FROM_FILE, FROM_LINE, FROM_NAME, FROM_ROOT};
use crate::openssh::{Config, Context, LoadError, LoadOptions, LocalSource, Restrictions};
use crate::words;
use crate::{Error, Result};
use std::collections::{HashMap, HashSet};
use std::path::Path;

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

/// Kept only until the preview closes. No import file can provide its own merge plan.
#[derive(Clone, Debug)]
pub(super) struct Plan {
    before: Bundle,
    after: Bundle,
    report: MergeReport,
    local: bool,
    watching: Option<std::sync::Arc<crate::openssh::Probe>>,
}

impl Preview {
    pub fn is_refresh(&self) -> bool {
        self.plan.is_some()
    }
}

impl Core {
    pub fn preview_ssh_file(&self, path: &Path) -> Result<Preview> {
        let path = std::path::absolute(path)?;
        let cx = Context::detached();
        let source = LocalSource::new("file", &path, LoadOptions::untrusted(), cx.clone());
        self.preview_source(source, cx, false)
    }

    pub(super) fn preview_source(
        &self,
        mut source: LocalSource,
        cx: Context,
        local: bool,
    ) -> Result<Preview> {
        source.set_restrictions(self.openssh_restrictions());
        let changes = source.refresh();
        if let Some(error) = changes.error {
            let why = changes.diagnostics.first().map_or(error.as_str(), |d| &d.message);
            return Err(Error::Invalid(format!("{} · {why}", source.path().display())));
        }
        let config = source.config().ok_or(Error::Cancelled)?;
        let mut found = import::vet(import::import_ssh_config_from(config, &cx));
        super::key_files::warn(&mut found);
        let before = self.bundle()?;
        let mut after = before.clone();
        let mut report = reconcile(&source, &mut after, found.clone());
        let mut preview = Self::preview_rows(found, &after, &report);
        preview.details = inspect(&source);
        if !report.updated.is_empty() {
            preview.warnings.insert(0, words::say("Review each change. Applying replaces the listed saved values and keeps your sign-in settings. Cancel to keep all saved values."));
        }
        report.warnings.clone_from(&preview.warnings);
        let watching = (local && self.openssh_watch()).then(|| std::sync::Arc::new(config.baseline()));
        preview.plan = Some(Box::new(Plan { before, after, report, local, watching }));
        Ok(preview)
    }

    /// Watch only a visible preview. Closing it releases the probe and stops polling.
    pub fn preview_changed(&self, p: &Preview) -> Option<impl Future<Output = bool> + Send + 'static> {
        let baseline = std::sync::Arc::downgrade(p.plan.as_ref()?.watching.as_ref()?);
        let settings = self.settings.clone();
        Some(async move {
            use std::time::{Duration, Instant};
            let mut watcher = crate::openssh::Watcher::new(Duration::from_millis(500));
            loop {
                tokio::time::sleep(Duration::from_secs(2)).await;
                let Some(probe) = baseline.upgrade() else {
                    return false;
                };
                if settings.text(SOURCE) != "watch" {
                    return false;
                }
                let copy = probe.clone();
                let Ok(now) = tokio::task::spawn_blocking(move || copy.again()).await else {
                    return false;
                };
                if watcher.observe(&probe, now, Instant::now()) {
                    return true;
                }
            }
        })
    }

    /// Apply exactly the changes shown. A stale preview must never overwrite a later edit.
    pub fn apply_preview(&self, p: Preview) -> Result<(MergeReport, Option<u64>)> {
        let Some(plan) = p.plan else {
            return self.add_import(p.found);
        };
        if (plan.local && self.settings.text(SOURCE) == "off") || self.bundle()? != plan.before {
            return Err(Error::Invalid(words::say("Saved hosts or policy changed. Read the file again.")));
        }
        self.commit_import(plan.after, plan.report)
    }
}

fn endpoint(h: &Host) -> String {
    format!(
        "{}@{}:{} · ServerAliveInterval {}",
        h.options.username.as_deref().unwrap_or("—"),
        h.address,
        h.options.port.unwrap_or(22),
        h.options.keepalive_secs.map_or("—".into(), |s| s.to_string())
    )
}

fn reconcile(source: &LocalSource, all: &mut Bundle, mut found: import::Imported) -> MergeReport {
    let changes = source.reconcile(&all.hosts);
    let mut prior = MergeReport::default();
    let mut matches = HashMap::new();
    let mut by_name: HashMap<_, _> = changes.present.into_iter().map(|(id, name)| (name, id)).collect();
    let clashes: HashSet<_> = changes.clashes.into_iter().map(|(_, name)| name).collect();
    for (_, name) in changes.orphaned {
        prior
            .warnings
            .push(format!("{name} · {}", words::say("No longer in the file. The saved host stays.")));
    }
    let key_paths = |keys: &[crate::model::Key]| {
        keys.iter()
            .map(|k| (k.id.clone(), (k.path.clone(), k.certificate.clone())))
            .collect::<HashMap<_, _>>()
    };
    let stored = key_paths(&all.keys);
    let incoming = key_paths(&found.keys);
    let mut saved: HashMap<_, _> = all.hosts.iter_mut().map(|h| (h.id.clone(), h)).collect();
    found.hosts.retain(|new| {
        let Some(name) = new.extra.get(FROM_NAME) else {
            return true;
        };
        let Some(id) = by_name.remove(name) else {
            if clashes.contains(name) {
                prior.warnings.push(format!(
                    "{name} · {}",
                    words::say("A local host already has this name. It stays unchanged.")
                ));
                return false;
            }
            return true;
        };
        let Some(old) = saved.get_mut(&id) else {
            return false;
        };
        if old.protocol != Protocol::Ssh || crate::managed::is_managed(&id) {
            prior.warnings.push(format!(
                "{name} · {}",
                words::say("A local host already has this name. It stays unchanged.")
            ));
            return false;
        }
        if old.options.key.as_ref().and_then(|k| stored.get(k))
            != new.options.key.as_ref().and_then(|k| incoming.get(k))
        {
            prior.warnings.push(format!(
                "{name} · {}",
                words::say(
                    "The key or certificate differs. The saved choice stays. Edit the host to change it."
                )
            ));
        }
        matches.insert(new.id.clone(), id.clone());
        let row = MergedHost { id, label: old.label.clone() };
        let before = endpoint(old);
        let original = (**old).clone();
        old.address.clone_from(&new.address);
        old.options.port = new.options.port;
        old.options.username.clone_from(&new.options.username);
        old.options.keepalive_secs = new.options.keepalive_secs;
        for key in [FROM_FILE, FROM_LINE, FROM_ROOT, FROM_NAME, import::ALIASES] {
            if let Some(value) = new.extra.get(key) {
                old.extra.insert(key.into(), value.clone());
            } else {
                old.extra.remove(key);
            }
        }
        if **old == original {
            prior.skipped.push(row);
        } else {
            let after = endpoint(old);
            if before != after {
                prior.warnings.push(format!("{name} ({}) · {before} → {after}", old.label));
            } else {
                prior.warnings.push(format!(
                    "{name} · {}:{}",
                    new.extra.get(FROM_FILE).map_or("", String::as_str),
                    new.extra.get(FROM_LINE).map_or("", String::as_str)
                ));
            }
            prior.updated.push(row);
        }
        false
    });
    // Existing hosts keep their credentials, jumps, commands, forwards and trust decisions.
    let used: HashSet<_> =
        found.hosts.iter().flat_map(|h| h.options.jump.iter().flatten().cloned()).collect();
    found.hosts.retain(|h| !import::is_hidden(h) || used.contains(&h.id));
    let keys: HashSet<_> = found.hosts.iter().filter_map(|h| h.options.key.as_ref()).collect();
    found.keys.retain(|k| keys.contains(&k.id));
    let hosts: HashSet<_> = found.hosts.iter().map(|h| &h.id).collect();
    found.forwards.retain(|f| hosts.contains(&f.host));
    // Never let address matching fold a declaration into a different saved host.
    let mut saved = std::mem::take(&mut all.hosts);
    let mut report = import::merge_mapped(all, found, matches);
    saved.append(&mut all.hosts);
    all.hosts = saved;
    report.updated.extend(prior.updated);
    report.skipped.extend(prior.skipped);
    report.warnings.extend(prior.warnings);
    report
}

// Only display non-secret, supported values. In particular do not echo SetEnv or commands.
fn inspect(source: &LocalSource) -> Vec<String> {
    let mut lines = Vec::new();
    for host in source.hosts().into_iter().filter(|h| !h.ignored) {
        let e = &host.effective;
        let mut text = format!("{} · {}:{}", host.name, host.file.display(), host.line);
        for s in &e.settings {
            if !matches!(
                s.key.as_str(),
                "user"
                    | "hostname"
                    | "port"
                    | "serveraliveinterval"
                    | "proxyjump"
                    | "identityfile"
                    | "certificatefile"
                    | "compression"
                    | "identitiesonly"
            ) {
                continue;
            }
            for v in &s.values {
                if let Some(at) = v.origin.place()
                    && !import::pasted(v.first())
                    && !v.first().contains(char::is_control)
                {
                    text.push_str(&format!("\n{} {} · {}:{}", s.name, v.first(), at.file.display(), at.line));
                }
            }
        }
        for issue in e.unresolved() {
            text.push_str(&format!("\n{} · {}", issue.name, issue.why));
        }
        lines.push(text);
    }
    lines
}
