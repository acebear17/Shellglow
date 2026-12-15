// SPDX-License-Identifier: GPL-3.0-only
//! The organisation's host directory (ADR 0004 M3, M4): hosts and groups a file that policy points at
//! (`hosts.managed_source`) lists, shown read-only under "Managed by your organisation".
//!
//! - The file follows `policy/managed-hosts.schema.json`. Passwords are references to a password manager
//!   (or `ask`), never values; a file holding anything else is refused as a whole.
//! - It is fetched with the rules of [`crate::assets`]: `https://`, a local path or a UNC path; `http://` is
//!   refused; no cookies, credentials or redirects.
//! - The last good copy is kept in the profile. Start-up reads only that copy; a bad or unreachable file
//!   keeps the last good one.

use crate::model::{Group, Host, Protocol};
use crate::secret::SecretRef;
use crate::update::Web;
use crate::{Error, Result};
use serde::Deserialize;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// The id of the group every managed host and group sits in.
pub const GROUP: &str = "managed";
/// What the ids of managed hosts and groups start with.
pub const PREFIX: &str = "managed:";
/// The largest directory taken.
pub const MAX_BYTES: usize = 4 * 1024 * 1024;
/// The most hosts and groups taken.
const MAX_ENTRIES: usize = 20_000;
/// The kinds of host a directory may list: ones that reach a server. Local shells, serial ports, WSL and
/// folders on this computer are each person's own.
pub const KINDS: [Protocol; 14] = [
    Protocol::Ssh,
    Protocol::Mosh,
    Protocol::Telnet,
    Protocol::Rlogin,
    Protocol::Sftp,
    Protocol::Ftp,
    Protocol::S3,
    Protocol::WebDav,
    Protocol::AzureBlob,
    Protocol::Gcs,
    Protocol::Vnc,
    Protocol::Rdp,
    Protocol::Xdmcp,
    Protocol::Browser,
];

/// Whether a host or group belongs to the organisation's directory.
#[must_use]
pub fn is_managed(id: &str) -> bool {
    id == GROUP || id.starts_with(PREFIX)
}

