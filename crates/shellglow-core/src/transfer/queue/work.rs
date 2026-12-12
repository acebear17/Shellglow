// SPDX-License-Identifier: GPL-3.0-only
//! How a job is carried out: plan it, settle conflicts, copy the bytes.

use super::{
    CHUNK, Conflict, ConflictPolicy, Control, Inner, Item, Job, JobState, Outcome, Target, TransferEvent,
    across, lock,
};
use crate::fs::{Entry, EntryKind, FileSystem, join, parent};
use crate::transfer::local::{partial_path, unfinished_name};
use crate::{Error, Result};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::{OwnedSemaphorePermit, mpsc, oneshot};
use tokio::task::JoinSet;

const MAX_ITEMS: usize = 1_000_000;
const MAX_DEPTH: usize = 128;

/// Runs a job from where it is to its end.
pub(super) async fn run(inner: Arc<Inner>, job: Arc<Job>) {
    let result = carry_out(&inner, &job).await;
    {
        let mut d = job.data();
        d.waiting = false;
        d.answer = None;
        d.question = None;
        let failed = |o: &Outcome| matches!(o, Outcome::Failed(_));
        let state = match result {
            Err(Error::Cancelled) => JobState::Cancelled,
            Err(e) => {
                d.problems.push((job.request.from_path.clone(), e.to_string()));
                JobState::Failed
            }
            Ok(()) if !d.problems.is_empty() || d.items.iter().any(|i| failed(&i.outcome)) => {
                JobState::Failed
            }
            Ok(()) if !d.items.is_empty() && d.items.iter().all(|i| i.outcome == Outcome::Skipped) => {
                JobState::Skipped
            }
            Ok(()) => JobState::Done,
        };
        d.over = Some(state);
    }
    inner.tell(&job, true);
}

async fn carry_out(inner: &Arc<Inner>, job: &Arc<Job>) -> Result<()> {
    let slot = slot(inner, job).await?;
    let planned = {
        let mut d = job.data();
        d.started = true;
        d.planned
    };
    inner.tell(job, true);
    if !planned {
        tokio::select! {
            result = plan(inner, job) => result?,
            () = cancelled(job) => return Err(Error::Cancelled),
        }
    }
    drop(slot);
    let mut workers = JoinSet::new();
    let many = inner.parallel.load(Ordering::SeqCst).min(job.data().items.len());
    for _ in 0..many {
        workers.spawn(work(inner.clone(), job.clone()));
    }
    // Each worker ends by itself, so none is stopped while it tidies up.
    let mut result = Ok(());
    while let Some(done) = workers.join_next().await {
        let done = done.map_err(|e| Error::Protocol(e.to_string())).and_then(|r| r);
        result = result.and(done);
    }
    result
}

/// Copies files until none is left.
async fn work(inner: Arc<Inner>, job: Arc<Job>) -> Result<()> {
    loop {
        let index = job.next.fetch_add(1, Ordering::SeqCst);
        let waiting = match job.data().items.get(index) {
            None => return Ok(()),
            Some(item) => item.outcome == Outcome::Waiting,
        };
        if !waiting {
            continue;
        }
        let finishing = AtomicBool::new(false);
        let result = {
            let copying = copy(&inner, &job, index, &finishing);
            tokio::pin!(copying);
            tokio::select! {
                result = &mut copying => result,
                // Cancelled while the file is being put in place: that goes on to its end, so the old file is
                // never left aside and nothing is tidied away from under it.
                () = cancelled(&job) => match finishing.load(Ordering::SeqCst) {
                    true => copying.await,
                    false => Err(Error::Cancelled),
                },
            }
        };
        if matches!(result, Err(Error::Cancelled)) {
            clean_up(&inner, &job, index).await;
            return Err(Error::Cancelled);
        }
        {
            let mut d = job.data();
            let Some(item) = d.items.get_mut(index) else { return Ok(()) };
            let size = item.source.size;
            let counted = item.counted;
            item.claim = None;
            item.outcome = match result {
                Ok(true) => Outcome::Copied,
                Ok(false) => Outcome::Skipped,
                Err(e) => Outcome::Failed(e.to_string()),
            };
            match item.outcome {
                // The real size can differ from the listed one.
                Outcome::Copied => d.total_bytes = d.total_bytes.saturating_add(counted).saturating_sub(size),
                Outcome::Skipped => d.total_bytes = d.total_bytes.saturating_sub(size),
                _ => {
                    item.counted = 0;
                    d.bytes = d.bytes.saturating_sub(counted);
                }
            }
        }
        inner.tell(&job, false);
    }
}

