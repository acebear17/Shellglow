// SPDX-License-Identifier: GPL-3.0-only
//! Shellglow's text editor, diff and hex viewers as window components (ADR 0055).
#![forbid(unsafe_code)]

pub mod clipboard;
pub mod diff_session;
mod find;
pub mod glue;
pub mod hex_session;
mod input;
pub mod keys;
pub mod painter;
pub mod pick;
pub mod session;
pub mod view_model;
pub mod worker;
