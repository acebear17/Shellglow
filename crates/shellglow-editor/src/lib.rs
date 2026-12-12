// SPDX-License-Identifier: GPL-3.0-only
//! Shellglow's text editor and diff engine, with no UI (ADR 0045).
#![forbid(unsafe_code)]

pub mod actions;
pub mod catalog;
pub mod change;
pub mod config;
pub mod diff;
pub mod document;
pub mod editor;
pub mod encoding;
pub mod folds;
pub mod hex;
pub mod history;
pub mod language;
mod literal;
pub mod panels;
pub mod provider;
pub mod recovery;
pub mod rules;
pub mod search;
pub mod selection;
pub mod syntax;
pub mod text;
pub mod view;