/// Removes what an item left half-written, and forgets it. Only while this process holds the file: one a failed
/// job let go may be someone else's by now, and then it is left alone.
pub(super) async fn clean_up(inner: &Inner, job: &Job, index: usize) {
    let (target, held) = {
        let mut d = job.data();
        let Some(item) = d.items.get_mut(index) else { return };
        let counted = std::mem::take(&mut item.counted);
        let target = item.target.take();
        let held = item.claim.take();
        d.bytes = d.bytes.saturating_sub(counted);
        (target, held)
    };
    let to = &job.request.to;
    if let Some(target) = target {
        let held = held.or_else(|| claim(inner, to.as_ref(), &target.path));
        if held.is_some() {
            let _ = to.remove(&partial_path(&target.path), false).await;
            if !target.existed {
                let _ = to.remove(&target.path, false).await;
            }
        }
        // Only now may another job write there.
        drop(held);
    }
}

async fn cancelled(job: &Job) {
    let mut control = job.control.subscribe();
    if control.wait_for(|c| *c == Control::Cancel).await.is_err() {
        std::future::pending::<()>().await;
    }
}

/// Waits until the job may run and there is room for one more.
async fn slot(inner: &Inner, job: &Job) -> Result<OwnedSemaphorePermit> {
    let mut control = job.control.subscribe();
    loop {
        let now = *control.borrow_and_update();
        match now {
            Control::Cancel => return Err(Error::Cancelled),
            Control::Pause => {
                control.changed().await.map_err(|_| Error::Cancelled)?;
                continue;
            }
            Control::Run => {}
        }
        tokio::select! {
            permit = inner.slots.clone().acquire_owned() => return permit.map_err(|_| Error::Cancelled),
            _ = control.changed() => {}
        }
    }
}

/// Both ends are the same place: the same file system, or this computer twice.
fn same_place(job: &Job) -> bool {
    let (from, to) = (&job.request.from, &job.request.to);
    Arc::ptr_eq(from, to) || (from.is_this_computer() && to.is_this_computer())
}

/// A file one job is writing. Another job may not write it at the same time; it is let go when dropped.
pub(crate) struct Claim {
    busy: Arc<Mutex<HashSet<(String, String)>>>,
    /// One for each name the place goes by.
    keys: Vec<(String, String)>,
    /// The same against other processes, where that can be done.
    across: Vec<across::Held>,
}

impl Drop for Claim {
    fn drop(&mut self) {
        // Before the file is free here, so the next writer in this process never finds it still locked.
        self.across.clear();
        let mut busy = lock(&self.busy);
        for key in &self.keys {
            busy.remove(key);
        }
    }
}

