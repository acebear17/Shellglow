// SPDX-License-Identifier: GPL-3.0-only
//! The Lua API described as data: what an editor needs for completion, hover and signature help, and the one
//! source of `api/shellglow-api.json`, `api/editor-catalog.json`, `types/shellglow.lua` and
//! `docs/scripting/api.md`. Tests check that it names exactly what the VM installs, and that the committed
//! files are what this module writes.
//!
//! Regenerate them with `SHELLGLOW_WRITE_API=1 cargo test -p shellglow-script --test documentation`.

use crate::lexer::{Token, tokens};
use crate::metadata::{API_VERSION, Diagnostic, ScriptMeta};
use crate::parameters::ParamKind;
use crate::permissions::{Capability, CapabilityInfo};
use serde::Serialize;
use serde_json::json;
use std::collections::HashSet;
use std::fmt::Write;
use std::sync::LazyLock;

/// A parameter, a returned value or a field.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Item {
    pub name: String,
    /// In LuaLS notation: `string`, `Host[]`, `string|Host`.
    #[serde(rename = "type")]
    pub kind: String,
    pub optional: bool,
    pub description: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Function {
    /// `shellglow.hosts.list`, or `Session:execute` for a method.
    pub name: String,
    /// `shellglow.hosts`, or `Session`.
    pub namespace: String,
    pub method: bool,
    pub description: String,
    pub params: Vec<Item>,
    pub returns: Vec<Item>,
    /// Any one of these is needed; nothing is when empty.
    pub permissions: Vec<String>,
    pub example: String,
    pub since: u32,
    /// What to use instead, once it is deprecated.
    pub deprecated: Option<String>,
}

impl Function {
    /// `shellglow.hosts.find(filter?)`.
    pub fn signature(&self) -> String {
        let mark = |p: &Item| format!("{}{}", p.name, if p.optional { "?" } else { "" });
        format!("{}({})", self.name, self.params.iter().map(mark).collect::<Vec<_>>().join(", "))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Class {
    pub name: String,
    pub description: String,
    pub fields: Vec<Item>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Api {
    pub api_version: u32,
    pub functions: Vec<Function>,
    pub classes: Vec<Class>,
    /// Values in the `shellglow` table that aren't functions.
    pub values: Vec<Item>,
    pub capabilities: Vec<CapabilityInfo>,
    /// `-- @key` lines of the header.
    pub metadata: Vec<Item>,
    pub parameter_types: Vec<String>,
    pub error_codes: Vec<String>,
}

/// The table this is all read from; its format is at the top of the file.
const SOURCE: &str = include_str!("api.txt");

/// `name?:type=description; ...`
fn items(text: &str) -> Vec<Item> {
    text.split("; ")
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(|t| {
            let (head, description) = t.split_once('=').unwrap_or((t, ""));
            let (name, kind) = head.split_once(':').unwrap_or((head, "any"));
            Item {
                name: name.trim_end_matches('?').into(),
                kind: kind.into(),
                optional: name.ends_with('?'),
                description: description.into(),
            }
        })
        .collect()
}

fn read() -> Api {
    let mut api = Api {
        api_version: API_VERSION,
        functions: Vec::new(),
        classes: Vec::new(),
        values: Vec::new(),
        capabilities: Capability::ALL.into_iter().map(CapabilityInfo::from).collect(),
        metadata: Vec::new(),
        parameter_types: ParamKind::ALL.iter().map(|k| k.name().to_string()).collect(),
        error_codes: Vec::new(),
    };
    for block in SOURCE.replace("\r\n", "\n").split("\n\n") {
        let mut lines = block.lines().filter(|l| !l.starts_with('#'));
        let Some((kind, name)) = lines.next().and_then(|l| l.split_once(' ')) else { continue };
        let (mut description, mut example) = (String::new(), String::new());
        let (mut params, mut returns, mut fields, mut permissions) = (vec![], vec![], vec![], vec![]);
        for l in lines {
            let (key, value) = l.split_once(' ').unwrap_or((l, ""));
            match key {
                "in" => params.extend(items(value)),
                "out" => returns.extend(items(value)),
                "field" => fields.extend(items(value)),
                "err" => returns.push(Item {
                    name: "err".into(),
                    kind: "ScriptError".into(),
                    optional: true,
                    description: "why it failed, when the first value is nil".into(),
                }),
                "needs" => permissions.extend(value.split(' ').map(str::to_string)),
                "eg" => example = value.into(),
                _ => description = l.into(),
            }
        }
        match kind {
            "fn" => api.functions.push(Function {
                name: name.into(),
                namespace: name.rsplit_once([':', '.']).map_or("", |(n, _)| n).into(),
                method: name.contains(':'),
                description,
                params,
                returns,
                permissions,
                example,
                since: 1,
                deprecated: None,
            }),
            "class" => api.classes.push(Class { name: name.into(), description, fields }),
            "list" if name == "values" => api.values = fields,
            "list" if name == "metadata" => api.metadata = fields,
            "list" => api.error_codes = fields.into_iter().map(|f| f.name).collect(),
            _ => {}
        }
    }
    api
}

static API: LazyLock<Api> = LazyLock::new(read);

/// The whole API.
pub fn api() -> &'static Api {
    &API
}

/// One function by name, for hover and signature help.
pub fn function(name: &str) -> Option<&'static Function> {
    API.functions.iter().find(|f| f.name == name)
}

/// What can follow what was typed (`shellglow.ho`, `shellglow.hosts.`, `Session:`).
pub fn completions(prefix: &str) -> Vec<&'static Function> {
    API.functions.iter().filter(|f| f.name.starts_with(prefix)).collect()
}

