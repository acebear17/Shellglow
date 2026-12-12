// SPDX-License-Identifier: GPL-3.0-only
//! The settings Shellglow has, parsed from `policy/schema.toml`.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::source::RawValue;

/// The longest text a string setting or a list entry may hold, in characters.
pub(crate) const MAX_TEXT: usize = 4096;

/// The value of a setting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Value {
    Bool(bool),
    Int(i64),
    Str(String),
    List(Vec<String>),
}

impl Value {
    /// Whether it turns something on: true, a number other than 0, or text or a list that isn't empty.
    #[must_use]
    pub fn is_on(&self) -> bool {
        match self {
            Self::Bool(on) => *on,
            Self::Int(n) => *n != 0,
            Self::Str(text) => !text.is_empty(),
            Self::List(all) => !all.is_empty(),
        }
    }

    #[must_use]
    pub fn as_bool(&self) -> Option<bool> {
        if let Self::Bool(value) = self { Some(*value) } else { None }
    }

    #[must_use]
    pub fn as_int(&self) -> Option<i64> {
        if let Self::Int(value) = self { Some(*value) } else { None }
    }

    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        if let Self::Str(value) = self { Some(value) } else { None }
    }

    #[must_use]
    pub fn as_list(&self) -> Option<&[String]> {
        if let Self::List(value) = self { Some(value) } else { None }
    }
}

/// What kind of value a setting holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Bool,
    Int,
    String,
    Enum,
    StringList,
}

/// How policy may tighten an AI-access setting. With `None`, policy replaces the user's value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tighten {
    #[default]
    None,
    /// Policy may only turn it off.
    OnlyFalse,
    /// Policy may only turn it on.
    OnlyTrue,
    /// Policy may only lower a number, pick an earlier enum value, or shrink a list.
    Lower,
    /// Policy may only raise a number, pick a later enum value, or grow a list.
    Higher,
}

/// An extra rule for the text of a string setting. Empty text always passes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    /// `#RRGGBB`
    HexColor,
    /// An address starting with `https://`
    HttpsUrl,
    /// A SHA-256 as 64 hexadecimal characters.
    Sha256,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    Windows,
    Linux,
}

impl Platform {
    /// The platform this build runs on.
    #[must_use]
    pub const fn current() -> Self {
        if cfg!(windows) { Self::Windows } else { Self::Linux }
    }
}

const fn yes() -> bool {
    true
}

/// One setting.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Setting {
    pub key: String,
    #[serde(rename = "type")]
    pub kind: Kind,
    pub default: Value,
    /// The allowed values of an enum, or of a list's entries (empty: any).
    #[serde(default)]
    pub values: Vec<String>,
    /// What people see for each of an enum's values, in the same order (empty: the values themselves).
    #[serde(default)]
    pub labels: Vec<String>,
    /// Whether the settings screen shows it. Hidden ones are set by policy, or on a page of their own.
    #[serde(default = "yes")]
    pub show: bool,
    /// Another setting this one only means something with: the settings screen shows it only while that one
    /// is on (see [`Value::is_on`]).
    #[serde(default)]
    pub needs: Option<String>,
    pub min: Option<i64>,
    pub max: Option<i64>,
    pub format: Option<Format>,
    /// Whether managed policy may set it.
    #[serde(default = "yes")]
    pub enforced: bool,
    /// Whether recommended policy may set it.
    #[serde(default = "yes")]
    pub recommended: bool,
    #[serde(default)]
    pub tighten: Tighten,
    pub category: String,
    pub title: String,
    pub description: String,
    pub platforms: Vec<Platform>,
    /// A value as an administrator would write it, shown with the policy's explanation. Text and lists whose
    /// entries aren't fixed need one; the others get one made from their type (see `generate::example`).
    #[serde(default)]
    pub example: Option<Value>,
    /// More for administrators only, after the description: what is easily confused, for example.
    #[serde(default)]
    pub note: Option<String>,
}

impl Setting {
    /// Says what is wrong with a value for this setting.
    ///
    /// # Errors
    /// Returns the reason when the type, range, text or list entries are not allowed.
    pub fn check(&self, value: &Value) -> Result<(), String> {
        match (self.kind, value) {
            (Kind::Bool, Value::Bool(_)) => Ok(()),
            (Kind::Int, Value::Int(number)) => {
                if self.min.is_some_and(|min| *number < min) || self.max.is_some_and(|max| *number > max) {
                    return Err(format!("{number} is out of range"));
                }
                Ok(())
            }
            (Kind::Enum, Value::Str(text)) => self.check_member(text),
            (Kind::String, Value::Str(text)) => {
                check_length(text)?;
                self.check_format(text)
            }
            (Kind::StringList, Value::List(items)) => items.iter().try_for_each(|item| {
                check_length(item)?;
                if self.values.is_empty() { Ok(()) } else { self.check_member(item) }
            }),
            _ => Err("the value has the wrong type".to_owned()),
        }
    }

