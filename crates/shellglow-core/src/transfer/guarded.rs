// SPDX-License-Identifier: GPL-3.0-only
//! A server's files behind policy (ADR 0046): whoever holds the place, the file manager, an editor, an assistant
//! or a script, changes nothing on it that policy does not allow now. The transfer queue asks policy itself
//! before each file; this is for everything that reaches the place without the queue.

use super::local::unfinished_name;
use super::policy::{Operation, TransferPolicy};
use super::queue::Direction;
use crate::Result;
use crate::fs::{BoxFuture, Capabilities, Entry, FileSystem, Space, VersionToken};
use std::sync::Arc;
use tokio::sync::watch;

/// A place whose changes are looked at by policy first. Only for servers: this computer's files are the person's.
pub struct Guarded {
    inner: Arc<dyn FileSystem>,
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
        Self { inner, policy, endpoint }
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

// Every method is passed on, those with a default too: one left out would quietly do less than the place can.
impl FileSystem for Guarded {
    fn label(&self) -> String {
        self.inner.label()
    }
    fn identity(&self) -> String {
        self.inner.identity()
    }
    fn other_identities(&self) -> Vec<String> {
        self.inner.other_identities()
    }
    fn endpoint(&self) -> Option<(String, String)> {
        self.endpoint.clone()
    }
    fn real_path<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<String>> {
        self.inner.real_path(path)
    }
    fn protocol(&self) -> &'static str {
        self.inner.protocol()
    }
    fn writes_in_place<'a>(&'a self, path: &'a str) -> BoxFuture<'a, bool> {
        self.inner.writes_in_place(path)
    }
    fn ignores_case(&self) -> bool {
        self.inner.ignores_case()
    }
    fn is_this_computer(&self) -> bool {
        self.inner.is_this_computer()
    }
    fn home(&self) -> BoxFuture<'_, Result<String>> {
        self.inner.home()
    }
    fn list<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Vec<Entry>>> {
        self.inner.list(path)
    }
    fn stat<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Entry>> {
        self.inner.stat(path)
    }
    // Not looked at here: checking an upload reads it back, which is no download. Who fetches a file for
    // someone asks policy first (the queue, the editor, the assistant's tools).
    fn read<'a>(&'a self, path: &'a str, offset: u64, len: usize) -> BoxFuture<'a, Result<Vec<u8>>> {
        self.inner.read(path, offset, len)
    }
    fn done_reading<'a>(&'a self, path: &'a str) -> BoxFuture<'a, ()> {
        self.inner.done_reading(path)
    }
    fn write<'a>(&'a self, path: &'a str, offset: u64, data: &'a [u8]) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            self.check_write()?;
            self.inner.write(path, offset, data).await
        })
    }
    fn finish<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<()>> {
        self.inner.finish(path)
    }
    fn finish_new<'a>(&'a self, path: &'a str, mode: Option<u32>) -> BoxFuture<'a, Result<()>> {
        self.inner.finish_new(path, mode)
    }
    fn mkdir<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            self.check_write()?;
            self.inner.mkdir(path).await
        })
    }
    fn rename<'a>(&'a self, from: &'a str, to: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            self.check(Operation::Modify)?;
            self.inner.rename(from, to).await
        })
    }
    fn remove<'a>(&'a self, path: &'a str, is_folder: bool) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            // Shellglow's own unfinished files may always be tidied away.
            let name = path.trim_end_matches('/').rsplit('/').next().unwrap_or_default();
            if is_folder || unfinished_name(name).is_none() {
                self.check(Operation::Delete)?;
            }
            self.inner.remove(path, is_folder).await
        })
    }
    fn chmod<'a>(&'a self, path: &'a str, mode: u32) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            self.check(Operation::ChangePermissions)?;
            self.inner.chmod(path, mode).await
        })
    }
    fn set_modified<'a>(&'a self, path: &'a str, seconds: i64) -> BoxFuture<'a, Result<()>> {
        self.inner.set_modified(path, seconds)
    }
    fn capabilities(&self) -> Capabilities {
        self.inner.capabilities()
    }
    fn version<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<VersionToken>> {
        self.inner.version(path)
    }
    fn copy_within<'a>(&'a self, from: &'a str, to: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            self.check_write()?;
            self.inner.copy_within(from, to).await
        })
    }
    fn read_link<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<String>> {
        self.inner.read_link(path)
    }
    fn space<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Space>> {
        self.inner.space(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Error;
    use crate::transfer::local::partial_path;
    use crate::transfer::testing::MemFs;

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
