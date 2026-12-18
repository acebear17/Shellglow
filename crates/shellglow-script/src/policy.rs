// SPDX-License-Identifier: GPL-3.0-only
//! Enterprise policy for scripting. Read from the same layered settings as every other key
//! (machine-managed → user-managed → recommended → user); policy can only tighten.

use crate::permissions::Capability;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Every policy key scripting reads. Each one is in `policy/schema.toml`.
pub const KEYS: &[&str] = &[
    "scripts.enabled",
    "scripts.allow_create",
    "scripts.allow_edit",
    "scripts.allow_import",
    "scripts.allow_export",
    "scripts.allow_scheduled",
    "scripts.allow_remote_execution",
    "scripts.allow_terminal_control",
    "scripts.allow_remote_files",
    "scripts.allow_local_files",
    "scripts.allow_persistent_approvals",
    "scripts.require_signed",
    "scripts.trusted_signers",
    "scripts.require_process_isolation",
    "scripts.max_duration_secs",
    "scripts.max_memory_mb",
    "scripts.max_concurrency",
    "scripts.max_targets",
    "scripts.max_output_kb",
    "scripts.history_days",
];

/// What policy says about scripting right now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScriptPolicy {
    pub enabled: bool,
    pub allow_create: bool,
    pub allow_edit: bool,
    pub allow_import: bool,
    pub allow_export: bool,
    pub allow_scheduled: bool,
    pub allow_remote_execution: bool,
    pub allow_terminal_control: bool,
    pub allow_remote_files: bool,
    pub allow_local_files: bool,
    pub allow_persistent_approvals: bool,
    pub require_signed: bool,
    /// Ed25519 public keys (base64 of the 32 raw bytes) whose signatures count.
    pub trusted_signers: Vec<String>,
    /// Scripts run only in a worker process; without one configured they don't run.
    pub require_process_isolation: bool,
    pub max_duration_secs: u64,
    pub max_memory_mb: u64,
    pub max_concurrency: usize,
    pub max_targets: usize,
    pub max_output_kb: u64,
    /// Days execution history is kept; 0 keeps none.
    pub history_days: u64,
}

impl Default for ScriptPolicy {
    fn default() -> Self {
        Self {
            enabled: true,
            allow_create: true,
            allow_edit: true,
            allow_import: true,
            allow_export: true,
            allow_scheduled: true,
            allow_remote_execution: true,
            allow_terminal_control: true,
            allow_remote_files: true,
            allow_local_files: true,
            allow_persistent_approvals: true,
            require_signed: false,
            trusted_signers: Vec::new(),
            require_process_isolation: false,
            // The most the engine allows (`Limits::default`): policy lowers a limit and can't raise it (ADR 0049 D6).
            max_duration_secs: 600,
            max_memory_mb: 64,
            max_concurrency: 8,
            max_targets: 100,
            max_output_kb: 1024,
            history_days: 30,
        }
    }
}

/// Where policy values come from: the app's resolved settings, or a test.
pub trait PolicyRead {
    fn bool(&self, key: &str) -> bool;
    fn int(&self, key: &str) -> i64;
    fn list(&self, key: &str) -> Vec<String>;
    /// Whether the organisation decided the value, so the person can't.
    fn locked(&self, key: &str) -> bool;
}

impl PolicyRead for shellglow_core::settings::Settings {
    fn bool(&self, key: &str) -> bool {
        shellglow_core::settings::Settings::bool(self, key)
    }
    fn int(&self, key: &str) -> i64 {
        shellglow_core::settings::Settings::int(self, key)
    }
    fn list(&self, key: &str) -> Vec<String> {
        shellglow_core::settings::Settings::list(self, key)
    }
    fn locked(&self, key: &str) -> bool {
        self.get(key).locked
    }
}

fn positive(v: i64) -> u64 {
    u64::try_from(v).unwrap_or(0)
}

