// SPDX-License-Identifier: GPL-3.0-only
//! This computer's files. On Windows `/` lists the drives and paths look like `C:/Users`.

use crate::fs::{BoxFuture, Capabilities, Capability, Entry, EntryKind, FileSystem, Strength, VersionToken};
use crate::words::fill;
use crate::{Error, Result};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const PARTIAL_END: &str = ".shellglow-part";

/// The hidden name a file has while it is being written; `finish` gives it its real name.
/// Removing this name drops an unfinished file, in every place that supports it.
pub fn partial_name(name: &str) -> String {
    format!(".{name}{PARTIAL_END}")
}

/// The whole path a file has while it is being written, beside where it goes.
pub fn partial_path(path: &str) -> String {
    match path.rsplit_once('/') {
        Some((_, name)) => crate::fs::join(&crate::fs::parent(path), &partial_name(name)),
        // Counted from the folder the place starts in, which is not its root.
        None => partial_name(path),
    }
}

/// The real name behind a name made by [`partial_name`].
pub fn unfinished_name(name: &str) -> Option<&str> {
    name.strip_prefix('.')?.strip_suffix(PARTIAL_END).filter(|n| !n.is_empty())
}

/// Whether a name is hidden by the Unix convention.
pub fn is_hidden(name: &str) -> bool {
    name.starts_with('.')
}

/// The most files kept open between pieces.
const MAX_OPEN: usize = 64;

/// Files kept open between the pieces of a copy, with the place the next piece starts.
#[derive(Debug, Default)]
struct Open {
    reading: HashMap<PathBuf, (fs::File, u64)>,
    writing: HashMap<PathBuf, (fs::File, u64)>,
    /// Files written beside their place and not put there yet. One that is here but no longer on the disk was
    /// taken away by someone, which is not the same as one continued in place.
    staged: HashSet<PathBuf>,
}

impl Open {
    /// Lets go of everything at or below a path, before it is moved or removed.
    fn forget(&mut self, path: &Path) {
        self.reading.retain(|p, _| !p.starts_with(path));
        self.writing.retain(|p, _| !p.starts_with(path));
    }
}

/// The files of this computer.
#[derive(Clone, Debug, Default)]
pub struct LocalFs {
    open: Arc<Mutex<Open>>,
}

impl LocalFs {
    pub fn new() -> Self {
        Self::default()
    }
    fn open(&self) -> MutexGuard<'_, Open> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// Lets go of what is kept open at or below these paths.
    fn forget(&self, paths: &[&Path]) {
        let mut open = self.open();
        for p in paths {
            open.forget(p);
        }
    }
    /// The names in a folder that are hidden, including Windows' hidden attribute.
    pub async fn hidden_names(&self, path: &str) -> Result<HashSet<String>> {
        let Some(dir) = native(path)? else { return Ok(HashSet::new()) };
        blocking(move || {
            let mut hidden = HashSet::new();
            for item in fs::read_dir(&dir).map_err(|e| explain(e, &dir))? {
                let item = item?;
                let name = item.file_name().to_string_lossy().into_owned();
                if is_hidden(&name) || item.metadata().is_ok_and(|m| has_hidden_attribute(&m)) {
                    hidden.insert(name);
                }
            }
            Ok(hidden)
        })
        .await
    }
}

