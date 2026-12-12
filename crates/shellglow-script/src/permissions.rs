// SPDX-License-Identifier: GPL-3.0-only
//! Capabilities, their scope, the decisions people make, and approvals kept for an exact script version.
//!
//! A script's metadata *requests* capabilities; only a person (or a persisted approval of the exact same
//! script, dependencies, scope and policy) *grants* them, and every use is checked here by Rust code.

use crate::error::{Error, Result, lock};
use crate::policy::hex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::Mutex;

/// One thing a script may be allowed to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Capability {
    #[serde(rename = "hosts.read")]
    HostsRead,
    #[serde(rename = "groups.read")]
    GroupsRead,
    #[serde(rename = "sessions.connect")]
    SessionsConnect,
    #[serde(rename = "sessions.execute")]
    SessionsExecute,
    #[serde(rename = "sessions.interactive")]
    SessionsInteractive,
    #[serde(rename = "sessions.output")]
    SessionsOutput,
    #[serde(rename = "files.remote.read")]
    FilesRemoteRead,
    #[serde(rename = "files.remote.write")]
    FilesRemoteWrite,
    #[serde(rename = "files.local.read")]
    FilesLocalRead,
    #[serde(rename = "files.local.write")]
    FilesLocalWrite,
    #[serde(rename = "transfers.upload")]
    TransfersUpload,
    #[serde(rename = "transfers.download")]
    TransfersDownload,
    #[serde(rename = "reports.export")]
    ReportsExport,
    #[serde(rename = "notifications.show")]
    NotificationsShow,
    #[serde(rename = "schedules.create")]
    SchedulesCreate,
}

/// How much a capability lets a script do. People see high-authority capabilities marked as such.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Authority {
    /// Reads Shellglow's own non-sensitive data, or shows something to the person.
    Low,
    /// Reads from servers or this computer.
    Medium,
    /// Changes servers or this computer, runs arbitrary commands, or types into a person's terminal.
    High,
}

/// What a capability's scope is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeKind {
    None,
    Host,
    Terminal,
    LocalRead,
    LocalWrite,
    /// A host and a local path (transfers).
    HostAndLocalRead,
    HostAndLocalWrite,
}

