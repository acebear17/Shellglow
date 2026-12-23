// SPDX-License-Identifier: GPL-3.0-only
//! Saved things, logs, history, macros, snippets, monitoring and forwards.

use super::{Core, Event, Toast};
use crate::fs::BoxFuture;
use crate::live::{Live, lock};
use crate::logs::{LogEntry, Recorder};
use crate::model::{Forward, Group, Host, Id, Macro, Protocol, Snippet};
use crate::tunnel::{self, Rules};
use crate::{Error, Result, export, hosts, monitor, snippets};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// What an import would do, for a person to look at first.
#[derive(Clone, Debug, Default)]
pub struct Preview {
    pub added: Vec<Host>,
    /// Hosts already here that would gain something.
    pub updated: Vec<Host>,
    /// Hosts already here that stay as they are.
    pub same: Vec<Host>,
    /// Groups, keys, sign-ins and the like.
    pub others: usize,
    pub warnings: Vec<String>,
    pub groups: Vec<Group>,
    pub found: crate::import::Imported,
    pub details: Vec<String>,
    pub(super) plan: Option<Box<super::openssh::Plan>>,
}

/// A file opened to import.
#[derive(Debug)]
pub struct Opened {
    /// What it holds; not known yet for a sheet whose columns have to be chosen first.
    pub preview: Option<Preview>,
    /// The sheet it is, if it is one.
    pub sheet: Option<crate::import::Sheet>,
}

/// The biggest file worth reading as an import.
const MAX_IMPORT: u64 = 64 << 20;
/// The longest wait between monitor samples after some failed.
const MONITOR_LONGEST_WAIT_MS: u64 = 60_000;

fn ssh_config_file() -> Option<std::path::PathBuf> {
    Some(dirs::home_dir()?.join(".ssh").join("config"))
}

/// Where DHCP reservations are kept.
const RESERVATIONS: &str = "dhcp.reservations";

fn managed_denied() -> Error {
    Error::Denied("hosts managed by your organisation can't be changed here".into())
}

/// The organisation's hosts and groups are read-only, and nothing of the person's goes inside them.
fn refuse_managed(id: &str, inside: Option<&str>) -> Result<()> {
    if crate::managed::is_managed(id) || inside.is_some_and(crate::managed::is_managed) {
        return Err(managed_denied());
    }
    Ok(())
}

impl Core {
    // ---- saved things ----

