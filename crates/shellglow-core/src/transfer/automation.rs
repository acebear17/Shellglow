// SPDX-License-Identifier: GPL-3.0-only
//! What a script may do with files (ADR 0051). A script never gets a connection or a path of its own choosing:
//! the app grants it named places, each below one folder, and it asks for things by name. Everything it starts
//! goes through the queue, so limits, policy, conflicts and the record apply as they do to a person. There is
//! nothing here to remove or rename a file, and nothing about any script language.

use super::ops::info::{list, read_bounded};
use super::policy::Operation;
use super::queue::{
    ConflictPolicy, Direction, FileResult, JobId, JobOptions, JobStatus, TransferQueue, TransferRequest,
};
use super::verify::{Verification, VerifyPolicy, check_copy, sha256_file};
use crate::fs::{Entry, EntryKind, FileSystem, join, parent};
use crate::tools::Cancel;
use crate::{Error, Result};
use std::collections::{BTreeMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// The most a script reads of one file at once.
pub const MAX_READ: u64 = 8 * 1024 * 1024;
/// The most entries of one folder it is given.
pub const MAX_LISTED: usize = 10_000;
/// The most of its transfers that may be going on at once.
pub const MAX_JOBS: usize = 1_000;

/// One place a script may use.
#[derive(Clone)]
pub struct Grant {
    pub place: Arc<dyn FileSystem>,
    /// Everything the script names is below this folder.
    pub folder: String,
    /// Transfers may go there too.
    pub write: bool,
}

/// A file by the name of a granted place and a path below its folder, as `logs/today.txt`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    pub place: String,
    pub path: String,
}

impl Location {
    pub fn new(place: &str, path: &str) -> Self {
        Self { place: place.into(), path: path.into() }
    }
}

/// Choices for a transfer a script starts.
#[derive(Clone, Copy, Debug)]
pub struct StartOptions {
    /// With [`ConflictPolicy::Ask`] a person is asked, never the script.
    pub conflict: ConflictPolicy,
    pub verify: VerifyPolicy,
    pub preserve_dates: bool,
}

impl Default for StartOptions {
    /// Never replaces anything.
    fn default() -> Self {
        Self { conflict: ConflictPolicy::Skip, verify: VerifyPolicy::WhenSupported, preserve_dates: true }
    }
}

/// One script's way to files. It sees and stops only the transfers it started itself.
pub struct Automation {
    queue: TransferQueue,
    grants: BTreeMap<String, Grant>,
    jobs: Mutex<HashSet<JobId>>,
}

/// A path below a granted folder: plain names only, so nothing climbs out of it.
fn below(folder: &str, path: &str) -> Result<String> {
    let mut at = folder.trim_end_matches('/').to_string();
    for name in path.split('/').filter(|n| !n.is_empty() && *n != ".") {
        if name == ".." || name.contains(['\\', '\0']) || (name.contains(':') && cfg!(windows)) {
            return Err(Error::Denied(format!("{path} is not below the folder that was granted")));
        }
        at = join(&at, name);
    }
    Ok(if at.is_empty() { "/".into() } else { at })
}

/// Where `path` really leads or, for one that is not there yet, the nearest folder above it that is, down to
/// `folder`. What is made below that folder later is inside it.
async fn nearest(place: &dyn FileSystem, path: &str, folder: &str) -> Result<String> {
    let mut at = path.to_string();
    loop {
        match place.real_path(&at).await {
            Err(Error::NotFound(_)) if at != folder => {
                // A link that leads nowhere now may lead anywhere later.
                if place.stat_link(&at).await.is_ok() {
                    return Err(Error::Denied(format!("it isn't certain where {at} leads")));
                }
                at = parent(&at);
            }
            other => return other,
        }
    }
}

impl Automation {
    pub fn new(queue: TransferQueue, grants: BTreeMap<String, Grant>) -> Self {
        Self { queue, grants, jobs: Mutex::default() }
    }

