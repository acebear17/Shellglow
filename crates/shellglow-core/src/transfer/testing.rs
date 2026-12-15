// SPDX-License-Identifier: GPL-3.0-only
//! An in-memory file system for tests.

use crate::fs::{BoxFuture, Capabilities, Capability, Entry, EntryKind, FileSystem, Space, parent};
use crate::transfer::local::{partial_path, unfinished_name};
use crate::{Error, Result};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tokio::sync::Notify;

#[derive(Clone)]
struct Node {
    folder: bool,
    data: Vec<u8>,
    modified: i64,
    mode: u32,
    /// Where it points, when it is a symbolic link.
    link: Option<String>,
}

impl Node {
    fn folder() -> Self {
        Self { folder: true, data: Vec::new(), modified: 0, mode: 0o755, link: None }
    }
    fn file(data: &[u8], modified: i64) -> Self {
        Self { folder: false, data: data.to_vec(), modified, mode: 0o644, link: None }
    }
}

#[derive(Default)]
struct State {
    nodes: BTreeMap<String, Node>,
    finished: Vec<String>,
    write_budget: Option<usize>,
    delay: Duration,
    finish_hold: Option<(Arc<Notify>, Arc<Notify>)>,
    active: usize,
    most_active: usize,
    listed_size: Option<u64>,
    endless: bool,
    /// The files left open for their next piece, as a server keeps a handle: read, but not to the end.
    readers: BTreeSet<String>,
    /// Writes go to a hidden file beside the real one, which `finish` puts in place, as the real places do.
    staging: bool,
    /// The files written beside their place and not put there yet.
    staged: BTreeSet<String>,
    caps: Option<Capabilities>,
    read_budget: Option<usize>,
    space: Option<u64>,
    ignore_case: bool,
    /// Folders that can't be listed.
    unlisted: BTreeSet<String>,
    no_folders: bool,
    mkdir_hold: Option<(Arc<Notify>, Arc<Notify>)>,
    no_modes: bool,
    no_real_paths: bool,
    /// How many more looks at a file change it right after.
    unsteady: usize,
    /// What looks at a file do once any file was finished: fail, or say so and wait.
    stats_fail: bool,
    stat_hold: Option<(Arc<Notify>, Arc<Notify>)>,
}

/// Files and folders that live in memory. Failures and slowness can be switched on.
pub struct MemFs {
    label: String,
    server: String,
    routes: Vec<String>,
    state: Arc<Mutex<State>>,
}

fn clean(path: &str) -> String {
    let p = path.trim_end_matches('/');
    if p.is_empty() { "/".into() } else { p.into() }
}

impl State {
    /// Where a path leads, every link on the way followed; `None` when it goes round in circles.
    fn resolve(&self, path: &str) -> Option<String> {
        let mut at = clean(path);
        for _ in 0..16 {
            let mut up = at.as_str();
            let step = loop {
                if let Some(to) = self.nodes.get(up).and_then(|n| n.link.as_ref()) {
                    let rest = at.get(up.len()..).unwrap_or_default();
                    break Some(clean(&format!("{}{rest}", to.trim_end_matches('/'))));
                }
                match up.rsplit_once('/') {
                    Some((above, _)) if !above.is_empty() => up = above,
                    _ => break None,
                }
            };
            match step {
                Some(next) => at = next,
                None => return Some(at),
            }
        }
        None
    }
}