    /// Save a host after checking it.
    pub fn save_host(&self, h: Host) -> Result<Id> {
        self.save_host_undoable(h).map(|(id, _)| id)
    }
    /// [`Core::save_host`], with the change to undo; `None` when it was saved like that already.
    pub fn save_host_undoable(&self, h: Host) -> Result<(Id, Option<u64>)> {
        self.write_host(h, false)
    }
    /// [`Core::save_host_undoable`] for a host that was saved before: one removed meanwhile isn't made again.
    pub fn edit_host_undoable(&self, h: Host) -> Result<(Id, Option<u64>)> {
        self.write_host(h, true)
    }
    fn write_host(&self, mut h: Host, must_be_saved: bool) -> Result<(Id, Option<u64>)> {
        refuse_managed(&h.id, h.group.as_deref())?;
        if let Some((field, why)) = hosts::validate(&h).first() {
            return Err(Error::Invalid(format!("{field}: {why}")));
        }
        self.options_allowed(&h.options)?;
        self.group_exists(h.group.as_deref())?;
        h.address = h.address.trim().to_string();
        // A password typed for one server is never offered to another.
        for s in self.sessions().iter().filter(|s| s.host.as_deref() == Some(h.id.as_str())) {
            *lock(&s.typed) = None;
        }
        if h.label.trim().is_empty() {
            h.label = h.address.clone();
        }
        let label = format!("Saved {}", h.label);
        let (ids, change) = self.store.batch_undoable(&label, |b| {
            if must_be_saved {
                b.saved::<Host>(&h.id)?;
            }
            b.put_all(&[h])
        })?;
        self.tell(Event::Saved);
        Ok((ids.into_iter().next().unwrap_or_default(), change))
    }
    /// A host goes into a group (`None`: the top level). Only its group is written: nothing else is checked
    /// again and a password typed for it stays. Returns the change to undo, `None` when it was there already.
    pub fn move_host(&self, id: &str, group: Option<&str>) -> Result<Option<u64>> {
        refuse_managed(id, group)?;
        let h = self.store.get::<Host>(id)?.ok_or_else(|| Error::NotFound("that host".into()))?;
        self.group_exists(group)?;
        if h.group.as_deref() == group {
            return Ok(None);
        }
        // Its group, on the host as it is saved when it is written: what was saved since it was read stays.
        let label = format!("Moved {}", h.label);
        let change = self.store.try_edit::<Host>(id, &label, |h| {
            h.group = group.map(str::to_string);
            Ok(())
        })?;
        self.tell(Event::Saved);
        Ok(change)
    }
    /// What work on a host starts from (connecting to it, signing in), so that what it finds out later is kept only
    /// while the host still reaches that server ([`hosts::Basis`]).
    pub fn basis(&self, h: &Host) -> hosts::Basis {
        let saved = matches!(self.store.get::<Host>(&h.id), Ok(Some(_)));
        hosts::Basis::of(h, &self.groups(), saved)
    }
    /// Keep what work on a saved host found out, read and written in one step: what the person saved meanwhile
    /// stays, a host removed meanwhile isn't made again ([`Error::NotFound`]), and one edited since the work began
    /// to reach another server (or, with `sign_in`, to sign in another way) isn't changed: then `false`.
    pub(crate) fn keep_found(
        &self,
        id: &str,
        from: &hosts::Basis,
        sign_in: bool,
        change: impl FnOnce(&mut Host),
    ) -> Result<bool> {
        // Read first: the store isn't to be read again while it writes.
        let groups = self.groups();
        let mut moved = false;
        let kept = self.store.try_edit::<Host>(id, "", |h| {
            let now = hosts::Basis::of(h, &groups, true);
            if !(if sign_in { from.same_sign_in(&now) } else { from.same_server(&now) }) {
                moved = true;
                return Err(Error::Cancelled);
            }
            change(h);
            Ok(())
        });
        match kept {
            Err(Error::Cancelled) if moved => Ok(false),
            Err(e) => Err(e),
            Ok(_) => {
                // Told whether or not it changed anything: no undo number is kept for it to say.
                self.tell(Event::Saved);
                Ok(true)
            }
        }
    }
    /// A host was opened: when, on the host as it is saved then. Never earlier than what is saved, and a host
    /// that isn't saved (or was removed) isn't made by it.
    pub(crate) fn note_used(&self, id: &str, at: i64) -> Result<()> {
        match self.store.try_edit::<Host>(id, "", |h| {
            h.last_used = h.last_used.max(at);
            Ok(())
        }) {
            Ok(_) => {
                self.tell(Event::Saved);
                Ok(())
            }
            Err(Error::NotFound(_)) => Ok(()),
            Err(e) => Err(e),
        }
    }
    /// Refuses a group that isn't there.
    fn group_exists(&self, group: Option<&str>) -> Result<()> {
        match group {
            Some(g) if self.store.get::<Group>(g)?.is_none() => Err(Error::NotFound("that group".into())),
            _ => Ok(()),
        }
    }
    pub fn duplicate_host(&self, id: &str) -> Result<Id> {
        let found =
            if crate::managed::is_managed(id) { self.host(id) } else { self.store.get::<Host>(id)? };
        let mut h = found.ok_or_else(|| Error::NotFound("that host".into()))?;
        h.id = String::new();
        h.label = format!("{} copy", h.label);
        h.last_used = 0;
        // A copy of the organisation's host is the person's own, outside its group.
        if h.group.as_deref().is_some_and(crate::managed::is_managed) {
            h.group = None;
        }
        // A group that is gone is no group.
        if let Some(g) = h.group.as_deref()
            && self.store.get::<Group>(g)?.is_none()
        {
            h.group = None;
        }
        self.save_host(h)
    }
    /// Returns the change to undo.
    pub fn remove_hosts(&self, ids: &[Id]) -> Result<Option<u64>> {
        if ids.iter().any(|id| crate::managed::is_managed(id)) {
            return Err(managed_denied());
        }
        let change = self.store.remove::<Host>(ids, "Removed hosts")?;
        self.tell(Event::Saved);
        Ok(change)
    }
    pub fn save_group(&self, g: Group) -> Result<Id> {
        self.save_group_undoable(g).map(|(id, _)| id)
    }
    /// [`Core::save_group`], with the change to undo; `None` when it was saved like that already.
    pub fn save_group_undoable(&self, g: Group) -> Result<(Id, Option<u64>)> {
        self.write_group(g, false)
    }
    /// [`Core::save_group_undoable`] for a group that was saved before: one removed meanwhile isn't made again.
    pub fn edit_group_undoable(&self, g: Group) -> Result<(Id, Option<u64>)> {
        self.write_group(g, true)
    }
    fn write_group(&self, g: Group, must_be_saved: bool) -> Result<(Id, Option<u64>)> {
        refuse_managed(&g.id, g.parent.as_deref())?;
        if g.name.trim().is_empty() {
            return Err(Error::Invalid("a group needs a name".into()));
        }
        self.options_allowed(&g.options)?;
        if !g.id.is_empty() && hosts::would_loop(&g.id, g.parent.as_deref(), &self.groups()) {
            return Err(Error::Invalid("a group can't be inside itself".into()));
        }
        let (ids, change) = self.store.batch_undoable("Saved a group", |b| {
            if must_be_saved {
                b.saved::<Group>(&g.id)?;
            }
            b.put_all(&[g])
        })?;
        self.tell(Event::Saved);
        Ok((ids.into_iter().next().unwrap_or_default(), change))
    }
    /// Remove a group; what was in it moves up.
    pub fn remove_group(&self, id: &str) -> Result<()> {
        refuse_managed(id, None)?;
        let parent = self.store.get::<Group>(id)?.and_then(|g| g.parent);
        let mut moved = self.hosts();
        moved.retain(|h| h.group.as_deref() == Some(id));
        for h in &mut moved {
            h.group.clone_from(&parent);
        }
        self.store.put_all(&moved, "")?;
        let mut subs = self.groups();
        subs.retain(|g| g.parent.as_deref() == Some(id));
        for g in &mut subs {
            g.parent.clone_from(&parent);
        }
        self.store.put_all(&subs, "")?;
        self.store.remove::<Group>(&[id.to_string()], "Removed a group")?;
        self.tell(Event::Saved);
        Ok(())
    }
    /// Put one change back, by its number.
    pub fn undo(&self, change: u64) -> Result<Option<String>> {
        let r = self.store.undo(change)?;
        self.tell(Event::Saved);
        Ok(r)
    }

