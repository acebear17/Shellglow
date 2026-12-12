// SPDX-License-Identifier: GPL-3.0-only
//! Shellglow's own files: bundles and single-host `.shellglow` files. They hold references to secrets,
//! never secrets. Anything read from one goes through `import::vet` before it is used.
//!
//! Version 2 files are TOML (ADR 0004 #3); version 1 files were JSON and are still read.

use crate::import::{Imported, is_hidden};
use crate::model::{
    Forward, Group, Host, Id, Identity, Key, KnownHost, Macro, Options, Protocol, Proxy, Snippet,
};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// The file layout this version writes, and the newest it can read.
pub const VERSION: u32 = 2;

/// Everything a person saved, or some of it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bundle {
    /// The layout's version; also what marks the file as Shellglow's.
    #[serde(rename = "shellglow", alias = "shellyard")]
    pub version: u32,
    /// In a single-host file, the host it is about. Others in it are hops.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub main: Option<Id>,
    pub hosts: Vec<Host>,
    pub groups: Vec<Group>,
    pub identities: Vec<Identity>,
    pub keys: Vec<Key>,
    pub snippets: Vec<Snippet>,
    pub forwards: Vec<Forward>,
    pub macros: Vec<Macro>,
    pub known_hosts: Vec<KnownHost>,
}

impl Default for Bundle {
    fn default() -> Self {
        Self {
            version: VERSION,
            main: None,
            hosts: Vec::new(),
            groups: Vec::new(),
            identities: Vec::new(),
            keys: Vec::new(),
            snippets: Vec::new(),
            forwards: Vec::new(),
            macros: Vec::new(),
            known_hosts: Vec::new(),
        }
    }
}

/// What [`Bundle::strip_personal`] takes out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Strip {
    /// References to passwords and keys, and the sign-ins made of them.
    pub secrets: bool,
    /// User names, and folders that may hold one.
    pub usernames: bool,
}

/// Overlay a group's or host's settings on what it inherits.
fn inherit(options: &mut Options, from: &Options) {
    macro_rules! take {
        ($($field:ident),* $(,)?) => {$( if options.$field.is_none() { options.$field.clone_from(&from.$field); } )*};
    }
    take!(port, username, identity, password, key, jump, proxy, env, startup_snippet, startup_macro, command);
    take!(keepalive_secs, compression, agent_auth, agent_forwarding, x11_forwarding, legacy_algorithms);
    take!(x11_untrusted);
    take!(
        post_quantum,
        monitoring,
        follow_folder,
        remote_folder,
        local_folder,
        theme,
        font_size,
        term,
        charset
    );
    take!(backspace_is_ctrl_h, log_output, paste_delay_ms, highlight, reconnect, lock_title, read_only);
}

/// The groups above a host, nearest first. A loop ends the list.
fn groups_above<'a>(host: &Host, group: impl Fn(&Id) -> Option<&'a Group>) -> Vec<&'a Group> {
    let mut out: Vec<&Group> = Vec::new();
    let mut seen: HashSet<&Id> = HashSet::new();
    let mut next = host.group.as_ref();
    while let Some(g) = next.and_then(&group) {
        if !seen.insert(&g.id) {
            break;
        }
        out.push(g);
        next = g.parent.as_ref();
    }
    out
}

/// A host's settings with everything its groups and sign-in hand down.
fn settle<'a>(
    host: &Host,
    group: impl Fn(&Id) -> Option<&'a Group>,
    identity: impl Fn(&Id) -> Option<&'a Identity>,
) -> Options {
    let mut options = host.options.clone();
    for g in groups_above(host, group) {
        inherit(&mut options, &g.options);
    }
    if let Some(i) = options.identity.as_ref().and_then(identity) {
        let username = Some(i.username.clone()).filter(|u| !u.is_empty());
        options.username = options.username.or(username);
        options.key = options.key.or_else(|| i.key.clone());
        options.password = options.password.or_else(|| i.password.clone());
    }
    options
}

/// Groups and sign-ins found by their ids, for working out many hosts at once. The first of an id wins, as
/// it does in [`Bundle::effective_options`].
pub(crate) struct Lookup<'a> {
    groups: HashMap<&'a Id, &'a Group>,
    identities: HashMap<&'a Id, &'a Identity>,
}