impl Capability {
    pub const ALL: [Capability; 15] = [
        Self::HostsRead,
        Self::GroupsRead,
        Self::SessionsConnect,
        Self::SessionsExecute,
        Self::SessionsInteractive,
        Self::SessionsOutput,
        Self::FilesRemoteRead,
        Self::FilesRemoteWrite,
        Self::FilesLocalRead,
        Self::FilesLocalWrite,
        Self::TransfersUpload,
        Self::TransfersDownload,
        Self::ReportsExport,
        Self::NotificationsShow,
        Self::SchedulesCreate,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::HostsRead => "hosts.read",
            Self::GroupsRead => "groups.read",
            Self::SessionsConnect => "sessions.connect",
            Self::SessionsExecute => "sessions.execute",
            Self::SessionsInteractive => "sessions.interactive",
            Self::SessionsOutput => "sessions.output",
            Self::FilesRemoteRead => "files.remote.read",
            Self::FilesRemoteWrite => "files.remote.write",
            Self::FilesLocalRead => "files.local.read",
            Self::FilesLocalWrite => "files.local.write",
            Self::TransfersUpload => "transfers.upload",
            Self::TransfersDownload => "transfers.download",
            Self::ReportsExport => "reports.export",
            Self::NotificationsShow => "notifications.show",
            Self::SchedulesCreate => "schedules.create",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.name() == name)
    }

    pub fn authority(self) -> Authority {
        match self {
            Self::HostsRead | Self::GroupsRead | Self::NotificationsShow => Authority::Low,
            Self::SessionsConnect | Self::FilesRemoteRead | Self::FilesLocalRead | Self::SessionsOutput => {
                Authority::Medium
            }
            Self::TransfersDownload | Self::ReportsExport => Authority::Medium,
            // Running any command is never the same as reading: it can change anything the account can.
            Self::SessionsExecute
            | Self::SessionsInteractive
            | Self::FilesRemoteWrite
            | Self::FilesLocalWrite
            | Self::TransfersUpload
            | Self::SchedulesCreate => Authority::High,
        }
    }

    /// What people are told the capability lets a script do.
    pub fn description(self) -> &'static str {
        match self {
            Self::HostsRead => {
                "See saved hosts: names, addresses, protocols, groups and tags (never passwords or keys)"
            }
            Self::GroupsRead => "See host groups",
            Self::SessionsConnect => "Open its own connections to the approved hosts",
            Self::SessionsExecute => "Run any command on the approved hosts, with your account there",
            Self::SessionsInteractive => "Type into the terminal sessions you selected",
            Self::SessionsOutput => "Read what the terminal sessions you selected show",
            Self::FilesRemoteRead => "Read files on the approved hosts",
            Self::FilesRemoteWrite => "Create, change and rename files on the approved hosts",
            Self::FilesLocalRead => "Read files in the approved folders on this computer",
            Self::FilesLocalWrite => "Create and change files in the approved folders on this computer",
            Self::TransfersUpload => "Send files from the approved folders to the approved hosts",
            Self::TransfersDownload => "Fetch files from the approved hosts into the approved folders",
            Self::ReportsExport => "Save reports to a file",
            Self::NotificationsShow => "Show notifications",
            Self::SchedulesCreate => {
                "Nothing yet: kept for a later version, when a script may ask to run on a schedule"
            }
        }
    }

    pub fn scope(self) -> ScopeKind {
        match self {
            Self::HostsRead | Self::GroupsRead | Self::NotificationsShow | Self::SchedulesCreate => {
                ScopeKind::None
            }
            Self::SessionsConnect
            | Self::SessionsExecute
            | Self::FilesRemoteRead
            | Self::FilesRemoteWrite => ScopeKind::Host,
            Self::SessionsInteractive | Self::SessionsOutput => ScopeKind::Terminal,
            Self::FilesLocalRead => ScopeKind::LocalRead,
            Self::FilesLocalWrite | Self::ReportsExport => ScopeKind::LocalWrite,
            Self::TransfersUpload => ScopeKind::HostAndLocalRead,
            Self::TransfersDownload => ScopeKind::HostAndLocalWrite,
        }
    }
}

impl std::fmt::Display for Capability {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// What one use of a capability touches.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Resource {
    None,
    Host(String),
    Terminal { session: String },
    LocalPath(PathBuf),
    HostAndPath { host: String, path: PathBuf },
}

/// A person's answer to a permission request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    /// Just this one use (runtime questions only); before a run it means "this execution".
    AllowOnce,
    /// Everything requested, until this execution ends.
    AllowExecution,
    /// Everything requested, for this exact script version, dependencies, scope and policy. Kept.
    AllowVersion,
    Deny,
}

/// What has been granted to one execution.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Grants {
    pub capabilities: BTreeSet<Capability>,
    /// Host ids.
    pub hosts: BTreeSet<String>,
    /// Terminal sessions the person selected.
    pub terminals: BTreeSet<String>,
    /// Folders (absolute, links followed) and everything in them.
    pub local_read: Vec<PathBuf>,
    pub local_write: Vec<PathBuf>,
    /// What a person allowed during the run: each for the one capability they were asked about.
    #[serde(skip)]
    extra: Vec<(Capability, Resource)>,
}

/// The answer of a permission check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Check {
    Allowed,
    /// Outside what was granted; a person may still be asked (never during a scheduled run).
    Ask(String),
    Denied(String),
}

/// Folders a script may never reach, whatever was approved: Shellglow's own data (vault, database, approvals).
#[derive(Clone, Debug, Default)]
pub struct Forbidden(pub Vec<PathBuf>);

/// The server and share a Windows path names, in lower case. Windows signs in to the server with the person's
/// own account as soon as anything looks at such a path.
pub fn network_share(path: &Path) -> Option<(String, String)> {
    let Some(Component::Prefix(p)) = path.components().next() else { return None };
    match p.kind() {
        Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => {
            Some((server.to_string_lossy().to_lowercase(), share.to_string_lossy().to_lowercase()))
        }
        _ => None,
    }
}