    /// Delete a log and its file, unless it is younger than the organisation or the person keeps logs.
    pub fn remove_log(&self, id: &str) -> Result<()> {
        let all = self.store.logs()?;
        let l = all.iter().find(|l| l.id == id).ok_or_else(|| Error::NotFound("that log".into()))?;
        let keep = self.settings.int("logs.min_keep_days");
        if keep > 0 && self.now() - l.started < keep.saturating_mul(86_400) {
            return Err(Error::Denied(format!("logs are kept for at least {keep} days")));
        }
        let _ = std::fs::remove_file(&l.path);
        self.store.remove_log(id)
    }

    /// Devices the DHCP server always gives the same address.
    pub fn dhcp_reservations(&self) -> Result<Vec<crate::servers::Reservation>> {
        Ok(self.store.checked_setting(RESERVATIONS)?.unwrap_or_default())
    }
    /// Keep a device's address, replacing what was kept for that device or that address. A running DHCP server knows
    /// at once.
    pub fn reserve(&self, mac: &str, ip: &str) -> Result<Vec<crate::servers::Reservation>> {
        let new = crate::servers::Reservation::new(mac, ip)?;
        let mut all = self.dhcp_reservations()?;
        all.retain(|r| r.mac != new.mac && r.ip != new.ip);
        all.push(new);
        all.sort_by_key(|r| u32::from(r.ip));
        self.keep_reservations(all)
    }
    pub fn unreserve(&self, mac: &str) -> Result<Vec<crate::servers::Reservation>> {
        let mut all = self.dhcp_reservations()?;
        all.retain(|r| r.mac != mac);
        self.keep_reservations(all)
    }
    fn keep_reservations(
        &self,
        all: Vec<crate::servers::Reservation>,
    ) -> Result<Vec<crate::servers::Reservation>> {
        self.store.set_setting(RESERVATIONS, &all)?;
        if let Some(dhcp) = self.servers.get(crate::servers::ServerKind::Dhcp) {
            dhcp.set_reservations(all.clone());
        }
        Ok(all)
    }

    /// Remove passwords that nothing uses any more, such as those of hosts that were removed. Done at the start,
    /// when nothing can be undone any more. A saved thing that can't be read (written by a newer Shellglow,
    /// say) still counts as using what it names. The keychain is only asked off the runtime's own threads.
    pub async fn sweep_secrets(&self) {
        // Only an open vault can say what it holds.
        if !self.secrets.vault().is_open() {
            return;
        }
        let kept: Vec<String> = self.store.setting(super::KEPT_SECRETS).ok().flatten().unwrap_or_default();
        let unused: Vec<String> = kept
            .iter()
            .filter(|r| {
                let used = serde_json::to_string(r)
                    .map_err(Error::from)
                    .and_then(|quoted| self.store.mentions(&quoted, super::KEPT_SECRETS));
                // Not sure: kept.
                matches!(used, Ok(false))
            })
            .cloned()
            .collect();
        if unused.is_empty() {
            return;
        }
        let secrets = self.secrets.clone();
        let removed = tokio::task::spawn_blocking(move || {
            unused
                .into_iter()
                .filter(|r| r.parse().is_ok_and(|r: crate::secret::SecretRef| secrets.delete(&r).is_ok()))
                .collect::<Vec<String>>()
        })
        .await
        .unwrap_or_default();
        if removed.is_empty() {
            return;
        }
        // Read again: a password may have been kept meanwhile.
        let mut left: Vec<String> =
            self.store.setting(super::KEPT_SECRETS).ok().flatten().unwrap_or_default();
        left.retain(|r| !removed.contains(r));
        let _ = self.store.set_setting(super::KEPT_SECRETS, &left);
    }

