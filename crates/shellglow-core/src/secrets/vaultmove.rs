// SPDX-License-Identifier: GPL-3.0-only
//! The new vault format's own folder, and the move into it from the files Shellglow 0.1.0 writes (ADR 0035,
//! ADR 0036).
//!
//! A version 1 vault stays where 0.1.0 put it until a new master password or PIN is chosen. Version 2 lives in
//! [`NEW`], a folder of its own with its own vault, binding file, PIN-at-start file, temporary files and lock,
//! so a 0.1.0 still running can't change it. It is made beside that name and renamed to it: from that rename on
//! it is the vault, and the old files are never read again.
//!
//! That the vault moved is also written down beside the old files, in [`MOVED`] (ADR 0038), where 0.1.0 writes
//! nothing: if the new folder is ever lost, what is at the old place is still never opened in its stead.

use super::*;

/// The version 2 vault's folder, inside the account's vault folder.
pub(super) const NEW: &str = "v2";
/// A version 2 folder not yet renamed into place.
const STAGING: &str = "v2.new-";
/// In the new folder while the files it was moved from are still to be retired: the moved vault's id.
pub(super) const RETIRE: &str = "retire";
/// Beside the old vault's files from the moment a version 2 folder is about to be renamed into place: the
/// record that this account's vault moved (ADR 0038). Its first line is [`MOVED_FORMAT`], its second the name
/// the folder was made under. While a folder of that name is still there, the move wasn't made.
pub(super) const MOVED: &str = "vault.moved";
const MOVED_FORMAT: &str = "shellglow-vault-moved 1";

fn moved_record(staging: &str) -> String {
    format!("{MOVED_FORMAT}\n{staging}\n")
}

/// What a 0.1.0 reader refuses as made by a newer Shellglow, at the old vault's place: a version 2 header and
/// nothing else.
fn marker() -> Result<Vec<u8>> {
    let raw = br#"{"version":2}"#;
    let mut out = MAGIC.to_vec();
    out.extend_from_slice(&length(raw)?);
    out.extend_from_slice(raw);
    out.resize(out.len() + 2 * MAC + NONCE, 0);
    Ok(out)
}

pub(super) fn is_marker(path: &Path) -> bool {
    let Ok(marker) = marker() else { return false };
    // Only a plain file of that size is read, and no more of it than that.
    let Ok(meta) = std::fs::symlink_metadata(path) else { return false };
    if !meta.is_file() || Some(meta.len()) != u64::try_from(marker.len()).ok() {
        return false;
    }
    let Ok(file) = std::fs::File::open(path) else { return false };
    let mut bytes = Vec::new();
    let read =
        std::io::Read::read_to_end(&mut std::io::Read::take(file, meta.len().saturating_add(1)), &mut bytes);
    read.is_ok() && bytes == marker
}

/// What retirement keeps in [`RETIRE`]: the moved vault's id, the binding and then, a line each, the items it
/// has to forget.
pub(super) fn retire_record(id: &str, binding: &str, items: &[Vec<u8>]) -> String {
    let mut record = format!("{id}\n{binding}");
    for item in items {
        record.push('\n');
        record.push_str(&B64.encode(item));
    }
    record
}

impl VaultFile {
    pub(super) fn new_folder(&self) -> PathBuf {
        self.place.folder.join(NEW)
    }

    /// Whether the version 2 folder is there. Anything at its name counts, even what can't be looked at: an
    /// older copy is never opened instead of it.
    pub(super) fn new_folder_there(&self) -> bool {
        there(&self.new_folder())
    }

    /// Whether this account's vault has moved to the version 2 folder: the folder is there, or the record
    /// beside the old files says one was installed (ADR 0038). From then on nothing at the old place is the
    /// vault, whatever is written there and whatever became of the folder.
    pub(super) fn moved(&self) -> bool {
        self.new_folder_there() || self.move_recorded()
    }