/// Turns a Shellglow path into one for this computer; `None` is Windows' list of drives.
pub fn native(path: &str) -> Result<Option<PathBuf>> {
    let bad = |why: &str| Err(Error::Invalid(why.into()));
    let not_here = |name: &str| Err(Error::Invalid(fill("Windows doesn't allow the name {}", &[name])));
    if path.contains('\0') {
        return bad("the name has a character that is not allowed");
    }
    if path.split('/').any(|part| part == "..") {
        return bad("a path can't have .. in it");
    }
    if !cfg!(windows) {
        return if path.starts_with('/') { Ok(Some(path.into())) } else { bad("the path must start with /") };
    }
    let share = path.starts_with("//");
    let trimmed = path.trim_start_matches('/');
    if trimmed.is_empty() {
        return Ok(None);
    }
    let mut parts = trimmed.split('/').filter(|p| !p.is_empty() && *p != ".");
    let mut out = String::new();
    if share {
        out.push_str("//");
    } else {
        let drive = parts.next().unwrap_or_default();
        let mut letters = drive.chars();
        match (letters.next(), letters.next(), letters.next()) {
            (Some(letter), Some(':'), None) if letter.is_ascii_alphabetic() => {
                out.push(letter.to_ascii_uppercase());
                out.push_str(":/");
            }
            _ => return bad("the path must start with a drive, like C:/"),
        }
    }
    let mut first = true;
    for part in parts {
        if part.chars().any(|c| matches!(c, '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c < ' ') {
            return not_here(part);
        }
        if part.ends_with(['.', ' ']) || crate::servers::is_device_name(part) {
            return not_here(part);
        }
        if !first {
            out.push('/');
        }
        first = false;
        out.push_str(part);
    }
    Ok(Some(out.into()))
}

fn file_path(path: &str) -> Result<PathBuf> {
    native(path)?.ok_or_else(|| Error::Invalid("the list of drives cannot be changed".into()))
}

/// A path that may be changed or removed: never a whole drive or the root.
fn changeable(path: &str) -> Result<PathBuf> {
    let p = file_path(path)?;
    if p.components().any(|c| matches!(c, Component::Normal(_))) {
        Ok(p)
    } else {
        Err(Error::Denied("a whole drive cannot be changed".into()))
    }
}

/// A path of this computer as Shellglow writes it. Only Windows separates names with `\\`; elsewhere it is a
/// character like any other.
pub(crate) fn with_slashes(path: &str) -> String {
    if cfg!(windows) { path.replace('\\', "/") } else { path.to_string() }
}

/// A folder a shell of this computer said it is in, as Shellglow writes it: `/C:/Users` from a file address and
/// `/c/Users` from Git Bash are `C:/Users`. None for what can't be one here. A network path is refused: anything
/// shown in the terminal can name one, and only looking at it would sign in to that computer.
pub(crate) fn told_folder(told: &str) -> Option<String> {
    if !cfg!(windows) {
        return told.starts_with('/').then(|| told.to_string());
    }
    let told = told.replace('\\', "/");
    if told.starts_with("//") {
        return None;
    }
    let path = told.strip_prefix('/').unwrap_or(&told);
    let (drive, rest) = path.split_once('/').unwrap_or((path, ""));
    let letter = match drive.strip_suffix(':') {
        Some(l) => l,
        // Only Git Bash writes a drive without its colon, and always after a `/`.
        None if told.starts_with('/') => drive,
        None => return None,
    };
    let mut letters = letter.chars();
    match (letters.next(), letters.next()) {
        (Some(l), None) if l.is_ascii_alphabetic() => Some(format!("{}:/{rest}", l.to_ascii_uppercase())),
        _ => None,
    }
}

/// Where a path really leads, every link followed. Its last part may not exist yet.
fn real_path(path: &Path) -> Result<String> {
    let found = match fs::canonicalize(path) {
        Ok(found) => found,
        Err(e) if e.kind() == ErrorKind::NotFound => {
            if fs::symlink_metadata(path).is_ok() {
                return Err(Error::Denied(fill("{} is a link that leads nowhere", &[&shown(path)])));
            }
            let (Some(up), Some(name)) = (path.parent(), path.file_name()) else {
                return Err(explain(e, path));
            };
            fs::canonicalize(up).map_err(|e| explain(e, up))?.join(name)
        }
        Err(e) => return Err(explain(e, path)),
    };
    let text =
        found.to_str().ok_or_else(|| Error::Invalid(format!("{} is not valid text", found.display())))?;
    if !cfg!(windows) {
        return Ok(text.to_string());
    }
    // Windows gives the long form of the path: `\\?\C:\…`, or `\\?\UNC\server\share\…`.
    let short = match text.strip_prefix(r"\\?\UNC\") {
        Some(share) => format!("//{share}"),
        None => text.strip_prefix(r"\\?\").unwrap_or(text).to_string(),
    };
    Ok(with_slashes(&short))
}

/// Whether two names that differ only in letter case are one entry, as on a file system that ignores case.
fn same_entry(a: &Path, b: &Path) -> bool {
    if a.to_string_lossy().to_lowercase() != b.to_string_lossy().to_lowercase() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        match (fs::symlink_metadata(a), fs::symlink_metadata(b)) {
            // Two names of one file with two names are two entries.
            (Ok(a), Ok(b)) => (a.dev(), a.ino()) == (b.dev(), b.ino()) && (a.is_dir() || a.nlink() == 1),
            _ => false,
        }
    }
    #[cfg(not(unix))]
    {
        fs::canonicalize(a).ok() == fs::canonicalize(b).ok()
    }
}

/// Gives `from` the name `to` only while nothing has it.
fn move_new(from: &Path, to: &Path) -> Result<()> {
    let taken = || Error::Invalid(fill("{} already exists", &[&shown(to)]));
    #[cfg(unix)]
    match shellglow_osbind::rename_no_replace(from, to) {
        Ok(()) => return Ok(()),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => return Err(taken()),
        // This file system can't do it in one step: the name is looked at, then taken.
        Err(e) if matches!(e.kind(), ErrorKind::Unsupported | ErrorKind::InvalidInput) => {}
        Err(e) => return Err(explain(e, from)),
    }
    match fs::symlink_metadata(to) {
        Ok(_) => Err(taken()),
        Err(e) if e.kind() == ErrorKind::NotFound => fs::rename(from, to).map_err(|e| explain(e, from)),
        Err(e) => Err(explain(e, to)),
    }
}

/// Copies a plain file to a new one. Nothing that is already called `to` is written to or through.
fn copy_new(from: &Path, to: &Path) -> Result<()> {
    let mut source = fs::File::open(from).map_err(|e| explain(e, from))?;
    let mut copy =
        fs::OpenOptions::new().write(true).create_new(true).open(to).map_err(|e| explain(e, to))?;
    let filled = (|| {
        std::io::copy(&mut source, &mut copy)?;
        // A file that came from elsewhere still says so in its copy (see `mark_from_elsewhere`).
        #[cfg(windows)]
        if let Ok(mark) = fs::read(mark_of(from)) {
            fs::write(mark_of(to), mark)?;
        }
        copy.set_permissions(source.metadata()?.permissions())
    })();
    filled.map_err(|e| {
        let _ = fs::remove_file(to);
        explain(e, from)
    })
}

/// Where Windows keeps the mark of a file that came from another computer.
#[cfg(windows)]
fn mark_of(path: &Path) -> std::ffi::OsString {
    let mut stream = path.as_os_str().to_os_string();
    stream.push(":Zone.Identifier");
    stream
}

fn partial_of(path: &Path) -> PathBuf {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    path.with_file_name(partial_name(&name))
}

/// A path of this computer as Shellglow writes it.
fn shown(path: &Path) -> String {
    let text = path.to_string_lossy();
    // The long form Windows gives for where a link leads.
    let text = match (text.strip_prefix(r"\\?\UNC\"), text.strip_prefix(r"\\?\")) {
        (Some(share), _) => format!(r"\\{share}"),
        (None, Some(plain)) => plain.to_string(),
        _ => text.into_owned(),
    };
    if cfg!(windows) { text.replace('\\', "/") } else { text }
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f).await.map_err(|_| Error::Cancelled)?
}

fn explain(e: std::io::Error, path: &Path) -> Error {
    match e.kind() {
        ErrorKind::NotFound => Error::NotFound(shown(path)),
        ErrorKind::PermissionDenied => Error::Denied(shown(path)),
        _ => Error::Io(e),
    }
}

fn seconds(t: SystemTime) -> Option<i64> {
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => i64::try_from(d.as_secs()).ok(),
        Err(e) => i64::try_from(e.duration().as_secs()).ok().map(|s| -s),
    }
}

