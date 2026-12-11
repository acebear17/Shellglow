// SPDX-License-Identifier: GPL-3.0-only
//! What a file is, where a link leads, and reading or writing a whole file of bounded size.

use crate::fs::{Capability, Entry, EntryKind, FileSystem, Space, Support, VersionToken, parent};
use crate::transfer::local::is_hidden;
use crate::transfer::queue::CHUNK;
use crate::{Error, Result};

/// Everything known about one file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileInfo {
    /// What is at the path, links followed. A link that leads nowhere is itself, of kind [`EntryKind::Link`].
    pub entry: Entry,
    pub version: VersionToken,
    /// Where it points, when the path is a symbolic link and the place can tell.
    pub link_target: Option<String>,
}

/// A symbolic link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkInfo {
    /// What is written in the link.
    pub target: String,
    /// What it leads to, or `None` when it leads nowhere.
    pub resolves_to: Option<Entry>,
}

/// What is at `path`, its version, and where it points when it is a link.
pub async fn metadata(fs: &dyn FileSystem, path: &str) -> Result<FileInfo> {
    let links = fs.capabilities().support(Capability::SymbolicLinks) != Support::No;
    let link_target = if links { fs.read_link(path).await.ok() } else { None };
    match fs.stat(path).await {
        Ok(entry) => {
            let version = fs.version(path).await?;
            Ok(FileInfo { entry, version, link_target })
        }
        // A link that leads nowhere is still there.
        Err(Error::NotFound(_)) if link_target.is_some() => {
            let name = path.trim_end_matches('/').rsplit('/').next().unwrap_or_default().to_string();
            let entry =
                Entry { name, kind: EntryKind::Link, size: 0, modified: None, mode: None, owner: None };
            let version = VersionToken::from_entry(&entry);
            Ok(FileInfo { entry, version, link_target })
        }
        Err(e) => Err(e),
    }
}

/// Where the link at `path` points and what is there. Refused where the place has no links.
pub async fn link_info(fs: &dyn FileSystem, path: &str) -> Result<LinkInfo> {
    if fs.capabilities().support(Capability::SymbolicLinks) == Support::No {
        return Err(fs.unavailable(Capability::SymbolicLinks));
    }
    let target = fs.read_link(path).await?;
    let resolves_to = match fs.stat(path).await {
        Ok(e) => Some(e),
        Err(Error::NotFound(_)) => None,
        Err(e) => return Err(e),
    };
    Ok(LinkInfo { target, resolves_to })
}

/// The space where `path` is. Refused where the place can't tell.
pub async fn space(fs: &dyn FileSystem, path: &str) -> Result<Space> {
    fs.space(path).await
}

/// The version of the file at `path` (see [`VersionToken`] for how much it proves on each place).
pub async fn version(fs: &dyn FileSystem, path: &str) -> Result<VersionToken> {
    fs.version(path).await
}

/// What is in a folder, without names hidden by the `.` convention unless `include_hidden`.
pub async fn list(fs: &dyn FileSystem, path: &str, include_hidden: bool) -> Result<Vec<Entry>> {
    let mut entries = fs.list(path).await?;
    if !include_hidden {
        entries.retain(|e| !is_hidden(&e.name));
    }
    Ok(entries)
}

/// Makes `path` and every folder above it that is missing. Folders already there are fine; a file in the way is
/// an error.
pub async fn make_folders(fs: &dyn FileSystem, path: &str) -> Result<()> {
    let mut chain = Vec::new();
    let mut at = path.trim_end_matches('/').to_string();
    loop {
        if at.is_empty() || at == "/" {
            break;
        }
        match fs.stat(&at).await {
            Ok(e) if e.kind == EntryKind::Folder => break,
            Ok(_) => return Err(Error::Invalid(format!("{at} is a file, not a folder"))),
            Err(Error::NotFound(_)) => {}
            Err(e) => return Err(e),
        }
        if chain.len() > super::MAX_DEPTH {
            return Err(Error::Invalid("the folders go too deep".into()));
        }
        chain.push(at.clone());
        let up = parent(&at);
        if up == at {
            break;
        }
        at = up;
    }
    for folder in chain.iter().rev() {
        if let Err(e) = fs.mkdir(folder).await {
            // Made by someone else meanwhile is as good.
            match fs.stat(folder).await {
                Ok(found) if found.kind == EntryKind::Folder => {}
                _ => return Err(e),
            }
        }
    }
    Ok(())
}

/// The whole of a file of at most `max_bytes`. A larger one is refused, never cut short.
pub async fn read_bounded(fs: &dyn FileSystem, path: &str, max_bytes: u64) -> Result<Vec<u8>> {
    let entry = fs.stat(path).await?;
    if entry.kind == EntryKind::Folder {
        return Err(Error::Invalid(format!("{path} is a folder")));
    }
    let too_large =
        || Error::Invalid(format!("{path} is too large: the most that can be read is {max_bytes} bytes"));
    if entry.size > max_bytes {
        return Err(too_large());
    }
    let mut out = Vec::with_capacity(usize::try_from(entry.size).unwrap_or(0).min(CHUNK * 4));
    loop {
        let room = max_bytes.saturating_sub(out.len() as u64).saturating_add(1);
        let want = usize::try_from(room).unwrap_or(CHUNK).min(CHUNK);
        let data = fs.read(path, out.len() as u64, want).await?;
        if data.is_empty() {
            return Ok(out);
        }
        out.extend_from_slice(&data);
        if out.len() as u64 > max_bytes {
            // It grew while it was read.
            fs.done_reading(path).await;
            return Err(too_large());
        }
    }
}

/// Writes `bytes` as the whole of the file at `path`. Each place writes it beside the old one and puts it in
/// place only once it is complete, so a failure leaves the old file as it was. A new file ends with `mode`, or
/// the place's usual permissions; one that replaces another keeps the old one's.
pub async fn write_whole(fs: &dyn FileSystem, path: &str, bytes: &[u8], mode: Option<u32>) -> Result<()> {
    let existed = match fs.stat(path).await {
        Ok(e) if e.kind == EntryKind::Folder => return Err(Error::Invalid(format!("{path} is a folder"))),
        Ok(_) => true,
        Err(Error::NotFound(_)) => false,
        Err(e) => return Err(e),
    };
    if bytes.is_empty() {
        fs.write(path, 0, &[]).await?;
    }
    let mut at = 0u64;
    for piece in bytes.chunks(CHUNK) {
        fs.write(path, at, piece).await?;
        at = at.saturating_add(piece.len() as u64);
    }
    if existed { fs.finish(path).await } else { fs.finish_new(path, mode).await }
}
