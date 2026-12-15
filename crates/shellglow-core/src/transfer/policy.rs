// SPDX-License-Identifier: GPL-3.0-only
//! What enterprise policy allows the transfer engine to do (ADR 0051). The values come from the settings, where
//! machine and user policy already outrank a person's own choices; here they are only applied. A refused transfer
//! waits in `AwaitingPolicyApproval` rather than failing, so a later policy that allows it lets it go on, and a
//! later one that forbids it stops queued and restored transfers before they start their next file.

use crate::fs::FileSystem;
use crate::settings::Settings;
use crate::transfer::queue::limit::{Bandwidth, Direction};
use crate::transfer::verify::VerifyPolicy;
use std::fmt;

/// Everything policy decides for transfers. The default allows everything and limits nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferPolicy {
    pub allow_upload: bool,
    pub allow_download: bool,
    pub allow_remote_to_remote: bool,
    /// Changing files on a server other than by a transfer: saving a document, renaming, making folders.
    pub allow_remote_modify: bool,
    pub allow_remote_delete: bool,
    pub allow_permission_edit: bool,
    /// Keeping the queue on disk so it survives a restart.
    pub allow_persistence: bool,
    pub allow_scheduled: bool,
    /// Dragging files in from, or out to, other programs.
    pub allow_external_drag: bool,
    /// Files copied at once; 0 is no limit.
    pub max_parallel: usize,
    pub max_per_host: usize,
    pub bandwidth: Bandwidth,
    /// The least checking every copy gets.
    pub minimum_verification: VerifyPolicy,
    /// How long finished transfers stay in the history; 0 keeps none.
    pub history_days: u32,
}

impl Default for TransferPolicy {
    fn default() -> Self {
        Self {
            allow_upload: true,
            allow_download: true,
            allow_remote_to_remote: true,
            allow_remote_modify: true,
            allow_remote_delete: true,
            allow_permission_edit: true,
            allow_persistence: true,
            allow_scheduled: true,
            allow_external_drag: true,
            max_parallel: 0,
            max_per_host: 0,
            bandwidth: Bandwidth::default(),
            minimum_verification: VerifyPolicy::Never,
            history_days: 30,
        }
    }
}

/// Something policy may refuse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Transfer(Direction),
    Modify,
    Delete,
    ChangePermissions,
    Persist,
    Schedule,
    ExternalDrag,
}

/// A refusal, saying what was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal(pub Operation);

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self.0 {
            Operation::Transfer(Direction::Upload) => "your organisation's policy does not allow uploads",
            Operation::Transfer(Direction::Download) => "your organisation's policy does not allow downloads",
            Operation::Transfer(Direction::Between) => {
                "your organisation's policy does not allow transfers from one server to another"
            }
            Operation::Transfer(Direction::Local) => {
                "your organisation's policy does not allow copies on this computer"
            }
            Operation::Modify => "your organisation's policy does not allow changes to files on servers",
            Operation::Delete => "your organisation's policy does not allow removing files from servers",
            Operation::ChangePermissions => "your organisation's policy does not allow changing permissions",
            Operation::Persist => {
                "your organisation's policy does not allow keeping transfers across restarts"
            }
            Operation::Schedule => "your organisation's policy does not allow scheduled transfers",
            Operation::ExternalDrag => {
                "your organisation's policy does not allow dragging files from or to other programs"
            }
        })
    }
}

impl From<Refusal> for crate::Error {
    fn from(r: Refusal) -> Self {
        crate::Error::Denied(r.to_string())
    }
}

/// Which way a copy goes between two places.
pub fn direction(from: &dyn FileSystem, to: &dyn FileSystem) -> Direction {
    match (from.is_this_computer(), to.is_this_computer()) {
        (true, true) => Direction::Local,
        (true, false) => Direction::Upload,
        (false, true) => Direction::Download,
        (false, false) => Direction::Between,
    }
}

