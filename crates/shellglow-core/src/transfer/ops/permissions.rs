// SPDX-License-Identifier: GPL-3.0-only
//! Changing Unix permissions of a file or of a folder and everything in it.

use super::{MAX_PROBLEMS, Problems, Walker};
use crate::fs::{Capability, Entry, EntryKind, FileSystem, Support, join};
use crate::tools::Cancel;
use crate::{Error, Result};

/// What happens to the permission bits of one kind of entry.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ModeChange {
    #[default]
    Keep,
    /// These bits exactly.
    Set(u32),
    /// The bits in `remove` taken away, then those in `add` given.
    Adjust { add: u32, remove: u32 },
}

impl ModeChange {
    pub fn add(bits: u32) -> Self {
        Self::Adjust { add: bits & 0o7777, remove: 0 }
    }
    pub fn remove(bits: u32) -> Self {
        Self::Adjust { add: 0, remove: bits & 0o7777 }
    }

    /// The bits an entry ends with, or `None` when that depends on bits that are not known.
    pub fn apply(self, current: Option<u32>) -> Option<u32> {
        match self {
            ModeChange::Keep => current,
            ModeChange::Set(bits) => Some(bits & 0o7777),
            ModeChange::Adjust { add, remove } => current.map(|m| ((m & 0o7777) & !remove) | add),
        }
    }

    /// Nothing is asked for, so an entry stays as it is whatever its bits are.
    fn leaves_alone(self) -> bool {
        matches!(self, ModeChange::Keep | ModeChange::Adjust { add: 0, remove: 0 })
    }

    /// This change followed by `next`.
    #[must_use]
    pub fn then(self, next: ModeChange) -> ModeChange {
        match (self, next) {
            (_, ModeChange::Set(b)) => ModeChange::Set(b),
            (c, ModeChange::Keep) => c,
            (ModeChange::Keep, n) => n,
            (ModeChange::Set(b), ModeChange::Adjust { add, remove }) => ModeChange::Set((b & !remove) | add),
            (ModeChange::Adjust { add: a1, remove: r1 }, ModeChange::Adjust { add: a2, remove: r2 }) => {
                ModeChange::Adjust { add: (a1 & !r2) | a2, remove: r1 | r2 }
            }
        }
    }
}

/// What happens to files and to folders.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PermissionChange {
    pub files: ModeChange,
    pub folders: ModeChange,
}

impl PermissionChange {
    /// The same change for both.
    pub fn both(change: ModeChange) -> Self {
        Self { files: change, folders: change }
    }

    /// Reads a `chmod`-style change: an octal mode (`750`), or clauses such as `u+rwX,go-w,o=r`. `X` is execute
    /// for folders only (for files it is left out, since whether a file is executable is not changed here by
    /// what other files are). As with `chmod`, `=` also takes the special bits it doesn't name from a file
    /// (`u=rw` ends setuid), while a folder keeps its setuid and setgid bits unless `s` is in the clause.
    pub fn parse(text: &str) -> Result<Self> {
        let text = text.trim();
        let bad = || Error::Invalid(format!("{text:?} is not a permission change"));
        if !text.is_empty() && text.chars().all(|c| c.is_digit(8)) {
            let bits = u32::from_str_radix(text, 8).map_err(|_| bad())?;
            if bits > 0o7777 {
                return Err(bad());
            }
            return Ok(Self::both(ModeChange::Set(bits)));
        }
        let mut change = Self::default();
        for clause in text.split(',') {
            let op_at = clause.find(['+', '-', '=']).ok_or_else(bad)?;
            let (who, rest) = clause.split_at(op_at);
            let mut chars = rest.chars();
            let op = chars.next().ok_or_else(bad)?;
            let mut mask = 0u32;
            for w in who.chars() {
                mask |= match w {
                    'u' => 0o4700,
                    'g' => 0o2070,
                    'o' => 0o1007,
                    'a' => 0o7777,
                    _ => return Err(bad()),
                };
            }
            if who.is_empty() {
                mask = 0o7777;
            }
            let (mut file_bits, mut folder_bits) = (0u32, 0u32);
            let folder_keeps = if rest.contains('s') { 0 } else { 0o6000 };
            for p in chars {
                let (f, d) = match p {
                    'r' => (0o444, 0o444),
                    'w' => (0o222, 0o222),
                    'x' => (0o111, 0o111),
                    'X' => (0, 0o111),
                    's' => (0o6000, 0o6000),
                    't' => (0o1000, 0o1000),
                    _ => return Err(bad()),
                };
                file_bits |= f;
                folder_bits |= d;
            }
            let clause_change = |bits: u32, keeps: u32| match op {
                '+' => ModeChange::Adjust { add: bits & mask, remove: 0 },
                '-' => ModeChange::Adjust { add: 0, remove: bits & mask },
                _ => ModeChange::Adjust { add: bits & mask, remove: mask & !keeps },
            };
            change.files = change.files.then(clause_change(file_bits, 0));
            change.folders = change.folders.then(clause_change(folder_bits, folder_keeps));
        }
        Ok(change)
    }