#[cfg(unix)]
fn unix_facts(m: &fs::Metadata) -> (Option<u32>, Option<String>) {
    use std::os::unix::fs::MetadataExt;
    (Some(m.mode() & 0o7777), Some(m.uid().to_string()))
}
#[cfg(not(unix))]
fn unix_facts(_: &fs::Metadata) -> (Option<u32>, Option<String>) {
    (None, None)
}

#[cfg(windows)]
fn has_hidden_attribute(m: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    m.file_attributes() & 0x2 != 0
}
#[cfg(not(windows))]
fn has_hidden_attribute(_: &fs::Metadata) -> bool {
    false
}

fn entry(name: String, m: &fs::Metadata) -> Entry {
    let kind = if m.file_type().is_symlink() {
        EntryKind::Link
    } else if m.is_dir() {
        EntryKind::Folder
    } else {
        EntryKind::File
    };
    let (mode, owner) = unix_facts(m);
    let size = if kind == EntryKind::Folder { 0 } else { m.len() };
    Entry { name, kind, size, modified: m.modified().ok().and_then(seconds), mode, owner }
}

fn drives() -> Vec<Entry> {
    (b'A'..=b'Z')
        .map(char::from)
        .filter(|letter| Path::new(&format!("{letter}:\\")).exists())
        .map(|letter| Entry {
            name: format!("{letter}:"),
            kind: EntryKind::Folder,
            size: 0,
            modified: None,
            mode: None,
            owner: None,
        })
        .collect()
}

/// The file a link points to, so that writing keeps the link.
fn real_target(path: &Path) -> PathBuf {
    if path.is_symlink() { fs::canonicalize(path).unwrap_or_else(|_| path.into()) } else { path.into() }
}

/// Writes the first piece of a file, or one after a pause; the file stays open for the next. Also whether it
/// is written beside its place, rather than continued there.
fn write_at(path: &Path, offset: u64, data: &[u8]) -> Result<(fs::File, bool)> {
    let path = real_target(path);
    if path.is_dir() {
        return Err(Error::Invalid(fill("{} is a folder", &[&shown(&path)])));
    }
    let partial = partial_of(&path);
    let mut options = fs::OpenOptions::new();
    options.write(true);
    #[cfg(unix)]
    {
        // Nobody else can read it while it is written; it gets its own permissions once whole.
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let waiting = fs::symlink_metadata(&partial).ok();
    let staged = offset == 0 || waiting.is_some();
    let mut file = if offset == 0 {
        // Always a new file: one someone else put there, or a link, is never written through.
        if waiting.is_some() {
            fs::remove_file(&partial).map_err(|e| explain(e, &partial))?;
        }
        options.create_new(true).open(&partial).map_err(|e| explain(e, &partial))?
    } else if let Some(m) = waiting {
        if !m.is_file() {
            return Err(Error::Denied(fill("{} is not a plain file", &[&shown(&partial)])));
        }
        options.open(&partial).map_err(|e| explain(e, &partial))?
    } else {
        // Nothing half-written: continue the file itself, only exactly where it stopped.
        let file = options.open(&path).map_err(|e| explain(e, &path))?;
        if file.metadata()?.len() != offset {
            return Err(Error::Invalid("the file has changed meanwhile".into()));
        }
        file
    };
    if offset > 0 {
        if file.metadata()?.len() < offset {
            return Err(Error::Invalid("the file ends before the place to continue from".into()));
        }
        file.seek(SeekFrom::Start(offset))?;
    }
    file.write_all(data)?;
    Ok((file, staged))
}

/// Tells Windows a file came from another computer (its Mark of the Web), so that Office opens it in
/// Protected View and SmartScreen looks at it before it runs. Only for files that came from elsewhere.
/// A place that can't keep the mark (FAT, some shares) just goes without it.
pub async fn mark_from_elsewhere(path: PathBuf) {
    #[cfg(windows)]
    {
        let mark = "[ZoneTransfer]\r\nZoneId=3\r\n";
        let _ = tokio::task::spawn_blocking(move || fs::write(mark_of(&path), mark)).await;
    }
    #[cfg(not(windows))]
    drop(path);
}

/// Put a whole file in place. It keeps the permissions of the one it replaces; a new one gets `mode`, or the
/// usual ones for a new file here. `staged` says it was written beside its place, so it has to be there still;
/// `new` that nothing was there, so nothing is replaced.
fn finish(path: &Path, mode: Option<u32>, staged: bool, new: bool) -> Result<()> {
    let path = real_target(path);
    let partial = partial_of(&path);
    match fs::symlink_metadata(&partial) {
        Ok(m) if m.is_file() => {}
        Ok(_) => return Err(Error::Denied(fill("{} is not a plain file", &[&shown(&partial)]))),
        Err(e) if e.kind() != ErrorKind::NotFound => return Err(explain(e, &partial)),
        Err(_) if staged => return Err(crate::fs::vanished(&path.display().to_string())),
        // It was continued in its place.
        Err(_) if path.exists() => return Ok(()),
        Err(_) => return Err(Error::NotFound(path.display().to_string())),
    }
    if let Ok(old) = fs::metadata(&path) {
        let _ = fs::set_permissions(&partial, old.permissions());
    } else {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = mode.unwrap_or_else(crate::fs::usual_mode) & 0o7777;
            fs::set_permissions(&partial, fs::Permissions::from_mode(mode))
                .map_err(|e| explain(e, &partial))?;
        }
        #[cfg(not(unix))]
        let _ = mode;
    }
    if new { move_new(&partial, &path) } else { fs::rename(&partial, &path).map_err(|e| explain(e, &path)) }
}

