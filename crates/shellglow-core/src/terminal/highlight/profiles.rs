// SPDX-License-Identifier: GPL-3.0-only
//! Highlighting profiles (ADR 0054): the built-in ones, a person's own, and the organisation's, and which one a
//! terminal uses.
//!
//! - A person's profiles are kept in the store as items of their own kind. A profile kept under a built-in id
//!   is that built-in profile as the person changed it; removing it restores the default.
//! - Every profile has an id that never changes with its name: hosts, sessions and policy refer to ids.
//! - Profiles go to and come from files in one versioned JSON format ([`FORMAT`], `policy/highlight-profiles.schema.json`)
//!   that holds only data: a file with any field it doesn't know is refused as a whole.
//! - The organisation's profiles come from a file policy points at (`terminal.highlight_managed_source`),
//!   fetched as the managed host directory is (ADR 0004 M3) and shown read-only.

use super::{Highlighter, Rule, builtin};
use crate::model::{Id, new_id};
use crate::settings::Settings;
use crate::store::Store;
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Turns highlighting on or off everywhere; off by policy, nothing turns it on.
pub const ON: &str = "terminal.keyword_highlighting";
/// The profile terminals use; set by policy, hosts and sessions can't choose another.
pub const DEFAULT: &str = "terminal.highlight_profile";
/// Whether a person may make, change and use profiles of their own.
pub const CUSTOM: &str = "terminal.highlight_custom_profiles";
pub const IMPORT: &str = "terminal.highlight_import";
pub const EXPORT: &str = "terminal.highlight_export";
/// Where the organisation's profiles are.
pub const SOURCE: &str = "terminal.highlight_managed_source";

/// What a profile file says it is.
pub const FORMAT: &str = "shellglow-highlighting";
/// The version of the file format this build writes and reads.
pub const VERSION: u32 = 1;
/// The largest profile file taken.
pub const MAX_FILE: usize = 512 * 1024;
/// The most profiles in one file.
pub const MAX_PROFILES: usize = 64;
/// The most rules in one profile.
pub const MAX_RULES: usize = 200;
pub const MAX_NAME: usize = 80;
pub const MAX_DESCRIPTION: usize = 500;
/// The longest id.
pub const MAX_ID: usize = 64;
/// What the ids of the organisation's profiles start with.
pub const MANAGED_PREFIX: &str = "managed:";
/// What the ids of profiles made here start with.
pub const CUSTOM_PREFIX: &str = "custom-";

/// A set of rules under a name.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub id: Id,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default)]
    pub rules: Vec<Rule>,
    /// The built-in profile this one was made from: restoring its defaults goes back to that one's rules.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub based_on: Option<String>,
}

impl Profile {
    fn from_built_in(b: &builtin::BuiltIn) -> Self {
        Self {
            id: b.id.into(),
            name: b.name.into(),
            description: b.description.into(),
            rules: b.rules(),
            based_on: None,
        }
    }
    /// The highlighter for it, and the names of its rules that can't be used.
    #[must_use]
    pub fn highlighter(&self) -> (Highlighter, Vec<String>) {
        Highlighter::new(&self.rules)
    }
}

/// Where a profile comes from, which says what may be done with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// As Shellglow has it.
    BuiltIn,
    /// A built-in profile the person changed: its defaults can be restored.
    Changed,
    /// The person's own.
    Custom,
    /// The organisation's: read-only.
    Managed,
}

/// A profile as offered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub profile: Profile,
    pub origin: Origin,
}

/// Whether an id is one of the built-in profiles'.
#[must_use]
pub fn is_built_in(id: &str) -> bool {
    builtin::find(id).is_some()
}