    /// Everything, as one bundle. It holds references to secrets, never secrets.
    pub fn bundle(&self) -> Result<export::Bundle> {
        Ok(export::Bundle {
            hosts: self.store.all()?,
            groups: self.store.all()?,
            identities: self.store.all()?,
            keys: self.store.all()?,
            snippets: self.store.all()?,
            forwards: self.store.all()?,
            macros: self.store.all()?,
            known_hosts: self.store.all()?,
            ..export::Bundle::default()
        })
    }
    /// Read a file made by another program (or by us) and add what is in it.
    pub fn import(&self, path: &Path) -> Result<crate::import::MergeReport> {
        let preview = self.read_import(path)?;
        if preview.plan.is_some() && !preview.updated.is_empty() {
            return Err(Error::Invalid(crate::words::say(
                "Review each change. Applying replaces the listed saved values and keeps your sign-in settings. Cancel to keep all saved values.",
            )));
        }
        self.apply_preview(preview).map(|(report, _)| report)
    }
    /// What a file holds, before anything is added.
    pub fn read_import(&self, path: &Path) -> Result<Preview> {
        let (bytes, name) = Self::import_bytes(path)?;
        self.preview_bytes(path, &bytes, &name)
    }
    fn preview_bytes(&self, path: &Path, bytes: &[u8], name: &str) -> Result<Preview> {
        if crate::import::detect(bytes, name) == Some(crate::import::Format::SshConfig) {
            return self.preview_ssh_file(path);
        }
        self.preview(crate::import::import_any(bytes, name)?)
    }
    /// The same for someone who can say which column of a sheet is which: a sheet is kept to choose them, and
    /// there is no preview while none is known to hold the address.
    pub fn open_import(&self, path: &Path) -> Result<Opened> {
        let (bytes, name) = Self::import_bytes(path)?;
        if crate::import::detect(&bytes, &name) != Some(crate::import::Format::Csv) {
            let preview = self.preview_bytes(path, &bytes, &name)?;
            return Ok(Opened { preview: Some(preview), sheet: None });
        }
        let sheet = crate::import::Sheet::read(&crate::import::decode_text(&bytes));
        let preview = if sheet.has_address() { Some(self.preview(sheet.import())?) } else { None };
        Ok(Opened { preview, sheet: Some(sheet) })
    }
    /// A file to import, wiped when dropped, and its name.
    fn import_bytes(path: &Path) -> Result<(zeroize::Zeroizing<Vec<u8>>, String)> {
        if std::fs::metadata(path)?.len() > MAX_IMPORT {
            return Err(Error::Invalid("that file is too big to be a list of hosts".into()));
        }
        let bytes = zeroize::Zeroizing::new(std::fs::read(path)?);
        Ok((bytes, path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()))
    }
    /// Whether this computer has something to read without a file: "openssh" or "putty".
    pub fn can_read_here(&self, program: &str) -> bool {
        match program {
            "openssh" => ssh_config_file().is_some_and(|p| p.is_file()),
            "putty" => crate::session::local::putty_sessions().is_some(),
            _ => false,
        }
    }
    /// Read what another program keeps on this computer.
    pub fn read_here(&self, program: &str) -> Result<Preview> {
        let none = || Error::NotFound("nothing to import on this computer".into());
        match program {
            // With what it includes from ~/.ssh and the system SSH folder, resolved for this computer.
            "openssh" => {
                let cx = crate::openssh::Context::from_system();
                if let Some(source) = self.openssh_user_source() {
                    self.preview_source(source, cx, true)
                } else {
                    // An explicit one-time import remains available with the live list off.
                    let home = dirs::home_dir().ok_or_else(none)?;
                    let source = crate::openssh::LocalSource::user(&home, cx.clone());
                    let mut preview = self.preview_source(source, cx, false)?;
                    preview.details.clear();
                    Ok(preview)
                }
            }
            "putty" => {
                let text = crate::session::local::putty_sessions().ok_or_else(none)?;
                self.preview(crate::import::import_putty_registry(text.as_bytes()))
            }
            _ => Err(none()),
        }
    }
    /// What adding something would do.
    pub fn preview(&self, found: crate::import::Imported) -> Result<Preview> {
        let mut found = crate::import::vet(found);
        super::key_files::warn(&mut found);
        let mut all = self.bundle()?;
        let report = crate::import::merge(&mut all, found.clone());
        Ok(Self::preview_rows(found, &all, &report))
    }
    pub(super) fn preview_rows(
        found: crate::import::Imported,
        all: &export::Bundle,
        report: &crate::import::MergeReport,
    ) -> Preview {
        let by_id: std::collections::HashMap<&str, &Host> =
            all.hosts.iter().map(|h| (h.id.as_str(), h)).collect();
        let hosts = |list: &[crate::import::MergedHost]| -> Vec<Host> {
            list.iter()
                .filter_map(|m| by_id.get(m.id.as_str()).copied())
                .filter(|h| !crate::import::is_hidden(h))
                .cloned()
                .collect()
        };
        Preview {
            added: hosts(&report.added),
            updated: hosts(&report.updated),
            same: hosts(&report.skipped),
            others: report.others_added,
            warnings: report.warnings.clone(),
            groups: all.groups.clone(),
            found,
            ..Default::default()
        }
    }
    /// Returns what was added, and the change to undo.
    pub fn add_import(
        &self,
        new: crate::import::Imported,
    ) -> Result<(crate::import::MergeReport, Option<u64>)> {
        let mut all = self.bundle()?;
        let report = crate::import::merge(&mut all, crate::import::vet(new));
        self.commit_import(all, report)
    }

