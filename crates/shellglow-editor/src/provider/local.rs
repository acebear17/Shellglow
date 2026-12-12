// SPDX-License-Identifier: GPL-3.0-only
//! Files on this computer.

use super::{
    Capabilities, DocumentProvider, ExternalChange, Loaded, Metadata, ProviderError, Sensitivity,
    VersionToken,
};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::UNIX_EPOCH;

/// A file on this computer.
#[derive(Clone, Debug)]
pub struct LocalFileProvider {
    path: PathBuf,
    sensitivity: Sensitivity,
}

impl LocalFileProvider {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into(), sensitivity: Sensitivity::Ordinary }
    }

    /// Marks the file as sensitive: the editor keeps no recovery copy of it.
    pub fn sensitive(mut self) -> Self {
        self.sensitivity = Sensitivity::Sensitive;
        self
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The real file behind a link, so saving replaces the file and keeps the link.
    fn target(&self) -> PathBuf {
        fs::canonicalize(&self.path).unwrap_or_else(|_| self.path.clone())
    }

    fn token_of(meta: &fs::Metadata) -> VersionToken {
        let nanos =
            meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
        VersionToken(format!("{nanos}:{}", meta.len()))
    }
}

/// Writes `bytes` to `path` so that a failure at any point leaves the old file whole: the bytes go to a new file
/// beside it, are flushed to disk, take the old file's permissions, and then replace it in one rename.
/// `before_replace` runs just before the rename (tests use it to fail there).
pub fn atomic_write(
    path: &Path,
    bytes: &[u8],
    before_replace: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    swap_in(path, bytes, false, before_replace)
}

/// As [`atomic_write`], for a file only its owner may read (on Unix; on Windows a new file takes the folder's
/// access list, and the folder is the caller's to choose).
pub fn atomic_write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    swap_in(path, bytes, true, || Ok(()))
}

