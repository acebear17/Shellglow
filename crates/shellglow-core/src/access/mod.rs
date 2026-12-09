// SPDX-License-Identifier: GPL-3.0-only
//! AI access: what an assistant may do, the record of what it did, and the one door everything goes
//! through (`Gate`). Off unless a person turns it on.

pub mod audit;
pub mod clock;
pub mod command;
pub mod gate;
pub mod local;
pub mod paths;
pub mod permissions;
pub mod programs;
pub mod redact;
pub mod workspace;

pub use audit::{Audit, AuditEntry, AuditFilter, AuditSink, Event, FileSink, MemorySink, NewEntry};
pub use clock::{Clock, ManualClock, SystemClock};
pub use command::Shell;
pub use gate::{
    ActiveCall, ApprovalQueue, ApprovalRequest, Approver, Gate, GateOptions, GateParts, client_name,
};
pub use permissions::{
    AccessPolicy, Decision, Grant, HostScope, Mode, Once, PermissionSet, Request, Scope, Standing, Tier, Tool,
};
pub use programs::Program;
pub use redact::{NoScrub, Scrub, redact};
pub use workspace::{CommandOutput, FileInfo, ForwardInfo, HostInfo, SessionInfo, SnippetInfo, Workspace};

#[cfg(test)]
mod gate_tests;
