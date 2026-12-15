// SPDX-License-Identifier: GPL-3.0-only
//! One file-system interface over every place files can live: this computer, SFTP, FTP, S3.

use crate::Result;
pub use crate::transfer::capability::{Capabilities, Capability, Space, Support, Unavailable};
pub use crate::transfer::version::{Sameness, Strength, VersionToken};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
pub enum EntryKind {
    Folder,
    File,
    Link,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Entry {
    pub name: String,
    pub kind: EntryKind,
    pub size: u64,
    /// Seconds since 1970, when known.
    pub modified: Option<i64>,
    /// Unix permission bits, when the place has them.
    pub mode: Option<u32>,
    pub owner: Option<String>,
}

/// Paths are absolute and use `/`. Implementations are cheap to clone behind an Arc.
pub trait FileSystem: Send + Sync {
    fn label(&self) -> String;
    /// What tells this place's files from another's, however it was reached: a server opened from its host and
    /// again from a terminal, whatever the two are called, must give one answer.
    fn identity(&self) -> String {
        self.label()
    }
    /// Other names the same place also goes by, each of which holds a destination too: a way to a server that
    /// stays the same when the server's key does not.
    fn other_identities(&self) -> Vec<String> {
        Vec::new()
    }
    /// Where a path really leads, with every link followed; its last part may not exist yet. Only where the
    /// server can tell for certain.
    fn real_path<'a>(&'a self, _path: &'a str) -> BoxFuture<'a, Result<String>> {
        Box::pin(async { Err(crate::Error::Unsupported("this place can't say where a path leads".into())) })
    }
    /// What the app finds this place by after a restart, as a kind and a key; none when it can't be found again.
    /// Nothing secret.
    fn endpoint(&self) -> Option<(String, String)> {
        None
    }
    /// The connection to this place is gone for good, and nothing more can be done through it.
    fn is_closed(&self) -> bool {
        false
    }
    /// How files there are reached: `local`, `sftp`, `ftp`, `ftps`, `s3`, or `other`.
    fn protocol(&self) -> &'static str {
        "other"
    }
    /// Whether what is being written to this file goes into the file itself, rather than beside it until
    /// `finish`: where a longer file is continued, or the place allows no other name there.
    fn writes_in_place<'a>(&'a self, _path: &'a str) -> BoxFuture<'a, bool> {
        Box::pin(async { false })
    }
    /// Waits until everything written to `path` so far has arrived, and says under which name it waits for
    /// `finish` to put it in place, so it can be read back first. `None` when it goes into the file itself, or
    /// can't be looked at before `finish`.
    fn staged<'a>(&'a self, _path: &'a str) -> BoxFuture<'a, Result<Option<String>>> {
        Box::pin(async { Ok(None) })
    }
    /// Whether `README` and `readme` are the same file there.
    fn ignores_case(&self) -> bool {
        false
    }
    /// Whether these are this computer's own files, so a file brought here came from elsewhere.
    fn is_this_computer(&self) -> bool {
        false
    }
    fn home(&self) -> BoxFuture<'_, Result<String>>;
    fn list<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Vec<Entry>>>;
    fn stat<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Entry>>;
    /// What is at `path` itself: a link is told as [`EntryKind::Link`], one that leads nowhere too, and is not
    /// followed. The default is [`FileSystem::stat`], for places that have no links.
    fn stat_link<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Entry>> {
        self.stat(path)
    }
    /// Read up to `len` bytes from `offset`; an empty result means the end.
    fn read<'a>(&'a self, path: &'a str, offset: u64, len: usize) -> BoxFuture<'a, Result<Vec<u8>>>;
    /// Lets go of what [`FileSystem::read`] keeps open for the next piece of a file that is not read to its
    /// end: a handle on the server, or a connection.
    fn done_reading<'a>(&'a self, _path: &'a str) -> BoxFuture<'a, ()> {
        Box::pin(async {})
    }
    /// Write at `offset`; offset 0 creates or truncates. Calls for one file arrive in order.
    fn write<'a>(&'a self, path: &'a str, offset: u64, data: &'a [u8]) -> BoxFuture<'a, Result<()>>;
    /// Called once after the last write (upload protocols finish here). It fails when what was written beside the
    /// file is gone by now, rather than take the old file for the new one.
    fn finish<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<()>>;
    /// `finish` for a file that wasn't there before: it ends with these Unix permissions, or the place's usual
    /// ones when None. Places that write a file privately first give it its own only once it is whole.
    fn finish_new<'a>(&'a self, path: &'a str, mode: Option<u32>) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            self.finish(path).await?;
            if let Some(m) = mode {
                // Not every place has Unix permissions; the file itself is fine without.
                let _ = self.chmod(path, m).await;
            }
            Ok(())
        })
    }
    /// Lets go of what was being written to `path` and never finished, the hidden file beside it included. Only
    /// for whoever was writing it: policy counts it as giving up an upload, not as removing a file.
    fn discard_unfinished<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move { self.remove(&crate::transfer::local::partial_path(path), false).await })
    }
    fn mkdir<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<()>>;
    /// Makes a folder that files being copied go into. It is [`FileSystem::mkdir`], except that policy counts it
    /// as part of the upload rather than as a change of its own.
    fn make_destination<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<()>> {
        self.mkdir(path)
    }
    /// Whether policy lets files already here be changed now, as an editor does when it saves. Writing alone
    /// doesn't ask that, because an upload writes too. Places no policy holds always allow it.
    fn may_modify(&self) -> Result<()> {
        Ok(())
    }
    fn rename<'a>(&'a self, from: &'a str, to: &'a str) -> BoxFuture<'a, Result<()>>;
    /// Gives a file or folder a name nothing has: refused when anything is called `to`, a link that leads nowhere
    /// included. Where [`Capability::ExclusiveRename`] is not [`Support::Yes`] the name is only looked at just
    /// before, and what is put there in that moment may be replaced.
    fn rename_new<'a>(&'a self, from: &'a str, to: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            match self.stat_link(to).await {
                Err(crate::Error::NotFound(_)) => self.rename(from, to).await,
                Ok(_) => Err(crate::Error::Invalid(crate::words::fill("{} already exists", &[to]))),
                Err(e) => Err(e),
            }
        })
    }
    /// Remove a file, or a folder and everything in it.
    fn remove<'a>(&'a self, path: &'a str, is_folder: bool) -> BoxFuture<'a, Result<()>>;
    fn chmod<'a>(&'a self, path: &'a str, mode: u32) -> BoxFuture<'a, Result<()>>;
    /// Set the modified time, where supported.
    fn set_modified<'a>(&'a self, path: &'a str, seconds: i64) -> BoxFuture<'a, Result<()>>;
    /// What this place can do, as far as is known now (ADR 0050). The default is only what every place does.
    fn capabilities(&self) -> Capabilities {
        Capabilities::basic()
    }
    /// The strongest identity of the version of the file at `path` this place can give. The default is the
    /// size and date of [`FileSystem::stat`].
    fn version<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<VersionToken>> {
        Box::pin(async move { Ok(VersionToken::from_entry(&self.stat(path).await?)) })
    }
    /// Copies a file to another path of this same place without the bytes passing through here
    /// ([`Capability::ServerSideCopy`]). The copy appears whole or not at all. It is refused when something is at
    /// `to` already; where the place has no copy that itself refuses to replace, that is a look just before.
    fn copy_within<'a>(&'a self, _from: &'a str, _to: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move { Err(self.unavailable(Capability::ServerSideCopy)) })
    }
    /// Where a symbolic link points, as written in it ([`Capability::SymbolicLinks`]).
    fn read_link<'a>(&'a self, _path: &'a str) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move { Err(self.unavailable(Capability::SymbolicLinks)) })
    }
    /// The space on the file system that holds `path` ([`Capability::AvailableSpace`]).
    fn space<'a>(&'a self, _path: &'a str) -> BoxFuture<'a, Result<Space>> {
        Box::pin(async move { Err(self.unavailable(Capability::AvailableSpace)) })
    }
    /// The structured refusal for a capability this place does not have.
    fn unavailable(&self, capability: Capability) -> crate::Error {
        Unavailable { capability, place: self.label(), support: self.capabilities().support(capability) }
            .into()
    }
}

