// SPDX-License-Identifier: GPL-3.0-only
//! The operating-system calls Shellglow can only make with `unsafe` code, kept in one place (ADR 0020 D8,
//! ADR 0021 R9). Every other crate forbids `unsafe`; here each block says why it is sound.
//!
//! What it offers is safe to call:
//! - [`UserBinding`]: keeps a small secret so that only the signed-in account can read it back (the vault's
//!   binding secret, ADR 0020 D4): DPAPI on Windows, `systemd-creds --user` or the Secret Service on Linux, the
//!   login keychain on macOS (ADR 0067), and an in-memory stand-in for tests. [`SystemBindings`] picks the best one.
//! - The vault's folder and its files' owner and access ([`vault_folder`], [`access`], [`make_private`]).
//!   [`claims_folder`]: where the account's processes hold what they write to against each other.
//! - [`rename_over`]: puts a finished file in another's place, waiting out a program that holds it for a moment
//!   (ADR 0060); [`rename_over_while`] for a file that others write too.
//! - On Windows, [`copy_access`]: a file that replaces another keeps the other's access list (ADR 0055).
//! - On Windows, [`ProgramGroup`]: programs that end together, so what a password manager's program starts
//!   is stopped with it (ADR 0015).
//! - On Linux and macOS, [`own_session`] (or [`own_session_outliving`]) and [`stop_group`]: the same for a
//!   program started in a session of its own (ADR 0015); [`effective_uid`]: the user this process runs as, to check a socket's other end (ADR 0031);
//!   [`rename_no_replace`]: another name for a file or folder only while nothing has that name.
//! - On Windows, [`PipeAccess`]: makes the AI pipe with an access list that lets in this account only (ADR 0018);
//!   [`pipe_server_is_mine`]: whether a pipe opened was made by a program of this account (ADR 0031);
//!   [`pipe_server_shares_my_session`] and [`let_pipe_server_come_forward`]: for a second start, which hands over
//!   to the Shellglow already running (ADR 0057).
//! - On Windows, [`on_setup`] and [`reopen_after_setup`]: an installer closes Shellglow when nothing would be lost, and
//!   Windows opens it again (ADR 0034).
//! - On macOS, [`on_app_requests`]: the Dock's Quit, logging out, restarting, shutting down and other programs' quit
//!   requests go through Shellglow, and a click on the Dock icon or opening it again brings its window back (ADR 0067).
//! - [`system_looks`]: whether the person asked the whole system for less motion and nothing see-through.
//! - [`pointer_on_screen`]: where the pointer is while files from another program are dragged over a window.
//! - On Windows, [`running_programs`], and on macOS, [`program_in_terminal`]: whether something a terminal's shell
//!   started runs there.
//! - On Windows, [`window_move_ended`]: a window carried by its title bar once may be carried again, even when
//!   that move never began.
//! - [`ContainedProgram`] on Windows and [`contained_start`] on Linux: the process a script runs in, shut in by
//!   the system (ADR 0056).
//! - [`host`]: in a Flatpak, the computer outside it: its programs, started and found there, and its system
//!   files (ADR 0017 items 7 to 11). No `unsafe` in it; it is here because every crate that starts a program
//!   needs it.
#![deny(unsafe_op_in_unsafe_fn, clippy::undocumented_unsafe_blocks)]

mod binding;
mod files;
pub mod host;
#[cfg(not(windows))]
mod linux;
#[cfg(target_os = "linux")]
mod linux_contain;
mod looks;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
mod macos_app;
mod pointer;
mod programs;
#[cfg(unix)]
mod unix_group;
#[cfg(unix)]
mod unix_rename;
#[cfg(windows)]
mod windows;

pub use binding::{
    BindingError, BindingKind, BindingSource, MemoryBinding, NoBinding, OneBinding, UserBinding,
};
#[cfg(windows)]
pub use files::copy_access;
pub use files::{
    Access, SystemBindings, access, claims_folder, make_private, memory_bytes, rename_over,
    rename_over_while, vault_folder,
};
#[cfg(target_os = "linux")]
pub use linux::portal_picks_files;
#[cfg(target_os = "linux")]
pub use linux_contain::contained_start;
pub use looks::{SystemLooks, system_looks};
#[cfg(target_os = "macos")]
pub use macos_app::on_app_requests;
pub use pointer::pointer_on_screen;
pub use programs::RunningProgram;
#[cfg(windows)]
pub use programs::running_programs;
#[cfg(target_os = "macos")]
pub use programs::{ProgramInTerminal, program_in_terminal};
#[cfg(unix)]
pub use unix_group::{effective_uid, own_session, own_session_outliving, stop_group};
#[cfg(unix)]
pub use unix_rename::rename_no_replace;
#[cfg(windows)]
pub use windows::contain::{ContainedPipes, ContainedProgram};
#[cfg(windows)]
pub use windows::job::{ProgramGroup, START_PAUSED};
#[cfg(windows)]
pub use windows::pipe_acl::{
    PipeAccess, let_pipe_server_come_forward, pipe_server_is_mine, pipe_server_shares_my_session,
};
#[cfg(windows)]
pub use windows::setup::{on_setup, reopen_after_setup};
#[cfg(windows)]
pub use windows::window_move::window_move_ended;