/// Every profile on offer, in order: built-in (as changed, when changes are allowed), the organisation's, then
/// the person's own by name.
#[must_use]
pub fn catalogue(own: &[Profile], managed: &[Profile], custom_allowed: bool) -> Vec<Entry> {
    let mut out: Vec<Entry> = builtin::ALL
        .iter()
        .map(|b| match own.iter().find(|p| p.id == b.id).filter(|_| custom_allowed && b.id != "none") {
            Some(p) => Entry {
                profile: Profile { name: b.name.into(), description: b.description.into(), ..p.clone() },
                origin: Origin::Changed,
            },
            None => Entry { profile: Profile::from_built_in(b), origin: Origin::BuiltIn },
        })
        .collect();
    out.extend(managed.iter().map(|p| Entry { profile: p.clone(), origin: Origin::Managed }));
    if custom_allowed {
        let mut mine: Vec<&Profile> =
            own.iter().filter(|p| !is_built_in(&p.id) && !p.id.starts_with(MANAGED_PREFIX)).collect();
        mine.sort_by_cached_key(|p| (p.name.to_lowercase(), p.id.clone()));
        out.extend(mine.into_iter().map(|p| Entry { profile: p.clone(), origin: Origin::Custom }));
    }
    out
}

/// What decides the profile a terminal uses.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wanted {
    /// Highlighting on, and whether the organisation decided it.
    pub on: bool,
    pub on_locked: bool,
    /// The profile terminals use, and whether the organisation decided it.
    pub default: String,
    pub default_locked: bool,
    /// The host's own choice.
    pub host: Option<String>,
    /// Chosen for this session only.
    pub session: Option<String>,
}

impl Wanted {
    /// From the settings, with a host's and a session's choices.
    #[must_use]
    pub fn from(settings: &Settings, host: Option<&str>, session: Option<&str>) -> Self {
        let (on, default) = (settings.get(ON), settings.get(DEFAULT));
        Self {
            on: on.as_bool(),
            on_locked: on.locked,
            default: default.as_str().to_string(),
            default_locked: default.locked,
            host: host.map(str::to_string),
            session: session.map(str::to_string),
        }
    }
}

/// The id of the profile a terminal uses. What the organisation decided comes first: highlighting it turned
/// off stays off, and the profile it set is the one used. Then the session's choice, then the host's, then the
/// default when highlighting is on. A choice of a profile that no longer exists falls through to the next.
#[must_use]
pub fn choose(w: &Wanted, entries: &[Entry]) -> String {
    let exists = |id: &str| entries.iter().any(|e| e.profile.id == id);
    let default = || if exists(&w.default) { w.default.clone() } else { "standard".to_string() };
    if !w.on && w.on_locked {
        return "none".into();
    }
    if w.default_locked {
        return default();
    }
    if let Some(id) = [&w.session, &w.host].into_iter().flatten().find(|id| exists(id)) {
        return id.clone();
    }
    if w.on { default() } else { "none".into() }
}

/// A profile on offer by id.
#[must_use]
pub fn find<'a>(entries: &'a [Entry], id: &str) -> Option<&'a Entry> {
    entries.iter().find(|e| e.profile.id == id)
}

fn count(s: &str) -> usize {
    s.chars().count()
}

/// Whether an id may be given to a profile in a file: lower-case letters, digits, `-` and `_`.
#[must_use]
pub fn valid_id(id: &str) -> bool {
    let mut c = id.chars();
    c.next().is_some_and(|f| f.is_ascii_lowercase() || f.is_ascii_digit())
        && count(id) <= MAX_ID
        && c.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

/// Checks the parts that keep a profile sound, leaving rules whose patterns can't be used for the person to
/// fix (they are skipped when drawing and shown beside the rule).
pub fn check_shape(p: &Profile) -> Result<()> {
    let bad = |why: String| Err(Error::Invalid(why));
    if p.name.trim().is_empty() {
        return bad("a profile needs a name".into());
    }
    if count(&p.name) > MAX_NAME || count(&p.description) > MAX_DESCRIPTION {
        return bad(format!("profile {}: its name or description is too long", p.name));
    }
    if p.rules.len() > MAX_RULES {
        return bad(format!("profile {}: more than {MAX_RULES} rules", p.name));
    }
    for r in &p.rules {
        if count(&r.name) > MAX_NAME || count(&r.description) > MAX_DESCRIPTION {
            return bad(format!("profile {}, rule {}: its name or description is too long", p.name, r.name));
        }
        if count(&r.pattern) > super::MAX_PATTERN {
            return bad(format!("profile {}, rule {}: the pattern is too long", p.name, r.name));
        }
    }
    Ok(())
}

/// Checks everything but that each pattern can be used.
fn check_sound(p: &Profile) -> Result<()> {
    if !valid_id(&p.id) {
        return Err(Error::Invalid(format!(
            "profile {}: the id must be 1 to {MAX_ID} lower-case letters, digits, - or _",
            p.id
        )));
    }
    check_shape(p)?;
    if p.rules.iter().any(|r| r.name.trim().is_empty()) {
        return Err(Error::Invalid(format!("profile {}: a rule needs a name", p.name)));
    }
    Ok(())
}

/// Checks everything, every pattern included: for profiles from a file.
pub fn check_strict(p: &Profile) -> Result<()> {
    check_sound(p)?;
    for r in &p.rules {
        r.check().map_err(|why| Error::Invalid(format!("profile {}, rule {}: {why}", p.name, r.name)))?;
    }
    Ok(())
}

/// A profile file.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    format: String,
    version: u32,
    profiles: Vec<Profile>,
}

