// SPDX-License-Identifier: GPL-3.0-only
//! Which value of a setting applies, and who decided it.

use std::collections::{BTreeMap, HashSet};
use std::path::{Component, Path};

use crate::schema::{Platform, Schema, Setting, Tighten, Value};
use crate::source::{Layer, RawValue, Source};

/// Who decided the value of a setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    MachineManaged,
    UserManaged,
    MachineRecommended,
    UserRecommended,
    User,
    Default,
}

impl From<Layer> for Origin {
    fn from(layer: Layer) -> Self {
        match layer {
            Layer::MachineManaged => Self::MachineManaged,
            Layer::UserManaged => Self::UserManaged,
            Layer::MachineRecommended => Self::MachineRecommended,
            Layer::UserRecommended => Self::UserRecommended,
        }
    }
}

/// The value of a setting that applies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    pub value: Value,
    pub origin: Origin,
    /// Whether the user's choice cannot change the value.
    pub locked: bool,
}

impl Resolved {
    /// The value of a yes/no setting; false for any other.
    #[must_use]
    pub fn as_bool(&self) -> bool {
        self.value.as_bool().unwrap_or_default()
    }

    /// The value of a number setting; 0 for any other.
    #[must_use]
    pub fn as_int(&self) -> i64 {
        self.value.as_int().unwrap_or_default()
    }

    /// The value of a text or enum setting; empty for any other.
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.value.as_str().unwrap_or_default()
    }

    /// The value of a list setting; empty for any other.
    #[must_use]
    pub fn as_list(&self) -> &[String] {
        self.value.as_list().unwrap_or_default()
    }
}

/// A policy value that was ignored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub layer: Layer,
    pub key: String,
    pub reason: String,
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?} policy {} was ignored: {}", self.layer, self.key, self.reason)
    }
}

/// Whether a policy value applies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// It applies (a limit applies together with every other limit on the same setting).
    InEffect,
    /// A stronger source sets the same setting, and its value is the one used.
    Overridden(Layer),
    /// It doesn't fit the setting, or there is no such setting: why.
    Ignored(String),
}

/// One value a policy source set, as About → Policies lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub layer: Layer,
    pub key: String,
    /// The value, when it could be read.
    pub value: Option<Value>,
    pub status: Status,
}

/// The policy in force.
#[derive(Debug, Clone, Default)]
pub struct Policy {
    layers: BTreeMap<Layer, BTreeMap<String, Value>>,
    problems: Vec<Problem>,
}

impl Policy {
    /// Reads every layer. Values that do not fit the schema are ignored and kept as problems.
    #[must_use]
    pub fn load(source: &dyn Source) -> Self {
        let mut policy = Self::default();
        for layer in Layer::ALL {
            let values = policy.layers.entry(layer).or_default();
            for (key, raw) in source.read(layer) {
                let checked = match (Schema::embedded().setting(&key), &raw) {
                    (Some(setting), raw) => allowed(setting, layer).and_then(|()| setting.coerce(raw)),
                    (None, RawValue::Invalid(reason)) => Err(reason.clone()),
                    (None, _) => Err("there is no such setting".to_owned()),
                };
                match checked {
                    Ok(value) => {
                        values.insert(key, value);
                    }
                    Err(reason) => policy.problems.push(Problem { layer, key, reason }),
                }
            }
        }
        policy
    }

    /// What was ignored while loading.
    #[must_use]
    pub fn problems(&self) -> &[Problem] {
        &self.problems
    }

    /// Whether any source sets anything, even a value that was ignored: then the organisation manages this copy.
    #[must_use]
    pub fn present(&self) -> bool {
        !self.problems.is_empty() || self.layers.values().any(|values| !values.is_empty())
    }