impl LocalFs {
    async fn put_in_place(&self, path: &str, mode: Option<u32>, new: bool) -> Result<()> {
        let p = changeable(path)?;
        self.forget(&[&p]);
        let me = self.clone();
        blocking(move || {
            let staged = me.open().staged.contains(&p);
            finish(&p, mode, staged, new)?;
            me.open().staged.remove(&p);
            Ok(())
        })
        .await
    }
}

impl FileSystem for LocalFs {
    fn label(&self) -> String {
        "This computer".into()
    }
    fn endpoint(&self) -> Option<(String, String)> {
        Some(("local".into(), String::new()))
    }
    fn protocol(&self) -> &'static str {
        "local"
    }
    fn ignores_case(&self) -> bool {
        cfg!(windows)
    }
    fn is_this_computer(&self) -> bool {
        true
    }
    fn home(&self) -> BoxFuture<'_, Result<String>> {
        Box::pin(async {
            Ok(dirs::home_dir().map_or_else(|| "/".into(), |p| with_slashes(&p.to_string_lossy())))
        })
    }
    fn real_path<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            let Some(p) = native(path)? else { return Ok("/".into()) };
            blocking(move || real_path(&p)).await
        })
    }
    fn list<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Vec<Entry>>> {
        Box::pin(async move {
            let Some(dir) = native(path)? else { return blocking(|| Ok(drives())).await };
            blocking(move || {
                let mut out = Vec::new();
                for item in fs::read_dir(&dir).map_err(|e| explain(e, &dir))? {
                    let item = item?;
                    let name = item.file_name().to_string_lossy().into_owned();
                    if unfinished_name(&name).is_some() {
                        continue;
                    }
                    match fs::symlink_metadata(item.path()) {
                        Ok(m) => out.push(entry(name, &m)),
                        // A file can disappear between being listed and being looked at.
                        Err(e) if e.kind() == ErrorKind::NotFound => {}
                        // Left out without a word, it would be taken for one that isn't there.
                        Err(e) => return Err(explain(e, &item.path())),
                    }
                }
                Ok(out)
            })
            .await
        })
    }
    fn stat<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Entry>> {
        Box::pin(async move {
            let Some(p) = native(path)? else {
                return Ok(Entry {
                    name: "/".into(),
                    kind: EntryKind::Folder,
                    size: 0,
                    modified: None,
                    mode: None,
                    owner: None,
                });
            };
            let name = path.trim_end_matches('/').rsplit('/').next().unwrap_or_default().to_string();
            blocking(move || Ok(entry(name, &fs::metadata(&p).map_err(|e| explain(e, &p))?))).await
        })
    }
    fn stat_link<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Entry>> {
        Box::pin(async move {
            // With a `/` at its end, the system would follow the link.
            let path = path.trim_end_matches('/');
            let Some(p) = native(path).ok().flatten().filter(|p| p.file_name().is_some()) else {
                return self.stat(if path.is_empty() { "/" } else { path }).await;
            };
            let name = path.rsplit('/').next().unwrap_or_default().to_string();
            blocking(move || Ok(entry(name, &fs::symlink_metadata(&p).map_err(|e| explain(e, &p))?))).await
        })
    }
    fn read<'a>(&'a self, path: &'a str, offset: u64, len: usize) -> BoxFuture<'a, Result<Vec<u8>>> {
        Box::pin(async move {
            let p = file_path(path)?;
            let me = self.clone();
            blocking(move || {
                let kept = me.open().reading.remove(&p).filter(|(_, at)| *at == offset);
                let mut file = match kept {
                    Some((file, _)) => file,
                    None => {
                        // Pipes and devices could keep this waiting for ever.
                        if !fs::metadata(&p).map_err(|e| explain(e, &p))?.is_file() {
                            return Err(Error::Invalid(fill("{} is not a plain file", &[&shown(&p)])));
                        }
                        let mut file = fs::File::open(&p).map_err(|e| explain(e, &p))?;
                        file.seek(SeekFrom::Start(offset))?;
                        file
                    }
                };
                let mut out = Vec::with_capacity(len.min(1 << 20));
                (&mut file).take(len as u64).read_to_end(&mut out)?;
                // Not at the end yet: the next piece goes on from here.
                if out.len() == len && len > 0 {
                    let mut open = me.open();
                    if open.reading.len() < MAX_OPEN {
                        open.reading.insert(p, (file, offset.saturating_add(len as u64)));
                    }
                }
                Ok(out)
            })
            .await
        })
    }
    fn done_reading<'a>(&'a self, path: &'a str) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            if let Ok(p) = file_path(path) {
                self.open().reading.remove(&p);
            }
        })
    }
    fn write<'a>(&'a self, path: &'a str, offset: u64, data: &'a [u8]) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let p = changeable(path)?;
            let data = data.to_vec();
            let me = self.clone();
            blocking(move || {
                let kept = me.open().writing.remove(&p).filter(|(_, at)| *at == offset && offset > 0);
                let file = match kept {
                    Some((mut file, _)) => {
                        file.write_all(&data)?;
                        file
                    }
                    None => {
                        let (file, staged) = write_at(&p, offset, &data)?;
                        let mut open = me.open();
                        if staged {
                            open.staged.insert(p.clone());
                        } else {
                            open.staged.remove(&p);
                        }
                        file
                    }
                };
                let mut open = me.open();
                if open.writing.len() < MAX_OPEN {
                    open.writing.insert(p, (file, offset.saturating_add(data.len() as u64)));
                }
                Ok(())
            })
            .await
        })
    }
    fn writes_in_place<'a>(&'a self, path: &'a str) -> BoxFuture<'a, bool> {
        Box::pin(async move {
            let Ok(p) = changeable(path) else { return false };
            if self.open().staged.contains(&p) {
                return false;
            }
            blocking(move || Ok(!partial_of(&real_target(&p)).exists())).await.unwrap_or(false)
        })
    }
    fn staged<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Option<String>>> {
        Box::pin(async move {
            let p = changeable(path)?;
            self.forget(&[&p]);
            blocking(move || {
                let partial = partial_of(&real_target(&p));
                Ok(partial.exists().then(|| shown(&partial)))
            })
            .await
        })
    }
    fn discard_unfinished<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let p = changeable(path)?;
            self.forget(&[&p]);
            self.open().staged.remove(&p);
            // Beside what a link leads to, where it was written.
            blocking(move || {
                let partial = partial_of(&real_target(&p));
                fs::remove_file(&partial).map_err(|e| explain(e, &partial))
            })
            .await
        })
    }
    fn finish<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(self.put_in_place(path, None, false))
    }
    fn finish_new<'a>(&'a self, path: &'a str, mode: Option<u32>) -> BoxFuture<'a, Result<()>> {
        Box::pin(self.put_in_place(path, mode, true))
    }
    fn mkdir<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let p = changeable(path)?;
            blocking(move || fs::create_dir(&p).map_err(|e| explain(e, &p))).await
        })
    }
    fn rename<'a>(&'a self, from: &'a str, to: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let (a, b) = (changeable(from)?, changeable(to)?);
            self.forget(&[&a, &b]);
            blocking(move || {
                // Only its letter case changes: what has the new name is this entry itself.
                if same_entry(&a, &b) {
                    return fs::rename(&a, &b).map_err(|e| explain(e, &a));
                }
                move_new(&a, &b)
            })
            .await
        })
    }
    fn rename_new<'a>(&'a self, from: &'a str, to: &'a str) -> BoxFuture<'a, Result<()>> {
        self.rename(from, to)
    }
    fn remove<'a>(&'a self, path: &'a str, is_folder: bool) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let p = changeable(path)?;
            // What was being written beside it goes too, and so does the file a half-written one was for.
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned());
            let real = name.as_deref().and_then(unfinished_name).map(|r| p.with_file_name(r));
            let beside = partial_of(&p);
            let mut paths = vec![p.as_path(), beside.as_path()];
            paths.extend(real.as_deref());
            self.forget(&paths);
            blocking(move || {
                let m = fs::symlink_metadata(&p).map_err(|e| explain(e, &p))?;
                if m.file_type().is_symlink() {
                    // Remove the link itself, never what it points to.
                    return fs::remove_file(&p).or_else(|_| fs::remove_dir(&p)).map_err(|e| explain(e, &p));
                }
                match (m.is_dir(), is_folder) {
                    (true, true) => fs::remove_dir_all(&p),
                    (false, _) => fs::remove_file(&p),
                    (true, false) => {
                        return Err(Error::Invalid(fill("{} is a folder", &[&shown(&p)])));
                    }
                }
                .map_err(|e| explain(e, &p))
            })
            .await
        })
    }
    fn chmod<'a>(&'a self, path: &'a str, mode: u32) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move { set_mode(changeable(path)?, mode).await })
    }
    fn set_modified<'a>(&'a self, path: &'a str, secs: i64) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let p = changeable(path)?;
            blocking(move || {
                let span = Duration::from_secs(secs.unsigned_abs());
                let time = if secs < 0 { UNIX_EPOCH.checked_sub(span) } else { UNIX_EPOCH.checked_add(span) }
                    .ok_or_else(|| Error::Invalid("that date is out of range".into()))?;
                let file = fs::OpenOptions::new().write(true).open(&p).map_err(|e| explain(e, &p))?;
                file.set_modified(time).map_err(|e| explain(e, &p))
            })
            .await
        })
    }
    fn capabilities(&self) -> Capabilities {
        // Free space would need statvfs or GetDiskFreeSpaceExW, both unsafe calls, which core does not make.
        let caps = Capabilities::basic().with([
            Capability::Resume,
            Capability::RandomAccess,
            Capability::AtomicReplace,
            Capability::ServerSideCopy,
            Capability::PreserveTimestamps,
            Capability::SymbolicLinks,
        ]);
        if cfg!(unix) {
            // Most Linux file systems refuse to rename over anything in one step; only trying tells which.
            caps.with([Capability::Permissions, Capability::Ownership]).maybe([Capability::ExclusiveRename])
        } else {
            caps
        }
    }
    fn version<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<VersionToken>> {
        Box::pin(async move {
            let p = file_path(path)?;
            blocking(move || {
                let m = fs::metadata(&p).map_err(|e| explain(e, &p))?;
                let e = entry(String::new(), &m);
                let nanos = m
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.subsec_nanos());
                let file_id = file_id(&m);
                let strength =
                    if file_id.is_some() && nanos.is_some() { Strength::Moderate } else { Strength::Weak };
                Ok(VersionToken { nanos, file_id, strength, ..VersionToken::from_entry(&e) })
            })
            .await
        })
    }
    fn copy_within<'a>(&'a self, from: &'a str, to: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let (a, b) = (file_path(from)?, changeable(to)?);
            self.forget(&[&b]);
            blocking(move || {
                if !fs::metadata(&a).map_err(|e| explain(e, &a))?.is_file() {
                    return Err(Error::Invalid(fill("{} is not a plain file", &[&shown(&a)])));
                }
                if fs::symlink_metadata(&b).is_ok() {
                    return Err(Error::Invalid(fill("{} already exists", &[&shown(&b)])));
                }
                // Copied privately beside it, then given its name by a link, which refuses to replace anything.
                let partial = partial_of(&b);
                match fs::remove_file(&partial) {
                    Err(e) if e.kind() != ErrorKind::NotFound => return Err(explain(e, &partial)),
                    _ => copy_new(&a, &partial)?,
                }
                match fs::hard_link(&partial, &b) {
                    Ok(()) => {
                        let _ = fs::remove_file(&partial);
                        Ok(())
                    }
                    Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                        let _ = fs::remove_file(&partial);
                        Err(Error::Invalid(fill("{} already exists", &[&shown(&b)])))
                    }
                    // File systems without hard links (FAT, some shares): the name is checked, then taken.
                    Err(_) => move_new(&partial, &b).inspect_err(|_| {
                        let _ = fs::remove_file(&partial);
                    }),
                }
            })
            .await
        })
    }
    fn read_link<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            let p = file_path(path)?;
            blocking(move || {
                Ok(with_slashes(&fs::read_link(&p).map_err(|e| explain(e, &p))?.to_string_lossy()))
            })
            .await
        })
    }
}