    pub(super) fn commit_import(
        &self,
        all: export::Bundle,
        report: crate::import::MergeReport,
    ) -> Result<(crate::import::MergeReport, Option<u64>)> {
        // One step: a failure halfway leaves things as they were, and undoing takes all of it back.
        let (_, change) = self.store.batch_undoable("Imported hosts", |b| {
            b.put_all(&all.groups)?;
            b.put_all(&all.identities)?;
            b.put_all(&all.keys)?;
            b.put_all(&all.snippets)?;
            b.put_all(&all.forwards)?;
            b.put_all(&all.macros)?;
            b.put_all(&all.known_hosts)?;
            b.put_all(&all.hosts)
        })?;
        self.tell(Event::Saved);
        Ok((report, change))
    }
    /// Whether the organisation lets hosts be saved to a file at all.
    pub fn may_export(&self) -> Result<()> {
        if self.settings.bool("sharing.enabled") {
            return Ok(());
        }
        Err(Error::Denied("your organisation turned exporting hosts off".into()))
    }
    /// Saves everything but the secrets to a file, where the organisation allows one.
    pub fn export(&self, path: &Path, strip: export::Strip) -> Result<()> {
        self.may_export()?;
        let folders = self.settings.list("sharing.locations");
        if !folders.is_empty() {
            // Links are followed on both sides, so one can't lead out of a folder that is allowed.
            let to = path.parent().and_then(|p| std::fs::canonicalize(p).ok());
            let inside = |f: &String| {
                let allowed = std::fs::canonicalize(f).ok().filter(|_| Path::new(f).is_absolute());
                allowed.zip(to.as_ref()).is_some_and(|(allowed, to)| to.starts_with(allowed))
            };
            if !folders.iter().any(inside) {
                let folders = folders.join(", ");
                return Err(Error::Denied(format!(
                    "your organisation allows hosts to be exported only to {folders}"
                )));
            }
        }
        let mut b = self.bundle()?;
        b.strip_personal(strip);
        crate::store::write_private(path, export::to_toml(&b)?.as_bytes())
    }

    // ---- logs and history ----

    pub(super) fn start_log(&self, live: &Live) {
        let host = live.host.as_deref().and_then(|h| self.host(h));
        let o = host.map(|h| hosts::effective(&h, &self.groups())).unwrap_or_default();
        // What the organisation decided comes before what a host says.
        let set = self.settings.get("terminal.log_output");
        let wanted = if set.locked { set.as_bool() } else { o.log_output.unwrap_or(set.as_bool()) };
        if wanted && lock(&live.recorder).is_none() {
            let _ = self.record(&live.id, true);
        }
    }
    /// Start or stop recording a session's output.
    /// Whether the person may start and stop recording a session: not when the organisation decided for all.
    pub fn may_record(&self) -> bool {
        !self.settings.get("terminal.log_output").locked
    }
    pub fn record(&self, id: &str, on: bool) -> Result<()> {
        let s = self.session(id).ok_or_else(|| Error::NotFound("that session".into()))?;
        if !on {
            if let Some(mut r) = lock(&s.recorder).take() {
                r.flush();
                if let Some(kind) = r.failure {
                    return Err(std::io::Error::from(kind).into());
                }
            }
            return Ok(());
        }
        let own = self.settings.text("terminal.log_folder");
        let folder = if own.is_empty() { crate::logs::folder(self.profile()) } else { PathBuf::from(own) };
        let (date, time) = date_time();
        let name = crate::logs::file_name("{date}_{time}_{label}", &s.title(), "", &date, &time);
        let log_id = crate::model::new_id();
        let path = folder.join(format!("{name}_{log_id}.log"));
        // The space for logs counts all of them together; it is kept by make_room_for_logs.
        if !self.make_room_for_logs() {
            return Err(Error::Denied("the space for logs is full".into()));
        }
        let most = None;
        let recorder = Recorder::create(&path, self.settings.bool("terminal.log_timestamps"), most)?;
        if let Err(e) = self.store.put_log(&LogEntry {
            id: log_id,
            host: s.host.clone().unwrap_or_default(),
            label: s.title(),
            started: self.now(),
            path: path.to_string_lossy().into_owned(),
            ..LogEntry::default()
        }) {
            drop(recorder);
            let _ = std::fs::remove_file(path);
            return Err(e);
        }
        *lock(&s.recorder) = Some(recorder);
        Ok(())
    }
    pub fn clean_logs(&self) {
        let days = self.settings.int("logs.retention_days");
        let keep = self.settings.int("logs.min_keep_days");
        let _ = crate::logs::clean_up(&self.store, self.now(), days, keep);
        self.make_room_for_logs();
    }
    /// Keep all logs within their space. In order: what must be kept is kept, then old ones are deleted, and
    /// only then does the space count; when it can't be made, recording stops. True when there is room.
    pub fn make_room_for_logs(&self) -> bool {
        let space = u64::try_from(self.settings.int("logs.space_mb")).unwrap_or(0);
        if space == 0 {
            return true;
        }
        let limit = space << 20;
        let mut busy = Vec::new();
        for s in self.sessions() {
            s.flush_recording();
            if let Some(r) = lock(&s.recorder).as_ref() {
                busy.push(r.path().to_path_buf());
            }
        }
        let mut all: Vec<(crate::logs::LogEntry, u64)> = self
            .store
            .logs()
            .unwrap_or_default()
            .into_iter()
            .map(|l| {
                let size = std::fs::metadata(&l.path).map_or(0, |m| m.len());
                (l, size)
            })
            .collect();
        let mut total: u64 = all.iter().map(|(_, n)| n).sum();
        if total < limit {
            return true;
        }
        if self.settings.text("logs.when_full") == "delete_oldest" {
            let keep = self.settings.int("logs.min_keep_days").saturating_mul(86_400);
            let now = self.now();
            all.sort_by_key(|(l, _)| l.started);
            for (l, size) in all {
                if total < limit {
                    break;
                }
                let kept = l.bookmarked
                    || now - l.started < keep
                    || busy.iter().any(|p| p.as_os_str() == l.path.as_str());
                if kept {
                    continue;
                }
                let _ = std::fs::remove_file(&l.path);
                if self.store.remove_log(&l.id).is_ok() {
                    total = total.saturating_sub(size);
                }
            }
        }
        if total < limit {
            return true;
        }
        // Nothing more may go: what records now stops.
        for s in self.sessions() {
            s.update_recording(Recorder::stop);
        }
        false
    }
    /// The text typed so far on the cursor's line, as the screen shows it.
    fn typed_line(s: &Live) -> String {
        let line = s.with(|t| if t.alt_screen() { String::new() } else { t.cursor_text() });
        command_on_line(&line).unwrap_or("").to_string()
    }
    /// Remember the command on the cursor's line. Only what the screen shows is read, so a password
    /// (which isn't echoed) can't be caught.
    pub fn remember_command(&self, id: &str) {
        if self.settings.bool("history.enabled")
            && let Some(s) = self.session(id)
        {
            let _ =
                self.store.add_history(s.host.as_deref().unwrap_or(""), &Self::typed_line(&s), self.now());
        }
    }
    /// What could finish the line being typed: past commands and snippets.
    pub fn suggest(&self, id: &str, limit: usize) -> Vec<String> {
        let Some(s) = self.session(id) else { return Vec::new() };
        let typed = Self::typed_line(&s);
        let mut out =
            self.store.history(s.host.as_deref().unwrap_or(""), &typed, limit * 3).unwrap_or_default();
        for x in self.store.all::<Snippet>().unwrap_or_default() {
            if x.script.lines().count() == 1 && x.script.contains(&typed) && !out.contains(&x.script) {
                out.push(x.script);
            }
        }
        out.retain(|c| *c != typed);
        // What starts the same way comes first.
        out.sort_by_key(|c| !c.starts_with(&typed));
        out.truncate(limit);
        out
    }
    /// Replace the line being typed with a suggestion.
    pub fn accept(&self, id: &str, text: &str) {
        let Some(s) = self.session(id) else { return };
        match text.strip_prefix(&Self::typed_line(&s)) {
            Some(rest) => s.send(rest.as_bytes().to_vec()),
            // Ctrl+U clears the line in every common shell.
            None => s.send([b"\x15".as_slice(), text.as_bytes()].concat()),
        };
    }