    /// Every value set, strongest source first and by key within it, with whether it applies.
    #[must_use]
    pub fn entries(&self) -> Vec<Entry> {
        let mut all = Vec::new();
        for layer in Layer::ALL {
            for (key, value) in self.layers.get(&layer).into_iter().flatten() {
                let tightens = Schema::embedded().setting(key).is_some_and(|s| s.tighten != Tighten::None);
                // A limit only ever narrows, so every source's applies; otherwise the strongest one decides.
                let stronger = Layer::ALL
                    .into_iter()
                    .take_while(|other| *other != layer)
                    .find(|other| self.layers.get(other).is_some_and(|values| values.contains_key(key)));
                let status = match stronger {
                    Some(other) if !tightens => Status::Overridden(other),
                    _ => Status::InEffect,
                };
                all.push(Entry { layer, key: key.clone(), value: Some(value.clone()), status });
            }
            for problem in self.problems.iter().filter(|p| p.layer == layer) {
                all.push(Entry {
                    layer,
                    key: problem.key.clone(),
                    value: None,
                    status: Status::Ignored(problem.reason.clone()),
                });
            }
        }
        all
    }

    /// Which value applies, given the user's own choice (`None` when they made none).
    /// An unknown key is off.
    #[must_use]
    pub fn resolve(&self, key: &str, user: Option<&Value>) -> Resolved {
        let Some(setting) = Schema::embedded().setting(key) else {
            return Resolved { value: Value::Bool(false), origin: Origin::Default, locked: false };
        };
        let (base, origin) = match user {
            None => (setting.default.clone(), Origin::Default),
            Some(value) if setting.check(value).is_ok() => (value.clone(), Origin::User),
            // A broken AI choice must not fall back to a wider default.
            Some(_) if setting.tighten != Tighten::None => (strictest(setting), Origin::Default),
            Some(_) => (setting.default.clone(), Origin::Default),
        };
        let set: Vec<(Layer, &Value)> = Layer::ALL
            .into_iter()
            .filter_map(|layer| Some((layer, self.layers.get(&layer)?.get(key)?)))
            .collect();
        if setting.tighten != Tighten::None {
            return tightened(setting, base, origin, &set);
        }
        match set.first() {
            Some((layer, value)) => {
                Resolved { value: (*value).clone(), origin: (*layer).into(), locked: true }
            }
            None => Resolved { value: base, origin, locked: false },
        }
    }

    /// Every setting with the value that applies, given the user's own choices.
    #[must_use]
    pub fn effective(&self, user: &BTreeMap<String, Value>) -> BTreeMap<String, Resolved> {
        Schema::embedded()
            .settings()
            .iter()
            .map(|setting| (setting.key.clone(), self.resolve(&setting.key, user.get(&setting.key))))
            .collect()
    }
}

fn allowed(setting: &Setting, layer: Layer) -> Result<(), String> {
    if !setting.supports(Platform::current()) {
        return Err("the setting does not exist on this platform".to_owned());
    }
    match layer.is_managed() {
        true if !setting.enforced => Err("the setting cannot be enforced".to_owned()),
        false if !setting.recommended => Err("the setting cannot be recommended".to_owned()),
        _ => Ok(()),
    }
}

/// Applies every layer to the base. Each can only make the value stricter.
fn tightened(setting: &Setting, base: Value, origin: Origin, set: &[(Layer, &Value)]) -> Resolved {
    let value = set.iter().fold(base.clone(), |value, (_, limit)| stricter(setting, &value, limit));
    let locked = set
        .iter()
        .map(|(_, limit)| (*limit).clone())
        .reduce(|one, other| stricter(setting, &one, &other))
        .is_some_and(|limit| {
            // A list that only grows has no strictest form, so the user can always add to it.
            let endless = setting.tighten == Tighten::Higher && limit.as_list().is_some();
            !endless && limit == strictest(setting)
        });
    let alone = |limit: &Value| stricter(setting, &base, limit);
    let decided = set
        .iter()
        .find(|(_, limit)| alone(limit) == value)
        .or_else(|| set.iter().find(|(_, limit)| alone(limit) != base))
        .map_or(origin, |(layer, _)| (*layer).into());
    let origin = if value == base { origin } else { decided };
    Resolved { value, origin, locked }
}

