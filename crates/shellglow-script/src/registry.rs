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
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};

/// The largest script or module.
pub const MAX_SOURCE: usize = 1 << 20;
/// Earlier versions kept per script.
const MAX_VERSIONS: usize = 50;
const MAX_DEPTH: usize = 8;
const BUILTIN: &str = "builtin:";

/// Writes a file so that a crash leaves the old content or the new, never half of either.
pub fn write_atomic(path: &Path, data: &[u8]) -> Result<()> {
    let dir = path.parent().ok_or_else(|| Error::Invalid("that path has no folder".into()))?;
    std::fs::create_dir_all(dir)?;
    let name = path.file_name().ok_or_else(|| Error::Invalid("that path names no file".into()))?;
    let tmp = dir.join(format!(".{}.{}.tmp", name.to_string_lossy(), random_id()?));
    let written = (|| -> std::io::Result<()> {
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
        drop(f);
        replace(&tmp, path)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    Ok(written?)
}

/// Renames over an existing file. On Windows a virus scanner or indexer may hold it for a moment.
fn replace(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut tries = 0;
    loop {
        match std::fs::rename(from, to) {
            Err(e) if cfg!(windows) && tries < 10 && matches!(e.raw_os_error(), Some(5 | 32)) => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(10 * tries));
            }
            r => return r,
        }
    }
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
}

macro_rules! builtin {
    ($($name:literal),* $(,)?) => {
        &[$(Builtin { file_name: $name, source: include_str!(concat!("../library/", $name)) }),*]
    };
}

/// The example scripts Shellglow ships. They are read-only: duplicate one to change it.
pub const EXAMPLES: &[Builtin] = builtin![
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
}