    /// Send bytes to several sessions. Returns how many took them.
    pub fn broadcast(&self, ids: &[Id], bytes: &[u8]) -> usize {
        ids.iter().filter_map(|i| self.session(i)).filter(|s| s.send(bytes.to_vec())).count()
    }

    // ---- macros and snippets ----

    fn macros_allowed(&self) -> Result<()> {
        if self.settings.bool("macros.enabled") {
            return Ok(());
        }
        Err(Error::Denied("your organisation turned macros off".into()))
    }
    pub fn record_macro(&self, id: &str, on: bool) -> Result<Option<Macro>> {
        let s = self.session(id);
        if let Err(e) = self.macros_allowed() {
            // Turned off while one was being recorded: what it holds goes.
            if let Some(s) = s {
                *lock(&s.macro_recorder) = None;
            }
            return Err(e);
        }
        let s = s.ok_or_else(|| Error::NotFound("that session".into()))?;
        let mut r = lock(&s.macro_recorder);
        if on {
            *r = Some(crate::macros::Recorder::new(crate::macros::RecorderOptions::default()));
            return Ok(None);
        }
        // Stopped in the middle of a hidden answer: that isn't kept either.
        let line = s.with(|t| t.question_text());
        Ok(r.take().map(|mut r| {
            r.drop_unseen(&line);
            r.finish()
        }))
    }
    pub async fn play_macro(&self, macro_id: &str, session: &str) -> Result<crate::macros::Ending> {
        self.play_macro_as(macro_id, session, false).await
    }
    /// `at_start`: it is what the host plays by itself when it connects, which is typed whoever the terminal
    /// listens to ([`Live::send_setup`]). Played by hand, it is the person's typing.
    pub(super) async fn play_macro_as(
        &self,
        macro_id: &str,
        session: &str,
        at_start: bool,
    ) -> Result<crate::macros::Ending> {
        self.macros_allowed()?;
        let all = self.store.all::<Macro>()?;
        let m = all.iter().find(|m| m.id == macro_id).cloned();
        let m = m.ok_or_else(|| Error::NotFound("that macro".into()))?;
        let library: HashMap<Id, Macro> = all.into_iter().map(|m| (m.id.clone(), m)).collect();
        let s = self.session(session).ok_or_else(|| Error::NotFound("that session".into()))?;
        let host = s.host.as_deref().and_then(|h| self.host(h)).unwrap_or_default();
        let vars = crate::macros::Variables {
            host: host.address,
            user: host.options.username.unwrap_or_default(),
            date: date_time().0,
        };
        let mut watcher = crate::macros::ChannelWatcher::new(s.watch_output());
        let cancel = crate::tools::Cancel::new();
        // Closing the tab ends it.
        let live = s.clone();
        let mut sink = Typing(s, at_start);
        tokio::select! {
            r = crate::macros::play(&m, &library, &vars, &mut sink, &mut watcher, &cancel) => r,
            () = live.until_closed() => Err(Error::Cancelled),
        }
    }
    /// A snippet's script filled in for the server behind a session: the person's answers, then the built-in
    /// variables from the session's host and the connection it signed in with.
    pub fn snippet_here(
        &self,
        session: &str,
        script: &str,
        values: &std::collections::BTreeMap<String, String>,
    ) -> Result<String> {
        if !self.settings.bool("snippets.enabled") {
            return Err(Error::Denied("your organisation turned snippets off".into()));
        }
        let mut here = snippets::Here::default();
        if let Some(s) = self.session(session) {
            if let Some(h) = s.host.as_deref().and_then(|h| self.host(h)) {
                here.user = hosts::effective(&h, &self.groups()).username;
                here.not_posix = snippets::not_posix(&h.os);
                here.name = h.label;
                here.address = h.address;
            }
            if let Some(c) = lock(&s.ssh).as_ref() {
                here.address = c.target().host.clone();
                here.user = Some(c.target().user.clone()).filter(|u| !u.is_empty());
            }
        }
        snippets::fill_here(script, values, snippets::Quote::None, &here)
    }

