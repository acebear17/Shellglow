// SPDX-License-Identifier: GPL-3.0-only
//! The script library: readable `.lua` files in a folder, with a small index next to them.
//!
//! ```text
//! <root>/library/<folders>/<name>.lua       scripts (and <name>.lua.sig when signed)
//! <root>/modules/<a>/<b>.lua                what require("a.b") loads
//! <root>/versions/<script id>/<hash>.lua    what a script was before each save
//! <root>/index.json                         ids, favourites, tags, recent use, presets, version list
//! ```
//!
//! The files are the truth: one changed, added or removed outside Shellglow is noticed the next time it is
//! read. Nothing here runs or approves anything; an imported script is only a file until someone starts it.

use crate::error::{Error, Result, lock};
use crate::metadata::{Diagnostic, ScriptMeta};
use crate::modules::{Module, valid_name};
use crate::permissions::content_hash;
use crate::policy::PolicySource;
use crate::signing::MAX_SIGNATURE;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use shellglow_osbind::rename_over;
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// The largest script or module.
pub const MAX_SOURCE: usize = 1 << 20;
/// Earlier versions kept per script.
const MAX_VERSIONS: usize = 50;
const MAX_DEPTH: usize = 8;
const BUILTIN: &str = "builtin:";

/// Reads a list Shellglow keeps as JSON. Nothing there is an empty one. A damaged file is set aside first; when
/// that or the reading fails it is an error, because whoever started empty would write over what is there.
pub(crate) fn read_store<T: Default + serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(T::default()),
        Err(e) => return Err(e.into()),
    };
    match serde_json::from_slice(&bytes) {
        Ok(v) => Ok(v),
        Err(_) => {
            std::fs::rename(path, path.with_extension("json.damaged"))?;
            Ok(T::default())
        }
    }
}

/// Writes a file only if nothing is there, whoever else writes at the same moment. `false`: something was.
pub fn write_new(path: &Path, data: &[u8]) -> Result<bool> {
    let dir = path.parent().ok_or_else(|| Error::Invalid("that path has no folder".into()))?;
    std::fs::create_dir_all(dir)?;
    let tmp = write_aside(dir, data)?;
    // A second name for the finished file, which no system gives when the name is taken.
    let linked = std::fs::hard_link(&tmp, path);
    let _ = std::fs::remove_file(&tmp);
    match linked {
        Ok(()) => return Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Ok(false),
        // A disk without such names (FAT, some network shares): straight to the file, if it can be made anew.
        Err(_) => {}
    }
    let mut f = match std::fs::OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Ok(false),
        Err(e) => return Err(e.into()),
    };
    if let Err(e) = f.write_all(data).and_then(|()| f.sync_all()) {
        drop(f);
        let _ = std::fs::remove_file(path);
        return Err(e.into());
    }
    Ok(true)
}

/// A finished temporary file in `dir`, with a short name whatever the real one is.
fn write_aside(dir: &Path, data: &[u8]) -> Result<PathBuf> {
    let tmp = dir.join(format!(".{}.tmp", random_id()?));
    let write = || -> std::io::Result<()> {
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        f.write_all(data)?;
        f.sync_all()
    };
    if let Err(e) = write() {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(tmp)
}

/// Writes a file so that a crash leaves the old content or the new, never half of either.
pub fn write_atomic(path: &Path, data: &[u8]) -> Result<()> {
    let dir = path.parent().ok_or_else(|| Error::Invalid("that path has no folder".into()))?;
    std::fs::create_dir_all(dir)?;
    path.file_name().ok_or_else(|| Error::Invalid("that path names no file".into()))?;
    let tmp = write_aside(dir, data)?;
    let written = rename_over(&tmp, path);
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    Ok(written?)
}

/// 128 random bits as hex.
pub(crate) fn random_id() -> Result<String> {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).map_err(|e| Error::Store(e.to_string()))?;
    Ok(crate::policy::hex(&b))
}

fn now() -> i64 {
    time::OffsetDateTime::now_utc().unix_timestamp()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Builtin,
    Created,
    Imported,
    /// Found in the folder, put there outside Shellglow.
    Found,
}