fn claim(inner: &Inner, fs: &dyn FileSystem, path: &str) -> Option<Claim> {
    let path = if fs.ignores_case() { path.to_lowercase() } else { path.to_string() };
    // Every name the place goes by holds the file, so one reached two ways, or by a key that was replaced
    // meanwhile, is still one place.
    let mut keys: Vec<(String, String)> = Vec::new();
    for name in std::iter::once(fs.identity()).chain(fs.other_identities()) {
        if !keys.iter().any(|(n, _)| *n == name) {
            keys.push((name, path.clone()));
        }
    }
    let taken = |keys: &[(String, String)]| {
        let mut busy = lock(&inner.busy);
        for key in keys {
            busy.remove(key);
        }
    };
    {
        let mut busy = lock(&inner.busy);
        if keys.iter().any(|k| busy.contains(k)) {
            return None;
        }
        busy.extend(keys.iter().cloned());
    }
    let mut across = Vec::new();
    if let Some(folder) = inner.claims.get() {
        for (name, path) in &keys {
            match across::hold(folder, name, path) {
                Ok(held) => across.extend(held),
                Err(across::Elsewhere) => {
                    // Let go in this order, so what was taken here is free before it is looked for again.
                    across.clear();
                    taken(&keys);
                    return None;
                }
            }
        }
    }
    Some(Claim { busy: inner.busy.clone(), keys, across })
}

pub(super) fn keep(inner: &Inner, fs: &dyn FileSystem, path: &str) -> Result<Claim> {
    claim(inner, fs, path).ok_or_else(|| busy(path))
}

fn busy(path: &str) -> Error {
    Error::Invalid(format!("another transfer is writing to {path}"))
}

/// A name a server sent must be one plain name: anything else could write outside the chosen folder.
fn is_plain(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\0'])
}

async fn find(fs: &dyn FileSystem, path: &str) -> Result<Option<Entry>> {
    match fs.stat(path).await {
        Ok(e) => Ok(Some(e)),
        Err(Error::NotFound(_)) => Ok(None),
        Err(e) => Err(e),
    }
}

/// A folder to copy: where it is, where it goes, and the folder it is in (an index into the list).
struct Folder {
    from: String,
    to: String,
    above: Option<usize>,
    listed: bool,
}