fn swap_in(
    path: &Path,
    bytes: &[u8],
    private: bool,
    before_replace: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    let old = fs::metadata(path).ok();
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    // The new text must never be open to more people than the old file is, not even while it is being written.
    #[cfg(unix)]
    if private || old.is_some() {
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    }
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let name =
        path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "document".into());
    let mut tmp = None;
    for n in 0..100u32 {
        let candidate = dir.join(format!(".{name}.{}-{n}.shellglow-save", std::process::id()));
        match options.open(&candidate) {
            Ok(f) => {
                tmp = Some((candidate, f));
                break;
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    let Some((tmp_path, mut file)) = tmp else {
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, "no free name for the temporary file"));
    };
    let result = (|| {
        file.write_all(bytes)?;
        file.sync_all()?;
        if let Some(meta) = old.filter(|_| !private) {
            fs::set_permissions(&tmp_path, meta.permissions())?;
        }
        drop(file);
        before_replace()?;
        fs::rename(&tmp_path, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
    result
}

impl DocumentProvider for LocalFileProvider {
    fn metadata(&self) -> Result<Metadata, ProviderError> {
        let name = self.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let location = self.path.display().to_string();
        match fs::metadata(&self.path) {
            Ok(m) => Ok(Metadata {
                name,
                location,
                size: Some(m.len()),
                modified: m.modified().ok(),
                read_only: m.permissions().readonly(),
                sensitivity: self.sensitivity,
            }),
            Err(e) => Err(ProviderError::from_io(e)),
        }
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities { save: true, save_as: true, detect_changes: true, read_range: true, follow: true }
    }

    fn load(&self) -> Result<Loaded, ProviderError> {
        let mut f = File::open(&self.path).map_err(ProviderError::from_io)?;
        let meta = f.metadata().map_err(ProviderError::from_io)?;
        let mut bytes = Vec::with_capacity(usize::try_from(meta.len()).unwrap_or(0));
        f.read_to_end(&mut bytes).map_err(ProviderError::from_io)?;
        Ok(Loaded { bytes, version: Some(Self::token_of(&meta)) })
    }

    fn save(
        &self,
        bytes: &[u8],
        expected: Option<&VersionToken>,
    ) -> Result<Option<VersionToken>, ProviderError> {
        let target = self.target();
        if let Some(expected) = expected {
            match fs::metadata(&target) {
                Ok(m) => {
                    let current = Self::token_of(&m);
                    if &current != expected {
                        return Err(ProviderError::Conflict { current: Some(current) });
                    }
                    if m.permissions().readonly() {
                        return Err(ProviderError::ReadOnly);
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(ProviderError::from_io(e)),
            }
        }
        atomic_write(&target, bytes, || Ok(())).map_err(ProviderError::from_io)?;
        self.version_token()
    }

    fn save_as(&self, location: &str, bytes: &[u8]) -> Result<Arc<dyn DocumentProvider>, ProviderError> {
        let path = PathBuf::from(location);
        atomic_write(&path, bytes, || Ok(())).map_err(ProviderError::from_io)?;
        Ok(Arc::new(LocalFileProvider { path, sensitivity: self.sensitivity }))
    }

    fn check_external_changes(&self, known: Option<&VersionToken>) -> Result<ExternalChange, ProviderError> {
        match fs::metadata(&self.path) {
            Ok(m) => {
                let now = Self::token_of(&m);
                Ok(if known == Some(&now) {
                    ExternalChange::Unchanged
                } else {
                    ExternalChange::Modified(Some(now))
                })
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(ExternalChange::Deleted),
            Err(e) => Err(ProviderError::from_io(e)),
        }
    }

    fn version_token(&self) -> Result<Option<VersionToken>, ProviderError> {
        fs::metadata(&self.path).map(|m| Some(Self::token_of(&m))).map_err(ProviderError::from_io)
    }

    fn read_range(&self, offset: u64, len: usize) -> Result<Vec<u8>, ProviderError> {
        let mut f = File::open(&self.path).map_err(ProviderError::from_io)?;
        f.seek(SeekFrom::Start(offset))?;
        let mut buf = Vec::with_capacity(len.min(1 << 20));
        f.take(len as u64).read_to_end(&mut buf)?;
        Ok(buf)
    }

    fn read_appended(&self, from: u64, max: usize) -> Result<Vec<u8>, ProviderError> {
        let len = fs::metadata(&self.path).map_err(ProviderError::from_io)?.len();
        if len <= from {
            return Ok(Vec::new());
        }
        self.read_range(from, max.min(usize::try_from(len - from).unwrap_or(max)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sg-editor-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).expect("temp dir");
        d
    }

    /// Nobody else may read the new text while it waits beside the old, nor after.
    #[cfg(unix)]
    #[test]
    fn a_private_file_is_private_all_along() {
        use std::os::unix::fs::PermissionsExt;
        let d = std::env::temp_dir().join(format!("shellglow-private-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).expect("folder");
        let mode = |p: &Path| fs::metadata(p).expect("there").permissions().mode() & 0o777;
        let p = d.join("key");
        fs::write(&p, b"old").expect("write");
        fs::set_permissions(&p, fs::Permissions::from_mode(0o640)).expect("chmod");
        atomic_write(&p, b"new", || Ok(())).expect("save");
        assert_eq!(mode(&p), 0o640, "the file keeps its own");
        atomic_write_private(&d.join("copy"), b"text").expect("save");
        assert_eq!(mode(&d.join("copy")), 0o600);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn interrupted_save_keeps_the_old_file() {
        let d = temp_dir("interrupted");
        let p = d.join("a.txt");
        fs::write(&p, "old").expect("write");
        let e = atomic_write(&p, b"new contents", || Err(io::Error::other("power cut")));
        assert!(e.is_err());
        assert_eq!(fs::read_to_string(&p).expect("read"), "old");
        let left: Vec<_> = fs::read_dir(&d).expect("dir").collect();
        assert_eq!(left.len(), 1, "the temporary file is removed");
        atomic_write(&p, b"new", || Ok(())).expect("save");
        assert_eq!(fs::read_to_string(&p).expect("read"), "new");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn conflicts_and_external_changes() {
        let d = temp_dir("conflict");
        let p = d.join("b.txt");
        fs::write(&p, "one").expect("write");
        let prov = LocalFileProvider::new(&p);
        let loaded = prov.load().expect("load");
        assert_eq!(
            prov.check_external_changes(loaded.version.as_ref()).expect("check"),
            ExternalChange::Unchanged
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(&p, "changed elsewhere").expect("write");
        assert!(matches!(
            prov.check_external_changes(loaded.version.as_ref()),
            Ok(ExternalChange::Modified(_))
        ));
        assert!(matches!(prov.save(b"mine", loaded.version.as_ref()), Err(ProviderError::Conflict { .. })));
        prov.save(b"mine", None).expect("overwrite");
        assert_eq!(fs::read_to_string(&p).expect("read"), "mine");
        fs::remove_file(&p).expect("rm");
        assert_eq!(prov.check_external_changes(None).expect("check"), ExternalChange::Deleted);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn following_appended_bytes() {
        let d = temp_dir("follow");
        let p = d.join("log.txt");
        fs::write(&p, "first\n").expect("write");
        let prov = LocalFileProvider::new(&p);
        assert!(prov.read_appended(6, 1024).expect("none").is_empty());
        let mut f = OpenOptions::new().append(true).open(&p).expect("open");
        f.write_all(b"second\n").expect("append");
        assert_eq!(prov.read_appended(6, 1024).expect("new"), b"second\n");
        let _ = fs::remove_dir_all(&d);
    }
}