impl Origin {
    /// Whether the person wrote it here, or it came with Shellglow. Anything else may be a stranger's, and runs
    /// only in a contained process (ADR 0056 D2).
    #[must_use]
    pub fn is_own(self) -> bool {
        matches!(self, Self::Builtin | Self::Created)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Version {
    pub hash: String,
    pub version: String,
    /// Seconds since 1970.
    pub saved_at: i64,
}

pub type Values = BTreeMap<String, Value>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Entry {
    /// Relative to `library/`, with `/`.
    path: String,
    origin: Origin,
    versions: Vec<Version>,
}

/// What a person added to a script, built-in ones included.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Marks {
    favourite: bool,
    tags: Vec<String>,
    last_used: Option<i64>,
    presets: BTreeMap<String, Values>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Index {
    scripts: BTreeMap<String, Entry>,
    marks: BTreeMap<String, Marks>,
}

/// A script as a list shows it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScriptInfo {
    pub id: String,
    /// The `@name`, or the file's name without one.
    pub name: String,
    /// Folder inside the library, `/` between parts, empty at the top.
    pub folder: String,
    pub file_name: String,
    pub origin: Origin,
    pub content_hash: String,
    pub meta: ScriptMeta,
    pub favourite: bool,
    /// The script's own tags and the person's.
    pub tags: Vec<String>,
    /// Seconds since 1970.
    pub last_used: Option<i64>,
    pub signed: bool,
}

/// A script with its text.
#[derive(Clone, Debug, PartialEq)]
pub struct Script {
    pub info: ScriptInfo,
    pub source: String,
    pub diagnostics: Vec<Diagnostic>,
    /// The text of its signature file. Only [`crate::signing::verify`] says whether it counts.
    pub signature: Option<String>,
}

/// What to do when an import meets a script that is already there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OnConflict {
    /// Stop, and say so (`Error::Conflict`).
    Stop,
    KeepBoth,
    /// Replace it, if it is still what the person saw (its content hash). The old text stays as a version.
    Replace {
        /// The library's id of the script the person was shown.
        id: String,
        expected_hash: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exported {
    pub file_name: String,
    pub source: String,
    pub signature: Option<String>,
}

pub struct Builtin {
    pub file_name: &'static str,
    pub source: &'static str,
    /// The folder a list shows it in.
    pub folder: &'static str,
}

macro_rules! builtin {
    ($folder:literal, $dir:literal: $($name:literal),* $(,)?) => {
        &[$(Builtin {
            file_name: $name,
            source: include_str!(concat!("../library/", $dir, $name)),
            folder: $folder,
        }),*]
    };
}

/// The folder the first scripts are listed in.
pub const STARTERS_FOLDER: &str = "Getting started";
/// The folder the scripts for servers are listed in.
pub const EXAMPLES_FOLDER: &str = "Examples";

/// First scripts to read and run: each shows one thing, asks for no permission and reaches nothing. They are
/// read-only like the examples: duplicate one to change it.
pub const STARTERS: &[Builtin] = builtin![
    "Getting started", "starters/":
    "hello-world.lua",
    "format-data.lua",
    "log-summary.lua",
    "parameters.lua",
    "selected-hosts.lua",
    "error-handling.lua",
    "long-running.lua",
];

/// The example scripts Shellglow ships. They are read-only: duplicate one to change it.
pub const EXAMPLES: &[Builtin] = builtin![
    "Examples", "":
    "certificate-expiration.lua",
    "compare-configuration.lua",
    "compare-file-checksum.lua",
    "cpu-information.lua",
    "disk-utilisation.lua",
    "docker-inventory.lua",
    "failed-services.lua",
    "host-inventory-export.lua",
    "linux-health.lua",
    "memory-utilisation.lua",
    "mounted-filesystems.lua",
    "network-device-versions.lua",
    "network-interfaces.lua",
    "os-inventory.lua",
    "package-inventory.lua",
    "proxmox-nodes.lua",
    "service-status.lua",
    "ssh-latency.lua",
    "time-comparison.lua",
    "uptime.lua",
];

/// Starting points for a new script: name and text.
pub const TEMPLATES: &[(&str, &str)] = &[
    (
        "Empty script",
        r#"-- @name New script
-- @version 1.0.0
-- @api 1

shellglow.log.info("Hello from Shellglow")
"#,
    ),
    (
        "Run a command on the selected hosts",
        r#"-- @name Run a command
-- @version 1.0.0
-- @api 1
-- @permission sessions.connect
-- @permission sessions.execute
-- @protocol ssh

local hosts = shellglow.hosts.selected()
local results = shellglow.parallel(hosts, { concurrency = 4, timeout = 30 }, function(host)
    local session, err = shellglow.sessions.connect(host)
    if not session then return { ok = false, error = err } end
    local out, failed = session:execute("uname -sr", { timeout = 10 })
    session:disconnect()
    if not out then return { ok = false, error = failed } end
    if out.exit_code ~= 0 then
        local code = tostring(out.exit_code or "nothing")
        return { ok = false, error = { message = "the command ended with " .. code .. ": " .. out.stderr } }
    end
    return { ok = true, text = shellglow.str.trim(out.stdout) }
end)

for i, r in ipairs(results) do
    if r.ok then
        shellglow.log.info(hosts[i].name .. ": " .. r.text)
    else
        shellglow.log.error(hosts[i].name .. ": " .. r.error.message)
    end
end
"#,
    ),
];

pub struct ScriptLibrary {
    root: PathBuf,
    policy: Arc<dyn PolicySource>,
    index: Mutex<Index>,
    /// The index in memory is ahead of the file: the last save failed.
    unsaved: AtomicBool,
}

impl ScriptLibrary {
    /// Opens the library, making its folders. A damaged index is set aside: ids, favourites and presets are
    /// lost then, the scripts are not.
    pub fn open(root: PathBuf, policy: Arc<dyn PolicySource>) -> Result<Self> {
        std::fs::create_dir_all(root.join("library"))?;
        std::fs::create_dir_all(root.join("modules"))?;
        let path = root.join("index.json");
        let index = read_store(&path)?;
        let lib = Self { root, policy, index: Mutex::new(index), unsaved: AtomicBool::new(false) };
        lib.refresh()?;
        Ok(lib)
    }

    /// Where the library lives; scripts can never reach it.
    pub fn root(&self) -> &Path {
        &self.root
    }

    fn save_index(&self, i: &Index) -> Result<()> {
        let saved = write_atomic(&self.root.join("index.json"), &serde_json::to_vec_pretty(i)?);
        self.unsaved.store(saved.is_err(), Ordering::SeqCst);
        saved
    }

    fn file(&self, rel: &str) -> PathBuf {
        rel.split('/').fold(self.root.join("library"), |p, part| p.join(part))
    }

    /// Looks at the folder again: new files get an id, files that are gone lose theirs.
    pub fn refresh(&self) -> Result<()> {
        let mut live = lock(&self.index);
        let mut i = live.clone();
        let mut found = Vec::new();
        walk(&self.root.join("library"), "", 0, &mut found, &mut Vec::new())?;
        let before = i.scripts.len();
        i.scripts.retain(|_, e| found.contains(&e.path));
        let mut changed = i.scripts.len() != before;
        for path in found {
            if !i.scripts.values().any(|e| e.path == path) {
                i.scripts.insert(random_id()?, Entry { path, origin: Origin::Found, versions: Vec::new() });
                changed = true;
            }
        }
        // Tried again as long as it fails, so nobody is given an id that is gone after a restart.
        if changed || self.unsaved.load(Ordering::SeqCst) {
            self.save_index(&i)?;
            *live = i;
        }
        Ok(())
    }

    /// Every script, built-in ones last. One that can't be read is left out.
    pub fn list(&self) -> Result<Vec<ScriptInfo>> {
        self.refresh()?;
        let ids: Vec<String> = lock(&self.index).scripts.keys().cloned().collect();
        let mut all: Vec<ScriptInfo> =
            ids.iter().filter_map(|id| self.get(id).ok()).map(|s| s.info).collect();
        all.sort_by_key(|s| (s.folder.to_lowercase(), s.name.to_lowercase()));
        all.extend(builtins().filter_map(|b| self.get(&builtin_id(b)).ok()).map(|s| s.info));
        Ok(all)
    }

    pub fn get(&self, id: &str) -> Result<Script> {
        let i = lock(&self.index);
        let marks = i.marks.get(id).cloned().unwrap_or_default();
        if let Some(b) = builtins().find(|b| builtin_id(b) == id) {
            let rel = format!("{}/{}", b.folder, b.file_name);
            return Ok(build(id, &rel, Origin::Builtin, b.source.into(), None, marks));
        }
        let e = i.scripts.get(id).cloned().ok_or_else(|| Error::NotFound(format!("script {id}")))?;
        drop(i);
        let path = self.file(&e.path);
        let source = read_source(&path)?;
        let signature = read_signature(&path);
        Ok(build(id, &e.path, e.origin, source, signature, marks))
    }

    /// Saves a new script. A name already taken gets a number after it.
    pub fn create(&self, name: &str, folder: &str, source: &str) -> Result<ScriptInfo> {
        self.allowed(|p| p.allow_create, "creating scripts")?;
        self.add(name, folder, source, None, Origin::Created)
    }

    fn allowed(&self, ok: impl Fn(&crate::policy::ScriptPolicy) -> bool, what: &str) -> Result<()> {
        let p = self.policy.current();
        if p.enabled && ok(&p) { Ok(()) } else { Err(Error::Policy(what.into())) }
    }

    fn add(
        &self,
        name: &str,
        folder: &str,
        source: &str,
        sig: Option<&str>,
        origin: Origin,
    ) -> Result<ScriptInfo> {
        fits(source)?;
        signature_fits(sig)?;
        let folder = clean_folder(folder)?;
        let stem = file_stem(name);
        let mut i = lock(&self.index);
        let mut n = 1u32;
        let rel = loop {
            let file = if n == 1 { format!("{stem}.lua") } else { format!("{stem} {n}.lua") };
            let rel = join(&folder, &file);
            if !self.file(&rel).exists() {
                break rel;
            }
            n = n.checked_add(1).ok_or_else(|| Error::Conflict("no free name".into()))?;
        };
        let path = self.file(&rel);
        write_atomic(&path, source.as_bytes())?;
        if let Some(s) = sig {
            write_atomic(&sig_path(&path), s.as_bytes())?;
        }
        let id = random_id()?;
        i.scripts.insert(id.clone(), Entry { path: rel, origin, versions: Vec::new() });
        self.save_index(&i)?;
        drop(i);
        Ok(self.get(&id)?.info)
    }

    /// Replaces a script's text. `expected_hash` is the content the editor loaded: when the file changed since,
    /// nothing is written. The old text is kept as a version; a signature no longer fits and is removed.
    pub fn save(&self, id: &str, source: &str, expected_hash: &str) -> Result<ScriptInfo> {
        self.allowed(|p| p.allow_edit, "editing scripts")?;
        self.replace_text(id, source, None, expected_hash, None)
    }

    fn replace_text(
        &self,
        id: &str,
        source: &str,
        sig: Option<&str>,
        expected: &str,
        origin: Option<Origin>,
    ) -> Result<ScriptInfo> {
        fits(source)?;
        signature_fits(sig)?;
        let mut i = lock(&self.index);
        let entry = editable(&mut i, id)?;
        let path = self.file(&entry.path);
        let old = read_source(&path)?;
        let old_hash = content_hash(old.as_bytes());
        if old_hash != expected {
            return Err(Error::Conflict("the script was changed since it was opened".into()));
        }
        if let Some(origin) = origin {
            // Kept before the text: a crash in between never leaves a stranger's text as the person's own.
            entry.origin = origin;
            self.save_index(&i)?;
        }
        let entry = editable(&mut i, id)?;
        if old != source {
            let dir = self.root.join("versions").join(id);
            write_atomic(&dir.join(format!("{old_hash}.lua")), old.as_bytes())?;
            entry.versions.retain(|v| v.hash != old_hash);
            let (meta, _) = crate::metadata::parse(&old);
            entry.versions.push(Version { hash: old_hash, version: meta.version, saved_at: now() });
            while entry.versions.len() > MAX_VERSIONS {
                let gone = entry.versions.remove(0);
                let _ = std::fs::remove_file(dir.join(format!("{}.lua", gone.hash)));
            }
            // The signature goes first: a crash in between leaves an unsigned script, never a wrongly signed one.
            remove_if_there(&sig_path(&path))?;
            write_atomic(&path, source.as_bytes())?;
        }
        if let Some(s) = sig {
            write_atomic(&sig_path(&path), s.as_bytes())?;
        }
        self.save_index(&i)?;
        drop(i);
        Ok(self.get(id)?.info)
    }

    /// Copies a script (a built-in one too) into the library.
    pub fn duplicate(&self, id: &str, name: &str, folder: &str) -> Result<ScriptInfo> {
        self.allowed(|p| p.allow_create, "creating scripts")?;
        let s = self.get(id)?;
        // A copy of someone else's script is still theirs.
        let origin = if s.info.origin == Origin::Builtin { Origin::Created } else { s.info.origin };
        self.add(name, folder, &s.source, None, origin)
    }

    /// Renames the file and moves it to a folder. The text, and so any approval, stays as it was.
    pub fn rename(&self, id: &str, name: &str, folder: &str) -> Result<ScriptInfo> {
        self.allowed(|p| p.allow_edit, "editing scripts")?;
        let rel = join(&clean_folder(folder)?, &format!("{}.lua", file_stem(name)));
        let mut i = lock(&self.index);
        let entry = editable(&mut i, id)?;
        if entry.path != rel {
            let (from, to) = (self.file(&entry.path), self.file(&rel));
            // Anything called that, a link that leads nowhere too.
            if std::fs::symlink_metadata(&to).is_ok() && !only_the_case_differs(&from, &to) {
                return Err(Error::Conflict(format!("'{rel}' exists already")));
            }
            if let Some(dir) = to.parent() {
                std::fs::create_dir_all(dir)?;
            }
            rename_over(&from, &to)?;
            let old = std::mem::replace(&mut entry.path, rel);
            let signed = sig_path(&from).exists();
            let mut rest: Result<()> = if signed {
                rename_over(&sig_path(&from), &sig_path(&to)).map_err(Error::from)
            } else {
                Ok(())
            };
            let moved = signed && rest.is_ok();
            if rest.is_ok() {
                rest = self.save_index(&i);
            }
            if let Err(e) = rest {
                // All of it moves or none does: the script stays where its id says.
                if moved {
                    let _ = rename_over(&sig_path(&to), &sig_path(&from));
                }
                let back = rename_over(&to, &from);
                if back.is_ok() {
                    editable(&mut i, id)?.path = old;
                }
                return Err(e);
            }
        }
        drop(i);
        Ok(self.get(id)?.info)
    }

    /// Deletes a script with its versions and presets. Its approvals are the engine's to drop
    /// ([`crate::execution::ScriptEngine::delete_script`]).
    pub fn delete(&self, id: &str) -> Result<()> {
        self.allowed(|p| p.allow_edit, "deleting scripts")?;
        let mut i = lock(&self.index);
        let path = self.file(&editable(&mut i, id)?.path);
        remove_if_there(&path)?;
        remove_if_there(&sig_path(&path))?;
        i.scripts.remove(id);
        i.marks.remove(id);
        self.save_index(&i)?;
        let versions = self.root.join("versions").join(id);
        if versions.exists() {
            std::fs::remove_dir_all(versions)?;
        }
        Ok(())
    }

    /// Adds a script from outside. It is never run or approved by this. It conflicts with a script of the same
    /// `@id`, or of the same file name in that folder.
    pub fn import(
        &self,
        file_name: &str,
        folder: &str,
        source: &str,
        signature: Option<&str>,
        on_conflict: &OnConflict,
    ) -> Result<ScriptInfo> {
        self.allowed(|p| p.allow_import, "importing scripts")?;
        fits(source)?;
        if source.contains('\0') || source.as_bytes().first() == Some(&0x1b) {
            return Err(Error::Invalid("that file isn't Lua source; compiled Lua isn't accepted".into()));
        }
        let name = file_name.strip_suffix(".lua").unwrap_or(file_name);
        let (meta, _) = crate::metadata::parse(source);
        let there = join(&clean_folder(folder)?, &format!("{}.lua", file_stem(name)));
        let mut twins = self.list()?.into_iter().filter(|s| s.origin != Origin::Builtin).filter(|s| {
            meta.id.is_some() && s.meta.id == meta.id
                || join(&s.folder, &s.file_name).eq_ignore_ascii_case(&there)
        });
        match on_conflict {
            OnConflict::Replace { id, expected_hash } => {
                self.allowed(|p| p.allow_edit, "editing scripts")?;
                // The very script the person saw, not another that looks the same.
                if !twins.any(|t| t.id == *id) {
                    return Err(Error::Conflict("the script to replace isn't there any more".into()));
                }
                self.replace_text(id, source, signature, expected_hash, Some(Origin::Imported))
            }
            OnConflict::Stop => match twins.next() {
                Some(t) => {
                    Err(Error::Conflict(format!("the library already has '{}' (script {})", t.name, t.id)))
                }
                None => self.add(name, folder, source, signature, Origin::Imported),
            },
            OnConflict::KeepBoth => self.add(name, folder, source, signature, Origin::Imported),
        }
    }

    pub fn export(&self, id: &str) -> Result<Exported> {
        self.allowed(|p| p.allow_export, "exporting scripts")?;
        let s = self.get(id)?;
        Ok(Exported { file_name: s.info.file_name, source: s.source, signature: s.signature })
    }

    /// Scripts holding every word, in their name, description, author, tags, folder or text.
    pub fn search(&self, text: &str) -> Result<Vec<ScriptInfo>> {
        let words: Vec<String> = text.to_lowercase().split_whitespace().map(str::to_string).collect();
        let mut out = Vec::new();
        for s in self.list()? {
            let Ok(full) = self.get(&s.id) else { continue };
            let hay =
                [&s.name, &s.meta.description, &s.meta.author, &s.tags.join(" "), &s.folder, &full.source]
                    .map(|t| t.to_lowercase())
                    .join("\n");
            if words.iter().all(|w| hay.contains(w)) {
                out.push(s);
            }
        }
        Ok(out)
    }

    /// Scripts used last, newest first.
    pub fn recent(&self, limit: usize) -> Result<Vec<ScriptInfo>> {
        let mut all: Vec<ScriptInfo> = self.list()?.into_iter().filter(|s| s.last_used.is_some()).collect();
        all.sort_by_key(|s| std::cmp::Reverse(s.last_used));
        all.truncate(limit);
        Ok(all)
    }

    fn mark(&self, id: &str, change: impl FnOnce(&mut Marks)) -> Result<()> {
        let mut i = lock(&self.index);
        if !i.scripts.contains_key(id) && !builtins().any(|b| builtin_id(b) == id) {
            return Err(Error::NotFound(format!("script {id}")));
        }
        change(i.marks.entry(id.to_string()).or_default());
        self.save_index(&i)
    }

    pub fn set_favourite(&self, id: &str, on: bool) -> Result<()> {
        self.mark(id, |m| m.favourite = on)
    }

    /// The person's own tags; the script's stay as its header says.
    pub fn set_tags(&self, id: &str, tags: Vec<String>) -> Result<()> {
        self.mark(id, |m| m.tags = tags)
    }

    pub(crate) fn used(&self, id: &str) -> Result<()> {
        self.mark(id, |m| m.last_used = Some(now()))
    }

    /// Keeps parameter values under a name. They must fit the script, and can't hold secrets.
    pub fn save_preset(&self, id: &str, name: &str, values: Values) -> Result<()> {
        if name.trim().is_empty() || name.len() > 100 {
            return Err(Error::Invalid("a preset needs a name of at most 100 characters".into()));
        }
        let script = self.get(id)?;
        for (k, v) in &values {
            let p = script.info.meta.parameters.iter().find(|p| &p.name == k);
            let p = p.ok_or_else(|| Error::Invalid(format!("the script has no parameter '{k}'")))?;
            p.coerce(v).map_err(|e| Error::Invalid(format!("{k}: {e}")))?;
        }
        self.mark(id, |m| {
            m.presets.insert(name.to_string(), values);
        })
    }

    pub fn presets(&self, id: &str) -> BTreeMap<String, Values> {
        lock(&self.index).marks.get(id).map(|m| m.presets.clone()).unwrap_or_default()
    }

    pub fn delete_preset(&self, id: &str, name: &str) -> Result<()> {
        self.mark(id, |m| {
            m.presets.remove(name);
        })
    }

    /// Earlier versions, newest first.
    pub fn versions(&self, id: &str) -> Result<Vec<Version>> {
        let i = lock(&self.index);
        let e = i.scripts.get(id).ok_or_else(|| Error::NotFound(format!("script {id}")))?;
        Ok(e.versions.iter().rev().cloned().collect())
    }

    pub fn version_source(&self, id: &str, hash: &str) -> Result<String> {
        if !self.versions(id)?.iter().any(|v| v.hash == hash) {
            return Err(Error::NotFound("that version".into()));
        }
        let s = read_source(&self.root.join("versions").join(id).join(format!("{hash}.lua")))?;
        if content_hash(s.as_bytes()) != hash {
            return Err(Error::Store("that version was changed on disk".into()));
        }
        Ok(s)
    }

    /// Folders, with `/` between parts.
    pub fn folders(&self) -> Result<Vec<String>> {
        let mut out = Vec::new();
        walk(&self.root.join("library"), "", 0, &mut Vec::new(), &mut out)?;
        out.sort();
        Ok(out)
    }

    pub fn create_folder(&self, folder: &str) -> Result<()> {
        self.allowed(|p| p.allow_edit, "editing scripts")?;
        Ok(std::fs::create_dir_all(self.file(&clean_folder(folder)?))?)
    }

    /// Removes an empty folder.
    pub fn delete_folder(&self, folder: &str) -> Result<()> {
        self.allowed(|p| p.allow_edit, "editing scripts")?;
        let f = clean_folder(folder)?;
        if f.is_empty() {
            return Err(Error::Invalid("that is the library itself".into()));
        }
        std::fs::remove_dir(self.file(&f)).map_err(|e| match e.kind() {
            std::io::ErrorKind::DirectoryNotEmpty => Error::Conflict("the folder isn't empty".into()),
            _ => e.into(),
        })
    }

    // ---- modules ----

    fn module_file(&self, name: &str) -> Result<PathBuf> {
        // `require("shellglow")` is the API itself, so a module of that name could never be loaded. Deeper than
        // the list looks, it would never be seen.
        if !valid_name(name) || name == "shellglow" || name.split('.').count() > MAX_DEPTH + 1 {
            return Err(Error::Invalid(format!("'{name}' isn't a module name")));
        }
        let p = name.split('.').fold(self.root.join("modules"), |p, part| p.join(part));
        Ok(p.with_extension("lua"))
    }

    /// A module by its `require` name. A link that leads out of the modules folder isn't followed.
    pub fn module(&self, name: &str) -> Result<Module> {
        let path = self.module_file(name)?;
        let missing = || Error::NotFound(format!("module {name}"));
        let (real, root) =
            (path.canonicalize().map_err(|_| missing())?, self.root.join("modules").canonicalize()?);
        if !real.starts_with(root) {
            return Err(missing());
        }
        Ok(Module { source: read_source(&path)?, signature: read_signature(&path) })
    }

    pub fn save_module(&self, name: &str, source: &str, signature: Option<&str>) -> Result<()> {
        self.allowed(|p| p.allow_edit, "editing scripts")?;
        fits(source)?;
        signature_fits(signature)?;
        let path = self.module_file(name)?;
        remove_if_there(&sig_path(&path))?;
        write_atomic(&path, source.as_bytes())?;
        match signature {
            Some(s) => write_atomic(&sig_path(&path), s.as_bytes()),
            None => Ok(()),
        }
    }

    pub fn delete_module(&self, name: &str) -> Result<()> {
        self.allowed(|p| p.allow_edit, "editing scripts")?;
        let path = self.module_file(name)?;
        remove_if_there(&sig_path(&path))?;
        Ok(std::fs::remove_file(path)?)
    }

    /// Module names, as `require` takes them.
    pub fn modules(&self) -> Result<Vec<String>> {
        let mut found = Vec::new();
        walk(&self.root.join("modules"), "", 0, &mut found, &mut Vec::new())?;
        // A file whose own name holds a dot isn't where `require` would look for it.
        let named = found.iter().filter_map(|f| f.strip_suffix(".lua")).filter(|f| !f.contains('.'));
        let mut names: Vec<String> = named.map(|f| f.replace('/', ".")).collect();
        names.retain(|n| self.module_file(n).is_ok());
        names.sort();
        Ok(names)
    }
}

/// Every script that comes with Shellglow: the first ones, then the ones for servers.
pub fn builtins() -> impl Iterator<Item = &'static Builtin> {
    STARTERS.iter().chain(EXAMPLES)
}

fn builtin_id(b: &Builtin) -> String {
    format!("{BUILTIN}{}", b.file_name.trim_end_matches(".lua"))
}

fn editable<'a>(i: &'a mut Index, id: &str) -> Result<&'a mut Entry> {
    if id.starts_with(BUILTIN) {
        return Err(Error::Invalid(
            "the scripts that come with Shellglow can't be changed; duplicate one".into(),
        ));
    }
    i.scripts.get_mut(id).ok_or_else(|| Error::NotFound(format!("script {id}")))
}