    fn jobs(&self) -> MutexGuard<'_, HashSet<JobId>> {
        self.jobs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The grant and the path. A link that leads out of the granted folder is refused, and so is everything below
    /// a granted folder of a place that can't say where its links lead (FTP): the names alone don't show it.
    async fn find(&self, at: &Location) -> Result<(&Grant, String)> {
        let grant = self
            .grants
            .get(&at.place)
            .ok_or_else(|| Error::Denied(format!("{} was not granted to this script", at.place)))?;
        let path = below(&grant.folder, &at.path)?;
        // With the whole place granted, there is nothing outside.
        if !grant.folder.trim_end_matches('/').is_empty() {
            let unsure = |e| match e {
                Error::Unsupported(_) => Error::Denied(format!(
                    "{} can't say where its links lead, so nothing keeps a script below one folder of it",
                    at.place
                )),
                e => e,
            };
            let root = grant.place.real_path(&grant.folder).await.map_err(unsure)?;
            let real =
                nearest(grant.place.as_ref(), &path, &below(&grant.folder, "")?).await.map_err(unsure)?;
            let root = root.trim_end_matches('/');
            if real.trim_end_matches('/') != root && !real.starts_with(&format!("{root}/")) {
                return Err(Error::Denied(format!("{} leads out of the folder that was granted", at.path)));
            }
        }
        Ok((grant, path))
    }

    /// Reading a server's file is a download, whoever does it.
    fn may_read(&self, grant: &Grant) -> Result<()> {
        if !grant.place.is_this_computer() {
            self.queue.policy().check(Operation::Transfer(Direction::Download))?;
        }
        Ok(())
    }

    /// The names of the granted places.
    pub fn places(&self) -> Vec<String> {
        self.grants.keys().cloned().collect()
    }

    pub async fn metadata(&self, at: &Location) -> Result<Entry> {
        let (grant, path) = self.find(at).await?;
        grant.place.stat(&path).await
    }

    /// What is in a folder. A folder with more than [`MAX_LISTED`] entries is refused, never cut short.
    pub async fn list(&self, at: &Location) -> Result<Vec<Entry>> {
        let (grant, path) = self.find(at).await?;
        let found = list(grant.place.as_ref(), &path, true).await?;
        if found.len() > MAX_LISTED {
            return Err(Error::Invalid(format!("{} holds more than {MAX_LISTED} entries", at.path)));
        }
        Ok(found)
    }

    /// The whole of a small file: at most `max` bytes, and never more than [`MAX_READ`].
    pub async fn read(&self, at: &Location, max: u64) -> Result<Vec<u8>> {
        let (grant, path) = self.find(at).await?;
        self.may_read(grant)?;
        read_bounded(grant.place.as_ref(), &path, max.min(MAX_READ)).await
    }

    /// Starts copying a file or folder. Refused at once when policy does not allow it, rather than left waiting
    /// for a change nobody may make.
    pub async fn start(&self, from: &Location, to: &Location, options: StartOptions) -> Result<JobId> {
        let (source, from_path) = self.find(from).await?;
        let (target, to_path) = self.find(to).await?;
        if !target.write {
            return Err(Error::Denied(format!("{} was granted for reading only", to.place)));
        }
        if to_path == below(&target.folder, "")? {
            return Err(Error::Invalid("a transfer needs a name below the folder that was granted".into()));
        }
        let way = super::policy::direction(source.place.as_ref(), target.place.as_ref());
        self.queue.policy().check(Operation::Transfer(way))?;
        let request = TransferRequest {
            from: source.place.clone(),
            from_path,
            to: target.place.clone(),
            to_path,
            policy: options.conflict,
            preserve_dates: options.preserve_dates,
        };
        // What is in the folder may lead out of it, and is only found once the job runs: no link is copied.
        let options = JobOptions { verify: options.verify, copy_links: false, ..JobOptions::default() };
        // Held from the count until the new one is in, or calls made together would all find room for one more.
        let mut jobs = self.jobs();
        let going =
            jobs.iter().filter(|id| self.queue.status(**id).is_ok_and(|s| !s.state.is_over())).count();
        if going >= MAX_JOBS {
            return Err(Error::Invalid(format!("a script may have {MAX_JOBS} transfers going on at once")));
        }
        let id = self.queue.add_with(request, options);
        jobs.insert(id);
        Ok(id)
    }

    fn own(&self, id: JobId) -> Result<JobId> {
        if self.jobs().contains(&id) { Ok(id) } else { Err(Error::NotFound(format!("transfer {id}"))) }
    }

    pub fn status(&self, id: JobId) -> Result<JobStatus> {
        self.queue.status(self.own(id)?)
    }

    /// Waits until a transfer is over.
    pub async fn wait(&self, id: JobId) -> Result<JobStatus> {
        let mut events = self.queue.subscribe();
        loop {
            let status = self.status(id)?;
            if status.state.is_over() {
                return Ok(status);
            }
            // Events can be missed by a slow listener, so it is looked at now and then whatever comes.
            let _ = tokio::time::timeout(std::time::Duration::from_secs(1), events.recv()).await;
        }
    }

    pub fn cancel(&self, id: JobId) -> Result<()> {
        self.queue.cancel(self.own(id)?)
    }