/// Lists everything to copy, then makes the folders. Nothing is made before everything is listed, so a copy
/// can never find its own new folders and go on copying them.
async fn plan(inner: &Inner, job: &Job) -> Result<()> {
    let r = &job.request;
    let (from_root, to_root) = (r.from_path.trim_end_matches('/'), r.to_path.trim_end_matches('/'));
    let to_name = to_root.rsplit('/').next().unwrap_or_default();
    if (!is_plain(to_name) || unfinished_name(to_name).is_some()) && !to_root.is_empty() {
        return Err(Error::Invalid("that name isn't allowed".into()));
    }
    let root = r.from.stat(&r.from_path).await?;
    let new = |from: String, to: String, source: Entry, fresh: bool| Item {
        from,
        to,
        source,
        outcome: Outcome::Waiting,
        fresh,
        target: None,
        counted: 0,
        claim: None,
    };
    let mut items = Vec::new();
    let mut problems: Vec<(String, String)> = Vec::new();
    if root.kind != EntryKind::Folder {
        items.push(new(r.from_path.clone(), r.to_path.clone(), root, false));
    } else {
        if same_place(job) && format!("{to_root}/").starts_with(&format!("{from_root}/")) {
            return Err(Error::Invalid("a folder cannot be copied into itself".into()));
        }
        let mut folders =
            vec![Folder { from: r.from_path.clone(), to: r.to_path.clone(), above: None, listed: false }];
        // Files found: the folder they are in, where they are and go, and what they are.
        let mut found: Vec<(usize, String, String, Entry)> = Vec::new();
        let mut todo = vec![(0, 0)];
        let mut size = 0u64;
        while let Some((at, depth)) = todo.pop() {
            let Some(folder) = folders.get(at) else { continue };
            let (from, to) = (folder.from.clone(), folder.to.clone());
            let mut list = match r.from.list(&from).await {
                Ok(list) => list,
                Err(e) if depth == 0 => return Err(e),
                Err(e) => {
                    problems.push((from, e.to_string()));
                    continue;
                }
            };
            if let Some(folder) = folders.get_mut(at) {
                folder.listed = true;
            }
            list.sort_by(|a, b| a.name.cmp(&b.name));
            for mut e in list {
                if !is_plain(&e.name) {
                    problems.push((from.clone(), format!("{:?} is not an allowed name", e.name)));
                    continue;
                }
                if unfinished_name(&e.name).is_some() {
                    // Shaped like a file still being written here: copying it would be taken for one.
                    let at = join(&from, &e.name);
                    problems.push((at, "left out: the name is the one an unfinished file has".into()));
                    continue;
                }
                let (from, to) = (join(&from, &e.name), join(&to, &e.name));
                if e.kind == EntryKind::Link {
                    // Links to files are copied as files. Links to folders could go in circles.
                    match r.from.stat(&from).await {
                        Ok(real) if real.kind == EntryKind::Folder => continue,
                        Ok(real) => e = Entry { name: e.name, ..real },
                        Err(error) => {
                            problems.push((from, error.to_string()));
                            continue;
                        }
                    }
                }
                if e.kind != EntryKind::Folder {
                    size = size.saturating_add(e.size);
                    found.push((at, from, to, e));
                } else if depth >= MAX_DEPTH {
                    problems.push((from, "the folders go too deep".into()));
                } else {
                    folders.push(Folder { from, to, above: Some(at), listed: false });
                    todo.push((folders.len() - 1, depth + 1));
                }
                if found.len().saturating_add(folders.len()) > MAX_ITEMS {
                    return Err(Error::Invalid("there are too many files for one transfer".into()));
                }
            }
            job.data().total_bytes = size;
            inner.tell(job, false);
        }
        // A folder comes after the one it is in, so that one is settled first. `None` is a folder that
        // could not be read or made: what is inside it is left out.
        let mut fresh: Vec<Option<bool>> = Vec::with_capacity(folders.len());
        for (n, folder) in folders.iter().enumerate() {
            let above = folder.above.map(|a| fresh.get(a).copied().flatten());
            let made = match above {
                _ if !folder.listed => None,
                Some(None) => None,
                // Inside a folder this job made, nothing can be in the way.
                Some(Some(true)) => Some(r.to.mkdir(&folder.to).await.map(|()| true)),
                _ => Some(match find(r.to.as_ref(), &folder.to).await {
                    Ok(Some(e)) if e.kind == EntryKind::File => {
                        Err(Error::Invalid(format!("{} is a file, not a folder", folder.to)))
                    }
                    Ok(Some(_)) => Ok(false),
                    Ok(None) => r.to.mkdir(&folder.to).await.map(|()| true),
                    Err(e) => Err(e),
                }),
            };
            fresh.push(match made {
                None => None,
                Some(Ok(new)) => Some(new),
                Some(Err(e)) if n == 0 => return Err(e),
                Some(Err(e)) => {
                    problems.push((folder.from.clone(), e.to_string()));
                    None
                }
            });
        }
        for (at, from, to, e) in found {
            if let Some(Some(made)) = fresh.get(at) {
                items.push(new(from, to, e, *made));
            }
        }
    }
    if r.to.ignores_case() {
        // Two files that become one there would end up mixed.
        let mut seen = std::collections::HashSet::new();
        for item in &mut items {
            if !seen.insert(item.to.to_lowercase()) {
                item.outcome = Outcome::Failed("another file's name differs only in capital letters".into());
            }
        }
    }
    let mut d = job.data();
    // On a second look, files that are done stay done.
    let mut before: HashMap<String, Item> = d.items.drain(..).map(|i| (i.from.clone(), i)).collect();
    for item in &mut items {
        if let Some(old) = before.remove(&item.from).filter(|_| item.outcome == Outcome::Waiting) {
            item.outcome = old.outcome;
            item.target = old.target;
            item.counted = old.counted;
        }
    }
    d.total_bytes = items
        .iter()
        .filter(|i| i.outcome != Outcome::Skipped)
        .map(|i| i.source.size)
        .fold(0u64, u64::saturating_add);
    d.items = items;
    d.problems = problems;
    d.planned = true;
    Ok(())
}

