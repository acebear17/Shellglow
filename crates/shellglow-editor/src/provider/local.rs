// SPDX-License-Identifier: GPL-3.0-only
//! Files on this computer.

use super::{
    Appended, Capabilities, DocumentProvider, ExternalChange, Loaded, Metadata, ProviderError, SavedCopy,
    Sensitivity, VersionToken,
};
use std::fs::{self, File, OpenOptions};
use std::hash::{DefaultHasher, Hasher};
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

    /// A version that tells contents apart: their length and a hash. Times can't be trusted to (a copy can keep
    /// them, and two saves can fall on one tick).
    fn token(len: u64, hash: u64) -> VersionToken {
        VersionToken(format!("{len}:{hash:016x}"))
    }

    fn token_of(bytes: &[u8]) -> VersionToken {
        let mut h = DefaultHasher::new();
        for block in bytes.chunks(HASH_BLOCK) {
            h.write(block);
        }
        Self::token(bytes.len() as u64, h.finish())
    }

    /// The version of a file too long to read again whenever something is added to it: its length and time.
    fn grown_token(meta: &fs::Metadata) -> VersionToken {
        let nanos =
            meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
        VersionToken(format!("{}@{nanos}", meta.len()))
    }

    /// `None` when the file at `path` is still the version `known`, otherwise a token for what it is now.
    fn changed(path: &Path, known: Option<&VersionToken>) -> io::Result<Option<VersionToken>> {
        let mut f = File::open(path)?;
        let meta = f.metadata()?;
        let now = Self::grown_token(&meta);
        let Some(known) = known else { return Ok(Some(now)) };
        if known.0.contains('@') {
            return Ok((*known != now).then_some(now));
        }
        if known.0.split(':').next() != Some(meta.len().to_string().as_str()) {
            return Ok(Some(now));
        }
        let mut h = DefaultHasher::new();
        let mut block = vec![0; HASH_BLOCK];
        let mut len = 0;
        loop {
            // Whole blocks, as `token_of` hashes them.
            let mut n = 0;
            while n < HASH_BLOCK {
                match f.read(block.get_mut(n..).unwrap_or_default()) {
                    Ok(0) => break,
                    Ok(r) => n += r,
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                    Err(e) => return Err(e),
                }
            }
            if n == 0 {
                break;
            }
            h.write(block.get(..n).unwrap_or_default());
            len += n as u64;
        }
        let now = Self::token(len, h.finish());
        Ok((*known != now).then_some(now))
    }

    /// Refuses when the file is no longer the version `expected`.
    fn still(path: &Path, expected: Option<&VersionToken>) -> Result<(), ProviderError> {
        if expected.is_none() {
            return Ok(());
        }
        match Self::changed(path, expected) {
            Ok(None) => Ok(()),
            Ok(current) => Err(ProviderError::Conflict { current }),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Err(ProviderError::Conflict { current: None }),
            Err(e) => Err(ProviderError::from_io(e)),
        }
    }
}

/// How much is hashed at a time.
const HASH_BLOCK: usize = 64 * 1024;

/// Writes `bytes` to `path` so that a failure at any point leaves the old file whole: the bytes go to a new file
/// beside it, are flushed to disk, and then replace it in one rename. The new file lets in only who the old one
/// did, from before the first byte is written.
/// `before_replace` runs just before the rename (tests use it to fail there), and again before each further try when
/// another program holds the file (ADR 0060). What it gives is kept until the try is over.
pub fn atomic_write<T>(
    path: &Path,
    bytes: &[u8],
    before_replace: impl FnMut() -> io::Result<T>,
) -> io::Result<()> {
    swap_in(path, bytes, false, before_replace)
}

/// As [`atomic_write`], for a file only its owner may read (and on Windows the system and administrators).
pub fn atomic_write_private<T>(
    path: &Path,
    bytes: &[u8],
    before_replace: impl FnMut() -> io::Result<T>,
) -> io::Result<()> {
    swap_in(path, bytes, true, before_replace)
}