/// What [`FileSystem::finish`] says when the file written beside `path` is no longer there.
pub(crate) fn vanished(path: &str) -> crate::Error {
    crate::Error::Invalid(crate::words::fill(
        "what was written for {} is gone, so nothing was put in its place",
        &[path],
    ))
}

/// [`FileSystem::finish`] on a task of its own. Putting a file in place may move the one it replaces out of the
/// way for a moment, so once begun it goes on to the end even when whoever asked is dropped, as an AI program's
/// call is when it is cancelled or no longer allowed. `held` is let go of only then.
/// With `new`, as [`FileSystem::finish_new`] with those permissions: nothing that came there meanwhile is replaced.
pub async fn finish_whole<H: Send + 'static>(
    fs: &Arc<dyn FileSystem>,
    path: &str,
    new: Option<u32>,
    held: H,
) -> Result<()> {
    let (fs, path) = (fs.clone(), path.to_owned());
    let done = tokio::spawn(async move {
        let done = match new {
            None => fs.finish(&path).await,
            Some(mode) => fs.finish_new(&path, Some(mode)).await,
        };
        drop(held);
        done
    });
    done.await.map_err(|e| crate::Error::Store(e.to_string()))?
}

/// The permissions a new file gets on this computer: read and write for all, less what the process's umask
/// takes away (Linux tells it; elsewhere the common 022 is assumed). Read once: the umask doesn't change while
/// Shellglow runs.
#[cfg(unix)]
pub fn usual_mode() -> u32 {
    static MODE: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *MODE.get_or_init(|| {
        let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
        let mask = status
            .lines()
            .find_map(|l| l.strip_prefix("Umask:"))
            .and_then(|v| u32::from_str_radix(v.trim(), 8).ok())
            .unwrap_or(0o022);
        0o666 & !mask
    })
}

