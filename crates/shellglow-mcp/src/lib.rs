// SPDX-License-Identifier: GPL-3.0-only
//! AI access adapter: shows the core's gate to assistants. It decides nothing itself.
//!
//! The running app opens a local endpoint (`Endpoint`). An assistant starts the `shellglow-mcp` program,
//! which connects to that endpoint (`bridge`) and passes messages back and forth.
//!
//! The Windows access list that limits the endpoint to this account (ADR 0018) comes from `shellglow-osbind`,
//! the one crate allowed `unsafe` code (ADR 0021 R9).
#![forbid(unsafe_code)]

pub mod bridge;
pub mod endpoint;
mod private;
pub mod server;
pub mod tools;
pub mod web;

pub use bridge::BridgeError;
pub use endpoint::{Endpoint, EndpointError};
pub use server::{ShellglowServer, serve};
pub use web::WebDoor;