/// The organisation's hosts and groups.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Directory {
    pub groups: Vec<Group>,
    pub hosts: Vec<Host>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    version: u32,
    #[serde(default)]
    groups: Vec<FileGroup>,
    #[serde(default)]
    hosts: Vec<FileHost>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileGroup {
    id: String,
    name: String,
    #[serde(default)]
    parent: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileHost {
    id: String,
    #[serde(default)]
    label: String,
    #[serde(default)]
    address: String,
    #[serde(default)]
    protocol: Option<String>,
    #[serde(default)]
    port: Option<u16>,
    #[serde(default)]
    username: Option<String>,
    /// A password manager's reference (`op://…`, `pass://…`, `passbolt://…`, `bw://…`) or `ask`.
    #[serde(default)]
    password: Option<String>,
    #[serde(default)]
    group: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    notes: String,
}

fn bad(why: impl Into<String>) -> Error {
    Error::Invalid(format!("the host directory was refused: {}", why.into()))
}

/// An id in the file: short, and only letters, digits and `-_.`.
fn id_ok(id: &str) -> bool {
    !id.is_empty() && id.len() <= 128 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

/// Text shown in a list: one line, no control characters, not too long.
fn line(text: &str, most: usize) -> Result<String> {
    if text.chars().count() > most || text.contains(char::is_control) {
        return Err(bad("a name or note is too long or holds control characters"));
    }
    Ok(text.trim().to_string())
}

/// Reads a directory and checks it against the schema and every rule. Nothing of a refused file is used.
pub fn parse(bytes: &[u8]) -> Result<Directory> {
    if bytes.len() > MAX_BYTES {
        return Err(bad("it is bigger than 4 MB"));
    }
    let file: File =
        serde_json::from_slice(bytes).map_err(|e| bad(format!("it doesn't follow the schema ({e})")))?;
    if file.version != 1 {
        return Err(bad(format!("version {} isn't known; this copy reads version 1", file.version)));
    }
    if file.groups.len() + file.hosts.len() > MAX_ENTRIES {
        return Err(bad("it lists too many hosts and groups"));
    }
    let mut ids = BTreeSet::new();
    let mut groups = Vec::with_capacity(file.groups.len() + 1);
    groups.push(Group { id: GROUP.into(), name: "Managed by your organisation".into(), ..Group::default() });
    let group_ids: BTreeSet<&str> = file.groups.iter().map(|g| g.id.as_str()).collect();
    let within = |g: &Option<String>| -> Result<Option<String>> {
        match g.as_deref() {
            None => Ok(Some(GROUP.into())),
            Some(g) if group_ids.contains(g) => Ok(Some(format!("{PREFIX}{g}"))),
            Some(_) => Err(bad("a group it names isn't in the file")),
        }
    };
    for g in &file.groups {
        if !id_ok(&g.id) || !ids.insert(format!("g{}", g.id)) {
            return Err(bad("a group's id is missing, repeated or holds other characters"));
        }
        let name = line(&g.name, 200)?;
        if name.is_empty() {
            return Err(bad("a group has no name"));
        }
        groups.push(Group {
            id: format!("{PREFIX}{}", g.id),
            name,
            parent: within(&g.parent)?,
            ..Group::default()
        });
    }
    // Every group must reach the top: none may sit inside itself.
    for g in &groups {
        let mut at = g.parent.clone();
        let mut steps = 0;
        while let Some(p) = at.filter(|p| p != GROUP) {
            steps += 1;
            if steps > groups.len() {
                return Err(bad("a group is inside itself"));
            }
            at = groups.iter().find(|x| x.id == p).and_then(|x| x.parent.clone());
        }
    }
    let mut hosts = Vec::with_capacity(file.hosts.len());
    for f in file.hosts {
        if !id_ok(&f.id) || !ids.insert(format!("h{}", f.id)) {
            return Err(bad("a host's id is missing, repeated or holds other characters"));
        }
        let protocol = match f.protocol.as_deref() {
            None => Protocol::Ssh,
            Some(p) => KINDS
                .into_iter()
                .find(|k| k.id() == p)
                .ok_or_else(|| bad(format!("the kind of host {p:?} isn't one a directory may list")))?,
        };
        let password = match f.password.as_deref() {
            None => None,
            Some(r) => match r.parse::<SecretRef>() {
                // A value in the built-in vault belongs to one person; the directory only names managers.
                Ok(SecretRef::Vault(_)) | Err(_) => {
                    return Err(bad(
                        "a password must be a password manager's reference or \"ask\", never a value",
                    ));
                }
                Ok(r) => Some(r),
            },
        };
        let mut h = Host {
            id: format!("{PREFIX}{}", f.id),
            address: line(&f.address, 255)?,
            protocol,
            group: within(&f.group)?,
            notes: line(&f.notes, 2000)?,
            ..Host::default()
        };
        h.label = match line(&f.label, 200)? {
            l if l.is_empty() => h.address.clone(),
            l => l,
        };
        h.tags = f.tags.iter().map(|t| line(t, 64)).collect::<Result<_>>()?;
        h.options.port = f.port;
        h.options.username = f.username.as_deref().map(|u| line(u, 128)).transpose()?;
        h.options.password = password;
        if let Some((field, why)) = crate::hosts::validate(&h).first() {
            return Err(bad(format!("host {}: {field}: {why}", f.id)));
        }
        hosts.push(h);
    }
    Ok(Directory { groups, hosts })
}

/// Where the last good copy for this source is kept.
fn kept_name(profile: &Path, source: &str) -> PathBuf {
    let key = crate::assets::sha256(source.trim().as_bytes());
    profile.join(crate::assets::FOLDER).join(format!("hosts-{}.json", key.get(..32).unwrap_or(&key)))
}

/// The last good copy, when there is one. Instant: start-up never waits for a network or a share.
#[must_use]
pub fn kept(profile: &Path, source: &str) -> Directory {
    if source.trim().is_empty() {
        return Directory::default();
    }
    std::fs::read(kept_name(profile, source)).ok().and_then(|b| parse(&b).ok()).unwrap_or_default()
}

/// Gets the directory, checks it and keeps it. A refused or unreachable file leaves the kept copy as it was.
pub async fn fetch(profile: &Path, web: Option<&dyn Web>, source: &str) -> Result<Directory> {
    let place = crate::assets::place(source)?;
    let bytes = crate::assets::read(web, place, "application/json", MAX_BYTES).await?;
    let directory = parse(&bytes)?;
    let path = kept_name(profile, source);
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    crate::store::write_private(&path, &bytes)?;
    Ok(directory)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = r#"{
        "version": 1,
        "groups": [{"id": "prod", "name": "Production"}, {"id": "eu", "name": "Europe", "parent": "prod"}],
        "hosts": [
            {"id": "web1", "label": "Web", "address": "web1.acme.example", "port": 2222, "username": "deploy",
             "password": "op://Work/web1/password", "group": "eu", "tags": ["prod"]},
            {"id": "db", "address": "db.acme.example", "password": "ask"}
        ]
    }"#;

    #[test]
    fn a_directory_that_follows_the_schema_is_read_into_read_only_hosts() {
        let d = parse(GOOD.as_bytes()).unwrap();
        let ids: Vec<_> = d.groups.iter().map(|g| (g.id.as_str(), g.parent.as_deref())).collect();
        assert_eq!(
            ids,
            [("managed", None), ("managed:prod", Some("managed")), ("managed:eu", Some("managed:prod"))]
        );
        assert_eq!(d.groups.first().unwrap().name, "Managed by your organisation");
        let web = d.hosts.first().unwrap();
        assert_eq!((web.id.as_str(), web.group.as_deref()), ("managed:web1", Some("managed:eu")));
        assert_eq!(web.options.port, Some(2222));
        assert_eq!(web.options.password, Some(SecretRef::OnePassword("op://Work/web1/password".into())));
        let db = d.hosts.get(1).unwrap();
        assert_eq!((db.label.as_str(), db.group.as_deref()), ("db.acme.example", Some("managed")));
        assert!(d.hosts.iter().all(|h| is_managed(&h.id)) && d.groups.iter().all(|g| is_managed(&g.id)));
    }

    #[test]
    fn a_directory_that_breaks_the_schema_or_holds_a_secret_is_refused_whole() {
        for bad in [
            "not json",
            r#"{"hosts": []}"#,
            r#"{"version": 2}"#,
            r#"{"version": 1, "extra": true}"#,
            r#"{"version": 1, "hosts": [{"id": "a", "address": "a", "colour": "red"}]}"#,
            r#"{"version": 1, "hosts": [{"id": "a", "address": "a", "password": "hunter2"}]}"#,
            r#"{"version": 1, "hosts": [{"id": "a", "address": "a", "password": "vault:mine"}]}"#,
            r#"{"version": 1, "hosts": [{"id": "a b", "address": "a"}]}"#,
            r#"{"version": 1, "hosts": [{"id": "a", "address": "a"}, {"id": "a", "address": "b"}]}"#,
            r#"{"version": 1, "hosts": [{"id": "a", "address": "a", "group": "nowhere"}]}"#,
            r#"{"version": 1, "hosts": [{"id": "a", "address": "a", "protocol": "gopher"}]}"#,
            r#"{"version": 1, "hosts": [{"id": "a", "address": "a", "protocol": "shell"}]}"#,
            r#"{"version": 1, "hosts": [{"id": "a", "address": ""}]}"#,
            r#"{"version": 1, "hosts": [{"id": "a", "address": "a", "label": "x\u001b[2J"}]}"#,
            r#"{"version": 1, "groups": [{"id": "a", "name": "A", "parent": "b"}, {"id": "b", "name": "B", "parent": "a"}]}"#,
        ] {
            let e = parse(bad.as_bytes()).unwrap_err();
            assert!(matches!(e, Error::Invalid(_)), "{bad}: {e}");
            assert!(!e.to_string().contains("hunter2"), "a refused value is never repeated");
        }
    }

    #[test]
    fn the_published_schema_names_every_field_the_reader_takes() {
        let schema: serde_json::Value =
            serde_json::from_str(include_str!("../../../policy/managed-hosts.schema.json")).unwrap();
        let fields = |at: &str| -> BTreeSet<String> {
            schema
                .pointer(at)
                .and_then(|v| v.as_object())
                .map(|o| o.keys().cloned().collect())
                .unwrap_or_default()
        };
        let set = |v: &[&str]| v.iter().map(|s| (*s).to_string()).collect::<BTreeSet<_>>();
        assert_eq!(fields("/properties"), set(&["version", "groups", "hosts"]));
        assert_eq!(fields("/$defs/group/properties"), set(&["id", "name", "parent"]));
        assert_eq!(
            fields("/$defs/host/properties"),
            set(&[
                "id", "label", "address", "protocol", "port", "username", "password", "group", "tags",
                "notes"
            ])
        );
        let kinds: Vec<&str> = schema
            .pointer("/$defs/host/properties/protocol/enum")
            .and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|v| v.as_str()).collect())
            .unwrap_or_default();
        assert_eq!(kinds, KINDS.iter().map(|p| p.id()).collect::<Vec<_>>());
        // The example in the file follows it.
        let example = schema.pointer("/examples/0").unwrap().to_string();
        assert!(parse(example.as_bytes()).is_ok());
    }

    #[tokio::test]
    async fn a_bad_or_unreachable_file_keeps_the_last_good_copy() {
        let profile = std::env::temp_dir().join("shellglow-managed-test").join(crate::model::new_id());
        let file = profile.join("source.json");
        std::fs::create_dir_all(&profile).unwrap();
        let source = file.to_string_lossy().into_owned();
        assert_eq!(kept(&profile, &source), Directory::default(), "nothing kept yet");
        std::fs::write(&file, GOOD).unwrap();
        let first = fetch(&profile, None, &source).await.unwrap();
        assert_eq!(kept(&profile, &source), first);
        std::fs::write(
            &file,
            r#"{"version": 1, "hosts": [{"id": "a", "address": "a", "password": "hunter2"}]}"#,
        )
        .unwrap();
        assert!(fetch(&profile, None, &source).await.is_err());
        std::fs::remove_file(&file).unwrap();
        assert!(fetch(&profile, None, &source).await.is_err());
        assert_eq!(kept(&profile, &source), first, "the last good copy stays");
        assert!(fetch(&profile, None, "http://intranet.example/hosts.json").await.is_err(), "plain http");
        let _ = std::fs::remove_dir_all(&profile);
    }
}