/// Whether a server's name plainly means this computer. Its shares are another way to the same files, which
/// couldn't be told from the folders no script may reach.
fn is_this_computer(server: &str) -> bool {
    let server = server.trim_end_matches('.');
    let first = server.split('.').next().unwrap_or_default();
    let own = std::env::var("COMPUTERNAME").unwrap_or_default().to_lowercase();
    server == "localhost"
        || server.ends_with(".localhost")
        || server == "--1.ipv6-literal.net"
        || server == "0-0-0-0-0-0-0-1.ipv6-literal.net"
        || server.parse::<std::net::IpAddr>().is_ok_and(|a| a.is_loopback() || a.is_unspecified())
        || (!own.is_empty() && first == own)
}

/// Why Windows would take a path for something else than the file it seems to name. Elsewhere a name is a name.
fn misread(path: &Path) -> Option<&'static str> {
    if !cfg!(windows) {
        return None;
    }
    for c in path.components() {
        match c {
            Component::Prefix(p) => match p.kind() {
                Prefix::DeviceNS(_) | Prefix::Verbatim(_) => return Some("a device isn't a file"),
                _ => {}
            },
            Component::Normal(name) => {
                let name = name.to_string_lossy();
                // `a.txt:b` is a hidden part of `a.txt`, and `folder::$INDEX_ALLOCATION` is the folder itself.
                if name.contains(':') {
                    return Some("a name can't hold ':'");
                }
                // Only after `\\?\`, where it would be part of the name until the path is used without that.
                if name.contains('/') {
                    return Some("a name can't hold '/'");
                }
                if name.ends_with(['.', ' ']) {
                    return Some("a name can't end in a dot or a space");
                }
                if is_device(&name) {
                    return Some("a device isn't a file");
                }
            }
            Component::RootDir | Component::CurDir | Component::ParentDir => {}
        }
    }
    None
}

/// The names Windows keeps for devices in every folder, whatever extension follows.
fn is_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end().to_uppercase();
    if ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&stem.as_str()) {
        return true;
    }
    let number = stem.strip_prefix("COM").or_else(|| stem.strip_prefix("LPT"));
    let mut number = number.unwrap_or_default().chars();
    matches!((number.next(), number.next()), (Some('0'..='9' | '¹' | '²' | '³'), None))
}

/// Resolves a local path the way the operating system will: absolute, `..` refused, links in the part that
/// exists followed. A path Windows would read in a way of its own is refused.
pub fn resolve_local(path: &Path) -> Result<PathBuf> {
    if !path.is_absolute() {
        return Err(Error::Invalid("a local path must be absolute".into()));
    }
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(Error::Invalid("a local path may not contain '..'".into()));
    }
    if let Some(why) = misread(path) {
        return Err(Error::Invalid(why.into()));
    }
    let mut existing = path.to_path_buf();
    let mut rest: Vec<std::ffi::OsString> = Vec::new();
    loop {
        match std::fs::canonicalize(&existing) {
            Ok(real) => {
                let mut out = real;
                for part in rest.iter().rev() {
                    out.push(part);
                }
                return Ok(strip_verbatim(out));
            }
            Err(_) => {
                let Some(name) = existing.file_name().map(std::ffi::OsStr::to_os_string) else {
                    return Err(Error::Invalid("that path can't be reached".into()));
                };
                rest.push(name);
                if !existing.pop() {
                    return Err(Error::Invalid("that path can't be reached".into()));
                }
            }
        }
    }
}

/// `\\?\C:\x` → `C:\x`, so paths compare the same however they were found.
fn strip_verbatim(p: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        let s = p.to_string_lossy();
        if let Some(rest) = s.strip_prefix(r"\\?\")
            && !rest.starts_with("UNC\\")
        {
            return PathBuf::from(rest);
        }
    }
    p
}

fn same_or_inside(path: &Path, root: &Path) -> bool {
    #[cfg(windows)]
    {
        let (p, r) = (path.to_string_lossy().to_lowercase(), root.to_string_lossy().to_lowercase());
        Path::new(&p).starts_with(Path::new(&r))
    }
    #[cfg(not(windows))]
    {
        path.starts_with(root)
    }
}