impl ScriptPolicy {
    /// Reads every key.
    pub fn read(from: &dyn PolicyRead) -> Self {
        // Where the organisation requires signatures but names no keys, a person's own list must not decide whose
        // signatures count: then none do.
        let own_keys = from.locked("scripts.trusted_signers") || !from.locked("scripts.require_signed");
        Self {
            enabled: from.bool("scripts.enabled"),
            allow_create: from.bool("scripts.allow_create"),
            allow_edit: from.bool("scripts.allow_edit"),
            allow_import: from.bool("scripts.allow_import"),
            allow_export: from.bool("scripts.allow_export"),
            allow_scheduled: from.bool("scripts.allow_scheduled"),
            allow_remote_execution: from.bool("scripts.allow_remote_execution"),
            allow_terminal_control: from.bool("scripts.allow_terminal_control"),
            allow_remote_files: from.bool("scripts.allow_remote_files"),
            allow_local_files: from.bool("scripts.allow_local_files"),
            allow_persistent_approvals: from.bool("scripts.allow_persistent_approvals"),
            require_signed: from.bool("scripts.require_signed"),
            trusted_signers: if own_keys { from.list("scripts.trusted_signers") } else { Vec::new() },
            require_process_isolation: from.bool("scripts.require_process_isolation"),
            max_duration_secs: positive(from.int("scripts.max_duration_secs")).max(1),
            max_memory_mb: positive(from.int("scripts.max_memory_mb")).max(1),
            max_concurrency: usize::try_from(positive(from.int("scripts.max_concurrency")).max(1))
                .unwrap_or(usize::MAX),
            max_targets: usize::try_from(positive(from.int("scripts.max_targets")).max(1))
                .unwrap_or(usize::MAX),
            max_output_kb: positive(from.int("scripts.max_output_kb")).max(1),
            history_days: positive(from.int("scripts.history_days")),
        }
    }

    /// Why policy forbids a capability, if it does.
    pub fn forbids(&self, cap: Capability) -> Option<&'static str> {
        use Capability as C;
        if !self.enabled {
            return Some("your organisation turned scripting off");
        }
        match cap {
            C::SessionsExecute if !self.allow_remote_execution => {
                Some("your organisation doesn't allow scripts to run commands on servers")
            }
            C::SessionsConnect if !self.allow_remote_execution && !self.allow_remote_files => {
                Some("your organisation doesn't allow scripts to connect to servers")
            }
            C::SessionsInteractive | C::SessionsOutput if !self.allow_terminal_control => {
                Some("your organisation doesn't allow scripts to control terminals")
            }
            C::FilesRemoteRead | C::FilesRemoteWrite | C::TransfersUpload | C::TransfersDownload
                if !self.allow_remote_files =>
            {
                Some("your organisation doesn't allow scripts to reach files on servers")
            }
            C::FilesLocalRead | C::FilesLocalWrite | C::ReportsExport | C::TransfersDownload
                if !self.allow_local_files =>
            {
                Some("your organisation doesn't allow scripts to reach files on this computer")
            }
            C::TransfersUpload if !self.allow_local_files => {
                Some("your organisation doesn't allow scripts to reach files on this computer")
            }
            C::SchedulesCreate if !self.allow_scheduled => {
                Some("your organisation doesn't allow scheduled scripts")
            }
            _ => None,
        }
    }

    /// A digest of everything here that restricts what an approved script may do. A persisted approval names
    /// the digest it was given under, so a change of policy asks again.
    pub fn fingerprint(&self) -> String {
        let text = serde_json::to_string(self).unwrap_or_default();
        hex(&Sha256::digest(text.as_bytes()))
    }
}

/// Lowercase hexadecimal.
pub(crate) fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// A policy value given by a test or a fixed configuration.
#[derive(Clone, Debug, Default)]
pub struct FixedPolicy(pub ScriptPolicy);

/// Gives the policy in force now. Read again before every validation, so a change applies at once.
pub trait PolicySource: Send + Sync {
    fn current(&self) -> ScriptPolicy;
}

impl PolicySource for FixedPolicy {
    fn current(&self) -> ScriptPolicy {
        self.0.clone()
    }
}

impl PolicySource for std::sync::Mutex<ScriptPolicy> {
    fn current(&self) -> ScriptPolicy {
        crate::error::lock(self).clone()
    }
}
