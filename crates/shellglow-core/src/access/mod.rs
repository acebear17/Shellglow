// SPDX-License-Identifier: GPL-3.0-only
//! AI access: what an assistant may do, the record of what it did, and the one door everything goes
//! through (`Gate`). Off unless a person turns it on.

pub mod audit;
pub mod autonomy;
pub mod clock;
pub mod command;
pub mod gate;
pub mod guard;
pub mod local;
pub mod paths;
pub mod permissions;
pub mod place;
pub mod programs;
pub mod redact;
pub mod workspace;

pub use audit::{Audit, AuditEntry, AuditFilter, AuditSink, Event, FileSink, MemorySink, NewEntry};
pub use autonomy::{Autonomy, Effective, Elevation, Outlook, Source};
pub use clock::{Clock, ManualClock, SystemClock};
pub use command::Shell;
pub use gate::{
    ActiveCall, ApprovalQueue, ApprovalRequest, Approver, Connection, Gate, GateOptions, GateParts,
    SHARES_AND, client_name,
};
pub use guard::{Guard, Limits, Outcome, Pause, Reading, Stop, Why};
pub use permissions::{
    AccessPolicy, Decision, Grant, HostScope, Mode, Once, Outline, PermissionSet, Preview, Request, Scope,
    Standing, Tier, Tool,
};
pub use place::{Candidate, Control, Handling, Holder, Place, PlaceQuestion, Placed, Remembered};
pub use programs::Program;
pub use redact::{NoScrub, Scrub, redact};
pub use workspace::{CommandOutput, FileInfo, ForwardInfo, HostInfo, SessionInfo, SnippetInfo, Workspace};

#[cfg(test)]
mod gate_tests;
#[cfg(test)]
mod profile_tests;