    fn for_entry(&self, entry: &Entry) -> ModeChange {
        if entry.kind == EntryKind::Folder { self.folders } else { self.files }
    }
}

/// What a change would do, before it is made.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PermissionPreview {
    /// Files and folders whose permissions would change.
    pub files: u64,
    pub folders: u64,
    /// Already as asked.
    pub unchanged: u64,
    /// Whose permissions the place did not tell, so what they would become is not known.
    pub unknown: u64,
    /// Links, which are left alone.
    pub links: u64,
    pub problems: Problems,
}

/// What a change did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PermissionReport {
    pub changed: u64,
    pub unchanged: u64,
    /// The first [`MAX_PROBLEMS`] that failed with why; `failed_total` counts them all.
    pub failed: Vec<(String, String)>,
    pub failed_total: u64,
    /// Folders that could not be read, whose contents were not changed.
    pub problems: Problems,
    /// Stopped by the cancel button: what is reported was done, the rest was not.
    pub cancelled: bool,
}

fn check(fs: &dyn FileSystem) -> Result<()> {
    // Where only trying tells, it is tried and every failure reported.
    match fs.capabilities().support(Capability::Permissions) {
        Support::No => Err(fs.unavailable(Capability::Permissions)),
        _ => Ok(()),
    }
}

/// Every entry to look at: the root, then (when `recursive`) everything below it, folder by folder. A root that
/// is a link is told as one and not gone into.
async fn each(
    fs: &dyn FileSystem,
    root: &str,
    recursive: bool,
    cancel: &Cancel,
    visit: &mut (dyn FnMut(&str, &Entry) + Send),
) -> Result<Problems> {
    let top = fs.stat_link(root).await?;
    visit(root, &top);
    if !recursive || top.kind != EntryKind::Folder {
        return Ok(Problems::default());
    }
    let mut walk = Walker::new(fs, root, None, cancel);
    while let Some(listing) = walk.next().await? {
        for entry in &listing.entries {
            visit(&join(&listing.folder, &entry.name), entry);
            walk.enter(&listing, entry);
        }
    }
    Ok(walk.problems)
}

/// Counts what `change` would do to `root` and, when `recursive`, everything below it. Nothing is changed.
pub async fn preview_permissions(
    fs: &dyn FileSystem,
    root: &str,
    change: &PermissionChange,
    recursive: bool,
    cancel: &Cancel,
) -> Result<PermissionPreview> {
    check(fs)?;
    let mut preview = PermissionPreview::default();
    preview.problems = each(fs, root, recursive, cancel, &mut |_, entry| {
        if entry.kind == EntryKind::Link {
            preview.links += 1;
            return;
        }
        let wanted = change.for_entry(entry);
        match wanted.apply(entry.mode) {
            _ if wanted.leaves_alone() => preview.unchanged += 1,
            None => preview.unknown += 1,
            Some(new) if entry.mode.map(|m| m & 0o7777) == Some(new) => preview.unchanged += 1,
            Some(_) if entry.kind == EntryKind::Folder => preview.folders += 1,
            Some(_) => preview.files += 1,
        }
    })
    .await?;
    Ok(preview)
}