    pub fn results(&self, id: JobId) -> Result<Vec<FileResult>> {
        self.queue.results(self.own(id)?)
    }

    /// Reads both files and compares their SHA-256.
    pub async fn verify(&self, one: &Location, other: &Location, cancel: &Cancel) -> Result<Verification> {
        let (a, a_path) = self.find(one).await?;
        let (b, b_path) = self.find(other).await?;
        self.may_read(a)?;
        self.may_read(b)?;
        let entry = a.place.stat(&a_path).await?;
        if entry.kind == EntryKind::Folder {
            return Err(Error::Invalid(format!("{} is a folder", one.path)));
        }
        let expected = sha256_file(a.place.as_ref(), &a_path, cancel).await?;
        check_copy(b.place.as_ref(), &b_path, Some(expected), entry.size, VerifyPolicy::Always, cancel).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transfer::policy::TransferPolicy;
    use crate::transfer::queue::JobState;
    use crate::transfer::testing::MemFs;
    use tokio::runtime::Handle;

    fn script() -> (Arc<MemFs>, Arc<MemFs>, TransferQueue, Automation) {
        let (a, b) = (Arc::new(MemFs::new("a")), Arc::new(MemFs::new("b")));
        a.put("/in/logs/one", b"hello", 1);
        a.put("/secret", b"no", 1);
        b.put("/out/there", b"old", 1);
        let queue = TransferQueue::new(2, Handle::current());
        let grant = |place: &Arc<MemFs>, folder: &str, write| Grant {
            place: place.clone() as Arc<dyn FileSystem>,
            folder: folder.into(),
            write,
        };
        let grants = BTreeMap::from([
            ("in".to_string(), grant(&a, "/in", false)),
            ("out".to_string(), grant(&b, "/out", true)),
        ]);
        let automation = Automation::new(queue.clone(), grants);
        (a, b, queue, automation)
    }

    #[tokio::test]
    async fn a_script_copies_and_checks_below_what_it_was_granted() {
        let (_, b, _, s) = script();
        assert_eq!(s.places(), ["in", "out"]);
        let (from, to) = (Location::new("in", "logs"), Location::new("out", "logs"));
        assert_eq!(s.list(&from).await.unwrap().len(), 1);
        let id = s.start(&from, &to, StartOptions::default()).await.unwrap();
        assert_eq!(s.wait(id).await.unwrap().state, JobState::Completed);
        assert_eq!(b.get("/out/logs/one").unwrap(), b"hello");
        assert_eq!(s.results(id).unwrap().len(), 1);
        let one = |place| Location::new(place, "logs/one");
        assert_eq!(s.read(&one("out"), 100).await.unwrap(), b"hello");
        assert!(s.read(&one("out"), 2).await.is_err(), "refused, not cut short");
        let same = s.verify(&one("in"), &one("out"), &Cancel::new()).await.unwrap();
        assert!(same.satisfies(VerifyPolicy::Always));
    }

    #[tokio::test]
    async fn a_link_leads_it_nowhere_else_and_where_links_cant_be_told_it_gets_nothing() {
        let (a, b, _, s) = script();
        a.link("/in/out", "/");
        a.link("/in/inside", "/in/logs");
        b.link("/out/gone", "/elsewhere");
        for path in ["out", "out/secret", "out/not/there"] {
            assert!(matches!(s.metadata(&Location::new("in", path)).await, Err(Error::Denied(_))), "{path}");
        }
        assert_eq!(s.read(&Location::new("in", "inside/one"), 10).await.unwrap(), b"hello");
        let one = Location::new("in", "logs/one");
        let lost = s.start(&one, &Location::new("out", "gone"), StartOptions::default()).await;
        assert!(matches!(lost, Err(Error::Denied(_))), "a link that leads nowhere yet: {lost:?}");
        // A folder that has to be made first is below the grant all the same.
        let (logs, deep) = (Location::new("in", "logs"), Location::new("out", "new"));
        let id = s.start(&logs, &deep, StartOptions::default()).await.unwrap();
        assert_eq!(s.wait(id).await.unwrap().state, JobState::Completed);
        assert!(s.start(&one, &Location::new("out", "x/y/z"), StartOptions::default()).await.is_ok());
        a.hide_real_paths();
        assert!(matches!(s.metadata(&one).await, Err(Error::Denied(_))));
    }

    #[tokio::test]
    async fn a_copied_folder_brings_nothing_its_links_lead_to() {
        let (a, b, queue, s) = script();
        a.link("/in/logs/out", "/secret");
        let (from, to) = (Location::new("in", "logs"), Location::new("out", "logs"));
        let id = s.start(&from, &to, StartOptions::default()).await.unwrap();
        let state = s.wait(id).await.unwrap().state;
        assert!(state.is_over() && state != JobState::Completed, "what was left out is told: {state:?}");
        assert_eq!((b.get("/out/logs/one").unwrap(), b.get("/out/logs/out")), (b"hello".to_vec(), None));
        // A person's own copy takes the file the link leads to.
        let id = queue.add(TransferRequest {
            from: a,
            from_path: "/in/logs".into(),
            to: b.clone(),
            to_path: "/out/mine".into(),
            policy: ConflictPolicy::Ask,
            preserve_dates: false,
        });
        while !queue.status(id).unwrap().state.is_over() {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        assert_eq!(b.get("/out/mine/out").unwrap(), b"no");
    }

    #[tokio::test]
    async fn this_computers_folders_can_be_granted_and_hold_it_too() {
        let dir = crate::transfer::testing::TempDir::new();
        std::fs::create_dir(dir.0.join("in")).unwrap();
        std::fs::write(dir.0.join("in/a"), b"1").unwrap();
        std::fs::write(dir.0.join("secret"), b"no").unwrap();
        let place: Arc<dyn FileSystem> = Arc::new(crate::transfer::local::LocalFs::new());
        let grant = Grant { place, folder: join(&dir.path(), "in"), write: true };
        let queue = TransferQueue::new(2, Handle::current());
        let s = Automation::new(queue, BTreeMap::from([("here".to_string(), grant)]));
        let at = |path| Location::new("here", path);
        assert_eq!(s.read(&at("a"), 10).await.unwrap(), b"1");
        let id = s.start(&at("a"), &at("b"), StartOptions::default()).await.unwrap();
        assert_eq!(s.wait(id).await.unwrap().state, JobState::Completed);
        assert_eq!(std::fs::read(dir.0.join("in/b")).unwrap(), b"1");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.0.join("secret"), dir.0.join("in/link")).unwrap();
            assert!(matches!(s.read(&at("link"), 10).await, Err(Error::Denied(_))));
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn transfers_started_together_stay_within_the_most() {
        let (a, _, queue, s) = script();
        a.set_delay(std::time::Duration::from_secs(600));
        let s = Arc::new(s);
        let starting: Vec<_> = (0..MAX_JOBS + 20)
            .map(|i| {
                let s = s.clone();
                tokio::spawn(async move {
                    let (from, to) = (Location::new("in", "logs/one"), Location::new("out", &format!("{i}")));
                    s.start(&from, &to, StartOptions::default()).await.is_ok()
                })
            })
            .collect();
        let mut started = 0;
        for one in starting {
            started += usize::from(one.await.unwrap());
        }
        assert_eq!(started, MAX_JOBS);
        for id in s.jobs().iter() {
            queue.cancel(*id).unwrap();
        }
    }

    #[tokio::test]
    async fn it_gets_nowhere_else() {
        let (_, b, queue, s) = script();
        for path in ["../secret", "logs/../../secret", "a\\..\\b"] {
            assert!(matches!(s.metadata(&Location::new("in", path)).await, Err(Error::Denied(_))), "{path}");
        }
        assert!(matches!(s.metadata(&Location::new("other", "x")).await, Err(Error::Denied(_))));
        let (inside, outside) = (Location::new("in", "logs/one"), Location::new("out", "there"));
        let back = s.start(&outside, &inside, StartOptions::default()).await;
        assert!(matches!(back, Err(Error::Denied(_))), "granted for reading only");
        // What is there stays unless the script says otherwise.
        let id = s.start(&inside, &outside, StartOptions::default()).await.unwrap();
        assert_eq!(s.wait(id).await.unwrap().state, JobState::Skipped);
        assert_eq!(b.get("/out/there").unwrap(), b"old");
        // Another's transfer is neither seen nor stopped.
        let theirs = queue.add(TransferRequest {
            from: b.clone(),
            from_path: "/out/there".into(),
            to: b.clone(),
            to_path: "/out/copy".into(),
            policy: ConflictPolicy::Ask,
            preserve_dates: true,
        });
        assert!(s.status(theirs).is_err() && s.cancel(theirs).is_err());
        queue.set_policy(TransferPolicy { allow_download: false, ..TransferPolicy::default() });
        assert!(matches!(s.read(&inside, 10).await, Err(Error::Denied(_))));
        assert!(matches!(s.start(&inside, &outside, StartOptions::default()).await, Err(Error::Denied(_))));
    }
}