/// Two checks as one: a refusal of either refuses, so approving a host never lets a forbidden path through.
fn both(a: Check, b: Check) -> Check {
    match (a, b) {
        (Check::Denied(w), _) | (_, Check::Denied(w)) => Check::Denied(w),
        (Check::Ask(x), Check::Ask(y)) => Check::Ask(format!("{x}; {y}")),
        (Check::Ask(w), _) | (_, Check::Ask(w)) => Check::Ask(w),
        _ => Check::Allowed,
    }
}

impl Grants {
    /// Whether a use is inside what was granted. `forbidden` always wins.
    pub fn check(&self, cap: Capability, resource: &Resource, forbidden: &Forbidden) -> Check {
        if !self.capabilities.contains(&cap) {
            return Check::Denied(format!("the script wasn't given '{cap}'"));
        }
        let inside_local = |p: &Path, roots: &[PathBuf]| -> Check {
            let Ok(real) = resolve_local(p) else {
                return Check::Denied("that local path isn't allowed".into());
            };
            // Asked here too: a drive letter may stand for such a share.
            if network_share(&real).is_some_and(|(server, _)| is_this_computer(&server)) {
                return Check::Denied("a share of this computer isn't reachable by scripts".into());
            }
            if forbidden.0.iter().any(|f| same_or_inside(&real, f)) {
                return Check::Denied("Shellglow's own files are never reachable by scripts".into());
            }
            if roots.iter().any(|r| same_or_inside(&real, r)) {
                Check::Allowed
            } else {
                Check::Ask(format!("'{}' is outside the approved folders", real.display()))
            }
        };
        // Allowed during the run, for this capability only.
        let extra = |covers: &dyn Fn(&Resource) -> bool| -> bool {
            self.extra.iter().any(|(c, r)| *c == cap && covers(r))
        };
        let in_extra = |p: &Path, root: &Path| resolve_local(p).is_ok_and(|p| same_or_inside(&p, root));
        let host_ok = |h: &str| -> Check {
            if self.hosts.contains(h) || extra(&|r| matches!(r, Resource::Host(x) if x == h)) {
                Check::Allowed
            } else {
                Check::Ask(format!("host '{h}' wasn't approved for this script"))
            }
        };
        let answer = match (cap.scope(), resource) {
            (ScopeKind::None, _) => Check::Allowed,
            (ScopeKind::Host, Resource::Host(h)) => host_ok(h),
            (ScopeKind::Terminal, Resource::Terminal { session }) => {
                if self.terminals.contains(session) {
                    Check::Allowed
                } else {
                    // Never a terminal the person didn't pick, and never asked for mid-run.
                    Check::Denied("that terminal wasn't selected for this script".into())
                }
            }
            (ScopeKind::LocalRead, Resource::LocalPath(p)) => inside_local(p, &self.local_read),
            (ScopeKind::LocalWrite, Resource::LocalPath(p)) => inside_local(p, &self.local_write),
            (ScopeKind::HostAndLocalRead, Resource::HostAndPath { host, path }) => {
                both(host_ok(host), inside_local(path, &self.local_read))
            }
            (ScopeKind::HostAndLocalWrite, Resource::HostAndPath { host, path }) => {
                both(host_ok(host), inside_local(path, &self.local_write))
            }
            _ => Check::Denied(format!("'{cap}' was used on the wrong kind of thing")),
        };
        // Only a question can have been answered before; a refusal stays one.
        let answered = |r: &Resource| match (r, resource) {
            (Resource::LocalPath(root), Resource::LocalPath(p)) => in_extra(p, root),
            (Resource::HostAndPath { host: h, path: root }, Resource::HostAndPath { host, path }) => {
                h == host && in_extra(path, root)
            }
            _ => false,
        };
        if matches!(answer, Check::Ask(_)) && extra(&answered) { Check::Allowed } else { answer }
    }