/// Calls in a script whose permission its header doesn't ask for. Found in the code, outside comments and text;
/// a call made in an unusual way is missed, and the broker checks the call itself either way.
pub(crate) fn undeclared(source: &str, meta: &ScriptMeta) -> Vec<Diagnostic> {
    let asked = meta.requested();
    let mut out: Vec<Diagnostic> = Vec::new();
    let mut warned: HashSet<&str> = HashSet::new();
    // The name being read, such as `shellglow.hosts.list` or `s:execute`, and the line it ends on.
    let (mut name, mut line) = (String::new(), 0);
    for (at, token) in tokens(source) {
        match token {
            Token::Name(n) => {
                if !name.ends_with(['.', ':']) {
                    name.clear();
                }
                name.push_str(n);
                line = at;
                continue;
            }
            Token::Sign(c @ ('.' | ':')) if !name.is_empty() && !name.ends_with(['.', ':']) => {
                name.push(c);
                continue;
            }
            // `f(x)`, `f "x"` and `f { x }` are calls.
            Token::Sign('(' | '{') | Token::Text(_) => {}
            Token::Sign(_) => name.clear(),
        }
        // A method's name alone says little (`x:list`), except for this one.
        let called = if name.ends_with(":execute") { "Session:execute" } else { name.as_str() };
        let f = API.functions.iter().find(|f| f.name == called && !f.permissions.is_empty());
        if let Some(f) = f.filter(|f| !f.method || called == "Session:execute") {
            let held = f.permissions.iter().any(|p| asked.iter().any(|a| a.name() == p));
            if !held && warned.insert(&f.name) {
                let message = format!("{} needs '-- @permission {}'", f.name, f.permissions.join("' or '"));
                out.push(Diagnostic::warning(line, "permission", message));
            }
        }
        name.clear();
    }
    out
}

/// `api/shellglow-api.json`.
pub fn json() -> String {
    serde_json::to_string_pretty(api()).unwrap_or_default() + "\n"
}