    /// Turns a value read from policy into a value of this setting.
    ///
    /// # Errors
    /// Returns the reason when the value does not fit this setting.
    pub fn coerce(&self, raw: &RawValue) -> Result<Value, String> {
        let value = match raw {
            RawValue::Bool(value) => Value::Bool(*value),
            RawValue::Int(value) => Value::Int(*value),
            RawValue::Dword(value @ (0 | 1)) if self.kind == Kind::Bool => Value::Bool(*value == 1),
            RawValue::Dword(value) => Value::Int(i64::from(*value)),
            RawValue::Str(value) => Value::Str(value.clone()),
            RawValue::List(value) => Value::List(value.clone()),
            RawValue::Invalid(reason) => return Err(reason.clone()),
        };
        self.check(&value)?;
        Ok(value)
    }

    /// Whether the setting exists on a platform.
    #[must_use]
    pub fn supports(&self, platform: Platform) -> bool {
        self.platforms.contains(&platform)
    }

    /// The key as an identifier without dots, used in the ADMX and ADML files.
    #[must_use]
    pub fn id(&self) -> String {
        self.key.replace('.', "_")
    }

    fn check_member(&self, text: &str) -> Result<(), String> {
        if self.values.iter().any(|allowed| allowed == text) {
            return Ok(());
        }
        Err(format!("\"{text}\" is not one of: {}", self.values.join(", ")))
    }

    fn check_format(&self, text: &str) -> Result<(), String> {
        if text.is_empty() {
            return Ok(());
        }
        let (fits, wanted) = match self.format {
            None => (true, ""),
            Some(Format::HexColor) => (
                text.strip_prefix('#')
                    .is_some_and(|hex| hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit())),
                "a colour like #RRGGBB",
            ),
            Some(Format::HttpsUrl) => (
                text.strip_prefix("https://").is_some_and(|rest| {
                    !rest.is_empty() && !rest.chars().any(|c| c.is_whitespace() || c.is_control())
                }),
                "an https:// address",
            ),
            Some(Format::Sha256) => (
                text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit()),
                "a SHA-256 of 64 hexadecimal characters",
            ),
        };
        if fits { Ok(()) } else { Err(format!("\"{text}\" is not {wanted}")) }
    }
}

fn check_length(text: &str) -> Result<(), String> {
    if text.chars().count() > MAX_TEXT {
        return Err(format!("the text is longer than {MAX_TEXT} characters"));
    }
    Ok(())
}

/// Why a schema was refused.
#[derive(Debug, thiserror::Error)]
pub enum SchemaError {
    #[error("the policy schema is not valid: {0}")]
    Parse(#[from] toml::de::Error),
    #[error("{key} is there twice")]
    Duplicate { key: String },
    #[error("{key} has a bad default: {reason}")]
    Default { key: String, reason: String },
    #[error("{key} has a bad example: {reason}")]
    Example { key: String, reason: String },
    #[error("{key} needs {needs}, which isn't a setting")]
    Needs { key: String, needs: String },
}

/// Every setting, in the order of the schema file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Schema {
    settings: Vec<Setting>,
    /// Where each key is in `settings`, so looking one up doesn't read them all.
    by_key: HashMap<String, usize>,
}

impl Schema {
    /// Parses a schema file.
    ///
    /// # Errors
    /// Fails on bad TOML, a key used twice or a default its own setting refuses.
    pub fn parse(text: &str) -> Result<Self, SchemaError> {
        #[derive(Deserialize)]
        struct File {
            setting: Vec<Setting>,
        }
        let File { setting: settings } = toml::from_str(text)?;
        let mut ids = HashSet::new();
        for setting in &settings {
            if !ids.insert(setting.id()) {
                return Err(SchemaError::Duplicate { key: setting.key.clone() });
            }
            setting
                .check(&setting.default)
                .map_err(|reason| SchemaError::Default { key: setting.key.clone(), reason })?;
            // An example teaches the syntax, so it must be one the policy would take.
            if let Some(example) = &setting.example {
                setting
                    .check(example)
                    .map_err(|reason| SchemaError::Example { key: setting.key.clone(), reason })?;
            }
        }
        let mut by_key = HashMap::new();
        for (at, setting) in settings.iter().enumerate() {
            by_key.entry(setting.key.clone()).or_insert(at);
        }
        for setting in &settings {
            if let Some(needs) = setting.needs.as_ref().filter(|n| !by_key.contains_key(n.as_str())) {
                return Err(SchemaError::Needs { key: setting.key.clone(), needs: needs.clone() });
            }
        }
        Ok(Self { settings, by_key })
    }

    /// The schema built into this program. A test proves that it parses.
    #[must_use]
    pub fn embedded() -> &'static Self {
        static SCHEMA: OnceLock<Schema> = OnceLock::new();
        SCHEMA.get_or_init(|| {
            // The text is compiled in and `embedded_schema_parses_and_is_large_enough` parses it, so this
            // cannot fail in a build that passed its tests. An empty schema instead would silently drop
            // every policy, AI limits included: stopping is the safe failure.
            #[allow(clippy::expect_used)]
            Self::parse(include_str!("../../../policy/schema.toml"))
                .expect("the built-in policy schema parses")
        })
    }

    #[must_use]
    pub fn settings(&self) -> &[Setting] {
        &self.settings
    }

    #[must_use]
    pub fn setting(&self, key: &str) -> Option<&Setting> {
        self.by_key.get(key).and_then(|at| self.settings.get(*at))
    }
}
