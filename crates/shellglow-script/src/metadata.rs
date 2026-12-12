// SPDX-License-Identifier: GPL-3.0-only
//! The metadata header: `-- @key value` comment lines at the top of a script (see `docs/scripting/metadata.md`).
//!
//! Declarations *request*; they never grant. A script that declares `@permission sessions.execute` still runs
//! only after a person (or policy-checked persisted approval) grants it.

use crate::parameters::{ParamKind, Parameter};
use crate::permissions::Capability;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// The newest API version this engine offers.
pub const API_VERSION: u32 = 1;

/// How serious a diagnostic is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warning,
    Info,
}

/// A problem found in a script, for an editor to show.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnostic {
    /// 1-based; 0 when it concerns the whole script.
    pub line: u32,
    pub severity: Severity,
    pub code: String,
    pub message: String,
}

impl Diagnostic {
    pub fn error(line: u32, code: &str, message: impl Into<String>) -> Self {
        Self { line, severity: Severity::Error, code: code.into(), message: message.into() }
    }
    pub fn warning(line: u32, code: &str, message: impl Into<String>) -> Self {
        Self { line, severity: Severity::Warning, code: code.into(), message: message.into() }
    }
}

/// Everything the header says.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScriptMeta {
    pub id: Option<String>,
    pub name: String,
    pub description: String,
    pub author: String,
    pub version: String,
    pub min_shellglow: Option<String>,
    pub api: u32,
    pub permissions: Vec<Capability>,
    pub optional_permissions: Vec<Capability>,
    pub protocols: Vec<String>,
    pub tags: Vec<String>,
    pub parameters: Vec<Parameter>,
    pub examples: Vec<String>,
    /// Whether the script states it changes nothing on servers (`-- @readonly`). Informational only.
    pub read_only: bool,
}

impl ScriptMeta {
    /// Every capability asked for, required first.
    pub fn requested(&self) -> Vec<Capability> {
        let mut all = self.permissions.clone();
        all.extend(self.optional_permissions.iter().copied().filter(|c| !self.permissions.contains(c)));
        all
    }
}

/// Splits on spaces, keeping "quoted text" (with `\"` and `\\`) together.
pub(crate) fn tokens(text: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut had = false;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                had = true;
            }
            '\\' if quoted => match chars.next() {
                Some(n) => cur.push(n),
                None => return Err("a line ends in '\\'".into()),
            },
            c if c.is_whitespace() && !quoted => {
                if had || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                    had = false;
                }
            }
            c => cur.push(c),
        }
    }
    if quoted {
        return Err("a quote isn't closed".into());
    }
    if had || !cur.is_empty() {
        out.push(cur);
    }
    Ok(out)
}

/// The numbers of a version like `1.2.0` or `1.2-beta`, the missing ones 0. `None` when it isn't one, or holds
/// a number too large to compare.
pub(crate) fn version_parts(v: &str) -> Option<[u64; 3]> {
    let mut out = [0; 3];
    let mut places = out.iter_mut();
    for p in v.split(['-', '+']).next()?.split('.') {
        if !p.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        *places.next()? = p.parse().ok()?;
    }
    Some(out)
}

fn valid_version(v: &str) -> bool {
    version_parts(v).is_some()
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 100
        && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// Reads the header: comment lines (and blank lines) up to the first line of code.
pub fn parse(source: &str) -> (ScriptMeta, Vec<Diagnostic>) {
    let mut meta = ScriptMeta { api: API_VERSION, ..ScriptMeta::default() };
    let mut diags = Vec::new();
    let mut saw_api = false;
    // A header can declare very many: looked up, not searched.
    let mut names = HashSet::new();
    for (i, raw) in source.lines().enumerate() {
        let line_no = u32::try_from(i + 1).unwrap_or(u32::MAX);
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if i == 0 && line.starts_with("#!") {
            continue;
        }
        let Some(comment) = line.strip_prefix("--") else { break };
        if crate::lexer::long_bracket(comment).is_some() {
            // A block comment ends the header.
            break;
        }
        let Some(rest) = comment.trim_start().strip_prefix('@') else { continue };
        let (key, value) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        let value = value.trim();
        let mut bad = |msg: String| diags.push(Diagnostic::error(line_no, "metadata", msg));
        match key {
            "id" if valid_id(value) => meta.id = Some(value.to_string()),
            "id" => bad("@id may hold only letters, digits, '-', '_' and '.' (up to 100)".into()),
            "name" => meta.name = value.chars().take(200).collect(),
            "description" => {
                if !meta.description.is_empty() {
                    meta.description.push(' ');
                }
                meta.description.push_str(value);
            }
            "author" => meta.author = value.chars().take(200).collect(),
            "version" if valid_version(value) => meta.version = value.to_string(),
            "version" => bad(format!("'{value}' isn't a version like 1.0.0")),
            "shellglow" | "min_shellglow" | "min-shellglow" if valid_version(value) => {
                meta.min_shellglow = Some(value.to_string());
            }
            "shellglow" | "min_shellglow" | "min-shellglow" => bad(format!("'{value}' isn't a version")),
            "api" => match value.parse::<u32>() {
                Ok(v) if (1..=API_VERSION).contains(&v) => {
                    meta.api = v;
                    saw_api = true;
                }
                Ok(v) => bad(format!("this Shellglow offers API {API_VERSION}; the script needs {v}")),
                Err(_) => bad(format!("'{value}' isn't an API version")),
            },
            "permission" | "optional_permission" | "optional-permission" => {
                let optional = key != "permission";
                for name in value.split([',', ' ']).filter(|s| !s.is_empty()) {
                    match Capability::parse(name) {
                        Some(c) if optional && !meta.optional_permissions.contains(&c) => {
                            meta.optional_permissions.push(c);
                        }
                        Some(_) if optional => {}
                        Some(c) if !meta.permissions.contains(&c) => meta.permissions.push(c),
                        Some(_) => {}
                        None => bad(format!("'{name}' isn't a permission")),
                    }
                }
            }
            "protocol" => meta
                .protocols
                .extend(value.split([',', ' ']).filter(|s| !s.is_empty()).map(str::to_lowercase)),
            "tag" | "tags" => {
                meta.tags.extend(value.split([',', ' ']).filter(|s| !s.is_empty()).map(str::to_string))
            }
            "example" => meta.examples.push(value.to_string()),
            "readonly" | "read-only" => meta.read_only = true,
            "parameter" | "param" => {
                match tokens(value).map_err(|e| e.to_string()).and_then(|t| Parameter::parse(&t)) {
                    Ok(p) if !names.insert(p.name.clone()) => {
                        bad(format!("parameter '{}' is declared twice", p.name));
                    }
                    Ok(p) => meta.parameters.push(p),
                    Err(e) => bad(e),
                }
            }
            "license" | "licence" | "see" | "todo" => {}
            other => diags.push(Diagnostic::warning(
                line_no,
                "metadata",
                format!("'@{other}' isn't known; it is ignored"),
            )),
        }
    }
    if meta.name.is_empty() {
        diags.push(Diagnostic::warning(0, "metadata", "the script has no @name"));
    }
    if !saw_api {
        diags.push(Diagnostic::warning(0, "metadata", format!("no @api: API {API_VERSION} is assumed")));
    }
    for p in &meta.parameters {
        if matches!(p.kind, ParamKind::Host | ParamKind::Group)
            && !meta.permissions.contains(&Capability::HostsRead)
        {
            diags.push(Diagnostic::warning(
                0,
                "metadata",
                format!("parameter '{}' names hosts, but the script doesn't ask for hosts.read", p.name),
            ));
        }
    }
    (meta, diags)
}