/// Profiles as a file, when the organisation allows exporting them. One that an import would refuse, for a rule
/// whose pattern can't be used, is refused here, where it can still be put right.
pub fn export(settings: &Settings, profiles: &[Profile]) -> Result<String> {
    allowed(settings, EXPORT, "exporting profiles")?;
    let text = to_file(profiles)?;
    parse(text.as_bytes())?;
    Ok(text)
}

fn to_file(profiles: &[Profile]) -> Result<String> {
    let profiles = profiles.iter().map(|p| Profile { based_on: None, ..p.clone() }).collect();
    let f = File { format: FORMAT.into(), version: VERSION, profiles };
    serde_json::to_string_pretty(&f).map_err(|e| Error::Invalid(e.to_string()))
}

/// Reads a profile file. Anything in it that isn't right refuses the whole file, with the first reason.
pub fn parse(bytes: &[u8]) -> Result<Vec<Profile>> {
    read(bytes, check_strict)
}

fn read(bytes: &[u8], check: fn(&Profile) -> Result<()>) -> Result<Vec<Profile>> {
    if bytes.len() > MAX_FILE {
        return Err(Error::Invalid(format!("the file is bigger than {} KB", MAX_FILE / 1024)));
    }
    let f: File = serde_json::from_slice(bytes)
        .map_err(|e| Error::Invalid(format!("this is not a highlighting profile file: {e}")))?;
    if f.format != FORMAT {
        return Err(Error::Invalid("this is not a highlighting profile file".into()));
    }
    if f.version != VERSION {
        return Err(Error::Invalid(format!(
            "profile files of version {} can't be read by this version",
            f.version
        )));
    }
    if f.profiles.is_empty() || f.profiles.len() > MAX_PROFILES {
        return Err(Error::Invalid(format!("a file holds 1 to {MAX_PROFILES} profiles")));
    }
    for (i, p) in f.profiles.iter().enumerate() {
        check(p)?;
        if f.profiles.iter().take(i).any(|o| o.id == p.id) {
            return Err(Error::Invalid(format!("profile id {} is in the file twice", p.id)));
        }
    }
    Ok(f.profiles.into_iter().map(|p| Profile { based_on: None, ..p }).collect())
}

/// A profile from a file, and what it would replace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Planned {
    pub profile: Profile,
    /// A profile on offer with the same id, or else the same name.
    pub conflict: Option<(Id, Origin)>,
}

/// What to do with a profile from a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resolution {
    /// Put it where the profile it conflicts with is, under that one's id (hosts keep using it).
    Replace,
    /// Take it as a new profile beside the other.
    KeepBoth,
    Skip,
}

/// What importing would do, to show before anything changes.
#[must_use]
pub fn plan(incoming: Vec<Profile>, entries: &[Entry]) -> Vec<Planned> {
    incoming
        .into_iter()
        .map(|profile| {
            let name = profile.name.trim().to_lowercase();
            let conflict = entries
                .iter()
                .find(|e| e.profile.id == profile.id)
                .or_else(|| entries.iter().find(|e| e.profile.name.trim().to_lowercase() == name))
                .map(|e| (e.profile.id.clone(), e.origin));
            Planned { profile, conflict }
        })
        .collect()
}

