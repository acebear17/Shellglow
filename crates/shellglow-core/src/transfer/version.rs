// SPDX-License-Identifier: GPL-3.0-only
//! Which version of a file is where: the strongest identity each kind of place can give (ADR 0050).
//!
//! A [`VersionToken`] is taken when a file is read and compared when it is about to be written over. How much the
//! comparison proves depends on the place, and [`Strength`] says so: an S3 ETag changes with every write; a local
//! file's nanosecond date and file number change with nearly every write; an SFTP or FTP server gives size and a
//! date to the second, so a change within the same second that keeps the size can't be seen. Callers never claim
//! more than the strength allows.

use crate::fs::{Entry, EntryKind};
use serde::{Deserialize, Serialize};

/// How much a matching token proves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Strength {
    /// Nothing usable: the place gave neither a date nor a tag.
    None,
    /// Size and a date to the second.
    Weak,
    /// Size, a fine-grained date and the file's own number on its file system.
    Moderate,
    /// A tag the place changes with every write (an S3 ETag). Not a checksum of the contents.
    Strong,
}

/// What identifies one version of one file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionToken {
    pub kind: EntryKind,
    pub size: u64,
    /// Seconds since 1970.
    pub modified: Option<i64>,
    /// The nanoseconds within that second, where the place keeps them.
    pub nanos: Option<u32>,
    /// The file's number on its file system (device and inode on Unix), where known.
    pub file_id: Option<String>,
    /// A tag the place changes with every write, such as an S3 ETag, quotes kept.
    pub tag: Option<String>,
    pub strength: Strength,
}

/// What comparing two tokens shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sameness {
    /// Nothing that can be seen changed, as far as [`Strength`] allows.
    Same,
    Changed,
    /// The tokens hold nothing that can be compared.
    Unknown,
}

impl VersionToken {
    /// The token a plain listing entry gives: size and date to the second.
    pub fn from_entry(e: &Entry) -> Self {
        Self {
            kind: e.kind,
            size: e.size,
            modified: e.modified,
            nanos: None,
            file_id: None,
            tag: None,
            strength: if e.modified.is_some() { Strength::Weak } else { Strength::None },
        }
    }

    /// Whether `other` is the same version. Only what both tokens hold is compared, and when both have a tag the
    /// tag decides.
    pub fn compare(&self, other: &VersionToken) -> Sameness {
        if self.kind != other.kind || self.size != other.size {
            return Sameness::Changed;
        }
        if let (Some(a), Some(b)) = (&self.tag, &other.tag) {
            return if a == b { Sameness::Same } else { Sameness::Changed };
        }
        if let (Some(a), Some(b)) = (&self.file_id, &other.file_id)
            && a != b
        {
            return Sameness::Changed;
        }
        match (self.modified, other.modified) {
            (Some(a), Some(b)) if a != b => Sameness::Changed,
            (Some(_), Some(_)) => match (self.nanos, other.nanos) {
                (Some(a), Some(b)) if a != b => Sameness::Changed,
                _ => Sameness::Same,
            },
            // The size alone matched: that proves nothing about the contents.
            _ => Sameness::Unknown,
        }
    }

    /// The weaker of the two strengths: what a comparison of the two can prove.
    pub fn strength_with(&self, other: &VersionToken) -> Strength {
        self.strength.min(other.strength)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn token(size: u64, modified: Option<i64>) -> VersionToken {
        VersionToken::from_entry(&Entry {
            name: "a".into(),
            kind: EntryKind::File,
            size,
            modified,
            mode: None,
            owner: None,
        })
    }

    #[test]
    fn tokens_compare_only_what_both_hold() {
        assert_eq!(token(1, Some(5)).compare(&token(1, Some(5))), Sameness::Same);
        assert_eq!(token(1, Some(5)).compare(&token(2, Some(5))), Sameness::Changed);
        assert_eq!(token(1, Some(5)).compare(&token(1, Some(6))), Sameness::Changed);
        // Size alone is never called the same.
        assert_eq!(token(1, None).compare(&token(1, None)), Sameness::Unknown);
        assert_eq!(token(1, None).strength, Strength::None);
        let tagged = |tag: &str| VersionToken {
            tag: Some(tag.into()),
            strength: Strength::Strong,
            ..token(1, Some(5))
        };
        assert_eq!(tagged("\"x\"").compare(&tagged("\"y\"")), Sameness::Changed);
        assert_eq!(tagged("\"x\"").compare(&tagged("\"x\"")), Sameness::Same);
        let fine = |nanos: u32, id: &str| VersionToken {
            nanos: Some(nanos),
            file_id: Some(id.into()),
            strength: Strength::Moderate,
            ..token(1, Some(5))
        };
        assert_eq!(fine(1, "a").compare(&fine(2, "a")), Sameness::Changed);
        assert_eq!(fine(1, "a").compare(&fine(1, "b")), Sameness::Changed);
        assert_eq!(fine(1, "a").compare(&fine(1, "a")), Sameness::Same);
        assert_eq!(fine(1, "a").strength_with(&token(1, Some(5))), Strength::Weak);
    }
}