/// The stricter of two values of a setting.
pub(crate) fn stricter(setting: &Setting, value: &Value, limit: &Value) -> Value {
    let lower = setting.tighten == Tighten::Lower;
    match (setting.tighten, value, limit) {
        (Tighten::OnlyFalse, Value::Bool(a), Value::Bool(b)) => Value::Bool(*a && *b),
        (Tighten::OnlyTrue, Value::Bool(a), Value::Bool(b)) => Value::Bool(*a || *b),
        (_, Value::Int(a), Value::Int(b)) => Value::Int(if lower { *a.min(b) } else { *a.max(b) }),
        (_, Value::Str(a), Value::Str(b)) => {
            let rank = |text: &String| setting.values.iter().position(|allowed| allowed == text);
            let keep = if lower { rank(a) <= rank(b) } else { rank(a) >= rank(b) };
            Value::Str(if keep { a.clone() } else { b.clone() })
        }
        // A folder allows what is inside it, so two lists share whatever is inside both.
        (_, Value::List(a), Value::List(b)) if lower && setting.key == "ai_access.local_folders" => {
            Value::List(shared_folders(a, b))
        }
        (_, Value::List(a), Value::List(b)) => Value::List(combine(a, b, lower)),
        _ => value.clone(),
    }
}

/// What both lists allow (`intersect`), or the entries of either; without repeats.
fn combine(a: &[String], b: &[String], intersect: bool) -> Vec<String> {
    let mut seen = HashSet::new();
    let literals = |list: &[String]| list.iter().cloned().collect::<HashSet<_>>();
    let (a_names, b_names) = (literals(a), literals(b));
    let patterns = |list: &[String]| list.iter().filter(|s| s.contains('*')).cloned().collect::<Vec<_>>();
    let (a_patterns, b_patterns) = (patterns(a), patterns(b));
    let covered = |item: &String, names: &HashSet<String>, patterns: &[String]| {
        names.contains(item) || patterns.iter().any(|pattern| covers(pattern, item))
    };
    let from_a = a.iter().filter(|item| !intersect || covered(item, &b_names, &b_patterns));
    let from_b = b.iter().filter(|item| !intersect || covered(item, &a_names, &a_patterns));
    from_a.chain(from_b).filter(|item| seen.insert(item.as_str())).cloned().collect()
}

/// Each folder of either list that is, or is inside, a folder of the other; without repeats.
fn shared_folders(a: &[String], b: &[String]) -> Vec<String> {
    // `..` could lead out of the folder it seems to be in, so such a path is inside only itself.
    let within = |inner: &String, outer: &String| {
        let (inner, outer) = (Path::new(inner), Path::new(outer));
        inner == outer || (inner.starts_with(outer) && !inner.components().any(|c| c == Component::ParentDir))
    };
    let mut seen = HashSet::new();
    let inside = |one: &[String], other: &[String]| {
        one.iter().filter(|x| other.iter().any(|y| within(x, y))).cloned().collect::<Vec<_>>()
    };
    inside(a, b).into_iter().chain(inside(b, a)).filter(|f| seen.insert(f.clone())).collect()
}

/// The strictest value a tightened setting can have.
fn strictest(setting: &Setting) -> Value {
    let lower = setting.tighten == Tighten::Lower;
    match (setting.tighten, &setting.default) {
        (Tighten::OnlyFalse, Value::Bool(_)) => Value::Bool(false),
        (Tighten::OnlyTrue, Value::Bool(_)) => Value::Bool(true),
        (_, Value::Int(default)) => {
            Value::Int(if lower { setting.min } else { setting.max }.unwrap_or(*default))
        }
        (_, Value::Str(default)) => {
            let edge = if lower { setting.values.first() } else { setting.values.last() };
            Value::Str(edge.unwrap_or(default).clone())
        }
        (Tighten::Lower, Value::List(_)) => Value::List(Vec::new()),
        (_, default) => default.clone(),
    }
}