    /// Fills a snippet in for a session ([`Self::snippet_here`]) and types it there, each line with its Enter.
    pub fn type_snippet(
        &self,
        session: &str,
        script: &str,
        values: &std::collections::BTreeMap<String, String>,
    ) -> Result<()> {
        self.type_snippet_as(session, script, values, false)
    }
    /// `at_start`: it is what the host types by itself when it connects ([`Live::send_setup`]). Run by hand, it
    /// is the person's typing, and kept back like it while an AI program holds the terminal.
    pub(super) fn type_snippet_as(
        &self,
        session: &str,
        script: &str,
        values: &std::collections::BTreeMap<String, String>,
        at_start: bool,
    ) -> Result<()> {
        let text = self.snippet_here(session, script, values)?;
        let s = self.session(session).ok_or_else(|| Error::NotFound("that session".into()))?;
        let lines = text.trim_end().replace("\r\n", "\r").replace('\n', "\r");
        let bytes = format!("{lines}\r").into_bytes();
        if at_start {
            s.send_setup(bytes);
        } else {
            s.send(bytes);
        }
        Ok(())
    }

    // ---- monitoring ----

    /// Watch a server's load while its session is open.
    pub fn start_monitor(&self, id: &str) {
        let (Some(s), Ok(core)) = (self.session(id), self.arc()) else { return };
        self.runtime.spawn(async move {
            let set = core.settings.get("ssh.monitoring_interval_secs");
            let tick = match set.origin {
                shellglow_policy::Origin::Default => monitor::INTERVAL_MS,
                _ => u64::try_from(set.as_int()).unwrap_or(2).max(1) * 1000,
            };
            // Only the newest one goes on: connecting again starts another.
            let turn = s.monitors.fetch_add(1, std::sync::atomic::Ordering::AcqRel) + 1;
            // Failures in a row, and whether the server ever gave a sample: a slow `df` or a busy server misses
            // one, and waits longer before the next, but a server that never could isn't asked again.
            let (mut failed, mut ever) = (0u32, false);
            while !s.is_closed() && s.monitors.load(std::sync::atomic::Ordering::Acquire) == turn {
                let Some(c) = lock(&s.ssh).clone() else { return };
                let out = c.exec(monitor::COMMAND, None, 256 * 1024, Duration::from_secs(10)).await;
                let (answered, sample) = match out {
                    Ok(o) => (true, monitor::parse(&String::from_utf8_lossy(&o.stdout))),
                    Err(_) if c.is_closed() => return,
                    Err(_) => (false, None),
                };
                let Some(sample) = sample else {
                    // Printed, but not what a Linux server prints: asking again won't change that.
                    if answered && !ever {
                        return;
                    }
                    failed = failed.saturating_add(1);
                    let wait = monitor_wait(tick, failed);
                    tokio::time::sleep(Duration::from_millis(wait)).await;
                    continue;
                };
                (failed, ever) = (0, true);
                {
                    let mut v = lock(&s.samples);
                    v.push((Instant::now(), sample));
                    let extra = v.len().saturating_sub(60);
                    v.drain(..extra);
                }
                core.tell(Event::Monitor(s.id.clone()));
                tokio::time::sleep(Duration::from_millis(tick)).await;
            }
        });
    }

    // ---- forwards ----