    /// Whether a person allowed anything on this network share.
    pub fn names_share(&self, share: &(String, String)) -> bool {
        self.local_read.iter().chain(&self.local_write).any(|p| network_share(p).as_ref() == Some(share))
    }

    /// Adds one resource after a person allowed it mid-run, for the capability they were asked about and no
    /// other: a host allowed for connecting is still a question when a command is to run there.
    pub fn widen(&mut self, cap: Capability, resource: &Resource) {
        let real = |p: &PathBuf| resolve_local(p).unwrap_or_else(|_| p.clone());
        let r = match resource {
            Resource::Host(h) => Resource::Host(h.clone()),
            Resource::LocalPath(p) => Resource::LocalPath(real(p)),
            Resource::HostAndPath { host, path } => {
                Resource::HostAndPath { host: host.clone(), path: real(path) }
            }
            // Never a question.
            Resource::None | Resource::Terminal { .. } => return,
        };
        self.extra.push((cap, r));
    }
}

/// A capability as people are shown it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilityInfo {
    pub capability: Capability,
    pub authority: Authority,
    pub description: String,
}

impl From<Capability> for CapabilityInfo {
    fn from(c: Capability) -> Self {
        Self { capability: c, authority: c.authority(), description: c.description().to_string() }
    }
}

/// A host as a permission request shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostRef {
    pub id: String,
    pub label: String,
}

/// What a person is asked before a script runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermissionRequest {
    pub execution_id: String,
    pub script_id: String,
    pub script_name: String,
    pub script_version: String,
    pub content_hash: String,
    /// Module name → content hash.
    pub dependencies: BTreeMap<String, String>,
    pub required: Vec<CapabilityInfo>,
    pub optional: Vec<CapabilityInfo>,
    pub hosts: Vec<HostRef>,
    pub terminals: Vec<String>,
    pub local_read: Vec<PathBuf>,
    pub local_write: Vec<PathBuf>,
    /// The key that signed the script, when it was signed by a trusted key.
    pub signed_by: Option<String>,
    /// Whether "allow this version" may be offered (policy can forbid keeping approvals).
    pub can_persist: bool,
    /// Plain warnings to show with the request.
    pub notes: Vec<String>,
}

impl PermissionRequest {
    pub fn high_authority(&self) -> bool {
        self.required.iter().chain(&self.optional).any(|c| c.authority == Authority::High)
    }
}

/// An approval kept for one exact script version. Any change to the script, its modules, what it asks for,
/// the scope or policy makes it stop matching.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalRecord {
    pub script_id: String,
    pub script_version: String,
    pub content_hash: String,
    pub dependencies: BTreeMap<String, String>,
    pub capabilities: BTreeSet<Capability>,
    pub hosts: BTreeSet<String>,
    pub local_read: Vec<PathBuf>,
    pub local_write: Vec<PathBuf>,
    /// What was granted: everything required, and the optional capabilities the person allowed.
    pub granted: BTreeSet<Capability>,
    pub policy: String,
    /// Seconds since 1970.
    pub approved_at: i64,
}

/// What a stored approval must match.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApprovalKey<'a> {
    pub script_id: &'a str,
    pub content_hash: &'a str,
    pub dependencies: &'a BTreeMap<String, String>,
    pub capabilities: &'a BTreeSet<Capability>,
    pub hosts: &'a BTreeSet<String>,
    pub local_read: &'a [PathBuf],
    pub local_write: &'a [PathBuf],
    pub policy: &'a str,
}

impl ApprovalRecord {
    /// Whether this approval covers the key: same script content, same dependencies, same policy, the same
    /// capabilities (what a changed script asks for is a new question), and scope within what was approved.
    pub fn covers(&self, k: &ApprovalKey<'_>) -> bool {
        let inside = |want: &[PathBuf], have: &[PathBuf]| {
            want.iter().all(|w| have.iter().any(|h| same_or_inside(w, h)))
        };
        self.script_id == k.script_id
            && self.content_hash == k.content_hash
            && &self.dependencies == k.dependencies
            && self.policy == k.policy
            && &self.capabilities == k.capabilities
            && k.hosts.is_subset(&self.hosts)
            && inside(k.local_read, &self.local_read)
            && inside(k.local_write, &self.local_write)
    }
}