impl<'a> Lookup<'a> {
    pub(crate) fn new(groups: &'a [Group], identities: &'a [Identity]) -> Self {
        let mut out = Self { groups: HashMap::new(), identities: HashMap::new() };
        for g in groups {
            out.groups.entry(&g.id).or_insert(g);
        }
        for i in identities {
            out.identities.entry(&i.id).or_insert(i);
        }
        out
    }

    pub(crate) fn effective_options(&self, host: &Host) -> Options {
        settle(host, |id| self.groups.get(id).copied(), |id| self.identities.get(id).copied())
    }
}

fn options_of(bundle: &mut Bundle) -> impl Iterator<Item = &mut Options> {
    bundle.hosts.iter_mut().map(|h| &mut h.options).chain(bundle.groups.iter_mut().map(|g| &mut g.options))
}

impl Bundle {
    /// The groups above a host, nearest first. A loop ends the list.
    fn groups_above(&self, host: &Host) -> Vec<&Group> {
        groups_above(host, |id| self.groups.iter().find(|g| g.id == *id))
    }

    /// A host's settings with everything its groups and sign-in hand down.
    pub fn effective_options(&self, host: &Host) -> Options {
        settle(
            host,
            |id| self.groups.iter().find(|g| g.id == *id),
            |id| self.identities.iter().find(|i| i.id == *id),
        )
    }

    /// The names of the groups a host is in, outermost first.
    pub fn folder_of(&self, host: &Host) -> Vec<String> {
        self.groups_above(host).iter().rev().map(|g| g.name.clone()).collect()
    }

    /// One host with only what it needs: its hops, keys, sign-ins, snippets, macros and forwards. What its
    /// groups hand down is written into it.
    pub fn single(&self, id: &str) -> Result<Bundle> {
        let mut out = Bundle { main: Some(id.to_string()), ..Bundle::default() };
        let mut waiting = vec![id.to_string()];
        while let Some(next) = waiting.pop() {
            if out.hosts.iter().any(|h| h.id == next) {
                continue;
            }
            let Some(host) = self.hosts.iter().find(|h| h.id == next) else {
                if next == id {
                    return Err(Error::NotFound("that host is not saved".to_string()));
                }
                continue;
            };
            let mut host = host.clone();
            let mut options = host.options.clone();
            for group in self.groups_above(&host) {
                inherit(&mut options, &group.options);
            }
            host.options = options;
            host.group = None;
            waiting.extend(host.options.jump.iter().flatten().cloned());
            out.hosts.push(host);
        }
        out.hosts.iter_mut().filter_map(|h| h.options.jump.as_mut()).for_each(|jump| {
            jump.retain(|hop| self.hosts.iter().any(|h| h.id == *hop));
        });
        let wants = |pick: fn(&Options) -> &Option<Id>| -> HashSet<Id> {
            out.hosts.iter().filter_map(|h| pick(&h.options).clone()).collect()
        };
        let identities = wants(|o| &o.identity);
        let mut keys = wants(|o| &o.key);
        let snippets = wants(|o| &o.startup_snippet);
        let mut macros = wants(|o| &o.startup_macro);
        out.identities = self.identities.iter().filter(|i| identities.contains(&i.id)).cloned().collect();
        keys.extend(out.identities.iter().filter_map(|i| i.key.clone()));
        out.keys = self.keys.iter().filter(|k| keys.contains(&k.id)).cloned().collect();
        out.snippets = self.snippets.iter().filter(|s| snippets.contains(&s.id)).cloned().collect();
        out.snippets.iter_mut().for_each(|s| s.targets.clear());
        // A macro may run another one.
        loop {
            let inner = self.macros.iter().filter(|m| macros.contains(&m.id)).flat_map(|m| &m.steps);
            let called: Vec<Id> = inner
                .filter_map(|s| match s {
                    crate::model::MacroStep::Run { macro_id } => Some(macro_id.clone()),
                    _ => None,
                })
                .collect();
            let before = macros.len();
            macros.extend(called);
            if macros.len() == before {
                break;
            }
        }
        out.macros = self.macros.iter().filter(|m| macros.contains(&m.id)).cloned().collect();
        out.forwards = self.forwards.iter().filter(|f| f.host == id).cloned().collect();
        Ok(out)
    }

