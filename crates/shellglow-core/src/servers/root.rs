// SPDX-License-Identifier: GPL-3.0-only
//! Keeps a server inside one folder. Client paths use `/` and start at that folder; anything that
//! would leave it (`..`, drive letters, network paths, links pointing outside) is refused.
//!
//! Links are checked when a path is resolved. Clients can't create links through any server here,
//! so only someone already on this computer could swap one in afterwards.

use crate::{Error, Result};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

#[derive(Clone, Debug)]
pub(super) struct Root(Arc<PathBuf>);

/// One thing in a folder.
#[derive(Clone, Debug)]
pub(super) struct Item {
    pub name: String,
    pub meta: std::fs::Metadata,
}

/// Seconds since 1970 (0 when unknown).
pub(super) fn modified(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
        .and_then(|d| i64::try_from(d.as_secs()).ok())
        .unwrap_or(0)
}

impl Root {
    pub fn open(path: &Path) -> Result<Self> {
        let full = path
            .canonicalize()
            .map_err(|e| Error::NotFound(format!("the folder {}: {e}", path.display())))?;
        if !full.is_dir() {
            return Err(Error::Invalid(format!("{} is not a folder", path.display())));
        }
        Ok(Self(Arc::new(full)))
    }

    /// For servers that use no files.
    pub fn nowhere() -> Self {
        Self(Arc::new(PathBuf::new()))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    /// Something that exists, links followed.
    pub async fn existing(&self, path: &str) -> Result<PathBuf> {
        self.off_thread(path, |root, path| root.existing_now(path)).await
    }

    /// A plain file that exists, links followed. (Pipes and devices could block for ever.)
    pub async fn file(&self, path: &str) -> Result<(PathBuf, std::fs::Metadata)> {
        self.off_thread(path, |root, path| {
            let full = root.existing_now(path)?;
            let meta = full.metadata()?;
            match meta.is_file() {
                true => Ok((full, meta)),
                false => Err(Error::NotFound("no such file".into())),
            }
        })
        .await
    }

    /// A file to create or overwrite: its folder must exist.
    pub async fn target(&self, path: &str) -> Result<PathBuf> {
        self.off_thread(path, |root, path| {
            let entry = root.entry_now(path)?;
            let Ok(meta) = entry.symlink_metadata() else { return Ok(entry) };
            // Follow a link to where it leads; one that leads nowhere or outside is refused.
            let full = if meta.is_symlink() { root.inside(entry.canonicalize()?)? } else { entry };
            match full.metadata()?.is_file() {
                true => Ok(full),
                false => Err(Error::Invalid("a folder has that name".into())),
            }
        })
        .await
    }

    /// The directory entry itself, links not followed: for removing and renaming. Never the root.
    pub async fn entry(&self, path: &str) -> Result<PathBuf> {
        self.off_thread(path, |root, path| root.entry_now(path)).await
    }

    /// What's in a folder, sorted by name. Links leading outside, and uploads still on their way in, are
    /// left out.
    pub async fn list(&self, path: &str) -> Result<Vec<Item>> {
        self.off_thread(path, |root, path| {
            let mut items: Vec<Item> =
                std::fs::read_dir(root.existing_now(path)?)?.filter_map(|e| root.item(e.ok()?)).collect();
            items.sort_by(|a, b| a.name.cmp(&b.name));
            Ok(items)
        })
        .await
    }

    /// The same, a page at a time, for folders too big to hold in memory at once. Not sorted.
    pub async fn listing(&self, path: &str) -> Result<Listing> {
        let entries =
            self.off_thread(path, |root, path| Ok(std::fs::read_dir(root.existing_now(path)?)?)).await?;
        Ok(Listing { root: self.clone(), entries: Some(entries) })
    }

    /// One entry as clients may see it.
    fn item(&self, entry: std::fs::DirEntry) -> Option<Item> {
        let name = entry.file_name().into_string().ok()?;
        if is_upload_part(&name) {
            return None;
        }
        let full = self.inside(entry.path().canonicalize().ok()?).ok()?;
        Some(Item { name, meta: full.metadata().ok()? })
    }

    pub async fn metadata(&self, path: &str) -> Result<std::fs::Metadata> {
        self.off_thread(path, |root, path| Ok(root.existing_now(path)?.metadata()?)).await
    }

    /// Begin a new file that only appears under its name once [`Upload::commit`] is called.
    pub async fn upload(&self, path: &str) -> Result<Upload> {
        let target = self.target(path).await?;
        let mut random = [0u8; 8];
        getrandom::fill(&mut random).map_err(|e| Error::Io(std::io::Error::other(e.to_string())))?;
        let partial =
            target.with_file_name(format!("{PART_START}{:016x}{PART_END}", u64::from_le_bytes(random)));
        let file = tokio::fs::OpenOptions::new().write(true).create_new(true).open(&partial).await?;
        Ok(Upload { file: Some(file), partial, target, committed: false, written: 0, limit: MAX_UPLOAD })
    }

    async fn off_thread<T: Send + 'static>(
        &self,
        path: &str,
        work: impl FnOnce(&Root, &str) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let (root, path) = (self.clone(), path.to_string());
        tokio::task::spawn_blocking(move || work(&root, &path))
            .await
            .map_err(|e| Error::Io(std::io::Error::other(e)))?
            .map_err(|e| match friendly(e) {
                // A path the system itself won't follow, such as an untrusted mount point.
                Error::Io(_) => refused(),
                e => e,
            })
    }

