// SPDX-License-Identifier: GPL-3.0-only
//! Shellglow's automation engine: Lua 5.4 scripts that run commands, move files and make reports across saved
//! hosts, inside a sandbox, with permissions people grant and policy can restrict.
//!
//! Start at [`ScriptEngine`]. The app gives it [`providers::Providers`] (what scripts can reach), a
//! [`policy::PolicySource`] and a [`registry::ScriptLibrary`]; the editor and the script panels use the engine,
//! [`documentation`] and nothing below them. `docs/scripting/integration.md` walks through all of it.

#![forbid(unsafe_code)]

pub mod audit;
pub mod broker;
mod contain;
pub mod documentation;
pub mod error;
pub mod events;
pub mod execution;
pub mod history;
mod lexer;
pub mod limits;
pub mod metadata;
pub mod modules;
pub mod parameters;
pub mod permissions;
pub mod policy;
pub mod protocol;
pub mod providers;
pub mod registry;
pub mod report;
pub mod scheduler;
pub mod signing;
pub mod vm;
pub mod worker;
pub mod zone;

pub use error::{Error, Result, ScriptError};
pub use execution::{EngineParts, ExecutionRequest, ScriptEngine, Status};