/// Join a folder and a name with exactly one `/`.
pub fn join(folder: &str, name: &str) -> String {
    format!("{}/{}", folder.trim_end_matches('/'), name)
}

/// The parent of an absolute path; the root is its own parent.
pub fn parent(path: &str) -> String {
    match path.trim_end_matches('/').rsplit_once('/') {
        Some(("", _)) | None => "/".into(),
        Some((p, _)) if p.len() == 2 && p.ends_with(':') => format!("{p}/"),
        Some((p, _)) => p.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paths_join_and_climb() {
        assert_eq!(join("/", "a"), "/a");
        assert_eq!(join("/a/", "b"), "/a/b");
        assert_eq!(parent("/a/b"), "/a");
        assert_eq!(parent("/a"), "/");
        assert_eq!(parent("/"), "/");
        assert_eq!(parent("C:/Users"), "C:/");
    }
}

#[cfg(test)]
mod finishing {
    use super::*;
    use crate::transfer::testing::MemFs;
    use std::time::Duration;

    #[tokio::test]
    async fn a_file_being_put_in_place_is_finished_though_nobody_waits() {
        let memory = Arc::new(MemFs::new("server"));
        let (started, release) = memory.hold_finish();
        let fs: Arc<dyn FileSystem> = memory.clone();
        let held = Arc::new(());
        let (kept, waiting) = (held.clone(), fs.clone());
        let caller = tokio::spawn(async move { finish_whole(&waiting, "/a", None, kept).await });
        started.notified().await;
        caller.abort();
        assert!(caller.await.is_err());
        // What was given to it is still held.
        assert_eq!(Arc::strong_count(&held), 2);
        release.notify_one();
        let let_go = async {
            while Arc::strong_count(&held) > 1 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        tokio::time::timeout(Duration::from_secs(5), let_go).await.unwrap();
        assert_eq!(memory.finished(), ["/a"]);
    }
}