impl MemFs {
    pub fn new(label: &str) -> Self {
        Self { label: label.into(), server: label.into(), routes: Vec::new(), state: Arc::default() }
    }
    /// The same files, known by another key but still reached by the way `route`, as after a server's host
    /// key is replaced.
    pub fn rekeyed(&self, key: &str, route: &str) -> Self {
        Self {
            label: self.label.clone(),
            server: key.into(),
            routes: vec![route.into()],
            state: self.state.clone(),
        }
    }
    /// The same files under another name, as when one server is reached twice.
    pub fn same_files_as(&self, label: &str) -> Self {
        Self {
            label: label.into(),
            server: self.server.clone(),
            routes: self.routes.clone(),
            state: self.state.clone(),
        }
    }
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn add_parents(state: &mut State, path: &str) {
        let up = parent(path);
        if up != "/" && !state.nodes.contains_key(&up) {
            Self::add_parents(state, &up);
            state.nodes.insert(up, Node::folder());
        }
    }
    /// Adds a symbolic link to an absolute path, which need not lead anywhere.
    pub fn link(&self, path: &str, to: &str) {
        let mut s = self.state();
        Self::add_parents(&mut s, path);
        s.nodes.insert(clean(path), Node { link: Some(to.into()), ..Node::file(&[], 0) });
    }
    /// Adds a file (and the folders above it).
    pub fn put(&self, path: &str, data: &[u8], modified: i64) {
        let mut s = self.state();
        Self::add_parents(&mut s, path);
        s.nodes.insert(clean(path), Node::file(data, modified));
    }
    /// The contents of a file.
    pub fn get(&self, path: &str) -> Option<Vec<u8>> {
        self.state().nodes.get(&clean(path)).filter(|n| !n.folder).map(|n| n.data.clone())
    }
    pub fn modified(&self, path: &str) -> Option<i64> {
        self.state().nodes.get(&clean(path)).map(|n| n.modified)
    }
    pub fn paths(&self) -> Vec<String> {
        self.state().nodes.keys().cloned().collect()
    }
    /// The files `finish` was called for, in order.
    pub fn finished(&self) -> Vec<String> {
        self.state().finished.clone()
    }
    /// After this many more bytes, writes fail. `None` heals it.
    pub fn fail_writes_after(&self, bytes: Option<usize>) {
        self.state().write_budget = bytes;
    }
    /// Makes every read take this long.
    pub fn set_delay(&self, delay: Duration) {
        self.state().delay = delay;
    }
    /// Makes `finish` say it has started, then wait to be released.
    pub fn hold_finish(&self) -> (Arc<Notify>, Arc<Notify>) {
        let hold = (Arc::new(Notify::new()), Arc::new(Notify::new()));
        self.state().finish_hold = Some(hold.clone());
        hold
    }
    /// Lets `finish` end at once again.
    pub fn release_finish(&self) {
        self.state().finish_hold = None;
    }
    /// Says this many bytes are free.
    pub fn set_space(&self, available: Option<u64>) {
        self.state().space = available;
    }
    /// Makes every file say it has this many bytes, whatever it holds.
    pub fn set_listed_size(&self, size: Option<u64>) {
        self.state().listed_size = size;
    }
    /// Makes every read give all it was asked for, past the end for ever, as a hostile server could.
    pub fn set_endless(&self, endless: bool) {
        self.state().endless = endless;
    }
    /// The files read but not to their end, and never let go of with `done_reading`.
    pub fn open_readers(&self) -> Vec<String> {
        self.state().readers.iter().cloned().collect()
    }
    /// Makes writes go beside the file until `finish` puts them in place, as every real place does.
    pub fn stage_writes(&self) {
        self.state().staging = true;
    }
    /// Says it can do exactly these; `None` goes back to what it really does.
    pub fn set_capabilities(&self, caps: Option<Capabilities>) {
        self.state().caps = caps;
    }
    /// After this many more bytes, reads fail as a lost connection does. `None` heals it.
    pub fn fail_reads_after(&self, bytes: Option<usize>) {
        self.state().read_budget = bytes;
    }
    /// Says `README` and `readme` are one file there.
    pub fn ignore_case(&self) {
        self.state().ignore_case = true;
    }
    /// Makes listing this folder fail.
    pub fn refuse_list(&self, path: &str) {
        self.state().unlisted.insert(clean(path));
    }
    /// Makes listing it work again.
    pub fn allow_list(&self, path: &str) {
        self.state().unlisted.remove(&clean(path));
    }
    /// Makes no folder, or makes them again.
    pub fn refuse_mkdir(&self, refuse: bool) {
        self.state().no_folders = refuse;
    }
    /// Makes `mkdir` say it started, then wait to be let go on.
    pub fn hold_mkdir(&self) -> (Arc<Notify>, Arc<Notify>) {
        let hold = (Arc::new(Notify::new()), Arc::new(Notify::new()));
        self.state().mkdir_hold = Some(hold.clone());
        hold
    }
    /// Says nothing about anyone's permissions.
    pub fn hide_modes(&self) {
        self.state().no_modes = true;
    }
    /// Can't say where a path really leads, as FTP can't.
    pub fn hide_real_paths(&self) {
        self.state().no_real_paths = true;
    }
    /// Makes a file grow right after each of the next `looks` looks at it.
    pub fn change_after_looks(&self, looks: usize) {
        self.state().unsteady = looks;
    }
    /// Makes every look at a file fail from the next finished file on, or no longer.
    pub fn fail_looks_once_finished(&self, fail: bool) {
        let mut s = self.state();
        s.stats_fail = fail;
        s.finished.clear();
    }
    /// Makes the first look after a file is finished say it has started, then wait to be released.
    pub fn hold_look_once_finished(&self) -> (Arc<Notify>, Arc<Notify>) {
        let hold = (Arc::new(Notify::new()), Arc::new(Notify::new()));
        let mut s = self.state();
        s.stat_hold = Some(hold.clone());
        s.finished.clear();
        hold
    }
    /// Whether anything waits beside `path` to be put in place.
    pub fn has_partial(&self, path: &str) -> bool {
        self.state().nodes.contains_key(&partial_path(&clean(path)))
    }
    /// The most reads that were running at the same time.
    pub fn most_active_reads(&self) -> usize {
        self.state().most_active
    }
    fn entry(path: &str, node: &Node, listed_size: Option<u64>) -> Entry {
        let size = node.data.len() as u64;
        Entry {
            name: path.rsplit('/').next().unwrap_or_default().into(),
            kind: match (&node.link, node.folder) {
                (Some(_), _) => EntryKind::Link,
                (None, true) => EntryKind::Folder,
                (None, false) => EntryKind::File,
            },
            size: if node.folder { size } else { listed_size.unwrap_or(size) },
            modified: Some(node.modified),
            mode: Some(node.mode),
            owner: None,
        }
    }
    fn missing(path: &str) -> Error {
        Error::NotFound(path.into())
    }
}

