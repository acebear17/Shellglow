// SPDX-License-Identifier: GPL-3.0-only
//! Script parameters: declared in the header, filled in by a person or a schedule, checked here before a run.
//!
//! Parameters are never a place for secrets. A parameter named like a password, token or key is refused when
//! the header is read, and a value that looks like a key or secret is refused when the script starts: scripts
//! sign in through Shellglow's own saved logins, which they never see.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ParamKind {
    String,
    Integer,
    Number,
    Boolean,
    /// One of `options` (a dropdown).
    Choice,
    /// Any of `options` (multiple selection); the value is a list.
    Multi,
    /// A saved host, by id or name.
    Host,
    /// A host group, by id or name.
    Group,
    /// A file on this computer (absolute path).
    File,
    /// A folder on this computer (absolute path).
    Directory,
    /// A length of time; the script gets whole seconds. `90`, `30s`, `5m`, `2h`, `1d`, `1h30m`.
    Duration,
}

impl ParamKind {
    pub const ALL: [ParamKind; 11] = [
        Self::String,
        Self::Integer,
        Self::Number,
        Self::Boolean,
        Self::Choice,
        Self::Multi,
        Self::Host,
        Self::Group,
        Self::File,
        Self::Directory,
        Self::Duration,
    ];

    pub fn parse(name: &str) -> Option<Self> {
        Some(match name.to_ascii_lowercase().as_str() {
            "string" | "text" => Self::String,
            "integer" | "int" => Self::Integer,
            "number" | "float" | "floating" => Self::Number,
            "boolean" | "bool" | "checkbox" => Self::Boolean,
            "choice" | "dropdown" | "select" | "enum" => Self::Choice,
            "multi" | "multiselect" | "multiple" | "list" => Self::Multi,
            "host" => Self::Host,
            "group" | "hostgroup" => Self::Group,
            "file" => Self::File,
            "directory" | "folder" | "dir" => Self::Directory,
            "duration" => Self::Duration,
            _ => return None,
        })
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::String => "string",
            Self::Integer => "integer",
            Self::Number => "number",
            Self::Boolean => "boolean",
            Self::Choice => "choice",
            Self::Multi => "multi",
            Self::Host => "host",
            Self::Group => "group",
            Self::File => "file",
            Self::Directory => "directory",
            Self::Duration => "duration",
        }
    }
}

/// One declared parameter.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Parameter {
    pub name: String,
    pub kind: ParamKind,
    pub default: Option<Value>,
    pub options: Vec<String>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub required: bool,
    pub label: String,
    pub description: String,
}

const SECRET_WORDS: &[&str] = &[
    "password",
    "passwd",
    "passphrase",
    "secret",
    "token",
    "apikey",
    "api_key",
    "credential",
    "private_key",
    "privatekey",
    "pin",
];

fn looks_secret_name(name: &str) -> bool {
    let n = name.to_ascii_lowercase().replace('-', "_");
    SECRET_WORDS.iter().any(|w| n == *w || n.contains(w) && *w != "pin")
        || n.split('_').any(|p| p == "pin" || p == "pwd")
}

/// Whether a value looks like key material or a secret someone pasted.
fn looks_secret_value(v: &str) -> bool {
    v.contains("-----BEGIN")
        || v.contains("PRIVATE KEY")
        || shellglow_core::access::redact(v) != shellglow_core::access::redact::plain(v)
}

/// Parses a duration into seconds.
pub fn parse_duration(text: &str) -> Option<i64> {
    let t = text.trim().to_ascii_lowercase();
    if let Ok(n) = t.parse::<i64>() {
        return (n >= 0).then_some(n);
    }
    let mut total: i64 = 0;
    let mut num = String::new();
    let mut any = false;
    for c in t.chars() {
        if c.is_ascii_digit() {
            num.push(c);
            continue;
        }
        let unit = match c {
            's' => 1,
            'm' => 60,
            'h' => 3600,
            'd' => 86_400,
            'w' => 604_800,
            ' ' => continue,
            _ => return None,
        };
        let n: i64 = num.parse().ok()?;
        total = total.checked_add(n.checked_mul(unit)?)?;
        num.clear();
        any = true;
    }
    (any && num.is_empty()).then_some(total)
}