fn swap_in<T, E: From<io::Error>>(
    path: &Path,
    bytes: &[u8],
    private: bool,
    mut before_replace: impl FnMut() -> Result<T, E>,
) -> Result<(), E> {
    let old = fs::metadata(path).ok();
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    // The new text must never be open to more people than the old file is, not even while it is being written.
    #[cfg(unix)]
    if private || old.is_some() {
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    }
    // Nobody else opens it while it is being written.
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, 0);
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    // A short name of its own: the file's may already be as long as a name can be.
    let mut tmp = None;
    for n in 0..100u32 {
        let candidate = dir.join(format!(".{}-{n}.shellglow-save", std::process::id()));
        match options.open(&candidate) {
            Ok(f) => {
                tmp = Some((candidate, f));
                break;
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
    let Some((tmp_path, mut file)) = tmp else {
        return Err(
            io::Error::new(io::ErrorKind::AlreadyExists, "no free name for the temporary file").into()
        );
    };
    let result = (|| {
        #[cfg(windows)]
        if private {
            shellglow_osbind::make_private(&tmp_path, false)?;
        } else if old.is_some() {
            shellglow_osbind::copy_access(path, &tmp_path)?;
        }
        file.write_all(bytes)?;
        file.sync_all()?;
        if let Some(meta) = old.filter(|_| !private) {
            fs::set_permissions(&tmp_path, meta.permissions())?;
        }
        drop(file);
        #[cfg(windows)]
        return shellglow_osbind::rename_over_while(&tmp_path, path, &mut before_replace);
        #[cfg(not(windows))]
        {
            let _held = before_replace()?;
            Ok(fs::rename(&tmp_path, path)?)
        }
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
        let version = Some(Self::token_of(&bytes));
        Ok(Loaded { bytes, version })
    }

    fn save(
        &self,
        bytes: &[u8],
        expected: Option<&VersionToken>,
    ) -> Result<Option<VersionToken>, ProviderError> {
        let target = self.target();
        if fs::metadata(&target).is_ok_and(|m| m.permissions().readonly()) {
            return Err(ProviderError::ReadOnly);
        }
        // Looked at last thing before the swap. Files have no "replace if unchanged", so a save by someone else in
        // the instant between the two is not seen.
        swap_in(&target, bytes, false, || Self::still(&target, expected)).map_err(|e| match e {
            ProviderError::Io(e) => ProviderError::from_io(e),
            e => e,
        })?;
        Ok(Some(Self::token_of(bytes)))
    }

    fn save_as(&self, location: &str, bytes: &[u8]) -> Result<SavedCopy, ProviderError> {
        let path = PathBuf::from(location);
        atomic_write(&path, bytes, || Ok(())).map_err(ProviderError::from_io)?;
        let provider = Arc::new(LocalFileProvider { path, sensitivity: self.sensitivity });
        Ok(SavedCopy { provider, version: Some(Self::token_of(bytes)) })
    }

    fn check_external_changes(&self, known: Option<&VersionToken>) -> Result<ExternalChange, ProviderError> {
        match Self::changed(&self.path, known) {
            Ok(None) => Ok(ExternalChange::Unchanged),
            Ok(now) => Ok(ExternalChange::Modified(now)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(ExternalChange::Deleted),
            Err(e) => Err(ProviderError::from_io(e)),
        }
    }

    fn read_range(&self, offset: u64, len: usize) -> Result<Vec<u8>, ProviderError> {
        let mut f = File::open(&self.path).map_err(ProviderError::from_io)?;
        f.seek(SeekFrom::Start(offset))?;
        let mut buf = Vec::with_capacity(len.min(1 << 20));
        f.take(len as u64).read_to_end(&mut buf)?;
        Ok(buf)
    }

    fn read_appended(&self, from: u64, max: usize) -> Result<Appended, ProviderError> {
        let mut f = File::open(&self.path).map_err(ProviderError::from_io)?;
        let meta = f.metadata()?;
        if meta.len() <= from {
            return Ok(Appended { bytes: Vec::new(), version: Some(Self::grown_token(&meta)) });
        }
        f.seek(SeekFrom::Start(from))?;
        let max = (max as u64).min(meta.len() - from);
        let mut bytes = Vec::with_capacity(usize::try_from(max).unwrap_or(0));
        f.take(max).read_to_end(&mut bytes)?;
        let whole = from + bytes.len() as u64 == meta.len();
        Ok(Appended { bytes, version: whole.then(|| Self::grown_token(&meta)) })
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
        atomic_write_private(&d.join("copy"), b"text", || Ok(())).expect("save");
        assert_eq!(mode(&d.join("copy")), 0o600);
        let _ = fs::remove_dir_all(&d);
    }

    /// A virus scanner or a backup holds the file for a moment; the save waits for it, unless the file changed.
    #[cfg(windows)]
    #[test]
    fn a_save_waits_for_a_file_held_for_a_moment_and_never_replaces_a_changed_one() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = temp_dir("held");
        let p = d.join("a.txt");
        fs::write(&p, "old").expect("write");
        let hold = || OpenOptions::new().read(true).share_mode(3).open(&p).expect("held");
        let count = || fs::read_dir(&d).expect("dir").count();
        let provider = LocalFileProvider::new(&p);
        let version = provider.load().expect("load").version;
        let held = hold();
        assert!(provider.save(b"new", version.as_ref()).is_err(), "held on to");
        assert_eq!((fs::read_to_string(&p).expect("read").as_str(), count()), ("old", 1));
        let (path, mut held) = (p.clone(), Some(held));
        let mut asked = 0;
        let changed = swap_in(&p, b"new", false, || {
            asked += 1;
            if asked == 2 {
                drop(held.take());
                fs::write(&path, "theirs").expect("write");
            }
            LocalFileProvider::still(&path, version.as_ref())
        });
        assert!(matches!(changed, Err(ProviderError::Conflict { .. })), "{changed:?}");
        assert_eq!((fs::read_to_string(&p).expect("read").as_str(), count()), ("theirs", 1));
        let held = hold();
        let let_go = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(100));
            drop(held);
        });
        provider.save(b"mine", None).expect("save");
        let_go.join().expect("let go");
        assert_eq!((fs::read_to_string(&p).expect("read").as_str(), count()), ("mine", 1));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn interrupted_save_keeps_the_old_file() {
        let d = temp_dir("interrupted");
        let p = d.join("a.txt");
        fs::write(&p, "old").expect("write");
        let e = atomic_write(&p, b"new contents", || Err::<(), _>(io::Error::other("power cut")));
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

    /// Same length, same time: only what is in it tells.
    #[test]
    fn a_change_that_keeps_length_and_time_is_still_a_change() {
        let d = temp_dir("same-time");
        let p = d.join("c.txt");
        fs::write(&p, "one").expect("write");
        let at = fs::metadata(&p).expect("meta").modified().expect("time");
        let prov = LocalFileProvider::new(&p);
        let version = prov.load().expect("load").version;
        fs::write(&p, "two").expect("write");
        File::options().write(true).open(&p).expect("open").set_modified(at).expect("time");
        assert!(matches!(prov.check_external_changes(version.as_ref()), Ok(ExternalChange::Modified(_))));
        assert!(matches!(prov.save(b"mine", version.as_ref()), Err(ProviderError::Conflict { .. })));
        fs::remove_file(&p).expect("rm");
        let gone = prov.save(b"mine", version.as_ref());
        assert!(matches!(gone, Err(ProviderError::Conflict { current: None })), "not brought back unasked");
        let saved = prov.save(b"mine", None).expect("asked");
        assert_eq!(prov.check_external_changes(saved.as_ref()).expect("check"), ExternalChange::Unchanged);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn a_long_name_can_be_saved() {
        let d = temp_dir("long");
        let p = d.join("n".repeat(150));
        fs::write(&p, "one").expect("write");
        LocalFileProvider::new(&p).save(b"two", None).expect("save");
        assert_eq!(fs::read(&p).expect("read"), b"two");
        let _ = fs::remove_dir_all(&d);
    }

    /// The new file lets in who the old one did, not who the folder would.
    #[cfg(windows)]
    #[test]
    fn a_private_file_stays_private() {
        use shellglow_osbind::{Access, access, make_private};
        let d = temp_dir("acl");
        let p = d.join("key");
        fs::write(&p, "one").expect("write");
        make_private(&p, false).expect("private");
        atomic_write(&p, b"two", || {
            let new = fs::read_dir(&d)?.flatten().map(|e| e.path()).find(|f| *f != p);
            assert_eq!(access(&new.expect("the new file")).expect("access"), Access::Private);
            Ok(())
        })
        .expect("save");
        assert_eq!(access(&p).expect("access"), Access::Private);
        atomic_write_private(&d.join("copy"), b"text", || Ok(())).expect("save");
        assert_eq!(access(&d.join("copy")).expect("access"), Access::Private);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn following_appended_bytes() {
        let d = temp_dir("follow");
        let p = d.join("log.txt");
        fs::write(&p, "first\n").expect("write");
        let prov = LocalFileProvider::new(&p);
        assert!(prov.read_appended(6, 1024).expect("none").bytes.is_empty());
        let mut f = OpenOptions::new().append(true).open(&p).expect("open");
        f.write_all(b"second\n").expect("append");
        assert_eq!(prov.read_appended(6, 1024).expect("new").bytes, b"second\n");
        let _ = fs::remove_dir_all(&d);
    }
}