/// Where and from which byte a file is written.
struct Start {
    to: String,
    offset: u64,
    existed: bool,
    claim: Claim,
}

/// Copies one file; false when it was skipped.
async fn copy(inner: &Arc<Inner>, job: &Arc<Job>, index: usize, finishing: &AtomicBool) -> Result<bool> {
    let Some(Start { to, offset, existed, claim }) = decide(inner, job, index).await? else {
        return Ok(false);
    };
    let r = &job.request;
    let (from, source) = {
        let mut d = job.data();
        let Some(item) = d.items.get_mut(index) else { return Ok(false) };
        item.target = Some(Target { path: to.clone(), existed, written: offset > 0 });
        item.claim = Some(claim);
        item.counted = offset;
        let found = (item.from.clone(), item.source.clone());
        d.bytes = d.bytes.saturating_add(offset);
        found
    };
    let mut at = offset;
    let mut restarted = false;
    loop {
        let slot = slot(inner, job).await?;
        job.data().current = from.clone();
        match pump(inner, job, index, &from, &to, at).await {
            Ok((end, true)) => {
                if end == 0 {
                    r.to.write(&to, 0, &[]).await?;
                }
                break;
            }
            // Paused: make room for others and wait.
            Ok((end, false)) => at = end,
            Err(Error::Unsupported(_)) if at > 0 && !restarted => {
                // This place cannot continue files, so start over.
                restarted = true;
                at = 0;
                let mut d = job.data();
                let counted = d.items.get_mut(index).map_or(0, |i| std::mem::take(&mut i.counted));
                d.bytes = d.bytes.saturating_sub(counted);
            }
            Err(e) => return Err(e),
        }
        drop(slot);
    }
    finishing.store(true, Ordering::SeqCst);
    if existed {
        r.to.finish(&to).await?;
    } else {
        // A private file ends as private as where it came from.
        r.to.finish_new(&to, source.mode.map(|m| m & 0o777)).await?;
    }
    if r.to.is_this_computer()
        && !r.from.is_this_computer()
        && let Ok(Some(path)) = crate::transfer::local::native(&to)
    {
        // Before the date is set, which writing the mark could change.
        crate::transfer::local::mark_from_elsewhere(path).await;
    }
    if r.preserve_dates
        && let Some(modified) = source.modified
    {
        // Not every place can set dates, and the file itself is fine without.
        let _ = r.to.set_modified(&to, modified).await;
    }
    Ok(true)
}

/// Moves bytes, reading ahead while writing. Returns the place reached and whether that was the end.
async fn pump(
    inner: &Inner,
    job: &Job,
    index: usize,
    from: &str,
    to: &str,
    start: u64,
) -> Result<(u64, bool)> {
    let r = &job.request;
    let (tx, mut rx) = mpsc::channel::<Vec<u8>>(4);
    let control = job.control.subscribe();
    let reader = async move {
        let mut at = start;
        loop {
            if *control.borrow() != Control::Run {
                return Ok::<_, Error>(false);
            }
            let data = r.from.read(from, at, CHUNK).await?;
            if data.is_empty() {
                return Ok(true);
            }
            at = at.saturating_add(data.len() as u64);
            if tx.send(data).await.is_err() {
                return Ok(false);
            }
        }
    };
    let writer = async {
        let mut at = start;
        while let Some(data) = rx.recv().await {
            r.to.write(to, at, &data).await?;
            let len = data.len() as u64;
            at = at.saturating_add(len);
            {
                let mut d = job.data();
                d.bytes = d.bytes.saturating_add(len);
                d.moved = d.moved.saturating_add(len);
                if let Some(item) = d.items.get_mut(index) {
                    item.counted = item.counted.saturating_add(len);
                    if let Some(target) = &mut item.target {
                        target.written = true;
                    }
                }
            }
            inner.tell(job, false);
        }
        Ok(at)
    };
    let (ended, at) = tokio::try_join!(reader, writer)?;
    Ok((at, ended))
}

