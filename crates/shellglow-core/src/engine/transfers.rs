// SPDX-License-Identifier: GPL-3.0-only
//! The transfer engine inside the app: policy from the settings, the queue's file, its places and its record.

use super::{Core, Event as Tell, Toast};
use crate::access::audit::{Audit, Event, FileSink, NewEntry};
use crate::access::clock::Clock;
use crate::fs::{BoxFuture, FileSystem};
use crate::model::Host;
use crate::settings::Settings;
use crate::transfer::guarded::Guarded;
use crate::transfer::policy::{Operation, TransferPolicy};
use crate::transfer::queue::restore::Report;
use crate::transfer::queue::{
    AuditAction, AuditRecord, Direction, EndpointRef, EndpointResolver, QueueStore, RetryPolicy,
    TransferAudit, TransferQueue,
};
use crate::words::{self, fill};
use crate::{Error, Result};
use std::path::Path;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Weak};

/// How a saved host is named in the queue's file.
const HOST: &str = "host";
const LOCAL: &str = "local";

/// Opens a kept transfer's places again, as a person opening them would.
pub(super) struct Places(pub(super) Weak<Core>);

impl EndpointResolver for Places {
    fn resolve<'a>(&'a self, place: &'a EndpointRef) -> BoxFuture<'a, Result<Arc<dyn FileSystem>>> {
        Box::pin(async move {
            let core = self.0.upgrade().ok_or(Error::Cancelled)?;
            match place.kind.as_str() {
                LOCAL => Ok(core.local_files()),
                HOST => core.files(&place.key).await,
                other => Err(Error::Unsupported(format!("{other} can't be opened again by this version"))),
            }
        })
    }
}

/// The record of transfers, in a file like the assistants' one. Written by a thread of its own, so no transfer
/// waits for the disk.
struct Record(Sender<AuditRecord>);

impl Record {
    fn open(path: &Path, clock: Arc<dyn Clock>) -> Result<Self> {
        let audit = Audit::open(Arc::new(FileSink::open(path)?), clock)?;
        let (tx, rx) = channel::<AuditRecord>();
        std::thread::Builder::new().name("transfer-audit".into()).spawn(move || {
            while let Ok(r) = rx.recv() {
                // A full disk must not stop the transfers; the record says with its numbers that one is missing.
                let _ = audit.record(entry(r));
            }
        })?;
        Ok(Self(tx))
    }
}

impl TransferAudit for Record {
    fn record(&self, record: AuditRecord) {
        let _ = self.0.send(record);
    }
}

fn entry(r: AuditRecord) -> NewEntry {
    let event = match r.action {
        AuditAction::Queued | AuditAction::Restored => Event::Received,
        AuditAction::Started => Event::Allowed,
        AuditAction::Completed | AuditAction::SourceRemoved => Event::Finished,
        AuditAction::Failed => Event::Failed,
        AuditAction::Cancelled => Event::Cancelled,
        AuditAction::Refused => Event::Denied,
    };
    let way = match r.direction {
        Direction::Upload => "transfer.upload",
        Direction::Download => "transfer.download",
        Direction::Between => "transfer.between-servers",
        Direction::Local => "transfer.local",
    };
    let tool = if r.action == AuditAction::SourceRemoved { "transfer.source-removed" } else { way };
    let mut e = NewEntry::new(r.job, event, "Shellglow", tool);
    e.host = Some(if r.direction == Direction::Download { r.from_label.clone() } else { r.to_label.clone() });
    e.detail = Some(format!("{}:{} -> {}:{}", r.from_label, r.from, r.to_label, r.to));
    e.reason = r.error;
    e.bytes = Some(r.bytes);
    e
}

/// Sets the queue to what the settings, and the policy in them, say now.
pub(super) fn apply(queue: &TransferQueue, settings: &Settings) {
    queue.set_parallel(usize::try_from(settings.int("sftp.max_parallel")).unwrap_or(4).max(1));
    queue.set_policy(TransferPolicy::from_settings(settings));
    queue.set_retry(RetryPolicy {
        attempts: u32::try_from(settings.int("transfer.retries")).unwrap_or(0).saturating_add(1),
        ..RetryPolicy::default()
    });
}

/// Puts kept transfers back, and keeps new ones. They wait for the person: going on may ask for a password.
fn keep(queue: &TransferQueue, profile: &Path, core: Weak<Core>) -> Result<Report> {
    let path = profile.join("transfers").join("queue.db");
    // A file there already is opened even when nothing may be kept, to take out what it holds.
    if queue.policy().check(Operation::Persist).is_err() && !path.exists() {
        return Ok(Report::default());
    }
    queue.restore(QueueStore::open(&path)?, Arc::new(Places(core)), false)
}

/// Writes every transfer down, when the settings say so.
pub(super) fn record(
    queue: &TransferQueue,
    settings: &Settings,
    profile: &Path,
    clock: Arc<dyn Clock>,
) -> Result<()> {
    if settings.bool("transfer.audit") {
        queue.audit_to(Arc::new(Record::open(&profile.join("transfer-audit.jsonl"), clock)?));
    }
    Ok(())
}

