// SPDX-License-Identifier: GPL-3.0-only
//! Moving files: the places they can live, and the queue that copies between them.

pub mod automation;
pub mod azure;
pub mod capability;
pub mod diff;
pub mod dnd;
pub mod document;
pub mod ftp;
pub mod gcs;
pub mod guarded;
pub mod http;
pub mod local;
pub mod net;
pub mod ops;
pub mod pattern;
pub mod policy;
pub mod queue;
pub mod s3;
pub mod sftp;
#[cfg(test)]
pub(crate) mod testing;
mod tree;
pub mod verify;
pub mod version;
mod web;
pub mod webdav;
