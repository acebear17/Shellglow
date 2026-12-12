// SPDX-License-Identifier: GPL-3.0-only
//! A server's files behind policy (ADR 0051): whoever holds the place, the file manager, an editor, an assistant
//! or a script, changes nothing on it that policy does not allow now. The transfer queue asks policy itself
//! before each file; this is for everything that reaches the place without the queue.
//!
//! A connection that is lost is made again here too, so a transfer that is tried again, and everything else that
//! holds the place, finds it working.

use super::local::unfinished_name;
use super::policy::{Operation, TransferPolicy};
use super::queue::Direction;
use crate::fs::{BoxFuture, Capabilities, Entry, FileSystem, Space, VersionToken};
use crate::{Error, Result};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tokio::sync::watch;

/// Makes the connection to the same place again.
pub type Reopen = Box<dyn Fn() -> BoxFuture<'static, Result<Arc<dyn FileSystem>>> + Send + Sync>;

/// The connection in use, and how many there were before it.
#[derive(Clone)]
struct Current {
    files: Arc<dyn FileSystem>,
    number: u64,
}

/// A place whose changes are looked at by policy first. Only for servers: this computer's files are the person's.
pub struct Guarded {
    current: Mutex<Current>,
    reopen: Option<Reopen>,
    /// One at a time makes the connection again.
    reopening: tokio::sync::Mutex<()>,
    /// The connection each file is being written over. What was sent over a lost one may not have arrived, so
    /// such a file is not simply written on over the next one, nor put in place by it.
    writing: Mutex<HashMap<String, u64>>,
    policy: watch::Receiver<TransferPolicy>,
    /// How the app finds the place again after a restart.
    endpoint: Option<(String, String)>,
}

impl Guarded {
    pub fn new(
        inner: Arc<dyn FileSystem>,
        policy: watch::Receiver<TransferPolicy>,
        endpoint: Option<(String, String)>,
    ) -> Self {
        Self {
            current: Mutex::new(Current { files: inner, number: 0 }),
            reopen: None,
            reopening: tokio::sync::Mutex::default(),
            writing: Mutex::default(),
            policy,
            endpoint,
        }
    }

    /// Makes a lost connection again with this, the next time the place is needed.
    pub fn reopened_by(mut self, reopen: Reopen) -> Self {
        self.reopen = Some(reopen);
        self
    }

    fn inner(&self) -> Current {
        lock(&self.current).clone()
    }

    /// The place, connected again if the connection was lost.
    async fn open(&self) -> Result<Current> {
        let current = self.inner();
        let Some(reopen) = self.reopen.as_ref().filter(|_| current.files.is_closed()) else {
            return Ok(current);
        };
        let _turn = self.reopening.lock().await;
        let current = self.inner();
        if !current.files.is_closed() {
            return Ok(current);
        }
        let files = reopen().await?;
        if files.identity() != current.files.identity() {
            return Err(Error::Denied(
                "the server is not the one it was before the connection was lost".into(),
            ));
        }
        let next = Current { files, number: current.number.saturating_add(1) };
        *lock(&self.current) = next.clone();
        Ok(next)
    }

    /// Puts a written file in place, but only over the connection it was written over.
    async fn put_in_place(&self, path: &str, new: Option<Option<u32>>) -> Result<()> {
        let current = self.open().await?;
        if lock(&self.writing).remove(path).is_some_and(|n| n != current.number) {
            return Err(lost());
        }
        match new {
            None => current.files.finish(path).await,
            Some(mode) => current.files.finish_new(path, mode).await,
        }
    }

    fn check(&self, op: Operation) -> Result<()> {
        Ok(self.policy.borrow().check(op)?)
    }