impl FileSystem for MemFs {
    fn label(&self) -> String {
        self.label.clone()
    }
    fn ignores_case(&self) -> bool {
        self.state().ignore_case
    }
    fn identity(&self) -> String {
        self.server.clone()
    }
    fn other_identities(&self) -> Vec<String> {
        self.routes.clone()
    }
    fn writes_in_place<'a>(&'a self, _path: &'a str) -> BoxFuture<'a, bool> {
        Box::pin(async { !self.state().staging })
    }
    fn staged<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Option<String>>> {
        Box::pin(async move {
            let partial = partial_path(&clean(path));
            let s = self.state();
            Ok(Some(partial).filter(|p| s.staging && s.nodes.contains_key(p)))
        })
    }
    fn home(&self) -> BoxFuture<'_, Result<String>> {
        Box::pin(async { Ok("/".into()) })
    }
    fn real_path<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            let s = self.state();
            if s.no_real_paths {
                return Err(Error::Unsupported("this place can't say where a path leads".into()));
            }
            let real = s.resolve(path).ok_or_else(|| Self::missing(path))?;
            let up = parent(&real);
            if up != "/" && !s.nodes.get(&up).is_some_and(|n| n.folder) {
                return Err(Self::missing(&up));
            }
            Ok(real)
        })
    }
    fn list<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Vec<Entry>>> {
        Box::pin(async move {
            let s = self.state();
            let path = s.resolve(path).ok_or_else(|| Self::missing(path))?;
            if s.unlisted.contains(&path) {
                return Err(Error::Denied(path));
            }
            if path != "/" && !s.nodes.get(&path).is_some_and(|n| n.folder) {
                return Err(Self::missing(&path));
            }
            let listed = s.listed_size;
            let staging = s.staging;
            let unfinished = |p: &str| unfinished_name(p.rsplit('/').next().unwrap_or_default()).is_some();
            Ok(s.nodes
                .iter()
                .filter(|(p, _)| parent(p) == path && !(staging && unfinished(p)))
                .map(|(p, n)| Self::entry(p, n, listed))
                .map(|e| Entry { mode: e.mode.filter(|_| !s.no_modes), ..e })
                .collect())
        })
    }
    fn stat<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Entry>> {
        Box::pin(async move {
            let path = clean(path);
            if path == "/" {
                return Ok(Self::entry("/", &Node::folder(), None));
            }
            let hold = {
                let mut s = self.state();
                if s.finished.is_empty() { None } else { s.stat_hold.take() }
            };
            if let Some((started, release)) = hold {
                started.notify_one();
                release.notified().await;
            }
            let mut s = self.state();
            if s.stats_fail && !s.finished.is_empty() {
                return Err(Error::Connect("the connection was lost".into()));
            }
            let listed = s.listed_size;
            let real = s.resolve(&path).ok_or_else(|| Self::missing(&path))?;
            let grow = s.unsteady > 0;
            s.unsteady = s.unsteady.saturating_sub(1);
            let no_modes = s.no_modes;
            let node = s.nodes.get_mut(&real).ok_or_else(|| Self::missing(&path))?;
            let mut found = Self::entry(&path, node, listed);
            if no_modes {
                found.mode = None;
            }
            if grow {
                node.data.push(b'+');
            }
            Ok(found)
        })
    }
    fn stat_link<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Entry>> {
        Box::pin(async move {
            let path = clean(path);
            let link = self.state().nodes.get(&path).filter(|n| n.link.is_some()).cloned();
            match link {
                Some(node) => Ok(Self::entry(&path, &node, None)),
                None => self.stat(&path).await,
            }
        })
    }
    fn read_link<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            let to = self.state().nodes.get(&clean(path)).and_then(|n| n.link.clone());
            to.ok_or_else(|| self.unavailable(Capability::SymbolicLinks))
        })
    }
    fn read<'a>(&'a self, path: &'a str, offset: u64, len: usize) -> BoxFuture<'a, Result<Vec<u8>>> {
        Box::pin(async move {
            let delay = {
                let mut s = self.state();
                s.active += 1;
                s.most_active = s.most_active.max(s.active);
                s.delay
            };
            if !delay.is_zero() {
                tokio::time::sleep(delay).await;
            }
            let mut s = self.state();
            s.active -= 1;
            let budget = s.read_budget;
            let real = s.resolve(path).ok_or_else(|| Self::missing(path))?;
            let node = s.nodes.get(&real).ok_or_else(|| Self::missing(path))?;
            if s.endless {
                return Ok(vec![b'x'; len]);
            }
            let from = usize::try_from(offset).unwrap_or(usize::MAX).min(node.data.len());
            let to = from.saturating_add(len).min(node.data.len());
            let found = node.data.get(from..to).unwrap_or_default().to_vec();
            if let Some(budget) = budget {
                if found.len() > budget {
                    return Err(Error::Connect("the connection was lost".into()));
                }
                s.read_budget = Some(budget - found.len());
            }
            // All that was asked for came, so the file stays open for the next piece; the end closes it.
            if found.len() == len && len > 0 {
                s.readers.insert(clean(path));
            } else {
                s.readers.remove(&clean(path));
            }
            Ok(found)
        })
    }
    fn done_reading<'a>(&'a self, path: &'a str) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            self.state().readers.remove(&clean(path));
        })
    }
    fn write<'a>(&'a self, path: &'a str, offset: u64, data: &'a [u8]) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let mut s = self.state();
            let place = clean(path);
            let path = if s.staging { partial_path(&place) } else { place.clone() };
            if let Some(budget) = s.write_budget {
                if data.len() > budget {
                    return Err(Error::Io(std::io::Error::other("the disk is full")));
                }
                s.write_budget = Some(budget - data.len());
            }
            let up = parent(&path);
            if up != "/" && !s.nodes.get(&up).is_some_and(|n| n.folder) {
                return Err(Self::missing(&up));
            }
            if s.staging {
                s.staged.insert(place);
            }
            let node = s.nodes.entry(path).or_insert_with(|| Node::file(&[], 0));
            if offset != node.data.len() as u64 && offset != 0 {
                return Err(Error::Invalid("the write is not where the last one ended".into()));
            }
            if offset == 0 {
                node.data.clear();
            }
            node.data.extend_from_slice(data);
            Ok(())
        })
    }
    fn finish<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let hold = self.state().finish_hold.clone();
            if let Some((started, release)) = hold {
                started.notify_one();
                release.notified().await;
            }
            let mut s = self.state();
            if s.staging {
                let path = clean(path);
                if let Some(mut node) = s.nodes.remove(&partial_path(&path)) {
                    // It keeps the permissions of the one it replaces.
                    if let Some(old) = s.nodes.get(&path) {
                        node.mode = old.mode;
                    }
                    s.nodes.insert(path.clone(), node);
                    s.staged.remove(&path);
                } else if s.staged.contains(&path) {
                    return Err(crate::fs::vanished(&path));
                } else if !s.nodes.contains_key(&path) {
                    return Err(Self::missing(&path));
                }
            }
            s.finished.push(clean(path));
            Ok(())
        })
    }
    fn mkdir<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let hold = self.state().mkdir_hold.clone();
            if let Some((started, release)) = hold {
                started.notify_one();
                release.notified().await;
            }
            let path = clean(path);
            let mut s = self.state();
            if s.no_folders {
                return Err(Error::Denied(path));
            }
            if s.nodes.contains_key(&path) {
                return Err(Error::Invalid(format!("{path} already exists")));
            }
            s.nodes.insert(path, Node::folder());
            Ok(())
        })
    }
    fn rename<'a>(&'a self, from: &'a str, to: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let (from, to) = (clean(from), clean(to));
            let mut s = self.state();
            if !s.nodes.contains_key(&from) {
                return Err(Self::missing(&from));
            }
            let below = format!("{from}/");
            let moved: Vec<String> =
                s.nodes.keys().filter(|p| **p == from || p.starts_with(&below)).cloned().collect();
            for path in moved {
                if let Some(node) = s.nodes.remove(&path) {
                    let rest = path.strip_prefix(&from).unwrap_or_default();
                    s.nodes.insert(format!("{to}{rest}"), node);
                }
            }
            Ok(())
        })
    }
    fn remove<'a>(&'a self, path: &'a str, _is_folder: bool) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let path = clean(path);
            let below = format!("{path}/");
            let mut s = self.state();
            if s.nodes.remove(&path).is_none() {
                return Err(Self::missing(&path));
            }
            s.nodes.retain(|p, _| !p.starts_with(&below));
            Ok(())
        })
    }
    fn chmod<'a>(&'a self, path: &'a str, mode: u32) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let mut s = self.state();
            let real = s.resolve(path).ok_or_else(|| Self::missing(path))?;
            s.nodes.get_mut(&real).ok_or_else(|| Self::missing(path))?.mode = mode;
            Ok(())
        })
    }
    fn set_modified<'a>(&'a self, path: &'a str, seconds: i64) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let mut s = self.state();
            s.nodes.get_mut(&clean(path)).ok_or_else(|| Self::missing(path))?.modified = seconds;
            Ok(())
        })
    }
    fn capabilities(&self) -> Capabilities {
        let s = self.state();
        s.caps.unwrap_or_else(|| {
            let caps = Capabilities::basic().with([
                Capability::Resume,
                Capability::RandomAccess,
                Capability::Permissions,
                Capability::PreserveTimestamps,
            ]);
            let caps = if s.staging { caps.with([Capability::AtomicReplace]) } else { caps };
            let links = s.nodes.values().any(|n| n.link.is_some());
            let caps = if links { caps.with([Capability::SymbolicLinks]) } else { caps };
            if s.space.is_some() { caps.with([Capability::AvailableSpace]) } else { caps }
        })
    }
    fn space<'a>(&'a self, _path: &'a str) -> BoxFuture<'a, Result<Space>> {
        Box::pin(async move {
            // Let go of the lock first: `unavailable` takes it too.
            let known = self.state().space;
            let available = known.ok_or_else(|| self.unavailable(Capability::AvailableSpace))?;
            Ok(Space { total: u64::MAX, available })
        })
    }
    fn copy_within<'a>(&'a self, from: &'a str, to: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            if !self.capabilities().has(Capability::ServerSideCopy) {
                return Err(self.unavailable(Capability::ServerSideCopy));
            }
            let mut s = self.state();
            let node = s
                .nodes
                .get(&clean(from))
                .filter(|n| !n.folder)
                .cloned()
                .ok_or_else(|| Self::missing(from))?;
            if s.nodes.contains_key(&clean(to)) {
                return Err(Error::Invalid(format!("{to} already exists")));
            }
            s.nodes.insert(clean(to), node);
            s.finished.push(clean(to));
            Ok(())
        })
    }
}