impl Core {
    /// Applies changed transfer settings to the queue, what is in it included.
    pub fn transfer_settings_changed(&self) {
        self.transfers.wait_opened();
        let keeps = || self.transfers.policy().check(Operation::Persist).is_ok();
        let kept = keeps();
        apply(&self.transfers, &self.settings);
        if !kept && keeps() && !self.transfers.has_store() {
            // Allowed for the first time since the app started: there is no file to keep them in yet.
            self.keep_transfers();
        }
    }

    /// [`Core::keep_transfers`] on a thread of its own, for the start of the app: opening the file takes some
    /// milliseconds that the first window need not wait for. A transfer added meanwhile does wait.
    pub fn keep_transfers_soon(self: &Arc<Self>) {
        let (core, opening) = (self.clone(), self.transfers.opening());
        let thread = std::thread::Builder::new().name("transfer-queue-open".into()).spawn(move || {
            core.keep_transfers();
            drop(opening);
        });
        if thread.is_err() {
            self.keep_transfers();
        }
    }

    /// Puts kept transfers back and keeps new ones. That it can't be done stops nothing, but the person is told:
    /// transfers they count on would otherwise be gone without a word.
    pub fn keep_transfers(&self) {
        let warn = |text: String| self.tell(Tell::Toast(Toast::Warning(text)));
        match keep(&self.transfers, &self.profile, self.me.clone()) {
            Ok(report) => {
                self.follow_unsaved();
                if !report.jobs.is_empty() {
                    // Said once, at the start: they wait on the Files page for the person to go on with them.
                    self.tell(Tell::TransfersRestored(report.jobs.len()));
                }
                for problem in &report.problems {
                    crate::crash::note(&format!("transfers: {problem}"));
                }
                if !report.problems.is_empty() {
                    let count = report.problems.len().to_string();
                    warn(fill("kept transfers that could not be read and are not shown: {}", &[&count]));
                }
            }
            Err(e) => warn(fill(
                "transfers from before can't be shown, and new ones won't be there after a restart: {}",
                &[&words::error(&e)],
            )),
        }
    }

    /// Tells the person once when changes to the queue can't be written down, and once when they are.
    fn follow_unsaved(&self) {
        let Some(mut unsaved) = self.transfers.watch_unsaved() else { return };
        let me = self.me.clone();
        self.runtime.spawn(async move {
            let mut told = false;
            loop {
                let why = unsaved.borrow_and_update().clone();
                if why.is_some() != told {
                    told = why.is_some();
                    let Some(core) = me.upgrade() else { return };
                    if let Some(why) = why {
                        crate::crash::note(&format!("transfers: changes wait to be saved: {why}"));
                    }
                    core.tell(Tell::TransfersUnsaved(told));
                }
                if unsaved.changed().await.is_err() {
                    return;
                }
            }
        });
    }

    /// A server's files with policy before every change. A saved host can be found again after a restart.
    pub(super) fn guarded(&self, fs: Arc<dyn FileSystem>, host: &str) -> Arc<dyn FileSystem> {
        let saved = self.store.get::<Host>(host).is_ok_and(|h| h.is_some());
        let endpoint = saved.then(|| (HOST.to_string(), host.to_string()));
        let again = saved && fs.protocol() == "sftp";
        let files = Guarded::new(fs, self.transfers.policy_changes(), endpoint);
        if !again {
            // The others connect again by themselves; a server that isn't saved can't be found again.
            return Arc::new(files);
        }
        let (core, host) = (self.me.clone(), host.to_string());
        Arc::new(files.reopened_by(Box::new(move || {
            let (core, host) = (core.clone(), host.clone());
            Box::pin(async move {
                let core = core.upgrade().ok_or(Error::Cancelled)?;
                core.sftp(&host).await
            })
        })))
    }

    /// Fetching what a server's file holds, other than by a transfer, is a download too.
    pub fn may_download(&self) -> Result<()> {
        Ok(self.transfers.policy().check(Operation::Transfer(Direction::Download))?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_record_names_the_transfer_and_hides_nothing_it_should_show() {
        let record = |action, direction| AuditRecord {
            at: 1,
            job: 7,
            action,
            direction,
            from_label: "web".into(),
            from: "/etc/hosts".into(),
            to_label: "This computer".into(),
            to: "C:/hosts".into(),
            bytes: 12,
            files: 1,
            failed: 0,
            error: None,
        };
        let e = entry(record(AuditAction::Completed, Direction::Download));
        assert_eq!((e.call, e.event, e.tool.as_str()), (7, Event::Finished, "transfer.download"));
        assert_eq!((e.host.as_deref(), e.bytes), (Some("web"), Some(12)));
        assert_eq!(e.detail.as_deref(), Some("web:/etc/hosts -> This computer:C:/hosts"));
        let e = entry(record(AuditAction::SourceRemoved, Direction::Download));
        assert_eq!(e.tool, "transfer.source-removed");
    }
}
