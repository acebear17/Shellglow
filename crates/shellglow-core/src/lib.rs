// SPDX-License-Identifier: GPL-3.0-only
//! Shellglow's headless engine. See AGENTS.md for the rules every file follows.
#![forbid(unsafe_code)]

pub mod access;
pub mod assets;
pub mod assist;
pub mod assistants;
pub mod cli;
pub mod crash;
pub mod desktop;
pub mod engine;
pub mod error;
pub mod export;
pub mod fs;
pub mod hosts;
pub mod import;
pub mod instance;
pub mod launch;
pub mod legacy;
pub mod live;
pub mod logs;
pub mod macros;
pub mod managed;
pub mod model;
pub mod monitor;
pub mod online;
pub mod openssh;
pub mod palette;
pub mod reach;
pub mod scrollback;
pub mod secret;
pub mod secrets;
pub mod servers;
pub mod session;
pub mod settings;
pub mod shortcuts;
pub mod snippets;
pub mod store;
pub mod targets;
pub mod terminal;
pub mod tools;
pub mod transfer;
pub mod tunnel;
pub mod update;
pub mod vnc;
pub mod wiped;
pub mod words;
pub mod workspace;

pub use error::{Error, Result};