/// The certificate [`test_tls_acceptor`] shows, for "localhost".
#[cfg(test)]
const TEST_CERT: &str = "MIIBkjCCATigAwIBAgIUBSyt+y5JBzZ3wFwW9xg5jJUCzLswCgYIKoZIzj0EAwIw\
    FDESMBAGA1UEAwwJbG9jYWxob3N0MCAXDTI2MTIwMzAwMzgxOFoYDzIxMjYxMTA5\
    MDAzODE4WjAUMRIwEAYDVQQDDAlsb2NhbGhvc3QwWTATBgcqhkjOPQIBBggqhkjO\
    PQMBBwNCAATfjdNtqZFWZvS7N3OReT9aXdCcVf5xURVpxzDZbyeoJMeUVHGIcC0r\
    aaSdVe5lFLKrfwQ0JIK1JHz0eZJnbLApo2YwZDAdBgNVHQ4EFgQUE7yPPfeaK1Qf\
    ZkQGt5WUWvarvOEwHwYDVR0jBBgwFoAUE7yPPfeaK1QfZkQGt5WUWvarvOEwFAYD\
    VR0RBA0wC4IJbG9jYWxob3N0MAwGA1UdEwEB/wQCMAAwCgYIKoZIzj0EAwIDSAAw\
    RQIgJPkBHZ4AulO+5XrWcHWZIzbhBAAqcxzQpNE07gW19icCIQDJfWWUkd6uAB/Q\
    ZtMIR/A04l0/UCiH/3zS0+bjaR32Sg==";