/// `api/editor-catalog.json`: the API in the catalogue format the built-in editor reads (format 1, described in
/// `crates/shellglow-editor/docs/lua-api-catalog.md`), so the editor needs no code of ours to complete it.
pub fn editor_catalog() -> String {
    let a = api();
    let optional = |i: &Item| format!("{}{}", i.kind, if i.optional { "?" } else { "" });
    let described = |i: &Item| json!({ "name": i.name, "type": optional(i), "doc": i.description });
    let function = |f: &Function| {
        let mut doc = f.description.clone();
        if !f.permissions.is_empty() {
            let _ = write!(doc, "\n\nNeeds `{}`.", f.permissions.join("` or `"));
        }
        let _ = write!(doc, "\n\n```lua\n{}\n```", f.example);
        json!({
            "name": f.name.rsplit([':', '.']).next(),
            "doc": doc,
            "params": f.params.iter().map(|p| {
                json!({ "name": p.name, "type": p.kind, "doc": p.description, "optional": p.optional })
            }).collect::<Vec<_>>(),
            "returns": f.returns.iter().map(|r| {
                json!({ "type": optional(r), "doc": format!("`{}`: {}", r.name, r.description) })
            }).collect::<Vec<_>>(),
            "deprecated": f.deprecated,
        })
    };
    let of =
        |space: &str| a.functions.iter().filter(|f| f.namespace == space).map(function).collect::<Vec<_>>();
    let types: Vec<_> = a
        .classes
        .iter()
        .map(|c| {
            json!({
                "name": c.name,
                "doc": c.description,
                "fields": c.fields.iter().map(described).collect::<Vec<_>>(),
                "methods": of(&c.name),
            })
        })
        .collect();
    let mut spaces = vec!["shellglow"];
    for f in a.functions.iter().filter(|f| !f.method) {
        if !spaces.contains(&f.namespace.as_str()) {
            spaces.push(&f.namespace);
        }
    }
    let modules: Vec<_> = spaces
        .into_iter()
        .map(|space| match space {
            "shellglow" => json!({
                "name": space,
                "doc": "The Shellglow API.",
                "functions": of(space),
                "constants": a.values.iter().map(described).collect::<Vec<_>>(),
                "types": types,
            }),
            _ => json!({ "name": space, "functions": of(space) }),
        })
        .collect();
    let catalog = json!({
        "format": 1,
        "language": "lua",
        "name": "Shellglow API",
        "version": a.api_version.to_string(),
        "modules": modules,
    });
    serde_json::to_string_pretty(&catalog).unwrap_or_default() + "\n"
}

/// `docs/scripting/api.md`: the reference people read.
pub fn markdown() -> String {
    let a = api();
    let mut o = String::from(
        "<!-- SPDX-License-Identifier: GPL-3.0-only -->\n# Lua API reference\n\n\
         Written by `shellglow-script` from `crates/shellglow-script/src/api.txt`; don't edit it here. \
         [Writing scripts](README.md) explains the ideas behind it.\n",
    );
    let one = |o: &mut String, i: &Item| {
        let mark = if i.optional { ", optional" } else { "" };
        let _ = writeln!(o, "- `{}` (`{}`{mark}): {}", i.name, i.kind, i.description);
    };
    let list = |o: &mut String, title: &str, all: &[Item]| {
        if !all.is_empty() {
            let _ = writeln!(o, "\n{title}\n");
            all.iter().for_each(|i| one(o, i));
        }
    };
    let _ = writeln!(
        o,
        "\nAPI version {}. Every time span is in seconds, unless its name ends in `_ms`.",
        a.api_version
    );
    list(&mut o, "## Values", &a.values);
    let mut space = "";
    for f in &a.functions {
        if f.namespace != space {
            space = &f.namespace;
            let _ = writeln!(o, "\n## `{space}`");
        }
        let _ = writeln!(o, "\n### `{}`\n\n{}", f.signature(), f.description);
        if !f.permissions.is_empty() {
            let _ = writeln!(o, "\nPermission: `{}`.", f.permissions.join("` or `"));
        }
        list(&mut o, "Parameters:", &f.params);
        list(&mut o, "Returns:", &f.returns);
        let _ = writeln!(o, "\n```lua\n{}\n```", f.example);
    }
    let _ = writeln!(o, "\n## Types");
    for c in &a.classes {
        let _ = writeln!(o, "\n### `{}`\n\n{}", c.name, c.description);
        list(&mut o, "Fields:", &c.fields);
    }
    let _ = writeln!(o, "\n## Permissions\n\n| Name | Authority | Lets a script |\n|---|---|---|");
    for c in Capability::ALL {
        let _ = writeln!(o, "| `{c}` | {:?} | {} |", c.authority(), c.description());
    }
    let _ = writeln!(o, "\n## Error codes\n\n`{}`", a.error_codes.join("`, `"));
    o
}

