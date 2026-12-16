// SPDX-License-Identifier: GPL-3.0-only
//! The things a person saves: hosts, groups, identities, keys, snippets, forwards, macros, workspaces.

use crate::secret::SecretRef;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub type Id = String;

/// A fresh random id.
pub fn new_id() -> Id {
    let mut b = [0u8; 8];
    if getrandom::fill(&mut b).is_err() {
        // Without random numbers, the time and a counter still make each one different.
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        b = (now.as_nanos() as u64).wrapping_add(n).to_be_bytes();
    }
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Protocol {
    #[default]
    Ssh,
    Mosh,
    Telnet,
    Rlogin,
    Serial,
    Shell,
    Wsl,
    Sftp,
    Ftp,
    S3,
    Vnc,
    Rdp,
    Xdmcp,
    Browser,
    File,
    WebDav,
    AzureBlob,
    Gcs,
}

impl Protocol {
    pub const ALL: [Protocol; 18] = [
        Self::Ssh,
        Self::Mosh,
        Self::Telnet,
        Self::Rlogin,
        Self::Serial,
        Self::Shell,
        Self::Wsl,
        Self::Sftp,
        Self::Ftp,
        Self::S3,
        Self::Vnc,
        Self::Rdp,
        Self::Xdmcp,
        Self::Browser,
        Self::File,
        Self::WebDav,
        Self::AzureBlob,
        Self::Gcs,
    ];
    pub fn default_port(self) -> u16 {
        match self {
            Self::Ssh | Self::Sftp | Self::Mosh => 22,
            Self::Telnet => 23,
            Self::Rlogin => 513,
            Self::Ftp => 21,
            Self::Vnc => 5900,
            Self::Rdp => 3389,
            Self::Xdmcp => 177,
            Self::S3 | Self::Browser | Self::WebDav | Self::AzureBlob | Self::Gcs => 443,
            Self::Serial | Self::Shell | Self::Wsl | Self::File => 0,
        }
    }
    pub fn id(self) -> &'static str {
        match self {
            Self::Ssh => "ssh",
            Self::Mosh => "mosh",
            Self::Telnet => "telnet",
            Self::Rlogin => "rlogin",
            Self::Serial => "serial",
            Self::Shell => "shell",
            Self::Wsl => "wsl",
            Self::Sftp => "sftp",
            Self::Ftp => "ftp",
            Self::S3 => "s3",
            Self::Vnc => "vnc",
            Self::Rdp => "rdp",
            Self::Xdmcp => "xdmcp",
            Self::Browser => "browser",
            Self::File => "file",
            Self::WebDav => "webdav",
            Self::AzureBlob => "azure_blob",
            Self::Gcs => "gcs",
        }
    }
    pub fn from_id(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.id() == s)
    }
}

/// A proxy in front of a connection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Proxy {
    Socks5 {
        host: String,
        port: u16,
        user: Option<String>,
        password: Option<SecretRef>,
    },
    Http {
        host: String,
        port: u16,
        user: Option<String>,
        password: Option<SecretRef>,
    },
    /// `%host`, `%port` and `%user` are replaced.
    Command {
        command: String,
    },
}

/// Settings a group can hand down and a host can override. `None` means "inherit".
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub port: Option<u16>,
    pub username: Option<String>,
    pub identity: Option<Id>,
    pub password: Option<SecretRef>,
    pub key: Option<Id>,
    /// Hosts to go through, in order.
    pub jump: Option<Vec<Id>>,
    pub proxy: Option<Proxy>,
    pub env: Option<BTreeMap<String, String>>,
    pub startup_snippet: Option<Id>,
    pub startup_macro: Option<Id>,
    /// A command to run instead of the login shell.
    pub command: Option<String>,
    pub keepalive_secs: Option<u32>,
    pub compression: Option<bool>,
    pub agent_auth: Option<bool>,
    pub agent_forwarding: Option<bool>,
    pub x11_forwarding: Option<bool>,
    /// Forwarded X11 programs are untrusted (ADR 0041).
    pub x11_untrusted: Option<bool>,
    pub legacy_algorithms: Option<bool>,
    pub post_quantum: Option<bool>,
    pub monitoring: Option<bool>,
    pub follow_folder: Option<bool>,
    pub remote_folder: Option<String>,
    pub local_folder: Option<String>,
    pub theme: Option<String>,
    pub font_size: Option<u16>,
    pub term: Option<String>,
    pub charset: Option<String>,
    pub backspace_is_ctrl_h: Option<bool>,
    pub log_output: Option<bool>,
    pub paste_delay_ms: Option<u32>,
    pub highlight: Option<String>,
    pub reconnect: Option<bool>,
    pub lock_title: Option<bool>,
    pub read_only: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Serial {
    /// Empty means "ask when the session starts".
    pub port: String,
    pub baud: u32,
    pub data_bits: u8,
    /// `none`, `odd` or `even`.
    pub parity: String,
    pub stop_bits: u8,
    /// `none`, `software` or `hardware`.
    pub flow: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Host {
    pub id: Id,
    pub label: String,
    pub address: String,
    pub protocol: Protocol,
    pub group: Option<Id>,
    pub tags: Vec<String>,
    pub notes: String,
    /// A colour token name for the tab (`amber`, `teal`...); empty is the default.
    pub color: String,
    /// Detected system (`ubuntu`, `debian`...), for the icon.
    pub os: String,
    pub favorite: bool,
    pub options: Options,
    pub serial: Option<Serial>,
    /// Extra per-protocol settings (FTPS mode, S3 region, RDP switches...).
    pub extra: BTreeMap<String, String>,
    pub last_used: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Group {
    pub id: Id,
    pub name: String,
    pub parent: Option<Id>,
    pub options: Options,
}

/// A reusable sign-in.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Identity {
    pub id: Id,
    pub label: String,
    pub username: String,
    pub password: Option<SecretRef>,
    pub key: Option<Id>,
}

/// A key pair. The private half lives behind `private` (a secret) or stays in the file at `path`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Key {
    pub id: Id,
    pub label: String,
    pub algorithm: String,
    pub public: String,
    pub certificate: Option<String>,
    pub private: Option<SecretRef>,
    pub path: Option<String>,
    pub passphrase: Option<SecretRef>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Snippet {
    pub id: Id,
    pub label: String,
    pub script: String,
    pub package: String,
    pub tags: Vec<String>,
    pub targets: Vec<Id>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ForwardKind {
    #[default]
    Local,
    Remote,
    Dynamic,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Forward {
    pub id: Id,
    pub label: String,
    pub kind: ForwardKind,
    pub host: Id,
    pub bind_address: String,
    pub bind_port: u16,
    pub target_host: String,
    pub target_port: u16,
    pub auto_start: bool,
    pub order: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum MacroStep {
    Type {
        text: String,
    },
    Wait {
        ms: u64,
    },
    /// Wait until this text appears, or stop after `timeout_ms`.
    Expect {
        text: String,
        timeout_ms: u64,
    },
    Run {
        macro_id: Id,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Macro {
    pub id: Id,
    pub label: String,
    pub folder: String,
    /// The pause between one step and the next.
    pub delay_ms: u64,
    pub steps: Vec<MacroStep>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct KnownHost {
    pub id: Id,
    /// `host` or `[host]:port`.
    pub host: String,
    pub algorithm: String,
    /// Base64 key body.
    pub key: String,
    pub added: i64,
}