    /// Take out what is one person's own, to share the rest with a team.
    pub fn strip_personal(&mut self, strip: Strip) {
        for host in &mut self.hosts {
            host.last_used = 0;
            host.favorite = false;
        }
        if strip.secrets || strip.usernames {
            for host in &mut self.hosts {
                crate::import::strip_kept(&mut host.extra, strip.usernames);
            }
        }
        for options in options_of(self) {
            options.local_folder = None;
            if strip.secrets {
                options.password = None;
                options.key = None;
                options.identity = None;
            }
            if strip.usernames {
                options.username = None;
                options.identity = None;
                options.remote_folder = None;
            }
            match &mut options.proxy {
                Some(Proxy::Socks5 { user, password, .. } | Proxy::Http { user, password, .. }) => {
                    if strip.secrets || strip.usernames {
                        *password = None;
                    }
                    if strip.usernames {
                        *user = None;
                    }
                }
                Some(Proxy::Command { .. }) | None => {}
            }
        }
        if strip.secrets {
            self.keys.clear();
        }
        if strip.secrets || strip.usernames {
            self.identities.clear();
        }
        if strip.usernames {
            // Names such as "joe@web" give the user away too.
            for host in self.hosts.iter_mut().filter(|h| h.label.ends_with(&format!("@{}", h.address))) {
                host.label.clone_from(&host.address);
            }
            // So do the folders keys are kept in (/home/joe/.ssh, C:\Users\joe\.ssh): only the file's name
            // stays. A certificate written out in full names its users, and a public key's comment is
            // often "joe@laptop".
            let file_name = |path: &str| path.rsplit(['/', '\\']).next().unwrap_or(path).to_string();
            for key in &mut self.keys {
                key.path = key.path.as_deref().map(file_name);
                key.certificate = match key.certificate.as_deref() {
                    Some(c)
                        if c.split_whitespace()
                            .next()
                            .is_some_and(|kind| kind.ends_with("-cert-v01@openssh.com"))
                            && c.split_whitespace().nth(1).is_some() =>
                    {
                        None
                    }
                    other => other.map(file_name),
                };
                let mut words = key.public.split_whitespace();
                if let (Some(kind), Some(body)) = (words.next(), words.next()) {
                    key.public = format!("{kind} {body}");
                }
            }
        }
    }

    /// What in this bundle starts a program on this computer. Show it before using someone else's file.
    pub fn local_programs(&self) -> Vec<String> {
        let mut out = Vec::new();
        for host in &self.hosts {
            let options = self.effective_options(host);
            if let Some(Proxy::Command { command }) = options.proxy {
                out.push(format!("{}: connecting runs this on your computer: {command}", host.label));
            }
            if matches!(host.protocol, Protocol::Shell | Protocol::Wsl) {
                out.push(format!("{}: opening it starts a shell on your computer.", host.label));
            }
        }
        out
    }

    /// Drop values that could hold a secret, whatever put them there.
    fn drop_secret_values(&mut self) {
        let secret = |k: &str| {
            let k = k.to_lowercase();
            [
                "password",
                "passwd",
                "passphrase",
                "secret",
                "token",
                "private_key",
                "access_key",
                "api_key",
                "apikey",
            ]
            .iter()
            .any(|w| k.contains(w))
        };
        for host in &mut self.hosts {
            for (_, mut value) in host.extra.extract_if(.., |k, _| secret(k)) {
                zeroize::Zeroize::zeroize(&mut value);
            }
        }
        let hosts = self.hosts.iter_mut().map(|h| &mut h.options);
        for env in hosts.chain(self.groups.iter_mut().map(|g| &mut g.options)).filter_map(|o| o.env.as_mut())
        {
            for (_, mut value) in env.extract_if(.., |k, _| secret(k)) {
                zeroize::Zeroize::zeroize(&mut value);
            }
        }
        for key in &mut self.keys {
            if let Some(path) = &mut key.path
                && path.contains("PRIVATE KEY")
            {
                zeroize::Zeroize::zeroize(path);
                key.path = None;
            }
        }
    }
}

impl From<Bundle> for Imported {
    fn from(bundle: Bundle) -> Self {
        let warnings = bundle.local_programs();
        Imported {
            hosts: bundle.hosts,
            groups: bundle.groups,
            identities: bundle.identities,
            keys: bundle.keys,
            snippets: bundle.snippets,
            forwards: bundle.forwards,
            macros: bundle.macros,
            known_hosts: bundle.known_hosts,
            warnings,
        }
    }
}

/// A bundle as JSON, the layout of version 1 files.
pub fn to_json(bundle: &Bundle) -> Result<String> {
    let mut bundle = bundle.clone();
    bundle.version = VERSION;
    bundle.drop_secret_values();
    Ok(serde_json::to_string_pretty(&bundle)?)
}