/// The file's own number: device and inode on Unix. Windows keeps it behind an interface that is not stable yet.
#[cfg(unix)]
fn file_id(m: &fs::Metadata) -> Option<String> {
    use std::os::unix::fs::MetadataExt;
    Some(format!("{}:{}", m.dev(), m.ino()))
}
#[cfg(not(unix))]
fn file_id(_: &fs::Metadata) -> Option<String> {
    None
}

#[cfg(unix)]
async fn set_mode(p: PathBuf, mode: u32) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    blocking(move || {
        fs::set_permissions(&p, fs::Permissions::from_mode(mode & 0o7777)).map_err(|e| explain(e, &p))
    })
    .await
}
#[cfg(not(unix))]
async fn set_mode(_: PathBuf, _: u32) -> Result<()> {
    Err(Error::Unsupported("Windows has no Unix permissions".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::join;
    use crate::transfer::testing::TempDir;

    #[cfg(windows)]
    #[test]
    fn a_folder_told_by_a_shell_is_one_of_this_computer() {
        let t = |s: &str| told_folder(s);
        assert_eq!(t("C:/Users/ana").as_deref(), Some("C:/Users/ana"));
        assert_eq!(t(r"d:\work").as_deref(), Some("D:/work"));
        assert_eq!(t("/C:/Users").as_deref(), Some("C:/Users"));
        assert_eq!(t("/c/Users").as_deref(), Some("C:/Users"));
        assert_eq!(t("/c").as_deref(), Some("C:/"));
        assert_eq!(t("C:").as_deref(), Some("C:/"));
        // Never another computer, nor a folder of a server someone went on to from here.
        for no in ["//evil/share", r"\\evil\share", "///evil/share", "/home/ana", "c/Users", "", "/", "~"] {
            assert_eq!(t(no), None, "{no}");
        }
    }
    #[cfg(not(windows))]
    #[test]
    fn a_folder_told_by_a_shell_is_one_of_this_computer() {
        assert_eq!(told_folder("/home/ana").as_deref(), Some("/home/ana"));
        assert_eq!(told_folder("home"), None);
    }

    #[test]
    fn an_unfinished_file_is_beside_its_place_also_without_a_folder() {
        assert_eq!(partial_path("/a/b.txt"), "/a/.b.txt.shellglow-part");
        assert_eq!(partial_path("/b.txt"), "/.b.txt.shellglow-part");
        assert_eq!(partial_path("C:/b.txt"), "C:/.b.txt.shellglow-part");
        assert_eq!(partial_path("a/b.txt"), "a/.b.txt.shellglow-part");
        // Counted from where the server starts, not from its root.
        assert_eq!(partial_path("b.txt"), ".b.txt.shellglow-part");
    }

    #[tokio::test]
    async fn a_file_appears_only_when_it_is_finished() {
        let dir = TempDir::new();
        let fs = LocalFs::new();
        let path = join(&dir.path(), "a.txt");
        fs.write(&path, 0, b"hel").await.unwrap();
        fs.write(&path, 3, b"lo").await.unwrap();
        assert!(matches!(fs.stat(&path).await, Err(Error::NotFound(_))));
        assert!(fs.list(&dir.path()).await.unwrap().is_empty());
        fs.finish(&path).await.unwrap();
        assert_eq!(fs.stat(&path).await.unwrap().size, 5);
        assert_eq!(fs.read(&path, 1, 3).await.unwrap(), b"ell");
        assert!(fs.read(&path, 5, 10).await.unwrap().is_empty());
        // Overwriting keeps the old contents until the new ones are complete.
        fs.write(&path, 0, b"new").await.unwrap();
        assert_eq!(fs.read(&path, 0, 10).await.unwrap(), b"hello");
        fs.finish(&path).await.unwrap();
        assert_eq!(fs.read(&path, 0, 10).await.unwrap(), b"new");
        // Continuing a finished file appends to it.
        fs.write(&path, 3, b"er").await.unwrap();
        fs.finish(&path).await.unwrap();
        assert_eq!(fs.read(&path, 0, 10).await.unwrap(), b"newer");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_file_being_written_is_private_and_a_new_one_ends_with_its_own_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TempDir::new();
        let fs = LocalFs::new();
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        let path = join(&dir.path(), "key");
        fs.write(&path, 0, b"secret").await.unwrap();
        assert_eq!(mode(&partial_of(Path::new(&path))), 0o600);
        fs.finish_new(&path, Some(0o640)).await.unwrap();
        assert_eq!(mode(Path::new(&path)), 0o640);
        // One that replaces another keeps the old one's permissions.
        fs.write(&path, 0, b"again").await.unwrap();
        fs.finish(&path).await.unwrap();
        assert_eq!(mode(Path::new(&path)), 0o640);
        let other = join(&dir.path(), "plain");
        fs.write(&other, 0, b"x").await.unwrap();
        fs.finish_new(&other, None).await.unwrap();
        assert_eq!(mode(Path::new(&other)), crate::fs::usual_mode());
    }

    #[tokio::test]
    async fn files_read_and_written_in_pieces_can_still_be_removed() {
        let dir = TempDir::new();
        let fs = LocalFs::new();
        let sub = join(&dir.path(), "sub");
        fs.mkdir(&sub).await.unwrap();
        let (a, b) = (join(&sub, "a"), join(&sub, "b"));
        let data: Vec<u8> = (0..10_000u32).map(|i| i as u8).collect();
        fs.write(&a, 0, &data[..4000]).await.unwrap();
        fs.write(&a, 4000, &data[4000..]).await.unwrap();
        fs.finish(&a).await.unwrap();
        let mut back = Vec::new();
        for at in [0, 3000, 6000] {
            back.extend(fs.read(&a, at, 3000).await.unwrap());
        }
        // Read again from elsewhere: not from where the open one stands.
        assert_eq!(fs.read(&a, 1, 2).await.unwrap(), &data[1..3]);
        assert_eq!(back, &data[..9000]);
        // Given up half-way, and started again from the beginning.
        fs.write(&b, 0, b"half").await.unwrap();
        fs.remove(&join(&sub, ".b.shellglow-part"), false).await.unwrap();
        fs.write(&b, 0, b"whole").await.unwrap();
        fs.write(&b, 5, b"!").await.unwrap();
        fs.finish(&b).await.unwrap();
        assert_eq!(fs.read(&b, 0, 100).await.unwrap(), b"whole!");
        // Nothing kept open stands in the way.
        fs.remove(&sub, true).await.unwrap();
        assert!(matches!(fs.stat(&sub).await, Err(Error::NotFound(_))));
    }

    #[tokio::test]
    async fn folders_dates_and_names() {
        let dir = TempDir::new();
        let fs = LocalFs::new();
        let sub = join(&dir.path(), "sub");
        fs.mkdir(&sub).await.unwrap();
        let path = join(&sub, ".hidden");
        fs.write(&path, 0, b"").await.unwrap();
        fs.finish(&path).await.unwrap();
        fs.set_modified(&path, 1_000_000_000).await.unwrap();
        assert_eq!(fs.stat(&path).await.unwrap().modified, Some(1_000_000_000));
        assert!(fs.hidden_names(&sub).await.unwrap().contains(".hidden"));
        let moved = join(&sub, "seen");
        fs.rename(&path, &moved).await.unwrap();
        assert!(fs.rename(&moved, &sub).await.is_err(), "renaming never replaces");
        assert!(fs.remove(&sub, false).await.is_err(), "a folder needs to be removed as one");
        fs.remove(&sub, true).await.unwrap();
        assert!(matches!(fs.stat(&sub).await, Err(Error::NotFound(_))));
        assert!(fs.remove("/", true).await.is_err());
    }

    #[tokio::test]
    async fn a_file_whose_new_contents_vanished_is_not_called_finished() {
        let dir = TempDir::new();
        let fs = LocalFs::new();
        let path = join(&dir.path(), "a.txt");
        std::fs::write(dir.0.join("a.txt"), b"old").unwrap();
        fs.write(&path, 0, b"new").await.unwrap();
        assert!(!fs.writes_in_place(&path).await);
        fs.remove(&partial_path(&path), false).await.unwrap();
        assert!(!fs.writes_in_place(&path).await, "it was never written where it is");
        assert!(fs.finish(&path).await.is_err(), "the old contents are not the new ones");
        assert_eq!(std::fs::read(dir.0.join("a.txt")).unwrap(), b"old");
        // Given up by whoever wrote it, then continued where it is: nothing has to wait beside it.
        fs.write(&path, 0, b"new").await.unwrap();
        fs.discard_unfinished(&path).await.unwrap();
        assert!(!dir.0.join(".a.txt.shellglow-part").exists());
        fs.write(&path, 3, b"er").await.unwrap();
        fs.finish(&path).await.unwrap();
        assert_eq!(std::fs::read(dir.0.join("a.txt")).unwrap(), b"older");
    }

    #[tokio::test]
    async fn a_new_file_and_a_copy_never_replace_what_came_there_meanwhile() {
        let dir = TempDir::new();
        let fs = LocalFs::new();
        let (a, b) = (join(&dir.path(), "a"), join(&dir.path(), "b"));
        fs.write(&a, 0, b"mine").await.unwrap();
        std::fs::write(dir.0.join("a"), b"theirs").unwrap();
        assert!(fs.finish_new(&a, None).await.is_err());
        assert!(fs.copy_within(&a, &a).await.is_err());
        assert_eq!(std::fs::read(dir.0.join("a")).unwrap(), b"theirs");
        fs.discard_unfinished(&a).await.unwrap();
        // What is in the way of the copy can't be removed: said, not written over or into.
        std::fs::create_dir(dir.0.join(".b.shellglow-part")).unwrap();
        assert!(fs.copy_within(&a, &b).await.is_err());
        std::fs::remove_dir(dir.0.join(".b.shellglow-part")).unwrap();
        fs.copy_within(&a, &b).await.unwrap();
        assert_eq!(std::fs::read(dir.0.join("b")).unwrap(), b"theirs");
        assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 2);
        // Only the letter case of its own name.
        let upper = join(&dir.path(), "B");
        fs.rename(&b, &upper).await.unwrap();
        assert!(fs.list(&dir.path()).await.unwrap().iter().any(|e| e.name == "B"));
    }

    #[tokio::test]
    async fn real_paths_are_told_also_for_what_is_not_there_yet() {
        let dir = TempDir::new();
        let fs = LocalFs::new();
        let root = fs.real_path(&dir.path()).await.unwrap();
        assert!(!root.contains('\\') && native(&root).is_ok(), "{root}");
        std::fs::write(dir.0.join("a"), b"1").unwrap();
        assert_eq!(fs.real_path(&join(&dir.path(), "a")).await.unwrap(), join(&root, "a"));
        assert_eq!(fs.real_path(&join(&dir.path(), "new")).await.unwrap(), join(&root, "new"));
        let deep = fs.real_path(&join(&dir.path(), "no/such")).await;
        assert!(matches!(deep, Err(Error::NotFound(_))), "{deep:?}");
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn a_copy_of_a_file_from_elsewhere_still_says_so() {
        let dir = TempDir::new();
        let fs = LocalFs::new();
        std::fs::write(dir.0.join("a.docx"), b"1").unwrap();
        mark_from_elsewhere(dir.0.join("a.docx")).await;
        fs.copy_within(&join(&dir.path(), "a.docx"), &join(&dir.path(), "b.docx")).await.unwrap();
        assert!(std::fs::read_to_string(mark_of(&dir.0.join("b.docx"))).unwrap().contains("ZoneId=3"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn links_are_seen_as_links_and_never_written_through() {
        use std::os::unix::fs::symlink;
        let dir = TempDir::new();
        let fs = LocalFs::new();
        let at = |name: &str| join(&dir.path(), name);
        std::fs::write(dir.0.join("a"), b"new").unwrap();
        std::fs::write(dir.0.join("victim"), b"precious").unwrap();
        symlink("victim", dir.0.join(".b.shellglow-part")).unwrap();
        fs.copy_within(&at("a"), &at("b")).await.unwrap();
        assert_eq!(std::fs::read(dir.0.join("victim")).unwrap(), b"precious");
        assert_eq!(std::fs::read(dir.0.join("b")).unwrap(), b"new");
        assert!(!dir.0.join("b").is_symlink());
        symlink(r"odd\name", dir.0.join("broken")).unwrap();
        assert_eq!(fs.read_link(&at("broken")).await.unwrap(), r"odd\name", "a name like any other");
        assert_eq!(fs.stat_link(&at("broken")).await.unwrap().kind, EntryKind::Link);
        assert!(matches!(fs.stat(&at("broken")).await, Err(Error::NotFound(_))));
        assert!(matches!(fs.real_path(&at("broken")).await, Err(Error::Denied(_))));
        assert!(fs.rename(&at("a"), &at("broken")).await.is_err(), "the link has that name");
        assert!(dir.0.join("a").exists());
        symlink(&dir.0, dir.0.join("loop")).unwrap();
        assert_eq!(fs.stat_link(&at("loop/")).await.unwrap().kind, EntryKind::Link);
        // Two names that differ in letter case are two files here.
        std::fs::write(dir.0.join("A"), b"other").unwrap();
        if std::fs::read(dir.0.join("a")).unwrap() == b"new" {
            assert!(fs.rename(&at("a"), &at("A")).await.is_err());
            assert_eq!(std::fs::read(dir.0.join("A")).unwrap(), b"other");
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_folder_whose_files_cant_be_looked_at_is_not_listed_as_empty() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TempDir::new();
        let sub = dir.0.join("sub");
        std::fs::create_dir(&sub).unwrap();
        std::fs::write(sub.join("f"), b"1").unwrap();
        let mode = |m| std::fs::set_permissions(&sub, std::fs::Permissions::from_mode(m)).unwrap();
        mode(0o444);
        let listed = LocalFs::new().list(&join(&dir.path(), "sub")).await;
        // The administrator may look at everything.
        let admin = std::fs::symlink_metadata(sub.join("f")).is_ok();
        mode(0o755);
        assert!(admin || matches!(listed, Err(Error::Denied(_))), "{listed:?}");
    }

    #[test]
    fn unsafe_paths_are_refused() {
        assert!(native("/a/../b").is_err());
        assert!(native("/a\0b").is_err());
        assert!(native("relative").is_err());
        if cfg!(windows) {
            for bad in [
                "C:/a:stream",
                "C:/NUL",
                "C:/com1.txt",
                "C:/a\\b",
                "C:/trail.",
                "C:/a*",
                "C:/CONIN$",
                "C:/x/COM¹.log",
            ] {
                assert!(native(bad).is_err(), "{bad}");
            }
            assert!(changeable("C:/").is_err());
        }
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn windows_drives_are_at_the_root() {
        let fs = LocalFs::new();
        let drives = fs.list("/").await.unwrap();
        assert!(drives.iter().any(|d| d.name == "C:" && d.kind == EntryKind::Folder));
        assert!(!fs.list(&join("/", "C:")).await.unwrap().is_empty());
        assert_eq!(native("/c:/Users").unwrap(), Some(PathBuf::from("C:/Users")));
        assert!(fs.home().await.unwrap().contains(":/"));
    }
}