    /// The folder being installed that the record names, while it is still there: a move that wasn't made.
    fn recorded_staging(&self) -> Option<PathBuf> {
        let record = read_small(&self.place.folder.join(MOVED)).ok()?;
        let mut lines = std::str::from_utf8(&record).ok()?.lines();
        let name = lines.next().filter(|format| *format == MOVED_FORMAT).and(lines.next())?;
        let tag = name.strip_prefix(STAGING)?;
        let ours = !tag.is_empty() && tag.bytes().all(|b| b.is_ascii_hexdigit());
        Some(self.place.folder.join(name)).filter(|staging| ours && there(staging))
    }

    /// Whether the record says a version 2 folder was installed. Anything at the record's name counts, even
    /// what can't be read, unless it names a folder still being installed.
    fn move_recorded(&self) -> bool {
        there(&self.place.folder.join(MOVED)) && self.recorded_staging().is_none()
    }

    /// Removes the record of a move that wasn't made. False when it is still there.
    fn unrecord(&self) -> bool {
        !self.at(Point::RecordStays) && remove_if_there(&self.place.folder.join(MOVED)).is_ok()
    }

    /// Writes the record for a version 2 folder that is there without one (its record was removed, or never
    /// reached the disk). The caller holds the old folder's lock.
    pub(super) fn record_move(&self) {
        if self.new_folder_there() && !there(&self.place.folder.join(MOVED)) {
            let _ = write_atomic(&self.place.folder, MOVED, moved_record("").as_bytes());
        }
    }

    /// Where the vault's files are, or would be put: the version 2 folder when it is there, else the old
    /// place. Not [`Self::dir`] when the vault moved and its folder is lost: then nothing is the vault, and
    /// what is at the old place can only be set aside.
    pub(super) fn files_home(&self) -> PathBuf {
        if self.new_folder_there() { self.new_folder() } else { self.place.folder.clone() }
    }