    fn existing_now(&self, path: &str) -> Result<PathBuf> {
        let mut full = self.0.as_path().to_path_buf();
        full.extend(components(path)?);
        self.inside(full.canonicalize()?)
    }

    fn entry_now(&self, path: &str) -> Result<PathBuf> {
        let mut parts = components(path)?;
        let Some(name) = parts.pop() else {
            return Err(Error::Denied("the root folder itself can't be changed".into()));
        };
        let mut folder = self.0.as_path().to_path_buf();
        folder.extend(parts);
        Ok(self.inside(folder.canonicalize()?)?.join(name))
    }

    fn inside(&self, full: PathBuf) -> Result<PathBuf> {
        match full.starts_with(self.0.as_path()) {
            true => Ok(full),
            false => Err(Error::Denied("that path leads outside the shared folder".into())),
        }
    }
}

/// System error text can contain full local paths; clients only learn what kind of thing failed.
pub(super) fn friendly(e: Error) -> Error {
    match e {
        Error::Io(e)
            if matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory) =>
        {
            Error::NotFound("no such file or folder".into())
        }
        Error::Io(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            Error::Denied("permission denied".into())
        }
        e => e,
    }
}

/// Split a client path, refusing every part that could mean something other than a plain name.
fn components(path: &str) -> Result<Vec<&str>> {
    let mut parts = Vec::new();
    if path.contains('\\') || path.starts_with("//") || path.chars().any(char::is_control) {
        return Err(refused());
    }
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => return Err(refused()),
            _ if is_drive(part) || is_upload_part(part) || (cfg!(windows) && is_odd_on_windows(part)) => {
                return Err(refused());
            }
            _ => parts.push(part),
        }
    }
    Ok(parts)
}

fn refused() -> Error {
    Error::Denied("that path is not allowed".into())
}

/// How an upload on its way in is named, around 16 hexadecimal digits.
const PART_START: &str = ".upload-";
const PART_END: &str = ".part";

/// An upload still on its way in: nobody may see, fetch or change it. Whatever the case, since Windows
/// and some other file systems take `.UPLOAD-…` for the same file.
fn is_upload_part(name: &str) -> bool {
    let (Some(start), Some(end)) = (name.get(..PART_START.len()), name.len().checked_sub(PART_END.len()))
    else {
        return false;
    };
    let (Some(digits), Some(ending)) = (name.get(PART_START.len()..end), name.get(end..)) else {
        return false;
    };
    start.eq_ignore_ascii_case(PART_START)
        && ending.eq_ignore_ascii_case(PART_END)
        && digits.len() == 16
        && digits.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The most one upload may hold, so a client allowed to change files can't fill the disk with one file.
/// (How much room the disk has left can't be read without code outside safe Rust or a new library.)
pub(super) const MAX_UPLOAD: u64 = 4 << 30;

/// Whether a file of `size` bytes may grow by `more`.
pub(super) fn fits(size: u64, more: u64) -> bool {
    size.checked_add(more).is_some_and(|total| total <= MAX_UPLOAD)
}

pub(super) fn too_large() -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::FileTooLarge, "the file would be larger than 4 GiB")
}