/// A type with the API's own class names prefixed, so they don't clash with a script's.
fn typed(kind: &str) -> String {
    let (mut out, mut word) = (String::new(), String::new());
    for c in kind.chars().map(Some).chain([None]) {
        match c {
            Some(c) if c.is_alphanumeric() || c == '_' => word.push(c),
            other => {
                if API.classes.iter().any(|x| x.name == word) {
                    out.push_str("shellglow.");
                }
                out.push_str(&std::mem::take(&mut word));
                out.extend(other);
            }
        }
    }
    out
}

/// `types/shellglow.lua`: LuaLS annotations, so any editor with the Lua language server completes the API.
pub fn annotations() -> String {
    let a = api();
    let q = |i: &Item| if i.optional { "?" } else { "" };
    let mut o = String::from(
        "---@meta shellglow\n-- Written by shellglow-script (src/documentation.rs); don't edit it here.\n-- Type information only: this file is never run.\n",
    );
    // Writing to a String can't fail.
    let _ = writeln!(o, "-- Shellglow Lua API {}\n", a.api_version);
    for c in &a.classes {
        let _ = writeln!(o, "---{}\n---@class shellglow.{}", c.description, c.name);
        for f in &c.fields {
            let _ = writeln!(o, "---@field {}{} {} {}", f.name, q(f), typed(&f.kind), f.description);
        }
        let _ = writeln!(o, "local {} = {{}}\n", c.name);
    }
    let _ = writeln!(o, "---The Shellglow API.\n---@class shellglow");
    for v in &a.values {
        let _ = writeln!(o, "---@field {} {} {}", v.name, typed(&v.kind), v.description);
    }
    let _ = writeln!(o, "shellglow = {{}}\n");
    let mut spaces: Vec<&str> = Vec::new();
    for f in a.functions.iter().filter(|f| !f.method && f.namespace != "shellglow") {
        if !spaces.contains(&f.namespace.as_str()) {
            spaces.push(&f.namespace);
            let _ = writeln!(o, "{} = {{}}", f.namespace);
        }
    }
    for f in &a.functions {
        let _ = writeln!(o, "\n---{}", f.description);
        if !f.permissions.is_empty() {
            let _ = writeln!(o, "---\n---Needs `{}`.", f.permissions.join("` or `"));
        }
        let _ = writeln!(o, "---\n---```lua\n---{}\n---```", f.example);
        if let Some(d) = &f.deprecated {
            let _ = writeln!(o, "---@deprecated {d}");
        }
        for p in &f.params {
            let _ = writeln!(o, "---@param {}{} {} {}", p.name, q(p), typed(&p.kind), p.description);
        }
        for r in &f.returns {
            let _ = writeln!(o, "---@return {}{} {} # {}", typed(&r.kind), q(r), r.name, r.description);
        }
        let params: Vec<&str> = f.params.iter().map(|p| p.name.as_str()).collect();
        let _ = writeln!(o, "function {}({}) end", f.name, params.join(", "));
    }
    let _ = writeln!(o, "\nreturn shellglow");
    o
}