impl Parameter {
    /// `name type [default] [key=value ...] [required]` from the header's tokens.
    pub fn parse(tokens: &[String]) -> Result<Self, String> {
        let mut it = tokens.iter();
        let name = it.next().ok_or("@parameter needs a name and a type")?.clone();
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return Err(format!("'{name}' isn't a parameter name (letters, digits and '_')"));
        }
        let kind_name = it.next().ok_or_else(|| format!("parameter '{name}' needs a type"))?;
        if matches!(kind_name.to_ascii_lowercase().as_str(), "password" | "secret" | "credential") {
            return Err(
                "parameters can't hold secrets: scripts sign in through Shellglow's saved logins".into()
            );
        }
        let kind =
            ParamKind::parse(kind_name).ok_or_else(|| format!("'{kind_name}' isn't a parameter type"))?;
        if looks_secret_name(&name) {
            return Err(format!(
                "parameter '{name}' looks like a secret: scripts sign in through Shellglow's saved logins, never parameters"
            ));
        }
        let mut p = Parameter {
            name: name.clone(),
            kind,
            default: None,
            options: Vec::new(),
            min: None,
            max: None,
            required: false,
            label: name.clone(),
            description: String::new(),
        };
        let mut raw_default = None;
        let bound = |which: &str, v: &str| -> Result<Option<f64>, String> {
            match v.parse::<f64>() {
                Ok(n) if n.is_finite() => Ok(Some(n)),
                _ => Err(format!("{which} '{v}' isn't a number")),
            }
        };
        for t in it {
            match t.split_once('=') {
                Some(("options", v)) => {
                    p.options = v
                        .split(['|', ','])
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .collect();
                }
                Some(("min", v)) => p.min = bound("min", v)?,
                Some(("max", v)) => p.max = bound("max", v)?,
                Some(("label", v)) => p.label = v.to_string(),
                Some(("description", v)) => p.description = v.to_string(),
                Some(("default", v)) => raw_default = Some(v.to_string()),
                Some((k, _)) => return Err(format!("'{k}' isn't a parameter setting")),
                None if t == "required" => p.required = true,
                None if raw_default.is_none() => raw_default = Some(t.clone()),
                None => p.description = t.clone(),
            }
        }
        if matches!(kind, ParamKind::Choice | ParamKind::Multi) && p.options.is_empty() {
            return Err(format!("parameter '{name}' needs options=a|b|c"));
        }
        if p.options.iter().any(|o| looks_secret_value(o)) {
            return Err(format!(
                "an option of parameter '{name}' looks like a secret; parameters can't hold secrets"
            ));
        }
        if looks_secret_name(&p.label) {
            return Err(format!(
                "parameter '{name}' is labelled like a secret; parameters can't hold secrets"
            ));
        }
        if let Some(d) = raw_default {
            let v = p.coerce(&Value::String(d)).map_err(|e| format!("default of '{name}': {e}"))?;
            // Paths are looked at before anyone approves the script, and looking at this one signs in there.
            let path = matches!(p.kind, ParamKind::File | ParamKind::Directory).then(|| v.as_str()).flatten();
            if path.is_some_and(|s| crate::permissions::network_share(std::path::Path::new(s)).is_some()) {
                return Err(format!("default of '{name}': a script can't name a network share"));
            }
            p.default = Some(v);
        }
        Ok(p)
    }

    /// Turns a given value into this parameter's type, or says why it can't.
    pub fn coerce(&self, v: &Value) -> Result<Value, String> {
        let text = |v: &Value| match v {
            Value::String(s) => Some(s.clone()),
            Value::Number(n) => Some(n.to_string()),
            Value::Bool(b) => Some(b.to_string()),
            _ => None,
        };
        let out = match self.kind {
            ParamKind::String | ParamKind::Host | ParamKind::Group => {
                let s = text(v).ok_or("expected text")?;
                if s.chars().count() > 4096 {
                    return Err("text is longer than 4096 characters".into());
                }
                if looks_secret_value(&s) {
                    return Err("that looks like a secret; parameters can't hold secrets".into());
                }
                Value::String(s)
            }
            ParamKind::File | ParamKind::Directory => {
                let s = text(v).ok_or("expected a path")?;
                if !std::path::Path::new(&s).is_absolute() {
                    return Err("expected an absolute path".into());
                }
                Value::String(s)
            }
            ParamKind::Integer => {
                // From -2^63 up to, not including, 2^63: outside it there is no such whole number to pass on.
                let whole = |f: &f64| f.fract() == 0.0 && (-(2f64.powi(63))..2f64.powi(63)).contains(f);
                let n = match v {
                    Value::Number(n) => n.as_i64().or_else(|| n.as_f64().filter(whole).map(|f| f as i64)),
                    Value::String(s) => s.trim().parse::<i64>().ok(),
                    _ => None,
                }
                .ok_or("expected a whole number")?;
                self.range(n as f64)?;
                Value::from(n)
            }
            ParamKind::Number => {
                let n = match v {
                    Value::Number(n) => n.as_f64(),
                    Value::String(s) => s.trim().parse::<f64>().ok(),
                    _ => None,
                }
                .filter(|f| f.is_finite())
                .ok_or("expected a number")?;
                self.range(n)?;
                serde_json::Number::from_f64(n).map(Value::Number).ok_or("expected a number")?
            }
            ParamKind::Boolean => match v {
                Value::Bool(b) => Value::Bool(*b),
                Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
                    "true" | "yes" | "on" | "1" => Value::Bool(true),
                    "false" | "no" | "off" | "0" => Value::Bool(false),
                    _ => return Err("expected true or false".into()),
                },
                _ => return Err("expected true or false".into()),
            },
            ParamKind::Duration => {
                let secs = match v {
                    Value::Number(n) => n.as_i64(),
                    Value::String(s) => parse_duration(s),
                    _ => None,
                }
                .filter(|n| *n >= 0)
                .ok_or("expected a duration such as 30s, 5m or 2h")?;
                self.range(secs as f64)?;
                Value::from(secs)
            }
            ParamKind::Choice => {
                let s = text(v).ok_or("expected one of the options")?;
                if !self.options.contains(&s) {
                    return Err(format!("'{s}' isn't one of {}", self.options.join(", ")));
                }
                Value::String(s)
            }
            ParamKind::Multi => {
                let items: Vec<String> = match v {
                    Value::Array(a) => {
                        a.iter().map(text).collect::<Option<_>>().ok_or("expected a list of options")?
                    }
                    Value::String(s) => {
                        s.split(',').map(str::trim).filter(|x| !x.is_empty()).map(str::to_string).collect()
                    }
                    _ => return Err("expected a list of options".into()),
                };
                if let Some(bad) = items.iter().find(|i| !self.options.contains(i)) {
                    return Err(format!("'{bad}' isn't one of {}", self.options.join(", ")));
                }
                Value::Array(items.into_iter().map(Value::String).collect())
            }
        };
        Ok(out)
    }

    fn range(&self, n: f64) -> Result<(), String> {
        if self.min.is_some_and(|m| n < m) || self.max.is_some_and(|m| n > m) {
            return Err(format!(
                "must be between {} and {}",
                self.min.map_or("-∞".into(), |m| m.to_string()),
                self.max.map_or("∞".into(), |m| m.to_string())
            ));
        }
        Ok(())
    }
}

/// Checks given values against the declarations, filling in defaults. Returns every problem, not just the first.
pub fn resolve(
    declared: &[Parameter],
    given: &BTreeMap<String, Value>,
) -> Result<Map<String, Value>, Vec<String>> {
    let mut out = Map::new();
    let mut problems = Vec::new();
    for name in given.keys() {
        if !declared.iter().any(|p| &p.name == name) {
            problems.push(format!("the script has no parameter '{name}'"));
        }
    }
    for p in declared {
        match given.get(&p.name).filter(|v| !v.is_null()) {
            Some(v) => match p.coerce(v) {
                Ok(v) => {
                    out.insert(p.name.clone(), v);
                }
                Err(e) => problems.push(format!("{}: {e}", p.name)),
            },
            None => match &p.default {
                Some(d) => {
                    out.insert(p.name.clone(), d.clone());
                }
                None if p.required => problems.push(format!("{}: a value is needed", p.name)),
                None => {}
            },
        }
    }
    if problems.is_empty() { Ok(out) } else { Err(problems) }
}