impl ScriptLibrary {
    /// Opens the library, making its folders. A damaged index is set aside: ids, favourites and presets are
    /// lost then, the scripts are not.
    pub fn open(root: PathBuf, policy: Arc<dyn PolicySource>) -> Result<Self> {
        std::fs::create_dir_all(root.join("library"))?;
        std::fs::create_dir_all(root.join("modules"))?;
        let path = root.join("index.json");
        let index = match std::fs::read(&path) {
            Ok(b) => serde_json::from_slice(&b).unwrap_or_else(|_| {
                let _ = std::fs::rename(&path, path.with_extension("json.damaged"));
                Index::default()
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Index::default(),
            Err(e) => return Err(e.into()),
        };
        let lib = Self { root, policy, index: Mutex::new(index) };
        lib.refresh()?;
        Ok(lib)
    }

    /// Where the library lives; scripts can never reach it.
    pub fn root(&self) -> &Path {
        &self.root
    }

    fn save_index(&self, i: &Index) -> Result<()> {
        write_atomic(&self.root.join("index.json"), &serde_json::to_vec_pretty(i)?)
    }

    fn file(&self, rel: &str) -> PathBuf {
        rel.split('/').fold(self.root.join("library"), |p, part| p.join(part))
    }

    /// Looks at the folder again: new files get an id, files that are gone lose theirs.
    pub fn refresh(&self) -> Result<()> {
        let mut i = lock(&self.index);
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
        if changed { self.save_index(&i) } else { Ok(()) }
    }

    /// Every script, built-in ones last. One that can't be read is left out.
    pub fn list(&self) -> Result<Vec<ScriptInfo>> {
        self.refresh()?;
        let ids: Vec<String> = lock(&self.index).scripts.keys().cloned().collect();
        let mut all: Vec<ScriptInfo> =
            ids.iter().filter_map(|id| self.get(id).ok()).map(|s| s.info).collect();
        all.sort_by_key(|s| (s.folder.to_lowercase(), s.name.to_lowercase()));
        all.extend(EXAMPLES.iter().filter_map(|b| self.get(&builtin_id(b)).ok()).map(|s| s.info));
        Ok(all)
    }

    pub fn get(&self, id: &str) -> Result<Script> {
        let i = lock(&self.index);
        let marks = i.marks.get(id).cloned().unwrap_or_default();
        if let Some(b) = EXAMPLES.iter().find(|b| builtin_id(b) == id) {
            let rel = format!("Examples/{}", b.file_name);
            return Ok(build(id, &rel, Origin::Builtin, b.source.into(), None, marks));
        }
        let e = i.scripts.get(id).cloned().ok_or_else(|| Error::NotFound(format!("script {id}")))?;
        drop(i);
        let path = self.file(&e.path);
        let source = read_source(&path)?;
        let signature = std::fs::read_to_string(sig_path(&path)).ok();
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
        self.replace_text(id, source, None, expected_hash)
    }

    fn replace_text(&self, id: &str, source: &str, sig: Option<&str>, expected: &str) -> Result<ScriptInfo> {
        fits(source)?;
        let mut i = lock(&self.index);
        let entry = editable(&mut i, id)?;
        let path = self.file(&entry.path);
        let old = read_source(&path)?;
        let old_hash = content_hash(old.as_bytes());
        if old_hash != expected {
            return Err(Error::Conflict("the script was changed since it was opened".into()));
        }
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
        self.add(name, folder, &s.source, None, Origin::Created)
    }

    /// Renames the file and moves it to a folder. The text, and so any approval, stays as it was.
    pub fn rename(&self, id: &str, name: &str, folder: &str) -> Result<ScriptInfo> {
        self.allowed(|p| p.allow_edit, "editing scripts")?;
        let rel = join(&clean_folder(folder)?, &format!("{}.lua", file_stem(name)));
        let mut i = lock(&self.index);
        let entry = editable(&mut i, id)?;
        if entry.path != rel {
            let (from, to) = (self.file(&entry.path), self.file(&rel));
            // Only the case may differ, and then Windows finds the script itself under the new name.
            if to.exists() && !(cfg!(windows) && entry.path.eq_ignore_ascii_case(&rel)) {
                return Err(Error::Conflict(format!("'{rel}' exists already")));
            }
            if let Some(dir) = to.parent() {
                std::fs::create_dir_all(dir)?;
            }
            replace(&from, &to)?;
            if sig_path(&from).exists() {
                replace(&sig_path(&from), &sig_path(&to))?;
            }
            entry.path = rel;
            self.save_index(&i)?;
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
        let twin = self.list()?.into_iter().filter(|s| s.origin != Origin::Builtin).find(|s| {
            meta.id.is_some() && s.meta.id == meta.id
                || join(&s.folder, &s.file_name).eq_ignore_ascii_case(&there)
        });
        match (twin, on_conflict) {
            (Some(t), OnConflict::Stop) => {
                Err(Error::Conflict(format!("the library already has '{}' (script {})", t.name, t.id)))
            }
            (Some(t), OnConflict::Replace { expected_hash }) => {
                self.allowed(|p| p.allow_edit, "editing scripts")?;
                self.replace_text(&t.id, source, signature, expected_hash)
            }
            _ => self.add(name, folder, source, signature, Origin::Imported),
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
        if !i.scripts.contains_key(id) && !EXAMPLES.iter().any(|b| builtin_id(b) == id) {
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
        // `require("shellglow")` is the API itself, so a module of that name could never be loaded.
        if !valid_name(name) || name == "shellglow" {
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
        Ok(Module { source: read_source(&path)?, signature: std::fs::read_to_string(sig_path(&path)).ok() })
    }

    pub fn save_module(&self, name: &str, source: &str, signature: Option<&str>) -> Result<()> {
        self.allowed(|p| p.allow_edit, "editing scripts")?;
        fits(source)?;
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
        let mut names: Vec<String> =
            found.iter().filter_map(|f| f.strip_suffix(".lua")).map(|f| f.replace('/', ".")).collect();
        names.retain(|n| valid_name(n));
        names.sort();
        Ok(names)
    }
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

fn read_source(path: &Path) -> Result<String> {
    let size = std::fs::metadata(path)?.len();
    if size > MAX_SOURCE as u64 {
        return Err(Error::Invalid("the script is larger than 1 MiB".into()));
    }
    String::from_utf8(std::fs::read(path)?).map_err(|_| Error::Invalid("the script isn't UTF-8 text".into()))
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
        format!("{stem}-script")
    } else {
        stem
    }
}