/// A name no profile on offer has: the name itself, or with (2), (3)... after it, cut where it would be too long.
#[must_use]
pub fn free_name(name: &str, entries: &[Entry]) -> String {
    let taken = |n: &str| entries.iter().any(|e| e.profile.name.trim().eq_ignore_ascii_case(n.trim()));
    let with = |end: &str| {
        let start: String = name.chars().take(MAX_NAME - count(end)).collect();
        format!("{}{end}", start.trim_end())
    };
    let name = with("");
    if !taken(&name) {
        return name;
    }
    (2..).map(|n| with(&format!(" ({n})"))).find(|n| !taken(n)).unwrap_or(name)
}

/// The organisation's rules on what a person may do with profiles.
fn allowed(settings: &Settings, key: &str, what: &str) -> Result<()> {
    if settings.bool(key) {
        Ok(())
    } else {
        Err(Error::Denied(format!("your organisation doesn't allow {what}")))
    }
}

/// The person's own profiles, built-in ones they changed included.
pub fn own(store: &Store) -> Result<Vec<Profile>> {
    store.all::<Profile>()
}

/// Keeps a person's profile, giving a new one an id. Built-in profiles are kept as changed copies under their
/// own id; the organisation's can't be changed.
pub fn save(store: &Store, settings: &Settings, mut p: Profile) -> Result<Id> {
    allowed(settings, CUSTOM, "profiles of your own")?;
    if p.id.starts_with(MANAGED_PREFIX) {
        return Err(Error::Denied("your organisation manages this profile".into()));
    }
    if p.id == "none" {
        return Err(Error::Denied("the None profile has no rules to change".into()));
    }
    check_shape(&p)?;
    if p.id.is_empty() {
        p.id = format!("{CUSTOM_PREFIX}{}", new_id());
    }
    if let Some(b) = builtin::find(&p.id) {
        p.name = b.name.into();
    }
    store.put(&p)
}

/// A copy of a profile on offer, as a new profile of the person's.
pub fn duplicate(store: &Store, settings: &Settings, entries: &[Entry], id: &str, name: &str) -> Result<Id> {
    let e = find(entries, id).ok_or_else(|| Error::NotFound(id.into()))?;
    let based_on = match e.origin {
        Origin::BuiltIn | Origin::Changed => Some(e.profile.id.clone()),
        _ => e.profile.based_on.clone(),
    };
    let copy = Profile { id: String::new(), name: free_name(name, entries), based_on, ..e.profile.clone() };
    save(store, settings, copy)
}

/// Removes a person's profile. Returns the change to undo.
pub fn remove(store: &Store, settings: &Settings, id: &str) -> Result<Option<u64>> {
    allowed(settings, CUSTOM, "profiles of your own")?;
    if is_built_in(id) || id.starts_with(MANAGED_PREFIX) {
        return Err(Error::Denied("only profiles of your own can be deleted".into()));
    }
    store.remove::<Profile>(&[id.to_string()], "Delete highlighting profile")
}

/// Puts a built-in profile back as Shellglow has it, or a profile made from one back to that one's rules.
pub fn restore(store: &Store, settings: &Settings, id: &str) -> Result<()> {
    allowed(settings, CUSTOM, "profiles of your own")?;
    if is_built_in(id) {
        return store.remove::<Profile>(&[id.to_string()], "Restore highlighting profile").map(|_| ());
    }
    let mut p = store.get::<Profile>(id)?.ok_or_else(|| Error::NotFound(id.into()))?;
    let b = p.based_on.as_deref().and_then(builtin::find).ok_or_else(|| Error::NotFound(id.into()))?;
    p.rules = b.rules();
    store.put(&p).map(|_| ())
}