/// Settles what to do with a file that may already be there; `None` is to skip it.
async fn decide(inner: &Inner, job: &Job, index: usize) -> Result<Option<Start>> {
    let r = &job.request;
    let (from, to, source, fresh, earlier) = {
        let d = job.data();
        let Some(i) = d.items.get(index) else { return Ok(None) };
        (i.from.clone(), i.to.clone(), i.source.clone(), i.fresh, i.target.clone())
    };
    // Two jobs writing one file at once would mix their contents.
    let start = |to: String, offset: u64, existed: bool| match claim(inner, r.to.as_ref(), &to) {
        Some(claim) => Ok(Some(Start { to, offset, existed, claim })),
        None => Err(busy(&to)),
    };
    if let Some(target) = earlier {
        // Tried before. The file is held first, so what is there is looked at only once nobody else can be
        // writing it: the job let it go when it failed, and someone else may have written there since.
        let path = target.path.clone();
        let Some(claim) = claim(inner, r.to.as_ref(), &path) else {
            // Held by someone else now: what was left there is no longer this job's to clean up.
            if let Some(item) = job.data().items.get_mut(index) {
                item.target = None;
            }
            return Err(busy(&path));
        };
        // Continue there if the source is still the same file, and what is there is still its beginning.
        let now = r.from.stat(&from).await?;
        let same = target.written && now.size == source.size && now.modified == source.modified;
        let existing = find(r.to.as_ref(), &path).await?;
        let offset = if same { resume_offset(job, &path, existing.as_ref(), source.size).await } else { 0 };
        let offset = if offset > 0 && continues(job, &from, &path, offset).await { offset } else { 0 };
        return Ok(Some(Start { to: path, offset, existed: target.existed, claim }));
    }
    let existing = if fresh { None } else { find(r.to.as_ref(), &to).await? };
    let standing = job.data().standing.unwrap_or(r.policy);
    let Some(existing) = existing else {
        let resume = standing == ConflictPolicy::Resume && !fresh;
        let offset = if resume { resume_offset(job, &to, None, source.size).await } else { 0 };
        return start(to, offset, false);
    };
    if existing.kind == EntryKind::Folder {
        return Err(Error::Invalid(format!("{to} is a folder, not a file")));
    }
    let policy = match standing {
        ConflictPolicy::Ask => ask(inner, job, &from, &to, &source, &existing).await?,
        policy => policy,
    };
    let itself = same_place(job) && from == to;
    match policy {
        ConflictPolicy::Ask | ConflictPolicy::Skip => Ok(None),
        ConflictPolicy::Rename => {
            let (to, claim) = free_name(inner, r.to.as_ref(), &to).await?;
            Ok(Some(Start { to, offset: 0, existed: false, claim }))
        }
        _ if itself => Err(Error::Invalid("a file cannot be copied onto itself".into())),
        ConflictPolicy::Overwrite => start(to, 0, true),
        ConflictPolicy::OnlyNewer => match (source.modified, existing.modified) {
            // Some places round dates, so one second does not count.
            (Some(new), Some(old)) if new <= old.saturating_add(1) => Ok(None),
            _ => start(to, 0, true),
        },
        ConflictPolicy::Resume => {
            if existing.size == source.size {
                return Ok(None);
            }
            let offset = resume_offset(job, &to, Some(&existing), source.size).await;
            start(to, offset, true)
        }
    }
}

/// How much of a file is already there: in its unfinished form, or under its own name.
async fn resume_offset(job: &Job, to: &str, existing: Option<&Entry>, size: u64) -> u64 {
    let partial = find(job.request.to.as_ref(), &partial_path(to)).await.ok().flatten();
    let have = partial.as_ref().or(existing).map_or(0, |e| e.size);
    if have <= size { have } else { 0 }
}