/// Whether `pattern` matches everything `item` stands for. `*` matches any text.
///
/// A `*` in `item` can only be matched by a `*` in `pattern`, so a pattern is kept only when the
/// other side allows all of it.
fn covers(pattern: &str, item: &str) -> bool {
    let mut parts: Vec<&str> = pattern.split('*').collect();
    let last = parts.pop().unwrap_or_default();
    let mut parts = parts.into_iter();
    let Some(first) = parts.next() else { return item == last };
    let Some(mut rest) = item.strip_prefix(first) else { return false };
    for part in parts {
        let Some((_, after)) = rest.split_once(part) else { return false };
        rest = after;
    }
    rest.ends_with(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_limits_keep_what_is_inside_both() {
        let list = |items: &[&str]| items.iter().map(|s| (*s).to_string()).collect::<Vec<_>>();
        let shared = |a: &[&str], b: &[&str]| shared_folders(&list(a), &list(b));
        assert_eq!(shared(&["/srv"], &["/srv/team"]), ["/srv/team"]);
        assert_eq!(shared(&["/srv/team", "/home/a"], &["/srv", "/tmp"]), ["/srv/team"]);
        assert_eq!(shared(&["/srv"], &["/srv"]), ["/srv"]);
        assert!(shared(&["/srv/team"], &["/srv/teams"]).is_empty());
        assert!(shared(&["/srv"], &["/srv/../etc"]).is_empty());
    }

    #[test]
    fn large_literal_intersections_preserve_order_and_remove_duplicates() {
        let a: Vec<_> = (0..20_000).map(|i| format!("host-{i}")).collect();
        let mut b: Vec<_> = (10_000..30_000).rev().map(|i| format!("host-{i}")).collect();
        b.push("host-10000".into());
        let expected: Vec<_> = (10_000..20_000).map(|i| format!("host-{i}")).collect();
        assert_eq!(combine(&a, &b, true), expected);
        assert_eq!(combine(&["web-*".into()], &["web-1".into(), "db-1".into()], true), ["web-1"]);
    }

    #[test]
    fn patterns_cover_names_and_narrower_patterns() {
        for (pattern, item) in
            [("*", "anything"), ("a*c", "abc"), ("a*c", "a*b*c"), ("web-*", "web-*"), ("a", "a"), ("", "")]
        {
            assert!(covers(pattern, item), "{pattern} {item}");
        }
        for (pattern, item) in [("a", "ab"), ("web-1", "web-*"), ("ab*ba", "aba"), ("a*", "*a"), ("", "a")] {
            assert!(!covers(pattern, item), "{pattern} {item}");
        }
    }

    #[test]
    fn only_true_and_higher_tighten_upwards() {
        let schema = Schema::parse(
            "[[setting]]\nkey='a.b'\ntype='bool'\ndefault=false\ntighten='only_true'\ncategory='c'\ntitle='t'\ndescription='d'\nplatforms=['linux']\n\
             [[setting]]\nkey='a.c'\ntype='int'\ndefault=1\nmax=9\ntighten='higher'\ncategory='c'\ntitle='t'\ndescription='d'\nplatforms=['linux']\n",
        )
        .unwrap();
        let flag = schema.setting("a.b").unwrap();
        assert_eq!(stricter(flag, &Value::Bool(false), &Value::Bool(true)), Value::Bool(true));
        assert_eq!(stricter(flag, &Value::Bool(true), &Value::Bool(false)), Value::Bool(true));
        let number = schema.setting("a.c").unwrap();
        assert_eq!(stricter(number, &Value::Int(2), &Value::Int(5)), Value::Int(5));
        assert_eq!(stricter(number, &Value::Int(7), &Value::Int(5)), Value::Int(7));
        assert_eq!(strictest(number), Value::Int(9));
    }

    #[test]
    fn a_setting_for_another_platform_is_refused() {
        let mut setting = Schema::embedded().setting("ui.theme").unwrap().clone();
        setting.platforms.retain(|platform| *platform != Platform::current());
        assert!(allowed(&setting, Layer::MachineManaged).is_err());
    }

    #[test]
    fn a_setting_that_cannot_be_enforced_is_refused() {
        let mut setting = Schema::embedded().setting("ui.theme").unwrap().clone();
        setting.enforced = false;
        assert!(allowed(&setting, Layer::UserManaged).is_err());
        assert!(allowed(&setting, Layer::UserRecommended).is_ok());
    }
}