/// A bundle as a file: TOML, version 2.
pub fn to_toml(bundle: &Bundle) -> Result<String> {
    let mut bundle = bundle.clone();
    bundle.version = VERSION;
    bundle.drop_secret_values();
    // Through JSON's value first: what TOML can't hold (an empty optional value) is simply left out.
    let value = without_nulls(serde_json::to_value(&bundle)?);
    toml::to_string_pretty(&value).map_err(|e| Error::Invalid(format!("the file can't be written: {e}")))
}

/// TOML has no null: optional values that aren't set are left out, as they are when read back.
fn without_nulls(value: serde_json::Value) -> serde_json::Value {
    use serde_json::Value;
    match value {
        Value::Object(map) => Value::Object(
            map.into_iter().filter(|(_, v)| !v.is_null()).map(|(k, v)| (k, without_nulls(v))).collect(),
        ),
        Value::Array(items) => {
            Value::Array(items.into_iter().filter(|v| !v.is_null()).map(without_nulls).collect())
        }
        other => other,
    }
}

/// Read a bundle from a file: TOML (version 2) or JSON (version 1).
pub fn from_text(text: &str) -> Result<Bundle> {
    if text.trim_start().starts_with('{') { from_json(text) } else { from_toml(text) }
}

/// Read a TOML bundle. Files from a newer Shellglow, and files that hold a secret where a reference belongs,
/// are refused.
pub fn from_toml(text: &str) -> Result<Bundle> {
    #[derive(Deserialize)]
    struct Head {
        #[serde(alias = "shellyard")]
        shellglow: Option<u32>,
    }
    let head: Head = toml::from_str(text).map_err(|e| unreadable_toml(text, &e))?;
    check_version(head.shellglow)?;
    let mut bundle: Bundle = toml::from_str(text).map_err(|e| unreadable_toml(text, &e))?;
    bundle.drop_secret_values();
    Ok(bundle)
}

/// Only the position: the parser's own message may repeat a value from the file.
fn unreadable_toml(text: &str, e: &toml::de::Error) -> Error {
    let at = e.span().map_or(0, |s| s.start).min(text.len());
    let before = text.get(..at).unwrap_or("");
    let line = before.matches('\n').count() + 1;
    let column = before.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
    Error::Invalid(format!("the file cannot be read (line {line}, column {column})"))
}

fn check_version(found: Option<u32>) -> Result<()> {
    match found {
        None | Some(0) => Err(Error::Invalid("this is not a Shellglow file".to_string())),
        Some(v) if v > VERSION => {
            Err(Error::Unsupported("this file was made by a newer Shellglow; update to open it".to_string()))
        }
        Some(_) => Ok(()),
    }
}

/// Read a bundle. Files from a newer Shellglow, and files that hold a secret where a reference belongs,
/// are refused.
pub fn from_json(text: &str) -> Result<Bundle> {
    #[derive(Deserialize)]
    struct Head {
        // Files from when it had its earlier name are marked with that.
        #[serde(alias = "shellyard")]
        shellglow: Option<u32>,
    }
    let head: Head = serde_json::from_str(text).map_err(|e| unreadable(&e))?;
    check_version(head.shellglow)?;
    let mut bundle: Bundle = serde_json::from_str(text).map_err(|e| unreadable(&e))?;
    bundle.drop_secret_values();
    Ok(bundle)
}

/// Only the position: the parser's own message may repeat a value from the file.
fn unreadable(e: &serde_json::Error) -> Error {
    Error::Invalid(format!("the file cannot be read (line {}, column {})", e.line(), e.column()))
}

/// The contents of a `.shellglow` file for one host.
pub fn host_to_file(bundle: &Bundle, id: &str) -> Result<String> {
    to_toml(&bundle.single(id)?)
}

/// Read a `.shellglow` file: the host it is about, and the bundle it came in.
pub fn host_from_file(text: &str) -> Result<(Host, Bundle)> {
    let bundle = from_text(text)?;
    let main = match &bundle.main {
        Some(id) => bundle.hosts.iter().find(|h| h.id == *id),
        None => bundle.hosts.iter().find(|h| !is_hidden(h)),
    };
    let host = main.cloned().ok_or_else(|| Error::Invalid("this file holds no host".to_string()))?;
    Ok((host, bundle))
}
