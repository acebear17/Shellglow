// SPDX-License-Identifier: GPL-3.0-only
//! Resource limits. Every limit is enforced by trusted Rust code, outside the script's reach.

use crate::policy::ScriptPolicy;
use serde::{Deserialize, Serialize};

/// How often, in Lua VM instructions, the engine looks at the clock, the cancel switch and the counters.
pub const HOOK_INTERVAL: u32 = 1000;

/// The limits of one execution. Defaults suit interactive administration; policy may lower each one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Limits {
    /// Memory the Lua state may allocate.
    pub memory_bytes: usize,
    /// Wall-clock time from start to end.
    pub max_duration_ms: u64,
    /// Lua VM instructions in all, across every coroutine.
    pub max_instructions: u64,
    /// Log, print and table output in all, in bytes.
    pub max_output_bytes: usize,
    /// Operations on hosts running at once (connections, commands, file operations).
    pub max_concurrency: usize,
    /// Distinct hosts one execution may reach, and items one `shellglow.parallel` call may take.
    pub max_targets: usize,
    /// How deeply `shellglow.parallel` calls may sit inside one another.
    pub max_nesting: usize,
    /// File operations (local and remote) in all.
    pub max_file_ops: usize,
    /// Bytes one file read or write may carry.
    pub max_file_bytes: usize,
    /// Bytes kept from one command's standard output, and again from its standard error.
    pub max_command_output_bytes: usize,
    /// Calls into the engine (hosts, sessions, files, interaction) in all.
    pub max_calls: u64,
    /// The longest single `shellglow.sleep`.
    pub max_sleep_ms: u64,
    /// Output events kept with the execution for people to read later.
    pub max_events: usize,
    /// Lua pattern functions refuse longer subjects than this (use `shellglow.re`, which runs in linear time).
    pub max_pattern_subject: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            memory_bytes: 64 << 20,
            max_duration_ms: 10 * 60 * 1000,
            max_instructions: 2_000_000_000,
            max_output_bytes: 1 << 20,
            max_concurrency: 8,
            max_targets: 100,
            max_nesting: 2,
            max_file_ops: 10_000,
            max_file_bytes: 16 << 20,
            max_command_output_bytes: 1 << 20,
            max_calls: 100_000,
            max_sleep_ms: 60_000,
            max_events: 10_000,
            max_pattern_subject: 1 << 20,
        }
    }
}

impl Limits {
    /// These limits, lowered to what policy allows. A limit can only become tighter here.
    pub fn within(&self, policy: &ScriptPolicy) -> Self {
        let mut l = self.clone();
        let mb = usize::try_from(policy.max_memory_mb).unwrap_or(usize::MAX).saturating_mul(1 << 20);
        // Not 0, which Lua takes for "no limit". Too little to start Lua with, and the script fails to start.
        l.memory_bytes = l.memory_bytes.min(mb).max(1);
        l.max_duration_ms = l.max_duration_ms.min(policy.max_duration_secs.saturating_mul(1000));
        // One at a time is the least there is.
        l.max_concurrency = l.max_concurrency.min(policy.max_concurrency).max(1);
        l.max_targets = l.max_targets.min(policy.max_targets);
        let out = usize::try_from(policy.max_output_kb).unwrap_or(usize::MAX).saturating_mul(1024);
        l.max_output_bytes = l.max_output_bytes.min(out);
        l.max_nesting = l.max_nesting.min(8);
        l
    }
}
