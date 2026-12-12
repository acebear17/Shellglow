// SPDX-License-Identifier: GPL-3.0-only
//! A configuration file kept as a live host inventory: read when asked, optionally watched, the last valid
//! reading kept when a new one fails. A source only reads: it never writes the person's files, and never
//! adds, changes or removes a host Shellglow saved (ADR 0045).

use super::load::{BlockKind, Config, Diagnostic, LoadOptions, Probe, Severity};
use super::policy::Restrictions;
use super::resolve::{Conflict, Effective, Mode, Origin, Request, Unresolved, resolve};
use super::{Context, Declared};
use crate::model::Host;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// `Host::extra` key: the configuration file a host was imported from.
pub const FROM_FILE: &str = "ssh_config.source";
/// The configuration it was read through: the file that includes the one above, or the same.
pub const FROM_ROOT: &str = "ssh_config.root";
/// `Host::extra` key: the line of its `Host` declaration.
pub const FROM_LINE: &str = "ssh_config.line";
/// `Host::extra` key: the name the configuration gives it.
pub const FROM_NAME: &str = "ssh_config.name";

/// A host the configuration declares.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InventoryHost {
    pub name: String,
    /// The file and line of the `Host` line that first names it.
    pub file: PathBuf,
    pub line: usize,
    /// Marked `# shellglow:ignore`.
    pub ignored: bool,
    pub effective: Effective,
}

/// What a refresh found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub modified: Vec<String>,
    /// Problems in the files read.
    pub diagnostics: Vec<Diagnostic>,
    /// Those problems are not the ones the refresh before this one found.
    pub diagnostics_changed: bool,
    /// Why the files could not be read, or were refused.
    pub error: Option<String>,
    /// The refresh before this one failed and this one did not.
    pub recovered: bool,
    /// The new reading was refused and the last valid one is still in use.
    pub kept_previous: bool,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty() && self.modified.is_empty()
    }
}

/// A source's state, for a list of sources.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceStatus {
    pub id: String,
    pub path: PathBuf,
    /// Whether a reading is in use.
    pub loaded: bool,
    /// Counts readings that were taken into use.
    pub generation: u64,
    pub hosts: usize,
    pub files: Vec<PathBuf>,
    pub errors: usize,
    pub warnings: usize,
    /// Why the last refresh failed.
    pub last_error: Option<String>,
    /// The last refresh failed and an earlier reading is in use.
    pub using_previous: bool,
}

/// How saved hosts and the inventory line up. Nothing is changed: this is for a person to act on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reconciliation {
    /// Names in the configuration with no saved host from this source.
    pub new: Vec<String>,
    /// Saved hosts from this source whose name is still declared: (host id, name).
    pub present: Vec<(String, String)>,
    /// Saved hosts from this source whose name is gone. They stay saved.
    pub orphaned: Vec<(String, String)>,
    /// Names in the configuration that a host saved independently already uses: (host id, name).
    pub clashes: Vec<(String, String)>,
}

#[derive(Clone, Debug)]
struct Snapshot {
    config: Config,
    hosts: BTreeMap<String, InventoryHost>,
}

/// One configuration file used as a host inventory.
#[derive(Clone, Debug)]
pub struct LocalSource {
    id: String,
    path: PathBuf,
    options: LoadOptions,
    cx: Context,
    restrictions: Restrictions,
    snapshot: Option<Snapshot>,
    /// How the files looked at the last refresh, whether or not it was taken into use: a reading that was
    /// refused is not tried again until something changes.
    seen: Option<Probe>,
    last_error: Option<String>,
    /// The problems the last refresh found, also when its reading was refused.
    problems: Vec<Diagnostic>,
    using_previous: bool,
    generation: u64,
}

/// How many names times blocks, patterns and settings an inventory resolves: each name is looked up in every
/// block, so a small file can ask for a great deal. Thousands of hosts stay well below it.
const MOST_WORK: usize = 100_000_000;

impl LocalSource {
    pub fn new(id: &str, path: &Path, options: LoadOptions, cx: Context) -> Self {
        Self {
            id: id.to_string(),
            path: path.to_path_buf(),
            options,
            cx,
            restrictions: Restrictions::default(),
            snapshot: None,
            seen: None,
            last_error: None,
            problems: Vec::new(),
            using_previous: false,
            generation: 0,
        }
    }