impl TransferPolicy {
    /// `Ok` when `op` is allowed.
    pub fn check(&self, op: Operation) -> Result<(), Refusal> {
        let allowed = match op {
            Operation::Transfer(Direction::Upload) => self.allow_upload,
            Operation::Transfer(Direction::Download) => self.allow_download,
            // Through this computer: it is a download and an upload too.
            Operation::Transfer(Direction::Between) => {
                self.allow_remote_to_remote && self.allow_download && self.allow_upload
            }
            Operation::Transfer(Direction::Local) => true,
            Operation::Modify => self.allow_remote_modify,
            Operation::Delete => self.allow_remote_delete,
            Operation::ChangePermissions => self.allow_permission_edit && self.allow_remote_modify,
            Operation::Persist => self.allow_persistence,
            Operation::Schedule => self.allow_scheduled,
            Operation::ExternalDrag => self.allow_external_drag,
        };
        if allowed { Ok(()) } else { Err(Refusal(op)) }
    }

    /// A change to files at `place`: only servers are held by the policy for remote changes.
    pub fn check_change(&self, place: &dyn FileSystem, op: Operation) -> Result<(), Refusal> {
        if place.is_this_computer() { Ok(()) } else { self.check(op) }
    }

    /// Reads the policy from the settings, in which enforced policy already has the last word.
    pub fn from_settings(s: &Settings) -> Self {
        let kib = |key: &str| u64::try_from(s.int(key)).unwrap_or(0).saturating_mul(1024);
        let count = |key: &str| usize::try_from(s.int(key)).unwrap_or(0);
        let verification = match s.text("transfer.minimum_verification").as_str() {
            "always" => VerifyPolicy::Always,
            "when_supported" => VerifyPolicy::WhenSupported,
            _ => VerifyPolicy::Never,
        };
        Self {
            allow_upload: s.bool("transfer.allow_upload"),
            allow_download: s.bool("transfer.allow_download"),
            allow_remote_to_remote: s.bool("transfer.allow_remote_to_remote"),
            allow_remote_modify: s.bool("transfer.allow_remote_modify"),
            allow_remote_delete: s.bool("transfer.allow_remote_delete"),
            allow_permission_edit: s.bool("transfer.allow_permission_edit"),
            allow_persistence: s.bool("transfer.keep_queue"),
            allow_scheduled: s.bool("transfer.allow_scheduled"),
            allow_external_drag: s.bool("transfer.allow_external_drag"),
            max_parallel: count("sftp.max_parallel"),
            max_per_host: count("transfer.max_per_host"),
            bandwidth: Bandwidth {
                total: kib("transfer.bandwidth_kib"),
                upload: kib("transfer.upload_kib"),
                download: kib("transfer.download_kib"),
                per_host: kib("transfer.host_bandwidth_kib"),
            },
            minimum_verification: verification,
            history_days: u32::try_from(s.int("transfer.history_days")).unwrap_or(0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transfer::local::LocalFs;
    use crate::transfer::testing::MemFs;
    use shellglow_policy::Policy;

    #[test]
    fn each_direction_is_held_by_its_own_switch() {
        let (here, there) = (LocalFs::new(), MemFs::new("server"));
        assert_eq!(direction(&here, &there), Direction::Upload);
        assert_eq!(direction(&there, &here), Direction::Download);
        assert_eq!(direction(&there, &there), Direction::Between);
        assert_eq!(direction(&here, &here), Direction::Local);
        let p = TransferPolicy { allow_download: false, ..TransferPolicy::default() };
        assert!(p.check(Operation::Transfer(Direction::Upload)).is_ok());
        assert!(p.check(Operation::Transfer(Direction::Download)).is_err());
        assert!(p.check(Operation::Transfer(Direction::Between)).is_err(), "it is also a download");
        assert!(p.check(Operation::Transfer(Direction::Local)).is_ok());
        let p = TransferPolicy { allow_remote_delete: false, ..TransferPolicy::default() };
        assert!(p.check_change(&here, Operation::Delete).is_ok(), "this computer's files are not held");
        let refused = p.check_change(&there, Operation::Delete).unwrap_err();
        assert!(crate::Error::from(refused).to_string().contains("removing files"));
    }

    #[test]
    fn the_defaults_in_the_schema_allow_everything() {
        let p = TransferPolicy::from_settings(
            &Settings::load(&crate::store::Store::memory().unwrap(), Policy::default()).unwrap(),
        );
        assert!(p.allow_upload && p.allow_download && p.allow_remote_to_remote && p.allow_persistence);
        assert_eq!(p.bandwidth, Bandwidth::default());
        assert_eq!(p.minimum_verification, VerifyPolicy::Never);
        assert_eq!(p.max_parallel, 4);
        assert_eq!(p.history_days, 30);
    }
}