/// `C:` and `C:name`.
fn is_drive(part: &str) -> bool {
    let mut chars = part.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic()) && chars.next() == Some(':')
}

/// Names Windows rewrites or gives a meaning: streams, trailing dots, devices.
fn is_odd_on_windows(part: &str) -> bool {
    part.contains([':', '*', '?', '"', '<', '>', '|']) || part.ends_with(['.', ' ']) || is_device_name(part)
}

/// A name Windows takes for a device whatever folder it is in, with or without an ending: `CON`, `nul.txt`,
/// `COM1`, `LPT²`, `CONIN$`. Opening one reaches the device, not a file.
pub(crate) fn is_device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end().to_ascii_uppercase();
    let numbered = |prefix: &str| {
        stem.strip_prefix(prefix)
            .is_some_and(|n| n.chars().count() == 1 && n.chars().all(|c| "0123456789¹²³".contains(c)))
    };
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || numbered("COM")
        || numbered("LPT")
}

/// Combine a current folder with a path from a client into one clean absolute path. `..` may climb
/// within the root (file clients send it all the time) but never above it.
pub(super) fn combine(folder: &str, path: &str) -> Result<String> {
    if path.starts_with("//") {
        return Err(refused());
    }
    let mut parts: Vec<&str> = Vec::new();
    let start = if path.starts_with('/') { "" } else { folder };
    for part in start.split('/').chain(path.split('/')) {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop().ok_or_else(refused)?;
            }
            _ => parts.push(part),
        }
    }
    Ok(format!("/{}", parts.join("/")))
}

/// A folder being read a page at a time.
pub(super) struct Listing {
    root: Root,
    /// `None` only while a page is being read, or once a read failed.
    entries: Option<std::fs::ReadDir>,
}

impl Listing {
    /// Up to `most` more entries; none once the folder is done.
    pub async fn next(&mut self, most: usize) -> Result<Vec<Item>> {
        let Some(mut entries) = self.entries.take() else { return Ok(Vec::new()) };
        let root = self.root.clone();
        let (entries, page) = tokio::task::spawn_blocking(move || {
            let page: Vec<Item> = entries.by_ref().filter_map(|e| root.item(e.ok()?)).take(most).collect();
            (entries, page)
        })
        .await
        .map_err(|e| Error::Io(std::io::Error::other(e)))?;
        self.entries = Some(entries);
        Ok(page)
    }
}

/// A file on its way in. Dropped without a commit, it disappears again.
pub(super) struct Upload {
    /// `None` only once committed.
    file: Option<tokio::fs::File>,
    partial: PathBuf,
    target: PathBuf,
    committed: bool,
    /// Bytes written so far.
    written: u64,
    /// The most it may hold: [`MAX_UPLOAD`], smaller in tests.
    limit: u64,
}

impl Upload {
    pub async fn write(&mut self, data: &[u8]) -> std::io::Result<()> {
        use tokio::io::AsyncWriteExt;
        let size = data.len() as u64;
        if self.written.checked_add(size).is_none_or(|total| total > self.limit) {
            return Err(too_large());
        }
        match &mut self.file {
            Some(file) => {
                file.write_all(data).await?;
                self.written += size;
                Ok(())
            }
            None => Err(std::io::ErrorKind::BrokenPipe.into()),
        }
    }

    pub async fn commit(mut self) -> Result<()> {
        use tokio::io::AsyncWriteExt;
        if let Some(mut file) = self.file.take() {
            file.flush().await?;
            // On the disk before it takes the old file's place: a crash can't leave an empty or half file there.
            file.sync_all().await?;
            drop(file.into_std().await);
        }
        tokio::fs::rename(&self.partial, &self.target).await?;
        self.committed = true;
        Ok(())
    }
}