fn build(
    id: &str,
    rel: &str,
    origin: Origin,
    source: String,
    signature: Option<String>,
    marks: Marks,
) -> Script {
    let (meta, diagnostics) = crate::metadata::parse(&source);
    let (folder, file_name) = rel.rsplit_once('/').unwrap_or(("", rel));
    let mut tags = meta.tags.clone();
    tags.extend(marks.tags.iter().filter(|t| !meta.tags.contains(t)).cloned());
    let name =
        if meta.name.is_empty() { file_name.trim_end_matches(".lua").into() } else { meta.name.clone() };
    let info = ScriptInfo {
        id: id.into(),
        name,
        folder: folder.into(),
        file_name: file_name.into(),
        origin,
        content_hash: content_hash(source.as_bytes()),
        meta,
        favourite: marks.favourite,
        tags,
        last_used: marks.last_used,
        signed: signature.is_some(),
    };
    Script { info, source, diagnostics, signature }
}

/// Files ending in `.lua`, and folders, below `dir`. Links aren't followed and hidden names are left out.
fn walk(
    dir: &Path,
    rel: &str,
    depth: usize,
    files: &mut Vec<String>,
    folders: &mut Vec<String>,
) -> Result<()> {
    if depth > MAX_DEPTH {
        return Ok(());
    }
    for e in std::fs::read_dir(dir)? {
        let e = e?;
        let Ok(name) = e.file_name().into_string() else { continue };
        if name.starts_with('.') {
            continue;
        }
        let (kind, path) = (e.file_type()?, join(rel, &name));
        if kind.is_dir() {
            folders.push(path.clone());
            walk(&e.path(), &path, depth + 1, files, folders)?;
        } else if kind.is_file() && name.ends_with(".lua") {
            files.push(path);
        }
    }
    Ok(())
}