/// Changes the permissions of `root` and, when `recursive`, of everything below it. Links are left alone, `root`
/// too when it is one.
/// Folders are changed after what is in them, deepest first, so taking away the right to read one never keeps
/// the change from reaching inside it. `progress` hears each path as it is changed. Stopped by `cancel`, the
/// report says what was done.
pub async fn apply_permissions(
    fs: &dyn FileSystem,
    root: &str,
    change: &PermissionChange,
    recursive: bool,
    cancel: &Cancel,
    progress: &mut (dyn FnMut(&str) + Send),
) -> Result<PermissionReport> {
    check(fs)?;
    let mut report = PermissionReport::default();
    let fail = |report: &mut PermissionReport, path: &str, why: String| {
        report.failed_total += 1;
        if report.failed.len() < MAX_PROBLEMS {
            report.failed.push((path.to_string(), why));
        }
    };
    // Files are changed as they are found; folders wait until everything has been listed.
    let mut pending = Pending::default();
    let top = fs.stat_link(root).await?;
    pending.decide(change, root, &top, &mut report);
    let mut walk = (recursive && top.kind == EntryKind::Folder).then(|| Walker::new(fs, root, None, cancel));
    loop {
        for path in pending.unknown.drain(..) {
            fail(&mut report, &path, "its current permissions are not known".into());
        }
        for (path, new) in pending.files.drain(..) {
            if cancel.is_cancelled() {
                report.cancelled = true;
                report.problems = walk.map(|w| w.problems).unwrap_or_default();
                return Ok(report);
            }
            match fs.chmod(&path, new).await {
                Ok(()) => {
                    report.changed += 1;
                    progress(&path);
                }
                Err(e) => fail(&mut report, &path, e.to_string()),
            }
        }
        let Some(w) = walk.as_mut() else { break };
        let listing = match w.next().await {
            Ok(Some(listing)) => listing,
            Ok(None) => break,
            Err(Error::Cancelled) => {
                report.cancelled = true;
                report.problems = w.problems.clone();
                return Ok(report);
            }
            Err(e) => return Err(e),
        };
        for entry in &listing.entries {
            pending.decide(change, &join(&listing.folder, &entry.name), entry, &mut report);
            w.enter(&listing, entry);
        }
    }
    if let Some(w) = walk {
        report.problems = w.problems;
    }
    // Deepest first.
    let mut folders = std::mem::take(&mut pending.folders);
    folders.sort_by_key(|(path, _)| std::cmp::Reverse(path.matches('/').count()));
    for (path, new) in folders {
        if cancel.is_cancelled() {
            report.cancelled = true;
            break;
        }
        match fs.chmod(&path, new).await {
            Ok(()) => {
                report.changed += 1;
                progress(&path);
            }
            Err(e) => fail(&mut report, &path, e.to_string()),
        }
    }
    Ok(report)
}

/// What is still to be changed: files as soon as they are found, folders at the end.
#[derive(Default)]
struct Pending {
    files: Vec<(String, u32)>,
    folders: Vec<(String, u32)>,
    unknown: Vec<String>,
}

impl Pending {
    fn decide(
        &mut self,
        change: &PermissionChange,
        path: &str,
        entry: &Entry,
        report: &mut PermissionReport,
    ) {
        if entry.kind == EntryKind::Link {
            return;
        }
        let wanted = change.for_entry(entry);
        match wanted.apply(entry.mode) {
            _ if wanted.leaves_alone() => report.unchanged += 1,
            None => self.unknown.push(path.to_string()),
            Some(new) if entry.mode.map(|m| m & 0o7777) == Some(new) => report.unchanged += 1,
            Some(new) if entry.kind == EntryKind::Folder => self.folders.push((path.to_string(), new)),
            Some(new) => self.files.push((path.to_string(), new)),
        }
    }
}