/// Approvals kept on disk (`approvals.json`), written whole and replaced atomically.
pub struct ApprovalStore {
    path: Option<PathBuf>,
    records: Mutex<Vec<ApprovalRecord>>,
}

impl ApprovalStore {
    /// Kept only in memory (tests, or when policy forbids keeping approvals).
    pub fn memory() -> Self {
        Self { path: None, records: Mutex::new(Vec::new()) }
    }

    /// Loads `path`. A damaged file is set aside and nothing is approved, which only means asking again. One
    /// that is there but can't be read is an error, since starting empty would replace it.
    pub fn open(path: PathBuf) -> Result<Self> {
        let records = crate::registry::read_store(&path)?;
        Ok(Self { path: Some(path), records: Mutex::new(records) })
    }

    pub fn find(&self, key: &ApprovalKey<'_>) -> Option<ApprovalRecord> {
        lock(&self.records).iter().find(|r| r.covers(key)).cloned()
    }

    /// Keeps an approval. Approvals of other versions of the script go (they no longer match); ones of the same
    /// version with another scope stay, since a schedule may rely on them.
    pub fn keep(&self, record: ApprovalRecord) -> Result<()> {
        let mut live = lock(&self.records);
        let mut all = live.clone();
        all.retain(|r| {
            let same_version = r.content_hash == record.content_hash
                && r.dependencies == record.dependencies
                && r.policy == record.policy;
            let same_scope = r.hosts == record.hosts
                && r.local_read == record.local_read
                && r.local_write == record.local_write;
            r.script_id != record.script_id || (same_version && !same_scope)
        });
        all.push(record);
        self.save(&all)?;
        // Counts only once it is written: an approval that couldn't be kept was never given.
        *live = all;
        Ok(())
    }

    /// Forgets every approval of a script. Returns how many there were. On an error all of them still stand,
    /// in memory and on disk, so it can be tried again.
    pub fn revoke(&self, script_id: &str) -> Result<usize> {
        let mut live = lock(&self.records);
        let all: Vec<_> = live.iter().filter(|r| r.script_id != script_id).cloned().collect();
        let gone = live.len() - all.len();
        self.save(&all)?;
        *live = all;
        Ok(gone)
    }

    pub fn list(&self) -> Vec<ApprovalRecord> {
        lock(&self.records).clone()
    }

    fn save(&self, all: &[ApprovalRecord]) -> Result<()> {
        let Some(path) = &self.path else { return Ok(()) };
        crate::registry::write_atomic(path, &serde_json::to_vec_pretty(all)?)
    }
}

/// SHA-256 of some bytes, as lowercase hex.
pub fn content_hash(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_names() {
        for n in ["nul", "CON.txt", "Aux .log", "com1", "LPT9.a.b", "COM¹", "conin$"] {
            assert!(is_device(n), "{n}");
        }
        for n in ["null", "console", "com", "com10", "lpt", "a.con", "コン", ""] {
            assert!(!is_device(n), "{n}");
        }
    }

    #[test]
    fn this_computer_by_name() {
        for n in ["localhost", "localhost.", "127.0.0.1", "127.8.9.1", "0.0.0.0", "--1.ipv6-literal.net"] {
            assert!(is_this_computer(n), "{n}");
        }
        for n in ["nas", "10.0.0.1", "localhost.example.org", ""] {
            assert!(!is_this_computer(n), "{n}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn shares_are_one_however_they_are_written() {
        let nas = Some(("nas".to_string(), "data".to_string()));
        for p in [r"\\nas\data\x", "//NAS/Data/x", r"\\?\UNC\nas\data\x"] {
            assert_eq!(network_share(Path::new(p)), nas, "{p}");
        }
        assert_eq!(network_share(Path::new(r"C:\nas\data")), None);
        let g = Grants { local_write: vec![r"\\?\UNC\nas\data\work".into()], ..Grants::default() };
        assert!(g.names_share(&("nas".into(), "data".into())));
        assert!(!g.names_share(&("nas".into(), "other".into())));
    }
}