    pub async fn start_forward(&self, id: &str) -> Result<u16> {
        let rule = self.store.get::<Forward>(id)?.ok_or_else(|| Error::NotFound("that rule".into()))?;
        self.stop_forward(id).await;
        let rules = Rules {
            enabled: self.settings.bool("forwarding.enabled"),
            non_loopback: self.settings.bool("forwarding.allow_non_loopback_bind"),
            non_loopback_by_policy: self.settings.get("forwarding.allow_non_loopback_bind").locked,
        };
        if !rules.enabled {
            return Err(Error::Denied("your organisation turned port forwarding off".into()));
        }
        self.allowed(Protocol::Ssh)?;
        // A connection of its own: a forward that isn't read from must not hold a terminal up.
        let r = tunnel::start(&rule, &self.ssh_apart(&rule.host).await?, rules).await?;
        let port = r.port;
        self.forwards.lock().await.push(r);
        self.tell(Event::Forwards);
        Ok(port)
    }
    pub async fn stop_forward(&self, id: &str) {
        let r = {
            let mut f = self.forwards.lock().await;
            f.iter().position(|r| r.rule.id == id).map(|i| f.remove(i))
        };
        if let Some(r) = r {
            r.stop().await;
            self.tell(Event::Forwards);
        }
    }
    /// Ids of the running rules, with the port each listens on and its open connections.
    pub async fn running_forwards(&self) -> Vec<(Id, u16, usize)> {
        let mut f = self.forwards.lock().await;
        // One whose connection is gone isn't running.
        f.retain(tunnel::Running::is_alive);
        let open = |r: &tunnel::Running| r.stats.open.load(std::sync::atomic::Ordering::Relaxed);
        f.iter().map(|r| (r.rule.id.clone(), r.port, open(r))).collect()
    }
    pub async fn auto_start_forwards(&self) {
        // Turned off: no rule can start, and saying so for each at every start would only be noise.
        if !self.settings.bool("forwarding.auto_start") || !self.settings.bool("forwarding.enabled") {
            return;
        }
        for f in self.store.all::<Forward>().unwrap_or_default().into_iter().filter(|f| f.auto_start) {
            if let Err(e) = self.start_forward(&f.id).await {
                self.tell(Event::Toast(Toast::Warning(format!("{}: {e}", f.label))));
            }
        }
    }
}

/// Where a macro types. The second: it is what the host plays by itself when it connects.
struct Typing(Arc<Live>, bool);
impl crate::macros::Sink for Typing {
    fn send<'a>(&'a mut self, text: &'a str) -> BoxFuture<'a, Result<()>> {
        let bytes = text.as_bytes().to_vec();
        let sent = if self.1 { self.0.send_setup(bytes) } else { self.0.send(bytes) };
        // Played by hand into a terminal an AI program holds: kept back, and said for what it is.
        let kept = !sent && !self.1 && self.0.held().is_some();
        Box::pin(async move {
            match (sent, kept) {
                (true, _) => Ok(()),
                (false, true) => Err(Error::Denied("an AI program is using this terminal".into())),
                (false, false) => Err(Error::Connect("the session is not connected".into())),
            }
        })
    }
}

/// The command on a prompt line: what follows the first `$ `, `# `, `> ` or `% `.
pub fn command_on_line(line: &str) -> Option<&str> {
    let marks = ["$ ", "# ", "> ", "% ", "❯ ", "➜ "];
    let end = marks.iter().filter_map(|m| line.find(m).map(|i| i + m.len())).min()?;
    line.get(end..).map(str::trim).filter(|c| !c.is_empty())
}

fn local_now() -> time::OffsetDateTime {
    time::OffsetDateTime::now_local().unwrap_or_else(|_| time::OffsetDateTime::now_utc())
}

fn monitor_wait(tick: u64, failed: u32) -> u64 {
    tick.saturating_mul(1 << failed.min(5)).min(MONITOR_LONGEST_WAIT_MS.max(tick))
}
/// Today's date and the time, for file names.
pub fn date_time() -> (String, String) {
    let t = local_now();
    (
        format!("{:04}-{:02}-{:02}", t.year(), u8::from(t.month()), t.day()),
        format!("{:02}-{:02}-{:02}", t.hour(), t.minute(), t.second()),
    )
}
pub(super) fn time_text() -> String {
    let t = local_now();
    format!("{:02}:{:02}:{:02}.{:03}", t.hour(), t.minute(), t.second(), t.millisecond())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failures_never_poll_faster_than_the_configured_interval() {
        assert_eq!(monitor_wait(300_000, 1), 300_000);
        assert_eq!(monitor_wait(1000, 3), 8000);
        assert_eq!(monitor_wait(5000, 9), 60_000);
    }
    #[test]
    fn the_command_is_found_after_the_prompt() {
        assert_eq!(command_on_line("ana@web:~$ ls -la"), Some("ls -la"));
        assert_eq!(command_on_line("PS C:\\Users> dir"), Some("dir"));
        assert_eq!(command_on_line("root@web:/# echo a # b"), Some("echo a # b"));
        assert_eq!(command_on_line("Password:"), None);
        assert_eq!(command_on_line("ana@web:~$ "), None);
    }
}
