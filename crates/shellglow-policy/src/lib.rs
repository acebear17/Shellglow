// SPDX-License-Identifier: GPL-3.0-only
//! Policy schema, generators and runtime reader.
//!
//! `policy/schema.toml` describes every setting. [`generate`] turns it into the files
//! administrators use. [`Policy::load`] reads what they set and [`Policy::resolve`] says which
//! value applies.
#![forbid(unsafe_code)]

mod accent;
pub mod generate;
mod policy;
mod schema;
mod source;

pub use accent::{contrast_ratio, fix_accent};
pub use policy::{Entry, Origin, Policy, Problem, Resolved, Status};
pub use schema::{Format, Kind, Platform, Schema, SchemaError, Setting, Tighten, Value};
#[cfg(windows)]
pub use source::RegistrySource;
pub use source::{FileSource, Layer, RawValue, Source, default_source};