/// Whether the bytes just before `offset` at the destination are the source's. Its length alone doesn't say
/// whose bytes they are; where they can't be read, or differ, the file is not continued but written afresh.
async fn continues(job: &Job, from: &str, to: &str, offset: u64) -> bool {
    let r = &job.request;
    let len = usize::try_from(offset).map_or(CHUNK, |o| o.min(CHUNK));
    let at = offset.saturating_sub(len as u64);
    let partial = partial_path(to);
    let there = match find(r.to.as_ref(), &partial).await {
        Ok(Some(_)) => partial.as_str(),
        _ => to,
    };
    let (ours, theirs) =
        tokio::join!(tail(r.from.as_ref(), from, at, len), tail(r.to.as_ref(), there, at, len));
    // The destination is only written from here on: what reading it left open would stay open for good.
    r.to.done_reading(there).await;
    let same = ours.is_some() && ours == theirs;
    if !same {
        // Read again from its start, so nothing is kept for a piece that is never asked for.
        r.from.done_reading(from).await;
    }
    same
}

/// `len` bytes of a file from `at`; `None` when it has fewer or can't be read.
async fn tail(fs: &dyn FileSystem, path: &str, at: u64, len: usize) -> Option<Vec<u8>> {
    let mut found = Vec::with_capacity(len);
    while found.len() < len {
        let more = fs.read(path, at.saturating_add(found.len() as u64), len - found.len()).await.ok()?;
        if more.is_empty() {
            return None;
        }
        found.extend(more);
    }
    found.truncate(len);
    Some(found)
}

async fn ask(
    inner: &Inner,
    job: &Job,
    from: &str,
    to: &str,
    new: &Entry,
    existing: &Entry,
) -> Result<ConflictPolicy> {
    // One question at a time: the answer may be meant for all.
    let _turn = job.asking.lock().await;
    let (tx, rx) = oneshot::channel();
    {
        let mut d = job.data();
        if let Some(policy) = d.standing {
            return Ok(policy);
        }
        d.waiting = true;
        d.answer = Some(tx);
    }
    let question = Conflict {
        job: job.id,
        from: from.into(),
        to: to.into(),
        new: new.clone(),
        existing: existing.clone(),
    };
    // Kept too, for whoever missed the event: a question nobody saw would keep the job waiting for ever.
    job.data().question = Some(question.clone());
    inner.tell(job, true);
    let _ = inner.events.send(TransferEvent::Conflict(question));
    let answer = rx.await.map_err(|_| Error::Cancelled)?;
    {
        let mut d = job.data();
        d.waiting = false;
        d.question = None;
        if answer.for_all {
            // Asking again is never the answer for all.
            let skip = answer.policy == ConflictPolicy::Ask;
            d.standing = Some(if skip { ConflictPolicy::Skip } else { answer.policy });
        }
    }
    inner.tell(job, true);
    Ok(answer.policy)
}

/// `name (1).txt`, or the next number that is free, here and among the files other jobs are writing.
async fn free_name(inner: &Inner, fs: &dyn FileSystem, path: &str) -> Result<(String, Claim)> {
    let folder = parent(path);
    let name = path.rsplit('/').next().unwrap_or_default();
    let (stem, end) = match name.rfind('.') {
        Some(i) if i > 0 => name.split_at(i),
        _ => (name, ""),
    };
    for n in 1..10_000 {
        let candidate = join(&folder, &format!("{stem} ({n}){end}"));
        if find(fs, &candidate).await?.is_none()
            && let Some(claim) = claim(inner, fs, &candidate)
        {
            return Ok((candidate, claim));
        }
    }
    Err(Error::Invalid(format!("there are too many copies of {name}")))
}