    /// Writing is an upload, or a change to what is there: either being allowed is enough.
    fn check_write(&self) -> Result<()> {
        let policy = self.policy.borrow();
        match policy.check(Operation::Modify) {
            Ok(()) => Ok(()),
            Err(_) => Ok(policy.check(Operation::Transfer(Direction::Upload))?),
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn lost() -> Error {
    Error::Connect("the connection was lost while the file was being written".into())
}

// Every method is passed on, those with a default too: one left out would quietly do less than the place can.
impl FileSystem for Guarded {
    fn label(&self) -> String {
        self.inner().files.label()
    }
    fn identity(&self) -> String {
        self.inner().files.identity()
    }
    fn other_identities(&self) -> Vec<String> {
        self.inner().files.other_identities()
    }
    fn endpoint(&self) -> Option<(String, String)> {
        self.endpoint.clone()
    }
    fn real_path<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move { self.open().await?.files.real_path(path).await })
    }
    fn protocol(&self) -> &'static str {
        self.inner().files.protocol()
    }
    fn writes_in_place<'a>(&'a self, path: &'a str) -> BoxFuture<'a, bool> {
        Box::pin(async move { self.inner().files.writes_in_place(path).await })
    }
    fn is_closed(&self) -> bool {
        self.inner().files.is_closed()
    }
    fn ignores_case(&self) -> bool {
        self.inner().files.ignores_case()
    }
    fn is_this_computer(&self) -> bool {
        self.inner().files.is_this_computer()
    }
    fn home(&self) -> BoxFuture<'_, Result<String>> {
        Box::pin(async move { self.open().await?.files.home().await })
    }
    fn list<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Vec<Entry>>> {
        Box::pin(async move { self.open().await?.files.list(path).await })
    }
    fn stat<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Entry>> {
        Box::pin(async move { self.open().await?.files.stat(path).await })
    }
    // Not looked at here: checking an upload reads it back, which is no download. Who fetches a file for
    // someone asks policy first (the queue, the editor, the assistant's tools).
    fn read<'a>(&'a self, path: &'a str, offset: u64, len: usize) -> BoxFuture<'a, Result<Vec<u8>>> {
        Box::pin(async move { self.open().await?.files.read(path, offset, len).await })
    }
    fn done_reading<'a>(&'a self, path: &'a str) -> BoxFuture<'a, ()> {
        Box::pin(async move { self.inner().files.done_reading(path).await })
    }
    fn write<'a>(&'a self, path: &'a str, offset: u64, data: &'a [u8]) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            self.check_write()?;
            let current = self.open().await?;
            let over = lock(&self.writing).insert(path.to_string(), current.number);
            let done = if offset > 0 && over.is_some_and(|n| n != current.number) {
                Err(lost())
            } else {
                current.files.write(path, offset, data).await
            };
            if done.is_err() {
                // Whoever goes on with it looks at what arrived first.
                lock(&self.writing).remove(path);
            }
            done
        })
    }
    fn staged<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Option<String>>> {
        Box::pin(async move {
            let current = self.open().await?;
            // What another connection was still sending may not have arrived.
            if lock(&self.writing).get(path).is_some_and(|n| *n != current.number) {
                return Err(lost());
            }
            current.files.staged(path).await
        })
    }
    fn finish<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(self.put_in_place(path, None))
    }
    fn finish_new<'a>(&'a self, path: &'a str, mode: Option<u32>) -> BoxFuture<'a, Result<()>> {
        Box::pin(self.put_in_place(path, Some(mode)))
    }
    fn mkdir<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            self.check_write()?;
            self.open().await?.files.mkdir(path).await
        })
    }
    fn rename<'a>(&'a self, from: &'a str, to: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            self.check(Operation::Modify)?;
            self.open().await?.files.rename(from, to).await
        })
    }
    fn remove<'a>(&'a self, path: &'a str, is_folder: bool) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            // Shellglow's own unfinished files may always be tidied away.
            let name = path.trim_end_matches('/').rsplit('/').next().unwrap_or_default();
            if is_folder || unfinished_name(name).is_none() {
                self.check(Operation::Delete)?;
            }
            lock(&self.writing).remove(path);
            self.open().await?.files.remove(path, is_folder).await
        })
    }
    fn chmod<'a>(&'a self, path: &'a str, mode: u32) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            self.check(Operation::ChangePermissions)?;
            self.open().await?.files.chmod(path, mode).await
        })
    }
    fn set_modified<'a>(&'a self, path: &'a str, seconds: i64) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move { self.open().await?.files.set_modified(path, seconds).await })
    }
    fn capabilities(&self) -> Capabilities {
        self.inner().files.capabilities()
    }
    fn version<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<VersionToken>> {
        Box::pin(async move { self.open().await?.files.version(path).await })
    }
    fn copy_within<'a>(&'a self, from: &'a str, to: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            self.check_write()?;
            self.open().await?.files.copy_within(from, to).await
        })
    }
    fn read_link<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move { self.open().await?.files.read_link(path).await })
    }
    fn space<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Space>> {
        Box::pin(async move { self.open().await?.files.space(path).await })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Error;
    use crate::transfer::local::partial_path;
    use crate::transfer::testing::MemFs;

    /// A connection that can be lost.
    struct Line(Arc<MemFs>, std::sync::atomic::AtomicBool);
    impl Line {
        fn new(mem: &Arc<MemFs>) -> Arc<Self> {
            Arc::new(Self(mem.clone(), Default::default()))
        }
        fn cut(&self) {
            self.1.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        fn up(&self) -> Result<()> {
            if self.is_closed() { Err(Error::Connect("lost".into())) } else { Ok(()) }
        }
    }
    impl FileSystem for Line {
        fn label(&self) -> String {
            self.0.label()
        }
        fn is_closed(&self) -> bool {
            self.1.load(std::sync::atomic::Ordering::SeqCst)
        }
        fn home(&self) -> BoxFuture<'_, Result<String>> {
            self.0.home()
        }
        fn list<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Vec<Entry>>> {
            self.0.list(path)
        }
        fn stat<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Entry>> {
            Box::pin(async move {
                self.up()?;
                self.0.stat(path).await
            })
        }
        fn read<'a>(&'a self, path: &'a str, offset: u64, len: usize) -> BoxFuture<'a, Result<Vec<u8>>> {
            self.0.read(path, offset, len)
        }
        fn write<'a>(&'a self, path: &'a str, offset: u64, data: &'a [u8]) -> BoxFuture<'a, Result<()>> {
            Box::pin(async move {
                self.up()?;
                self.0.write(path, offset, data).await
            })
        }
        fn finish<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<()>> {
            self.0.finish(path)
        }
        fn mkdir<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<()>> {
            self.0.mkdir(path)
        }
        fn rename<'a>(&'a self, from: &'a str, to: &'a str) -> BoxFuture<'a, Result<()>> {
            self.0.rename(from, to)
        }
        fn remove<'a>(&'a self, path: &'a str, is_folder: bool) -> BoxFuture<'a, Result<()>> {
            self.0.remove(path, is_folder)
        }
        fn chmod<'a>(&'a self, path: &'a str, mode: u32) -> BoxFuture<'a, Result<()>> {
            self.0.chmod(path, mode)
        }
        fn set_modified<'a>(&'a self, path: &'a str, seconds: i64) -> BoxFuture<'a, Result<()>> {
            self.0.set_modified(path, seconds)
        }
    }

    #[tokio::test]
    async fn a_lost_connection_is_made_again_but_never_writes_on_blindly() {
        let mem = Arc::new(MemFs::new("a"));
        mem.stage_writes();
        let lines = Arc::new([Line::new(&mem), Line::new(&mem), Line::new(&Arc::new(MemFs::new("other")))]);
        let (next, all) = (Arc::new(std::sync::atomic::AtomicUsize::new(1)), lines.clone());
        let reopen: Reopen = Box::new(move || {
            let n = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let line: Arc<dyn FileSystem> = all[n].clone();
            Box::pin(async move { Ok(line) })
        });
        let (_tx, rx) = watch::channel(TransferPolicy::default());
        let fs = Guarded::new(lines[0].clone(), rx, None).reopened_by(reopen);
        fs.write("/f", 0, b"half").await.unwrap();
        fs.write("/g", 0, b"whole").await.unwrap();
        lines[0].cut();
        // Nothing says all that was sent arrived: neither is it written on, nor taken for whole.
        assert!(matches!(fs.write("/f", 4, b" more").await, Err(Error::Connect(_))));
        assert!(matches!(fs.finish("/g").await, Err(Error::Connect(_))));
        assert_eq!((mem.get("/f"), mem.get("/g")), (None, None));
        // Once it was looked at, it goes on over the new connection.
        fs.write("/f", 4, b" more").await.unwrap();
        fs.finish("/f").await.unwrap();
        assert_eq!(mem.get("/f").unwrap(), b"half more");
        // Another server at the same address gets nothing.
        lines[1].cut();
        assert!(matches!(fs.stat("/f").await, Err(Error::Denied(_))));
    }

    #[tokio::test]
    async fn policy_holds_every_change_and_follows_at_once() {
        let mem = Arc::new(MemFs::new("a"));
        mem.put("/f", b"x", 1);
        mem.put(&partial_path("/g"), b"x", 1);
        let strict = TransferPolicy {
            allow_upload: false,
            allow_remote_modify: false,
            allow_remote_delete: false,
            allow_permission_edit: false,
            ..TransferPolicy::default()
        };
        let (tx, rx) = watch::channel(strict);
        let fs = Guarded::new(mem.clone(), rx, None);
        let denied = |r: Result<()>| assert!(matches!(r, Err(Error::Denied(_))), "{r:?}");
        denied(fs.write("/f", 0, b"y").await);
        denied(fs.mkdir("/d").await);
        denied(fs.rename("/f", "/h").await);
        denied(fs.remove("/f", false).await);
        denied(fs.chmod("/f", 0o600).await);
        denied(fs.copy_within("/f", "/h").await);
        assert_eq!(mem.get("/f").unwrap(), b"x");
        fs.remove(&partial_path("/g"), false).await.unwrap();
        assert_eq!(fs.read("/f", 0, 9).await.unwrap(), b"x");
        tx.send_replace(TransferPolicy::default());
        fs.remove("/f", false).await.unwrap();
    }
}