/// Takes profiles from a file as the person decided for each. All of it or nothing; can be undone as one step.
/// Returns the ids the profiles were kept under, and the change to undo.
pub fn import(
    store: &Store,
    settings: &Settings,
    entries: &[Entry],
    chosen: &[(Planned, Resolution)],
) -> Result<(Vec<Id>, Option<u64>)> {
    allowed(settings, IMPORT, "importing profiles")?;
    allowed(settings, CUSTOM, "profiles of your own")?;
    let mut offered = entries.to_vec();
    let mut keep = Vec::new();
    for (plan, how) in chosen {
        let mut p = plan.profile.clone();
        check_strict(&p)?;
        match (how, &plan.conflict) {
            (Resolution::Skip, _) => continue,
            (Resolution::Replace, Some((_, Origin::Managed))) => {
                return Err(Error::Denied("your organisation manages this profile".into()));
            }
            (Resolution::Replace, Some((id, _))) => {
                if let Some(other) = keep.iter().find(|k: &&Profile| k.id == *id) {
                    return Err(Error::Invalid(format!(
                        "{} and {} would replace the same profile: keep both or skip one of them",
                        other.name, p.name
                    )));
                }
                p.id.clone_from(id);
                if let Some(b) = builtin::find(id) {
                    p.name = b.name.into();
                }
            }
            (Resolution::KeepBoth, Some(_)) | (_, None) => {
                if plan.conflict.is_some()
                    || offered.iter().any(|e| e.profile.id == p.id)
                    || is_built_in(&p.id)
                {
                    p.id = format!("{CUSTOM_PREFIX}{}", new_id());
                }
                p.name = free_name(&p.name, &offered);
            }
        }
        if p.id == "none" {
            return Err(Error::Denied("the None profile has no rules to change".into()));
        }
        offered.push(Entry { profile: p.clone(), origin: Origin::Custom });
        keep.push(p);
    }
    store.batch_undoable("Import highlighting profiles", |b| b.put_all(&keep))
}

/// Where the organisation says its profiles are. Only policy says so: a place a person set would pass their own
/// profiles off as the organisation's, even where it allows none of their own.
#[must_use]
pub fn source(settings: &Settings) -> String {
    let set = settings.get(SOURCE);
    if set.locked { set.as_str().trim().to_string() } else { String::new() }
}

/// The organisation's profiles from a file: checked as an import is, read-only, under ids of their own.
pub fn parse_managed(bytes: &[u8]) -> Result<Vec<Profile>> {
    Ok(managed(parse(bytes)?))
}

fn managed(profiles: Vec<Profile>) -> Vec<Profile> {
    let ours = |p: Profile| Profile { id: format!("{MANAGED_PREFIX}{}", p.id), based_on: None, ..p };
    profiles.into_iter().map(ours).collect()
}

/// Where the last good copy of the organisation's profiles is kept.
fn kept_name(profile: &Path, source: &str) -> PathBuf {
    let key = crate::assets::sha256(source.trim().as_bytes());
    profile.join(crate::assets::FOLDER).join(format!("highlighting-{}.json", key.get(..32).unwrap_or(&key)))
}

/// The last good copy of the organisation's profiles. Quick: start-up never waits for a network or a share, nor
/// for thousands of patterns to be tried again. They were when the copy was kept, and one that can't be used is
/// skipped when drawing.
#[must_use]
pub fn kept(profile: &Path, source: &str) -> Vec<Profile> {
    if source.trim().is_empty() {
        return Vec::new();
    }
    std::fs::read(kept_name(profile, source))
        .ok()
        .and_then(|b| read(&b, check_sound).ok())
        .map(managed)
        .unwrap_or_default()
}

/// Gets the organisation's profiles, checks them and keeps them. A refused or unreachable file leaves the kept
/// copy as it was.
pub async fn fetch(
    profile: &Path,
    web: Option<&dyn crate::update::Web>,
    source: &str,
) -> Result<Vec<Profile>> {
    let place = crate::assets::place(source)?;
    let bytes = crate::assets::read(web, place, "application/json", MAX_FILE).await?;
    let profiles = parse_managed(&bytes)?;
    let path = kept_name(profile, source);
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    crate::store::write_private(&path, &bytes)?;
    Ok(profiles)
}

#[cfg(test)]
mod tests;
