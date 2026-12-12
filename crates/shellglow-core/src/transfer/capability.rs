// SPDX-License-Identifier: GPL-3.0-only
//! What a place that holds files can do, as found out from the place itself (ADR 0050).
//!
//! Each [`crate::fs::FileSystem`] reports a [`Capabilities`] value. A capability is [`Support::Yes`] only when the
//! place is known to do it, [`Support::No`] when it is known not to, and [`Support::Unknown`] when the only way to
//! find out is to try (an SFTP server's atomic rename, for one). Nothing is simulated: an operation a place can't
//! do fails with [`Unavailable`], never with an imitation of it.

use crate::Error;
use serde::{Deserialize, Serialize};
use std::fmt;

/// One thing a place may be able to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Capability {
    /// Files can be read.
    Read,
    /// Files can be written.
    Write,
    /// An unfinished upload can be continued from where it stopped, also after Shellglow restarts.
    Resume,
    /// Reading can start anywhere in a file.
    RandomAccess,
    /// A finished file takes the place of the one it replaces in one step: readers see the old file or the new
    /// one, never neither and never half.
    AtomicReplace,
    /// The place copies a file to another path itself, without the bytes passing through Shellglow.
    ServerSideCopy,
    /// The place can give a cryptographic checksum of a file itself (not an ETag).
    NativeChecksum,
    /// Unix permissions can be read and changed.
    Permissions,
    /// The owner of a file can be read.
    Ownership,
    /// A file's modification time can be set.
    PreserveTimestamps,
    /// Symbolic links are seen as links and can be read.
    SymbolicLinks,
    /// The free and total space can be asked for.
    AvailableSpace,
    /// Large files are sent in independent parts.
    Multipart,
    /// A file is replaced only if it is still the version that was read (compare-and-swap).
    ConditionalReplace,
    /// Files and folders can be renamed.
    Rename,
    /// Renaming to a name that is taken is refused by the place itself, in the same step, so nothing put there at
    /// the last moment is replaced.
    ExclusiveRename,
    /// Files and folders can be removed.
    Remove,
    /// Folders can be made.
    MakeFolder,
}

impl Capability {
    pub const ALL: [Capability; 18] = [
        Capability::Read,
        Capability::Write,
        Capability::Resume,
        Capability::RandomAccess,
        Capability::AtomicReplace,
        Capability::ServerSideCopy,
        Capability::NativeChecksum,
        Capability::Permissions,
        Capability::Ownership,
        Capability::PreserveTimestamps,
        Capability::SymbolicLinks,
        Capability::AvailableSpace,
        Capability::Multipart,
        Capability::ConditionalReplace,
        Capability::Rename,
        Capability::ExclusiveRename,
        Capability::Remove,
        Capability::MakeFolder,
    ];

    fn bit(self) -> u32 {
        1 << (self as u32)
    }

    /// A stable name, for logs, the audit record and the capability matrix.
    pub fn name(self) -> &'static str {
        match self {
            Capability::Read => "read",
            Capability::Write => "write",
            Capability::Resume => "resume",
            Capability::RandomAccess => "random-access",
            Capability::AtomicReplace => "atomic-replace",
            Capability::ServerSideCopy => "server-side-copy",
            Capability::NativeChecksum => "native-checksum",
            Capability::Permissions => "permissions",
            Capability::Ownership => "ownership",
            Capability::PreserveTimestamps => "preserve-timestamps",
            Capability::SymbolicLinks => "symbolic-links",
            Capability::AvailableSpace => "available-space",
            Capability::Multipart => "multipart",
            Capability::ConditionalReplace => "conditional-replace",
            Capability::Rename => "rename",
            Capability::ExclusiveRename => "exclusive-rename",
            Capability::Remove => "remove",
            Capability::MakeFolder => "make-folder",
        }
    }
}

impl fmt::Display for Capability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Whether a place can do something.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Support {
    Yes,
    No,
    /// Only trying tells, and it was not tried yet.
    Unknown,
}

/// Everything one place can do. Cheap to copy.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Capabilities {
    yes: u32,
    unknown: u32,
}

impl Capabilities {
    /// Nothing at all.
    pub const fn none() -> Self {
        Self { yes: 0, unknown: 0 }
    }