    /// The person's own `~/.ssh/config`.
    pub fn user(home: &Path, cx: Context) -> Self {
        Self::new("user", &home.join(".ssh").join("config"), LoadOptions::user(home), cx)
    }

    /// Policy to mark resolved hosts with.
    pub fn set_restrictions(&mut self, restrictions: Restrictions) {
        self.restrictions = restrictions;
        if let Some(s) = &mut self.snapshot {
            for h in s.hosts.values_mut() {
                h.effective.apply_policy(&self.restrictions);
            }
        }
    }

    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Read the files again. A reading that fails, or that OpenSSH would refuse, does not replace a valid
    /// one already in use.
    pub fn refresh(&mut self) -> Changes {
        // Looked at before reading, so a change made meanwhile is noticed afterwards.
        let before = self.seen.as_ref().map_or_else(|| Probe::of(&self.path), Probe::again);
        let config = match Config::load(&self.path, &self.options) {
            Ok(config) => config,
            Err(e) => {
                self.seen = Some(before);
                return self.refuse(e.to_string(), Vec::new());
            }
        };
        self.seen = Some(config.baseline());
        let diagnostics = config.diagnostics.clone();
        if config.has_errors() {
            let error = format!("the configuration has {} errors OpenSSH would refuse", config.errors);
            return self.refuse(error, diagnostics);
        }
        let Some(hosts) = self.inventory(&config) else {
            return self.refuse("the configuration declares too many hosts to look up".into(), diagnostics);
        };
        let mut changes = Changes {
            diagnostics_changed: diagnostics != self.problems,
            recovered: self.last_error.is_some(),
            ..Changes::default()
        };
        self.problems.clone_from(&diagnostics);
        changes.diagnostics = diagnostics;
        let before = self.snapshot.as_ref().map(|s| &s.hosts);
        for (key, host) in &hosts {
            match before.and_then(|b| b.get(key)) {
                None => changes.added.push(host.name.clone()),
                // Not the line: it moves with every edit above it.
                Some(old)
                    if old.effective.lines() != host.effective.lines()
                        || (old.ignored, &old.file) != (host.ignored, &host.file) =>
                {
                    changes.modified.push(host.name.clone());
                }
                Some(_) => {}
            }
        }
        for (key, old) in before.into_iter().flatten() {
            if !hosts.contains_key(key) {
                changes.removed.push(old.name.clone());
            }
        }
        self.snapshot = Some(Snapshot { config, hosts });
        self.generation += 1;
        self.last_error = None;
        self.using_previous = false;
        changes
    }

    /// Leave a reading out of use, and keep the last valid one if there is one.
    fn refuse(&mut self, error: String, diagnostics: Vec<Diagnostic>) -> Changes {
        self.using_previous = self.snapshot.is_some();
        let error =
            if self.using_previous { format!("{error}; the last valid reading is kept") } else { error };
        self.last_error = Some(error.clone());
        let diagnostics_changed = diagnostics != self.problems;
        self.problems.clone_from(&diagnostics);
        Changes {
            diagnostics,
            diagnostics_changed,
            error: Some(error),
            kept_previous: self.using_previous,
            ..Changes::default()
        }
    }

    /// Every declared host, resolved; `None` when that would take too long.
    fn inventory(&self, config: &Config) -> Option<BTreeMap<String, InventoryHost>> {
        let patterns: usize = config
            .blocks
            .iter()
            .map(|b| match &b.kind {
                BlockKind::Host(patterns) => patterns.len(),
                _ => 1,
            })
            .sum();
        let each = config.items.len().saturating_add(patterns);
        if config.declared().len().saturating_mul(each) > MOST_WORK {
            return None;
        }
        let mut out = BTreeMap::new();
        let mut inactive: BTreeMap<String, Effective> = BTreeMap::new();
        for Declared { name, block, at, ignored } in config.declarations() {
            if out.contains_key(&name) {
                continue;
            }
            let mut effective = match inactive.remove(&name) {
                Some(resolved) => resolved,
                None => resolve(config, &Request::host(&name), &self.cx, Mode::OpenSsh),
            };
            // A name declared in a block that does not apply to it (inside a conditional include) is not a
            // host OpenSSH would use; a later block may still declare it.
            if !effective.active.contains(&block) {
                inactive.insert(name, effective);
                continue;
            }
            effective.apply_policy(&self.restrictions);
            let file = config.path(at.file).map(PathBuf::from).unwrap_or_default();
            out.insert(name.clone(), InventoryHost { name, file, line: at.line, ignored, effective });
        }
        Some(out)
    }