impl Drop for Upload {
    fn drop(&mut self) {
        if self.committed {
            return;
        }
        drop(self.file.take());
        let partial = std::mem::take(&mut self.partial);
        // Best effort: an unfinished upload is worth nothing. Removing a file can wait on the disk, which a
        // server's own threads must not do.
        let remove = move || {
            let _ = std::fs::remove_file(partial);
        };
        match tokio::runtime::Handle::try_current() {
            Ok(runtime) => drop(runtime.spawn_blocking(remove)),
            Err(_) => remove(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);
    impl Folder {
        fn new() -> Self {
            let mut random = [0u8; 8];
            getrandom::fill(&mut random).unwrap();
            let path = std::env::temp_dir().join(format!("shellglow-root-{:x}", u64::from_le_bytes(random)));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn device_names_are_known_whatever_their_ending() {
        for name in ["CON", "nul.txt", "Com1", "COM¹", "lpt³.log", "CONIN$", "conout$.x", "aux .c"] {
            assert!(is_device_name(name), "{name}");
        }
        for name in ["COM10", "console", "LPT", "conin", "a.con", "nul2"] {
            assert!(!is_device_name(name), "{name}");
        }
    }

    #[tokio::test]
    async fn uploads_on_their_way_in_are_hidden_and_refused() {
        let folder = Folder::new();
        std::fs::write(folder.0.join("a.txt"), "a").unwrap();
        let root = Root::open(&folder.0).unwrap();
        let mut upload = root.upload("/b.txt").await.unwrap();
        upload.write(b"half").await.unwrap();
        let on_disk: Vec<String> = std::fs::read_dir(&folder.0)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        let part = on_disk.iter().find(|n| n.starts_with(PART_START)).unwrap().clone();
        let names: Vec<String> = root.list("/").await.unwrap().into_iter().map(|i| i.name).collect();
        assert_eq!(names, ["a.txt"]);
        let mut listing = root.listing("/").await.unwrap();
        let page: Vec<String> = listing.next(10).await.unwrap().into_iter().map(|i| i.name).collect();
        assert_eq!(page, ["a.txt"]);
        let by_name = format!("/{part}");
        assert!(matches!(root.file(&by_name).await, Err(Error::Denied(_))));
        assert!(matches!(root.entry(&by_name).await, Err(Error::Denied(_))));
        assert!(root.upload(&by_name).await.is_err());
        // Given up: the half-written file goes, without the server's thread waiting for the disk.
        drop(upload);
        for _ in 0..200 {
            if !folder.0.join(&part).exists() {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        panic!("the unfinished upload is still there");
    }

    #[tokio::test]
    async fn an_upload_stops_at_its_limit() {
        let folder = Folder::new();
        let root = Root::open(&folder.0).unwrap();
        let mut upload = root.upload("/big.bin").await.unwrap();
        assert_eq!(upload.limit, MAX_UPLOAD);
        upload.limit = 10;
        upload.write(b"0123456789").await.unwrap();
        let e = upload.write(b"x").await.unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::FileTooLarge);
        assert!(fits(MAX_UPLOAD - 1, 1) && !fits(MAX_UPLOAD, 1) && !fits(u64::MAX, 2));
    }

    #[test]
    fn uploads_on_their_way_in_are_known_whatever_the_case() {
        assert!(is_upload_part(".upload-0123456789abcdef.part"));
        assert!(is_upload_part(".UPLOAD-0123456789ABCDEF.PART"));
        assert!(is_upload_part(".Upload-0123456789abcdef.Part"));
        assert!(!is_upload_part(".upload-0123.part"));
    }

    #[tokio::test]
    async fn big_folders_are_listed_a_page_at_a_time() {
        let folder = Folder::new();
        for n in 0..25 {
            std::fs::write(folder.0.join(format!("f{n:02}")), "x").unwrap();
        }
        let root = Root::open(&folder.0).unwrap();
        let mut listing = root.listing("/").await.unwrap();
        let mut sizes = Vec::new();
        loop {
            let page = listing.next(10).await.unwrap();
            if page.is_empty() {
                break;
            }
            sizes.push(page.len());
        }
        assert_eq!(sizes, [10, 10, 5]);
        assert!(root.listing("/../").await.is_err());
    }
}