fn join(folder: &str, name: &str) -> String {
    if folder.is_empty() { name.to_string() } else { format!("{folder}/{name}") }
}

fn fits(source: &str) -> Result<()> {
    if source.len() > MAX_SOURCE {
        return Err(Error::Invalid("a script may be at most 1 MiB".into()));
    }
    Ok(())
}

/// At most `max` bytes and one more, which tells a longer file, whatever its size was said to be.
fn read_up_to(path: &Path, max: usize) -> std::io::Result<Vec<u8>> {
    let mut out = Vec::new();
    std::fs::File::open(path)?.take((max as u64).saturating_add(1)).read_to_end(&mut out)?;
    Ok(out)
}

fn read_source(path: &Path) -> Result<String> {
    let bytes = read_up_to(path, MAX_SOURCE)?;
    if bytes.len() > MAX_SOURCE {
        return Err(Error::Invalid("the script is larger than 1 MiB".into()));
    }
    String::from_utf8(bytes).map_err(|_| Error::Invalid("the script isn't UTF-8 text".into()))
}

/// The signature file next to a script or module. One that is too large comes back cut, still too large, and is
/// refused when it is checked.
fn read_signature(path: &Path) -> Option<String> {
    let bytes = read_up_to(&sig_path(path), MAX_SIGNATURE).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn signature_fits(sig: Option<&str>) -> Result<()> {
    match sig {
        Some(s) if s.len() > MAX_SIGNATURE => Err(Error::Invalid("the signature file is too large".into())),
        _ => Ok(()),
    }
}

/// Whether `to` is `from` itself, found under a name of another case by a file system that ignores case
/// (Windows, macOS): the same folder, which holds `from` under exactly its name and nothing called exactly `to`,
/// neither of them a link, and both names one file. A link or another file called `to` is something else, and a
/// folder is never given another case this way: the file would stay where it is, under a path the library no
/// longer has. In doubt it isn't, and the rename is refused.
fn only_the_case_differs(from: &Path, to: &Path) -> bool {
    let (Some(folder), Some(new), Some(old)) = (to.parent(), to.file_name(), from.file_name()) else {
        return false;
    };
    if from.parent() != Some(folder) {
        return false;
    }
    let Ok(there) = std::fs::read_dir(folder) else { return false };
    let mut has_old = false;
    for entry in there {
        let Ok(entry) = entry else { return false };
        let name = entry.file_name();
        if name == new {
            return false;
        }
        has_old |= name == old;
    }
    let plain = |path: &Path| std::fs::symlink_metadata(path).is_ok_and(|m| !m.file_type().is_symlink());
    has_old && plain(from) && plain(to) && one_file(from, to)
}

/// Whether two names that are not links stand for one file.
#[cfg(unix)]
fn one_file(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let id = |path: &Path| std::fs::symlink_metadata(path).map(|m| (m.dev(), m.ino()));
    matches!((id(a), id(b)), (Ok(a), Ok(b)) if a == b)
}
#[cfg(not(unix))]
fn one_file(a: &Path, b: &Path) -> bool {
    // Windows answers with the name as the folder has it, whatever case was asked for.
    matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

fn sig_path(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_os_string();
    s.push(".sig");
    s.into()
}

fn remove_if_there(path: &Path) -> Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

/// A folder inside the library: plain names only, so nothing can point out of it.
fn clean_folder(folder: &str) -> Result<String> {
    let parts: Vec<&str> = folder.split(['/', '\\']).map(str::trim).filter(|p| !p.is_empty()).collect();
    let plain = |p: &&str| {
        matches!(Path::new(p).components().collect::<Vec<_>>().as_slice(), [Component::Normal(_)])
            && !p.starts_with('.')
            && file_stem(p) == **p
    };
    if parts.len() > MAX_DEPTH || !parts.iter().all(plain) {
        return Err(Error::Invalid(format!("'{folder}' isn't a folder name that can be used")));
    }
    Ok(parts.join("/"))
}

/// A file name every platform takes, made from what the person typed.
fn file_stem(name: &str) -> String {
    let safe = |c: char| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '-' } else { c };
    let cleaned: String = name.trim().chars().map(safe).take(80).collect();
    let stem = cleaned.trim_matches(['.', ' ']).to_string();
    let device = stem.split('.').next().unwrap_or("").trim().to_ascii_uppercase();
    let numbered = |p: &str| {
        device.strip_prefix(p).is_some_and(|n| n.len() == 1 && n.chars().all(|c| c.is_ascii_digit()))
    };
    if stem.is_empty() {
        "script".into()
    } else if matches!(device.as_str(), "CON" | "PRN" | "AUX" | "NUL") || numbered("COM") || numbered("LPT") {
        // Windows goes by what stands before the first dot.
        match stem.split_once('.') {
            Some((device, rest)) => format!("{}-script.{rest}", device.trim_end()),
            None => format!("{stem}-script"),
        }
    } else {
        stem
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    /// As a virus scanner does: others may read and write the file, but not take its name.
    fn held_for(path: &Path, ms: u64) -> std::thread::JoinHandle<()> {
        use std::os::windows::fs::OpenOptionsExt;
        let held = std::fs::OpenOptions::new().read(true).share_mode(3).open(path);
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(ms));
            drop(held);
        })
    }

    #[test]
    fn a_file_held_for_a_moment_is_replaced_and_one_held_on_to_stays_whole() {
        let dir = std::env::temp_dir().join(format!("shellglow-registry-{}", random_id().unwrap()));
        let path = dir.join("index.json");
        write_atomic(&path, b"first").unwrap();
        let held = held_for(&path, 100);
        write_atomic(&path, b"second").unwrap();
        held.join().unwrap();
        let held = held_for(&path, 2_000);
        assert!(write_atomic(&path, b"third").is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"second");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        held.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