    /// Whether the files look different from the last refresh (sizes, times and folder listings).
    pub fn changed_on_disk(&self) -> bool {
        match &self.seen {
            Some(s) => s.again() != *s,
            None => self.path.exists(),
        }
    }

    /// The files as they were at the last refresh, and as they are now.
    pub fn probes(&self) -> Option<(Probe, Probe)> {
        self.seen.as_ref().map(|s| (s.clone(), s.again()))
    }

    /// The hosts the configuration declares, by name.
    pub fn hosts(&self) -> Vec<&InventoryHost> {
        self.snapshot.as_ref().map(|s| s.hosts.values().collect()).unwrap_or_default()
    }

    pub fn host(&self, name: &str) -> Option<&InventoryHost> {
        self.snapshot.as_ref()?.hosts.get(name)
    }

    /// Resolve any name, declared or not, as `ssh -G name` would.
    pub fn resolve(&self, request: &Request) -> Option<Effective> {
        let config = &self.snapshot.as_ref()?.config;
        let mut effective = resolve(config, request, &self.cx, Mode::OpenSsh);
        effective.apply_policy(&self.restrictions);
        Some(effective)
    }

    /// Where one setting of a host came from.
    pub fn origin(&self, host: &str, setting: &str) -> Option<Origin> {
        self.resolve(&Request::host(host))?.origin(setting).cloned()
    }

    /// What Shellglow will not do as the configuration says, for a host.
    pub fn unresolved(&self, host: &str) -> Vec<Unresolved> {
        self.resolve(&Request::host(host)).map(|e| e.unresolved()).unwrap_or_default()
    }

    /// Values that lost to a different, earlier one, for a host.
    pub fn conflicts(&self, host: &str) -> Vec<Conflict> {
        self.resolve(&Request::host(host)).map(|e| e.conflicts()).unwrap_or_default()
    }

    pub fn config(&self) -> Option<&Config> {
        self.snapshot.as_ref().map(|s| &s.config)
    }

    /// The problems the last refresh found, also when its reading was refused.
    pub fn diagnostics(&self) -> Vec<Diagnostic> {
        self.problems.clone()
    }

    pub fn status(&self) -> SourceStatus {
        let diagnostics = self.diagnostics();
        let count = |s: Severity| diagnostics.iter().filter(|d| d.severity == s).count();
        SourceStatus {
            id: self.id.clone(),
            path: self.path.clone(),
            loaded: self.snapshot.is_some(),
            generation: self.generation,
            hosts: self.snapshot.as_ref().map_or(0, |s| s.hosts.len()),
            files: self
                .config()
                .map(|c| c.files.iter().map(|f| f.path.clone()).collect())
                .unwrap_or_default(),
            errors: count(Severity::Error),
            warnings: count(Severity::Warning),
            last_error: self.last_error.clone(),
            using_previous: self.using_previous,
        }
    }

    /// How saved hosts line up with the inventory. A host whose `ssh_config.root` names this file came
    /// from it; any other host is independent and is never matched by name alone.
    pub fn reconcile(&self, saved: &[Host]) -> Reconciliation {
        let from_here = |h: &&Host| {
            h.extra
                .get(FROM_ROOT)
                .or_else(|| h.extra.get(FROM_FILE))
                .is_some_and(|f| Path::new(f) == self.path)
        };
        let mut out = Reconciliation::default();
        let mut claimed = std::collections::BTreeSet::new();
        for h in saved.iter().filter(from_here) {
            let name = h.extra.get(FROM_NAME).cloned().unwrap_or_else(|| h.label.clone());
            if self.host(&name).is_some() {
                claimed.insert(name.clone());
                out.present.push((h.id.clone(), name));
            } else {
                out.orphaned.push((h.id.clone(), name));
            }
        }
        for host in self.hosts().into_iter().filter(|h| !h.ignored) {
            if claimed.contains(&host.name) {
                continue;
            }
            let independent =
                saved.iter().filter(|h| !from_here(h)).find(|h| h.label.eq_ignore_ascii_case(&host.name));
            match independent {
                Some(h) => out.clashes.push((h.id.clone(), host.name.clone())),
                None => out.new.push(host.name.clone()),
            }
        }
        out
    }
}