    /// What every place Shellglow has supported so far can do: read, write, make folders, rename, remove.
    pub fn basic() -> Self {
        Self::none().with([
            Capability::Read,
            Capability::Write,
            Capability::MakeFolder,
            Capability::Rename,
            Capability::Remove,
        ])
    }

    /// The same, plus these.
    #[must_use]
    pub fn with(mut self, caps: impl IntoIterator<Item = Capability>) -> Self {
        for c in caps {
            self.yes |= c.bit();
            self.unknown &= !c.bit();
        }
        self
    }

    /// The same, less these.
    #[must_use]
    pub fn without(mut self, caps: impl IntoIterator<Item = Capability>) -> Self {
        for c in caps {
            self.yes &= !c.bit();
            self.unknown &= !c.bit();
        }
        self
    }

    /// The same, with these known only by trying.
    #[must_use]
    pub fn maybe(mut self, caps: impl IntoIterator<Item = Capability>) -> Self {
        for c in caps {
            self.yes &= !c.bit();
            self.unknown |= c.bit();
        }
        self
    }

    /// Sets one capability to what was found out.
    #[must_use]
    pub fn set(self, cap: Capability, support: Support) -> Self {
        match support {
            Support::Yes => self.with([cap]),
            Support::No => self.without([cap]),
            Support::Unknown => self.maybe([cap]),
        }
    }

    pub fn support(&self, cap: Capability) -> Support {
        if self.yes & cap.bit() != 0 {
            Support::Yes
        } else if self.unknown & cap.bit() != 0 {
            Support::Unknown
        } else {
            Support::No
        }
    }

    /// Known to be supported.
    pub fn has(&self, cap: Capability) -> bool {
        self.support(cap) == Support::Yes
    }

    /// Every capability with its support, in [`Capability::ALL`] order.
    pub fn list(&self) -> Vec<(Capability, Support)> {
        Capability::ALL.iter().map(|c| (*c, self.support(*c))).collect()
    }

    /// `Ok` when `cap` is known to be supported; otherwise a structured refusal naming the place.
    pub fn require(&self, cap: Capability, place: &str) -> std::result::Result<(), Unavailable> {
        match self.support(cap) {
            Support::Yes => Ok(()),
            support => Err(Unavailable { capability: cap, place: place.to_string(), support }),
        }
    }
}

impl fmt::Debug for Capabilities {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut set = f.debug_set();
        for (cap, support) in self.list() {
            match support {
                Support::Yes => set.entry(&cap.name()),
                Support::Unknown => set.entry(&format_args!("{}?", cap.name())),
                Support::No => &mut set,
            };
        }
        set.finish()
    }
}

/// A capability a place does not have (or that was not established), as a structured error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unavailable {
    pub capability: Capability,
    /// The place's label.
    pub place: String,
    /// [`Support::No`], or [`Support::Unknown`] when it was required to be known.
    pub support: Support,
}

impl fmt::Display for Unavailable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.support {
            Support::Unknown => {
                write!(f, "{} can't be relied on at {} until it has been tried", self.capability, self.place)
            }
            _ => write!(f, "{} can't do {}", self.place, self.capability),
        }
    }
}

impl std::error::Error for Unavailable {}

impl From<Unavailable> for Error {
    fn from(u: Unavailable) -> Self {
        Error::Unsupported(u.to_string())
    }
}

/// Space on the file system that holds a path.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Space {
    pub total: u64,
    /// What this account can still write.
    pub available: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn support_is_tri_state_and_required_only_when_known() {
        let caps = Capabilities::basic().with([Capability::Resume]).maybe([Capability::AtomicReplace]);
        assert!(caps.has(Capability::Read));
        assert_eq!(caps.support(Capability::AtomicReplace), Support::Unknown);
        assert_eq!(caps.support(Capability::ServerSideCopy), Support::No);
        let refused = caps.require(Capability::AtomicReplace, "server").unwrap_err();
        assert_eq!(refused.support, Support::Unknown);
        assert!(caps.require(Capability::Resume, "server").is_ok());
        let error: Error = caps.require(Capability::ServerSideCopy, "server").unwrap_err().into();
        assert!(matches!(error, Error::Unsupported(m) if m.contains("server-side-copy")));
        let known = caps.set(Capability::AtomicReplace, Support::Yes);
        assert!(known.has(Capability::AtomicReplace));
        assert!(!known.without([Capability::Read]).has(Capability::Read));
        assert_eq!(caps.list().len(), Capability::ALL.len());
    }
}