    /// The version 2 folder, if it is there, is a folder of its own: never a link, which could lead anywhere.
    /// And this account's own, kept from the others, as the checks at start want it: a vault is never made
    /// where the next start would refuse it.
    pub(super) fn check_new_folder(&self) -> Result<()> {
        if !self.new_folder_there() {
            return Ok(());
        }
        let new = self.new_folder();
        if !std::fs::symlink_metadata(&new).is_ok_and(|m| m.is_dir()) {
            return Err(refusal(&VaultStatus::OtherAccount));
        }
        let access =
            if self.at(Point::NotMine) { Ok(Access::NotMine) } else { shellglow_osbind::access(&new) };
        match access {
            Ok(Access::Private) => Ok(()),
            Ok(Access::Wider) => Ok(shellglow_osbind::make_private(&new, true)?),
            Ok(Access::NotMine) => Err(refusal(&VaultStatus::OtherAccount)),
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                Err(refusal(&VaultStatus::OtherAccount))
            }
            Err(e) => Err(e.into()),
        }
    }

    /// The folder of the vault in use.
    pub(super) fn dir(&self) -> PathBuf {
        if self.moved() { self.new_folder() } else { self.place.folder.clone() }
    }

    /// Where a vault of this version belongs.
    pub(super) fn home(&self, version: u32) -> PathBuf {
        if version == LEGACY { self.place.folder.clone() } else { self.new_folder() }
    }

    /// Reads the vault of this folder: its version must be the one that folder holds.
    pub(super) fn read_in(&self, dir: &Path) -> Result<Parsed> {
        let parsed = read_file(&dir.join(FILE))?;
        let expected = if dir == self.place.folder { LEGACY } else { VERSION };
        if parsed.header.version != expected {
            return Err(crypto::changed());
        }
        Ok(parsed)
    }

    /// Whether choosing a new master password or PIN now moves a version 1 vault, after which Shellglow 0.1.0
    /// can't open it: the person is asked to close other copies first.
    pub fn moves_on_new_credential(&self) -> bool {
        let live = self.place.folder.join(FILE);
        !self.moved() && live.exists() && !is_marker(&live)
    }

    /// Makes the version 2 folder with these files, checked by `verify`, then renames it into place. Nothing
    /// is changed if it fails. The caller holds the old folder's lock.
    ///
    /// Just before the rename the move is recorded beside the old files, under the name the folder still has:
    /// stopped before the rename, that folder is still there and says the move wasn't made; after it, the
    /// record says a vault moved, whatever becomes of the folder (ADR 0038). True when this is what recorded
    /// it: a vault whose folder was lost keeps the record it has.
    pub(super) fn install(
        &self,
        files: &[(&str, &[u8])],
        verify: impl FnOnce(&Path) -> Result<()>,
    ) -> Result<bool> {
        let tag: String = crypto::random::<8>()?.iter().map(|b| format!("{b:02x}")).collect();
        let name = format!("{STAGING}{tag}");
        let staging = self.place.folder.join(&name);
        let record = !self.moved();
        let builder = std::fs::DirBuilder::new();
        // Never readable by others, not even for a moment.
        #[cfg(unix)]
        let builder = {
            let mut private = builder;
            std::os::unix::fs::DirBuilderExt::mode(&mut private, 0o700);
            private
        };
        builder.create(&staging)?;
        let done = (|| -> Result<()> {
            shellglow_osbind::make_private(&staging, true)?;
            for (name, bytes) in files {
                write_atomic(&staging, name, bytes)?;
            }
            verify(&staging)?;
            if self.new_folder_there() {
                return Err(Error::Vault(VaultError::ChangedElsewhere));
            }
            if record {
                write_atomic(&self.place.folder, MOVED, moved_record(&name).as_bytes())?;
            }
            if self.at(Point::InstallFails) {
                return Err(Error::Vault(VaultError::CannotMove));
            }
            rename_over(&staging, &self.new_folder())?;
            Ok(())
        })();
        if let Err(e) = done {
            // The record first: without the folder it names it would say a vault moved. Not when another
            // copy's folder is there after all: then it did.
            // A record that can't be removed keeps the folder it names, which says the move wasn't made.
            if record && !self.new_folder_there() && !self.unrecord() {
                return Err(e);
            }
            let _ = std::fs::remove_dir_all(&staging);
            return Err(e);
        }
        #[cfg(unix)]
        if let Ok(dir) = std::fs::File::open(&self.place.folder) {
            let _ = dir.sync_all();
        }
        Ok(record)
    }

    /// Reads a staged vault back and opens it with what the person has now.
    pub(super) fn verify(
        &self,
        dir: &Path,
        dek: &Key,
        bound: &[u8],
        entries: &BTreeMap<String, Secret>,
    ) -> Result<()> {
        let parsed = read_file(&dir.join(FILE))?;
        let h = &parsed.header;
        let id = fixed::<KEY>(&h.id)?;
        let mut good = h.version == VERSION
            && crypto::same(&header_check(bound, &id, &parsed.raw)?, &parsed.header_mac)
            && read_body(dek, &parsed)? == *entries;
        let failed = |e: BindingError| Error::Store(e.to_string());
        if h.binding != UNBOUND {
            let kind = BindingKind::from_name(&h.binding).ok_or_else(crypto::changed)?;
            let binding = self.place.bindings.of(kind).map_err(failed)?;
            let sealed = read_small(&dir.join(BIND))?;
            good &= crypto::same(&binding.open(&sealed).map_err(failed)?, bound);
        }
        let account = self.place.bindings.account().map_err(failed)?;
        let machine = self.place.bindings.machine().map_err(failed)?;
        good &= crypto::same(&owner_tag(bound, &account, &machine)?, &fixed::<MAC>(&h.owner)?);
        if let Some(os) = slot(h, OS) {
            let kek = self.account_key(h, os)?;
            good &= open_slot(&kek, os, h)?.is_some_and(|d| crypto::same(d.as_ref(), dek.as_ref()));
        }
        if good { Ok(()) } else { Err(crypto::changed()) }
    }

    /// Moves the open version 1 vault into its own folder with the new credential `change` puts in (ADR 0036).
    /// Every other slot stays as it was, over the same B and DEK, with new binding items of its own. Until the
    /// folder is renamed into place nothing of the old vault changes; after it, the old files are retired.
    /// A new `pin` becomes the open vault's with the header that holds it, in one step: a lock in between
    /// keeps either the old pair or the new one. Says whether a PIN at start went in with the folder.
    pub(super) fn move_with(
        &self,
        change: impl FnOnce(&mut Header, &Key) -> Result<()>,
        pin: Option<&PinKey>,
    ) -> Result<bool> {
        let _w = guard(&self.writing);
        let (mut header, dek, bound, start, since) = {
            let s = guard(&self.state);
            if let Some(r) = &s.refused {
                return Err(refusal(r));
            }
            let Inner::Open(o) = &s.inner else { return Err(refusal(&VaultStatus::Locked)) };
            // The PIN at start goes in with the folder: stopped after the rename, it still opens.
            let start = match pin.or(o.pin.as_ref()) {
                Some(pin) if self.start_wanted(&s, &o.header.binding, o.master_at) => {
                    let file = seal_start(pin, &o.bound, &o.dek, &o.header.id, o.master_at.0)?;
                    Some(serde_json::to_vec(&file)?)
                }
                _ => None,
            };
            (o.header.clone(), o.dek.clone(), o.bound.clone(), start, o.master_at.0)
        };
        let legacy = self.place.folder.clone();
        let held = self.hold_files(&legacy)?;
        // Without the lock nothing keeps another copy from saving to the old vault until the new one is in
        // place: that save would be lost.
        if !held.1 {
            return Err(Error::Vault(VaultError::CannotMove));
        }
        if self.moved() {
            return Err(Error::Vault(VaultError::ChangedElsewhere));
        }
        // The complete state as it is on disk, and only if it is the one open here.
        let old = self.read_in(&legacy)?;
        let id = fixed::<KEY>(&header.id)?;
        if old.header.id != header.id
            || old.header.counter != header.counter
            || !crypto::same(&header_check(&bound, &id, &old.raw)?, &old.header_mac)
        {
            return Err(Error::Vault(VaultError::ChangedElsewhere));
        }
        let entries = read_body(&dek, &old)?;
        change(&mut header, &dek)?;
        header.version = VERSION;
        header.counter = header.counter.saturating_add(1);

        // New binding items for the same B and OS-unlock key: nothing the old vault names serves the new one.
        let (mut b_item, mut os_item, mut sealed_b) = (None, None, None);
        if header.binding != UNBOUND {
            let name = header.binding.clone();
            let kind = BindingKind::from_name(&name).ok_or_else(crypto::changed)?;
            let binding = self.place.bindings.of(kind).map_err(|e| refusal(&binding_error(&e)))?;
            let reseal = |secret: &[u8], old: &[u8]| -> Result<(Unused<'_>, Vec<u8>)> {
                let new = binding.seal(secret).map_err(|e| Error::Store(e.to_string()))?;
                if new == old {
                    return Err(Error::Vault(VaultError::CannotMove));
                }
                let item = Unused { file: self, binding: name.clone(), sealed: Some(new.clone()) };
                let back = binding.open(&new).map_err(|e| Error::Store(e.to_string()))?;
                if !crypto::same(&back, secret) {
                    return Err(Error::Vault(VaultError::CannotMove));
                }
                Ok((item, new))
            };
            let (item, new) = reseal(&bound, &read_small(&legacy.join(BIND))?)?;
            (b_item, sealed_b) = (Some(item), Some(new));
            if let Some(os) = slot(&header, OS) {
                // The account unlock stays, or nothing moves.
                let carried = || Error::Vault(VaultError::AccountNotCarried);
                let kek = self.account_key(&header, os).map_err(|_| carried())?;
                if open_slot(&kek, os, &header)?.is_none() {
                    return Err(carried());
                }
                let was = B64.decode(os.sealed.as_deref().unwrap_or_default());
                let (item, new) = reseal(kek.as_ref(), &was.map_err(|_| crypto::changed())?)?;
                os_item = Some(item);
                if let Some(os) = header.slots.iter_mut().find(|s| s.kind == OS) {
                    os.sealed = Some(B64.encode(new));
                }
            }
        }

        let bytes = encode_file(&dek, &bound, &header, &entries)?;
        // What retirement has to forget, recorded with the folder: it is retried until it is done.
        let mut items: Vec<Vec<u8>> = old
            .header
            .slots
            .iter()
            .filter(|s| s.kind == OS)
            .filter_map(|s| s.sealed.as_ref().and_then(|v| B64.decode(v).ok()))
            .collect();
        items.extend(bind_there(&legacy)?);
        let record = retire_record(&header.id, &old.header.binding, &items);
        let mut files: Vec<(&str, &[u8])> = vec![(FILE, &bytes), (RETIRE, record.as_bytes())];
        if let Some(sealed) = &sealed_b {
            files.push((BIND, sealed));
        }
        if let Some(start) = &start {
            files.push((START_PIN, start));
        }
        self.install(&files, |dir| self.verify(dir, &dek, &bound, &entries))?;
        // Committed.
        b_item.into_iter().chain(os_item).for_each(Unused::keep);
        {
            let mut s = guard(&self.state);
            if let Some(seen) = &mut s.seen {
                seen.counter = header.counter;
            }
            // The PIN at start is the one that went in with the folder, or none: the old folder's file is
            // retired, whatever was written there since this move looked.
            s.start = start.is_some().then_some(StartInfo { since, wrong: 0, moved: true });
            let same = s.seen.as_ref().is_some_and(|seen| seen.id == header.id);
            match &mut s.inner {
                Inner::Open(o) if o.header.id == header.id => {
                    o.header = header;
                    o.entries = entries;
                    if let Some(pin) = pin {
                        o.pin = Some(pin.copy());
                    }
                }
                // Locked while it moved, with the PIN there was then in memory. That PIN is the moved
                // vault's too when only the master password changed: it goes on opening it, in its new
                // home. A new PIN took its place in the file: the one in memory opens nothing any more, and
                // isn't said to.
                Inner::Wrapped(w) if same && pin.is_none() => w.version = VERSION,
                Inner::Wrapped(_) if same => s.inner = Inner::Locked,
                _ => {}
            }
        }
        self.retire();
        Ok(start.is_some())
    }

    /// Retires the files a vault was moved from: the old vault's place gets the [`marker`], its binding file,
    /// binding items and PIN-at-start file go. Done once, and again until it succeeds; what a 0.1.0 still
    /// running writes there afterwards is left alone. The caller holds the old folder's lock.
    ///
    /// [`RETIRE`] holds the moved vault's id, then the binding and the items it kept, a line each: written
    /// before the marker takes the header that names them, and kept until the binding has dropped them.
    pub(super) fn retire(&self) {
        let new = self.new_folder();
        let flag = new.join(RETIRE);
        // Read as every small file of the vault's is: never something that isn't a plain file, which could
        // keep the check at start waiting for ever. One that can't be read stays, to be tried again.
        let Some(record) = read_small(&flag).ok().and_then(|bytes| String::from_utf8(bytes).ok()) else {
            return;
        };
        let mut lines = record.lines();
        let Some(id) = lines.next() else { return };
        let mut kind = lines.next().map(str::to_string);
        let mut items: Vec<Vec<u8>> = lines.filter_map(|l| B64.decode(l).ok()).collect();
        let recorded = items.len();
        let folder = &self.place.folder;
        let live = folder.join(FILE);
        let old = read_file(&live).ok().filter(|p| p.header.version == LEGACY);
        // Another vault than the one moved: not ours to touch.
        if old.as_ref().is_some_and(|p| p.header.id != id) {
            if kind.is_none_or(|k| self.forget_raw(&k, &items)) {
                let _ = std::fs::remove_file(&flag);
            }
            return;
        }
        kind = kind
            .or_else(|| old.as_ref().map(|p| p.header.binding.clone()))
            .or_else(|| self.read_in(&new).ok().map(|p| p.header.binding));
        let named = old
            .iter()
            .flat_map(|p| p.header.slots.iter())
            .filter(|s| s.kind == OS)
            .filter_map(|s| s.sealed.as_ref().and_then(|v| B64.decode(v).ok()));
        // A binding file that can't be read stays, and with it the record: removed unread, what it names
        // could never be forgotten. The old place is closed to 0.1.0 all the same.
        let bind = bind_there(folder);
        for item in named.chain(bind.as_ref().ok().into_iter().flatten().cloned()) {
            if !items.contains(&item) {
                items.push(item);
            }
        }
        let Some(kind) = kind else { return };
        // What the record doesn't have yet is added to it before anything that names an item goes: an item is
        // never left with nothing to forget it by. Then the marker: the old vault is closed to 0.1.0 before
        // anything else that can fail.
        if items.len() > recorded
            && (self.at(Point::RecordFails)
                || write_atomic(&new, RETIRE, retire_record(id, &kind, &items).as_bytes()).is_err())
        {
            return;
        }
        let closed = marker()
            .and_then(|m| write_atomic(folder, FILE, &m))
            .and_then(|()| remove_if_there(&folder.join(START_PIN)));
        if closed.is_err() || bind.is_err() {
            return;
        }
        if remove_if_there(&folder.join(BIND)).is_ok() && self.forget_raw(&kind, &items) {
            let _ = std::fs::remove_file(&flag);
        }
    }

    /// Whether the files the vault was moved from are still there to be retired (tried again at each start).
    pub fn move_unfinished(&self) -> bool {
        self.new_folder().join(RETIRE).exists()
    }

    /// Folders a move left halfway. The caller holds the old folder's lock, so none is being made. What the
    /// binding sealed for the vault in one (a login-keyring item) is forgotten first; a folder whose items
    /// can't be forgotten yet stays until they can.
    pub(super) fn clear_staging(&self) {
        // The record of a move that wasn't made goes before the folder it names: without that folder it
        // would say the vault moved.
        // A record that can't be removed keeps its folder: without it, it would say the vault moved.
        if self.recorded_staging().is_some() && !self.new_folder_there() && !self.unrecord() {
            return;
        }
        let Ok(entries) = std::fs::read_dir(&self.place.folder) else { return };
        for e in entries.filter_map(|e| e.ok()) {
            let ours = e.file_name().to_string_lossy().starts_with(STAGING);
            if ours && e.file_type().is_ok_and(|t| t.is_dir()) && self.forget_staged(&e.path()) {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }

    /// Asks the binding to drop what it sealed for the vault staged in `dir`: its B, and the key of its
    /// account unlock. Nothing else names them: a move seals new ones for the folder it makes. False when one
    /// couldn't be dropped. A folder without a vault that can be read holds nothing that says what was sealed.
    fn forget_staged(&self, dir: &Path) -> bool {
        let Ok(staged) = read_file(&dir.join(FILE)) else { return true };
        let mut items: Vec<Vec<u8>> = staged
            .header
            .slots
            .iter()
            .filter(|s| s.kind == OS)
            .filter_map(|s| s.sealed.as_ref().and_then(|v| B64.decode(v).ok()))
            .collect();
        match bind_there(dir) {
            Ok(bind) => items.extend(bind),
            Err(_) => return false,
        }
        self.forget_raw(&staged.header.binding, &items)
    }
}

/// Whether anything is at `path`, even something that can't be looked at.
fn there(path: &Path) -> bool {
    !matches!(std::fs::symlink_metadata(path), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
}