/// Every configuration source in use, in order of precedence: a name declared by an earlier source is
/// resolved there.
#[derive(Clone, Debug, Default)]
pub struct Sources {
    list: Vec<LocalSource>,
}

impl Sources {
    /// Add a source; one with the same id is replaced.
    pub fn add(&mut self, source: LocalSource) {
        self.list.retain(|s| s.id != source.id);
        self.list.push(source);
    }
    pub fn remove(&mut self, id: &str) -> Option<LocalSource> {
        let at = self.list.iter().position(|s| s.id == id)?;
        Some(self.list.remove(at))
    }
    /// Every source and its state.
    pub fn list(&self) -> Vec<SourceStatus> {
        self.list.iter().map(LocalSource::status).collect()
    }
    pub fn get(&self, id: &str) -> Option<&LocalSource> {
        self.list.iter().find(|s| s.id == id)
    }
    pub fn get_mut(&mut self, id: &str) -> Option<&mut LocalSource> {
        self.list.iter_mut().find(|s| s.id == id)
    }
    /// Read every source again.
    pub fn refresh_all(&mut self) -> Vec<(String, Changes)> {
        self.list.iter_mut().map(|s| (s.id.clone(), s.refresh())).collect()
    }
    /// A name resolved by the first source that declares it: the source's id and the configuration.
    pub fn resolve(&self, request: &Request) -> Option<(String, Effective)> {
        let source = self.list.iter().find(|s| s.host(&request.host).is_some())?;
        Some((source.id.clone(), source.resolve(request)?))
    }
}

/// Decides when to read again: once the files have changed and then stayed the same for a while, so an
/// editor saving in several steps causes one reload.
#[derive(Clone, Debug)]
pub struct Watcher {
    debounce: Duration,
    seen: Option<Probe>,
    since: Option<Instant>,
}

impl Watcher {
    pub fn new(debounce: Duration) -> Self {
        Self { debounce, seen: None, since: None }
    }

    /// Given the reading in use and the files now: whether to refresh.
    pub fn observe(&mut self, baseline: &Probe, now_probe: Probe, now: Instant) -> bool {
        if *baseline == now_probe {
            self.seen = None;
            self.since = None;
            return false;
        }
        if self.seen.as_ref() != Some(&now_probe) {
            self.seen = Some(now_probe);
            self.since = Some(now);
            return false;
        }
        let settled = self.since.is_some_and(|s| now.saturating_duration_since(s) >= self.debounce);
        if settled {
            self.seen = None;
            self.since = None;
        }
        settled
    }
}

/// Watch a source by looking at its files every `every`, refreshing after they settle for `debounce`, and
/// sending each refresh's changes. Stops when the receiver is dropped. Uses no file system notification
/// service, so it works the same everywhere and adds no dependency (ADR 0045).
pub fn watch(
    source: Arc<Mutex<LocalSource>>,
    every: Duration,
    debounce: Duration,
    tell: tokio::sync::mpsc::UnboundedSender<Changes>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut watcher = Watcher::new(debounce);
        loop {
            tokio::time::sleep(every).await;
            if tell.is_closed() {
                return;
            }
            let source = source.clone();
            let mut w = watcher.clone();
            let tick = tokio::task::spawn_blocking(move || {
                let mut s = source.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                let due = match s.probes() {
                    Some((baseline, now)) => w.observe(&baseline, now, Instant::now()),
                    // Nothing read yet: read as soon as the file is there.
                    None => s.path().exists(),
                };
                (due.then(|| s.refresh()), w)
            })
            .await;
            let Ok((changes, w)) = tick else { return };
            watcher = w;
            if let Some(changes) = changes
                && (!changes.is_empty()
                    || changes.error.is_some()
                    || changes.recovered
                    || changes.diagnostics_changed)
                && tell.send(changes).is_err()
            {
                return;
            }
        }
    })
}
