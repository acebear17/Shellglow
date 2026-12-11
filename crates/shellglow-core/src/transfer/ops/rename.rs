// SPDX-License-Identifier: GPL-3.0-only
//! Renaming many entries of one folder by rules, with a preview that shows every clash before anything moves.

use crate::fs::{FileSystem, join};
use crate::tools::Cancel;
use crate::transfer::local::unfinished_name;
use crate::{Error, Result};
use regex::{NoExpand, Regex};
use std::collections::HashMap;

/// The longest name, in bytes, that most file systems take.
const LONGEST_NAME: usize = 255;

/// Where a number goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NumberPosition {
    Prefix,
    Suffix,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaseChange {
    Lower,
    Upper,
    /// The first letter of each word in capitals, the rest small.
    Title,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExtensionChange {
    /// A new ending, with or without its dot; an empty one removes it.
    Replace(String),
    Remove,
    Lower,
    Upper,
}

/// One step of a renaming. Steps apply in order, to the name without its ending unless
/// [`RenameOptions::apply_to_extension`]; [`RenameRule::Extension`] changes only the ending.
#[derive(Clone, Debug)]
pub enum RenameRule {
    Prefix(String),
    /// Added before the ending.
    Suffix(String),
    FindReplace {
        find: String,
        replace: String,
        ignore_case: bool,
    },
    /// `$1` and `${name}` in `replacement` stand for what the groups matched.
    RegexReplace {
        regex: Regex,
        replacement: String,
    },
    /// `start`, `start + step`, … in the order the names are given, padded with zeros to `width` digits.
    Number {
        start: u64,
        step: u64,
        width: usize,
        position: NumberPosition,
        separator: String,
    },
    Case(CaseChange),
    Extension(ExtensionChange),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RenameOptions {
    /// Rules other than [`RenameRule::Extension`] change the whole name, ending included.
    pub apply_to_extension: bool,
}

/// Why one renaming can't be done as planned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RenameIssue {
    /// The rules leave the name as it is. Not a problem: it is simply left alone.
    Unchanged,
    InvalidName(String),
    /// Another entry would get the same name (letter case aside, where the place ignores it).
    DuplicateTarget,
    /// Something already has that name and is not itself being renamed away.
    ExistsAlready,
}

impl RenameIssue {
    /// Whether it keeps the whole renaming from being done.
    pub fn blocks(&self) -> bool {
        !matches!(self, RenameIssue::Unchanged)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenamePreview {
    pub from: String,
    pub to: String,
    pub issue: Option<RenameIssue>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenameResult {
    pub from: String,
    pub to: String,
    /// `Err` says what went wrong, and where the entry is now when that is not `from`.
    pub outcome: std::result::Result<(), String>,
}

/// A name split into the part rules change and its ending, dot included.
fn split(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(i) if i > 0 => name.split_at(i),
        _ => (name, ""),
    }
}

fn title(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut start = true;
    for c in text.chars() {
        if c.is_alphanumeric() {
            if start {
                out.extend(c.to_uppercase());
            } else {
                out.extend(c.to_lowercase());
            }
            start = false;
        } else {
            out.push(c);
            start = true;
        }
    }
    out
}

fn change_case(text: &str, case: CaseChange) -> String {
    match case {
        CaseChange::Lower => text.to_lowercase(),
        CaseChange::Upper => text.to_uppercase(),
        CaseChange::Title => title(text),
    }
}

/// The new name for `name`, the `index`th of the names given.
pub fn new_name(name: &str, index: usize, rules: &[RenameRule], options: RenameOptions) -> Result<String> {
    let (stem, ending) = if options.apply_to_extension { (name, "") } else { split(name) };
    let (mut stem, mut ending) = (stem.to_string(), ending.to_string());
    for rule in rules {
        match rule {
            RenameRule::Prefix(p) => stem.insert_str(0, p),
            RenameRule::Suffix(s) => stem.push_str(s),
            RenameRule::FindReplace { find, replace, ignore_case } if !find.is_empty() => {
                let flags = if *ignore_case { "(?i)" } else { "" };
                let regex = Regex::new(&format!("{flags}{}", regex::escape(find)))
                    .map_err(|e| Error::Invalid(e.to_string()))?;
                stem = regex.replace_all(&stem, NoExpand(replace)).into_owned();
            }
            RenameRule::FindReplace { .. } => {}
            RenameRule::RegexReplace { regex, replacement } => {
                stem = regex.replace_all(&stem, replacement.as_str()).into_owned();
            }
            RenameRule::Number { start, step, width, position, separator } => {
                let n = (index as u64).saturating_mul(*step).saturating_add(*start);
                let number = format!("{n:0width$}", width = (*width).min(20));
                stem = match position {
                    NumberPosition::Prefix => format!("{number}{separator}{stem}"),
                    NumberPosition::Suffix => format!("{stem}{separator}{number}"),
                };
            }
            RenameRule::Case(case) => stem = change_case(&stem, *case),
            RenameRule::Extension(change) => {
                // With the ending part of the name, it is split off now, changed and put back.
                if options.apply_to_extension {
                    let (s, e) = split(&stem);
                    let (s, e) = (s.to_string(), e.to_string());
                    stem = s;
                    ending = e;
                }
                ending = match change {
                    ExtensionChange::Replace(new) if new.trim_start_matches('.').is_empty() => String::new(),
                    ExtensionChange::Replace(new) => format!(".{}", new.trim_start_matches('.')),
                    ExtensionChange::Remove => String::new(),
                    ExtensionChange::Lower => ending.to_lowercase(),
                    ExtensionChange::Upper => ending.to_uppercase(),
                };
                if options.apply_to_extension {
                    stem.push_str(&ending);
                    ending.clear();
                }
            }
        }
    }
    Ok(format!("{stem}{ending}"))
}

/// Why `name` can't be a name at `fs`, if it can't.
fn invalid(fs: &dyn FileSystem, name: &str) -> Option<String> {
    if name.is_empty() {
        return Some("the name is empty".into());
    }
    if name == "." || name == ".." {
        return Some("that name is reserved".into());
    }
    if name.contains(['/', '\0']) {
        return Some("a name can't have / or a null character".into());
    }
    if name.len() > LONGEST_NAME {
        return Some(format!("the name is longer than {LONGEST_NAME} bytes"));
    }
    if unfinished_name(name).is_some() {
        return Some("that is how Shellglow names a file still being written".into());
    }
    if fs.is_this_computer() && cfg!(windows) {
        if name.chars().any(|c| matches!(c, '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c < ' ') {
            return Some("Windows does not allow that character in a name".into());
        }
        if name.ends_with(['.', ' ']) || crate::servers::is_device_name(name) {
            return Some("Windows does not allow that name".into());
        }
    }
    None
}

/// Shows what `rules` would make of each of `names` in `folder`, and every clash, without changing anything.
pub async fn preview(
    fs: &dyn FileSystem,
    folder: &str,
    names: &[String],
    rules: &[RenameRule],
    options: RenameOptions,
) -> Result<Vec<RenamePreview>> {
    let fold = |n: &str| if fs.ignores_case() { n.to_lowercase() } else { n.to_string() };
    let mut out = Vec::with_capacity(names.len());
    for (index, from) in names.iter().enumerate() {
        let to = new_name(from, index, rules, options)?;
        let issue = if to == *from {
            Some(RenameIssue::Unchanged)
        } else {
            invalid(fs, &to).map(RenameIssue::InvalidName)
        };
        out.push(RenamePreview { from: from.clone(), to, issue });
    }
    // Names that will be free: those of entries that move away.
    let moving: HashMap<String, usize> =
        out.iter().enumerate().filter(|(_, p)| p.issue.is_none()).map(|(i, p)| (fold(&p.from), i)).collect();
    let staying: HashMap<String, usize> =
        out.iter().enumerate().filter(|(_, p)| p.issue.is_some()).map(|(i, p)| (fold(&p.from), i)).collect();
    let mut targets: HashMap<String, usize> = HashMap::new();
    for p in out.iter().filter(|p| p.issue.is_none()) {
        *targets.entry(fold(&p.to)).or_default() += 1;
    }
    for p in &mut out {
        if p.issue.is_some() {
            continue;
        }
        let (to, from) = (fold(&p.to), fold(&p.from));
        if targets.get(&to).is_some_and(|n| *n > 1) {
            p.issue = Some(RenameIssue::DuplicateTarget);
        } else if to == from || moving.contains_key(&to) {
            // Only its letter case changes, or the name is freed by another renaming.
        } else if staying.contains_key(&to) || exists(fs, &join(folder, &p.to)).await? {
            p.issue = Some(RenameIssue::ExistsAlready);
        }
    }
    Ok(out)
}

async fn exists(fs: &dyn FileSystem, path: &str) -> Result<bool> {
    match fs.stat(path).await {
        Ok(_) => Ok(true),
        Err(Error::NotFound(_)) => Ok(false),
        Err(e) => Err(e),
    }
}

/// Renames as previewed. Refused whole when any preview has a blocking issue. Nothing is ever renamed over
/// something else: each new name is looked at just before it is taken. Entries whose new names are other
/// entries' old ones (swaps, chains) first move to names of their own, then to their new names; if that second
/// step fails, the entry is put back under its old name where it can be, and the result says where it is. The
/// cancel button stops between entries, never in the middle of a swap.
pub async fn apply(
    fs: &dyn FileSystem,
    folder: &str,
    previews: &[RenamePreview],
    cancel: &Cancel,
) -> Result<Vec<RenameResult>> {
    if let Some(p) = previews.iter().find(|p| p.issue.as_ref().is_some_and(RenameIssue::blocks)) {
        return Err(Error::Invalid(format!("{} can't be renamed to {}: {:?}", p.from, p.to, p.issue)));
    }
    let fold = |n: &str| if fs.ignores_case() { n.to_lowercase() } else { n.to_string() };
    let work: Vec<&RenamePreview> = previews.iter().filter(|p| p.issue.is_none()).collect();
    let sources: HashMap<String, usize> = work.iter().enumerate().map(|(i, p)| (fold(&p.from), i)).collect();
    // Those whose new name is still taken by another one of them when they move.
    let chained: Vec<bool> =
        work.iter().enumerate().map(|(i, p)| sources.get(&fold(&p.to)).is_some_and(|j| *j != i)).collect();
    let mut results: Vec<Option<RenameResult>> = vec![None; work.len()];
    let done = |p: &RenamePreview, outcome| RenameResult { from: p.from.clone(), to: p.to.clone(), outcome };
    let stamp = crate::model::new_id();

    // First, out of the way: every entry that is part of a chain, and every entry another one's name leads to.
    let mut aside: Vec<(usize, String)> = Vec::new();
    let in_chain: Vec<bool> = work
        .iter()
        .enumerate()
        .map(|(i, p)| {
            chained.get(i).copied().unwrap_or(false) || work.iter().any(|q| fold(&q.to) == fold(&p.from))
        })
        .collect();
    if in_chain.iter().any(|c| *c) && cancel.is_cancelled() {
        return Ok(work.iter().map(|p| done(p, Err("cancelled".into()))).collect());
    }
    for (i, p) in work.iter().enumerate() {
        if !in_chain.get(i).copied().unwrap_or(false) {
            continue;
        }
        let temp = format!(".shellglow-rename-{stamp}-{i}");
        let moved = match exists(fs, &join(folder, &temp)).await {
            Ok(false) => fs.rename(&join(folder, &p.from), &join(folder, &temp)).await,
            Ok(true) => Err(Error::Invalid(format!("{temp} is in the way"))),
            Err(e) => Err(e),
        };
        if let Err(e) = moved {
            // Back where they were, and none of the chain is done.
            for (j, t) in aside.drain(..).rev() {
                if let Some(q) = work.get(j) {
                    let back = fs.rename(&join(folder, &t), &join(folder, &q.from)).await;
                    let why = match back {
                        Ok(()) => "not renamed: another entry of the swap could not be moved".to_string(),
                        Err(b) => format!("not renamed, and left as {t}: {b}"),
                    };
                    if let Some(slot) = results.get_mut(j) {
                        *slot = Some(done(q, Err(why)));
                    }
                }
            }
            for (j, q) in work.iter().enumerate() {
                if in_chain.get(j).copied().unwrap_or(false)
                    && let Some(slot) = results.get_mut(j)
                    && slot.is_none()
                {
                    let why =
                        if j == i { e.to_string() } else { "not renamed: the swap was given up".into() };
                    *slot = Some(done(q, Err(why)));
                }
            }
            aside.clear();
            break;
        }
        aside.push((i, temp));
    }

    // Then every entry to its new name.
    for (i, p) in work.iter().enumerate() {
        if results.get(i).is_some_and(Option::is_some) {
            continue;
        }
        let temp = aside.iter().find(|(j, _)| *j == i).map(|(_, t)| t.clone());
        if temp.is_none() && cancel.is_cancelled() {
            if let Some(slot) = results.get_mut(i) {
                *slot = Some(done(p, Err("cancelled".into())));
            }
            continue;
        }
        let now = temp.clone().unwrap_or_else(|| p.from.clone());
        let target = join(folder, &p.to);
        let only_case = fold(&p.to) == fold(&p.from);
        let free = match exists(fs, &target).await {
            Ok(false) => Ok(()),
            Ok(true) if only_case && temp.is_none() => Ok(()),
            Ok(true) => Err(Error::Invalid(format!("{} exists now", p.to))),
            Err(e) => Err(e),
        };
        let moved = match free {
            Ok(()) => fs.rename(&join(folder, &now), &target).await,
            Err(e) => Err(e),
        };
        let outcome = match (moved, temp) {
            (Ok(()), _) => Ok(()),
            (Err(e), None) => Err(e.to_string()),
            (Err(e), Some(t)) => match exists(fs, &join(folder, &p.from)).await {
                Ok(false) => match fs.rename(&join(folder, &t), &join(folder, &p.from)).await {
                    Ok(()) => Err(format!("{e}; put back as {}", p.from)),
                    Err(b) => Err(format!("{e}; left as {t}: {b}")),
                },
                _ => Err(format!("{e}; left as {t}, since {} is taken now", p.from)),
            },
        };
        if let Some(slot) = results.get_mut(i) {
            *slot = Some(done(p, outcome));
        }
    }
    Ok(results
        .into_iter()
        .zip(work)
        .map(|(r, p)| r.unwrap_or_else(|| done(p, Err("not run".into()))))
        .collect())
}