/// That certificate as it travels (DER).
#[cfg(test)]
pub(crate) fn test_certificate() -> Vec<u8> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.decode(TEST_CERT).unwrap()
}

/// A throwaway TLS identity for "localhost", used only by in-process test servers.
#[cfg(test)]
pub(crate) fn test_tls_acceptor() -> tokio_rustls::TlsAcceptor {
    use base64::Engine;
    use tokio_rustls::rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
    use tokio_rustls::rustls::{ServerConfig, crypto::ring};
    const KEY: &str = "MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgHh49eyn4aD1SD6kX\
        7i6hGNIyHnmawZYzIw2YCU9g+lOhRANCAATfjdNtqZFWZvS7N3OReT9aXdCcVf5x\
        URVpxzDZbyeoJMeUVHGIcC0raaSdVe5lFLKrfwQ0JIK1JHz0eZJnbLAp";
    let decode = |s: &str| base64::engine::general_purpose::STANDARD.decode(s).unwrap();
    let config = ServerConfig::builder_with_provider(std::sync::Arc::new(ring::default_provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(
            vec![CertificateDer::from(test_certificate())],
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(decode(KEY))),
        )
        .unwrap();
    std::sync::Arc::new(config).into()
}

/// TLS that rejects everything except the test server's own certificate, when `trust` says so.
#[cfg(test)]
pub(crate) fn test_tls(trust: bool) -> super::net::Tls {
    super::net::Tls::new(Some(std::sync::Arc::new(move |c| {
        assert_eq!(c.host, "localhost");
        assert_eq!(c.fingerprint.len(), 64);
        trust
    })))
    .unwrap()
}

/// A private folder for one test, removed when dropped.
#[cfg(test)]
pub(crate) struct TempDir(pub std::path::PathBuf);

#[cfg(test)]
impl TempDir {
    pub fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("shellglow-test-{}", crate::model::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    /// The folder as a Shellglow path.
    pub fn path(&self) -> String {
        self.0.to_string_lossy().replace('\\', "/")
    }
}

#[cfg(test)]
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
