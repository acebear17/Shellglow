// SPDX-License-Identifier: GPL-3.0-only
//! The files administrators use, made from the schema. The same schema always gives the same text.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde_json::{Value as Json, json};

use crate::schema::{Format, Kind, MAX_TEXT, Schema, Setting, Tighten, Value};

/// The registry key of managed policy, below HKLM and HKCU.
pub(crate) const MANAGED_KEY: &str = r"SOFTWARE\Policies\Shellglow";
/// The registry key of recommended policy, below HKLM and HKCU.
pub(crate) const RECOMMENDED_KEY: &str = r"SOFTWARE\Policies\Shellglow\Recommended";

const XML: &str = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
    <!-- SPDX-License-Identifier: GPL-3.0-only -->\n\
    <!-- Generated from policy/schema.toml by shellglow-policy-gen. Do not edit. -->\n";
const NAMESPACES: &str = "xmlns:xsd=\"http://www.w3.org/2001/XMLSchema\" \
    xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" revision=\"1.0\" schemaVersion=\"1.0\" \
    xmlns=\"http://schemas.microsoft.com/GroupPolicy/2006/07/PolicyDefinitions\"";

/// Every generated file: its path below the repository, and its text.
#[must_use]
pub fn all(schema: &Schema) -> [(&'static str, String); 5] {
    [
        ("policy/shellglow.admx", admx(schema)),
        ("policy/en-US/shellglow.adml", adml(schema)),
        ("policy/shellglow-policy.schema.json", json_schema(schema)),
        ("docs/policy-reference.md", reference(schema)),
        ("crates/shellglow-ui/ui/setting-words.slint", setting_words(schema)),
    ]
}

/// The words the settings screen shows (categories, titles, descriptions and choices), each marked for
/// translation, so a schema change reaches the translators: `SettingWords.say(text)` gives the person's language.
#[must_use]
pub fn setting_words(schema: &Schema) -> String {
    let mut seen = std::collections::BTreeSet::new();
    let mut out = String::from(
        "// SPDX-License-Identifier: GPL-3.0-only\n\
         // Generated from policy/schema.toml by shellglow-policy-gen. Do not edit.\n\
         // The settings screen's words in the person's language; anything else comes back as it is.\n\n\
         export global SettingWords {\n    pure public function say(text: string) -> string {\n",
    );
    let quoted = |t: &str| t.replace('\\', "\\\\").replace('"', "\\\"");
    for s in schema.settings().iter().filter(|s| s.show) {
        for text in [&s.category, &s.title, &s.description].into_iter().chain(&s.labels) {
            if text.is_empty() || !seen.insert(text.clone()) {
                continue;
            }
            let plain = quoted(text);
            let tr = plain.replace('{', "{{").replace('}', "}}");
            let _ = writeln!(out, "        if (text == \"{plain}\") {{ return @tr(\"{tr}\"); }}");
        }
    }
    out.push_str("        text\n    }\n}\n");
    out
}

/// The two forms a policy can take.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Form {
    Managed,
    Recommended,
}

impl Form {
    const ALL: [Self; 2] = [Self::Managed, Self::Recommended];

    const fn suffix(self) -> &'static str {
        match self {
            Self::Managed => "",
            Self::Recommended => "_recommended",
        }
    }

    const fn key(self) -> &'static str {
        match self {
            Self::Managed => MANAGED_KEY,
            Self::Recommended => RECOMMENDED_KEY,
        }
    }

    const fn root(self) -> &'static str {
        match self {
            Self::Managed => "Shellglow",
            Self::Recommended => "Shellglow_recommended",
        }
    }

    const fn has(self, setting: &Setting) -> bool {
        match self {
            Self::Managed => setting.enforced,
            Self::Recommended => setting.recommended,
        }
    }
}

/// Categories with the settings of one form, in schema order.
fn categories(schema: &Schema, form: Form) -> Vec<(&str, Vec<&Setting>)> {
    let mut found: Vec<(&str, Vec<&Setting>)> = Vec::new();
    for setting in schema.settings().iter().filter(|setting| form.has(setting)) {
        match found.iter_mut().find(|(name, _)| *name == setting.category) {
            Some((_, settings)) => settings.push(setting),
            None => found.push((&setting.category, vec![setting])),
        }
    }
    found
}

fn category_id(name: &str, form: Form) -> String {
    let name: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    format!("Cat_{name}{}", form.suffix())
}

fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            c => escaped.push(c),
        }
    }
    escaped
}

// Writing to a String cannot fail.
macro_rules! line {
    ($out:expr, $($text:tt)*) => {{ let _ = writeln!($out, $($text)*); }};
}

/// The Group Policy definitions.
#[must_use]
pub fn admx(schema: &Schema) -> String {
    let mut out = String::from(XML);
    line!(out, "<policyDefinitions {NAMESPACES}>");
    line!(out, "  <policyNamespaces>");
    line!(out, "    <target prefix=\"shellglow\" namespace=\"Shellglow.Policies\" />");
    line!(out, "  </policyNamespaces>");
    line!(out, "  <resources minRequiredRevision=\"1.0\" />");
    line!(out, "  <supportedOn>");
    line!(out, "    <definitions>");
    line!(
        out,
        "      <definition name=\"SUPPORTED_Shellglow\" displayName=\"$(string.SUPPORTED_Shellglow)\" />"
    );
    line!(out, "    </definitions>");
    line!(out, "  </supportedOn>");
    line!(out, "  <categories>");
    for form in Form::ALL {
        let root = form.root();
        match form {
            Form::Managed => line!(out, "    <category name=\"{root}\" displayName=\"$(string.{root})\" />"),
            Form::Recommended => {
                line!(out, "    <category name=\"{root}\" displayName=\"$(string.{root})\">");
                line!(out, "      <parentCategory ref=\"{}\" />", Form::Managed.root());
                line!(out, "    </category>");
            }
        }
        for (name, _) in categories(schema, form) {
            let id = category_id(name, form);
            line!(out, "    <category name=\"{id}\" displayName=\"$(string.{id})\">");
            line!(out, "      <parentCategory ref=\"{root}\" />");
            line!(out, "    </category>");
        }
    }
    line!(out, "  </categories>");
    line!(out, "  <policies>");
    for form in Form::ALL {
        for (name, settings) in categories(schema, form) {
            for setting in settings {
                admx_policy(&mut out, setting, form, &category_id(name, form));
            }
        }
    }
    line!(out, "  </policies>");
    line!(out, "</policyDefinitions>");
    out
}

fn admx_policy(out: &mut String, setting: &Setting, form: Form, category: &str) {
    let id = format!("{}{}", setting.id(), form.suffix());
    let key = &setting.key;
    let value_name = if setting.kind == Kind::Bool { format!(" valueName=\"{key}\"") } else { String::new() };
    line!(
        out,
        "    <policy name=\"{id}\" class=\"Both\" displayName=\"$(string.{id})\" \
         explainText=\"$(string.{id}_help)\" presentation=\"$(presentation.{id})\" key=\"{}\"{value_name}>",
        form.key()
    );
    line!(out, "      <parentCategory ref=\"{category}\" />");
    line!(out, "      <supportedOn ref=\"SUPPORTED_Shellglow\" />");
    if setting.kind == Kind::Bool {
        line!(out, "      <enabledValue><decimal value=\"1\" /></enabledValue>");
        line!(out, "      <disabledValue><decimal value=\"0\" /></disabledValue>");
        line!(out, "    </policy>");
        return;
    }
    line!(out, "      <elements>");
    match setting.kind {
        Kind::Bool => {}
        Kind::Int => line!(
            out,
            "        <decimal id=\"{id}_value\" valueName=\"{key}\" required=\"true\" \
             minValue=\"{}\" maxValue=\"{}\" />",
            setting.min.unwrap_or(0),
            setting.max.unwrap_or(i64::from(u32::MAX))
        ),
        Kind::Enum => {
            line!(out, "        <enum id=\"{id}_value\" valueName=\"{key}\" required=\"true\">");
            for (index, value) in setting.values.iter().enumerate() {
                line!(
                    out,
                    "          <item displayName=\"$(string.{}_item{index})\">\
                     <value><string>{}</string></value></item>",
                    setting.id(),
                    escape(value)
                );
            }
            line!(out, "        </enum>");
        }
        Kind::String => {
            line!(out, "        <text id=\"{id}_value\" valueName=\"{key}\" maxLength=\"{MAX_TEXT}\" />");
        }
        Kind::StringList => line!(out, "        <multiText id=\"{id}_value\" valueName=\"{key}\" />"),
    }
    line!(out, "      </elements>");
    line!(out, "    </policy>");
}

/// The en-US texts of the Group Policy definitions.
#[must_use]
pub fn adml(schema: &Schema) -> String {
    let mut out = String::from(XML);
    line!(out, "<policyDefinitionResources {NAMESPACES}>");
    line!(out, "  <displayName>Shellglow</displayName>");
    line!(out, "  <description>Policy settings for Shellglow.</description>");
    line!(out, "  <resources>");
    line!(out, "    <stringTable>");
    for (id, text) in strings(schema) {
        line!(out, "      <string id=\"{id}\">{}</string>", escape(&text));
    }
    line!(out, "    </stringTable>");
    line!(out, "    <presentationTable>");
    for form in Form::ALL {
        for (_, settings) in categories(schema, form) {
            for setting in settings {
                presentation(&mut out, setting, form);
            }
        }
    }
    line!(out, "    </presentationTable>");
    line!(out, "  </resources>");
    line!(out, "</policyDefinitionResources>");
    out
}

/// Every string of the ADML, by id.
fn strings(schema: &Schema) -> Vec<(String, String)> {
    let mut all = vec![
        ("SUPPORTED_Shellglow".to_owned(), "Shellglow on Windows 10 or later".to_owned()),
        (Form::Managed.root().to_owned(), "Shellglow".to_owned()),
        (Form::Recommended.root().to_owned(), "Recommended".to_owned()),
    ];
    for form in Form::ALL {
        for (name, settings) in categories(schema, form) {
            all.push((category_id(name, form), name.to_owned()));
            for setting in settings {
                let id = format!("{}{}", setting.id(), form.suffix());
                all.push((format!("{id}_help"), help(setting, form)));
                all.push((id, setting.title.clone()));
            }
        }
    }
    for setting in schema.settings() {
        if setting.kind == Kind::Enum && Form::ALL.iter().any(|form| form.has(setting)) {
            for (index, value) in setting.values.iter().enumerate() {
                all.push((format!("{}_item{index}", setting.id()), value.clone()));
            }
        }
    }
    all
}

fn presentation(out: &mut String, setting: &Setting, form: Form) {
    let id = format!("{}{}", setting.id(), form.suffix());
    let title = escape(&setting.title);
    if setting.kind == Kind::Bool {
        line!(out, "      <presentation id=\"{id}\" />");
        return;
    }
    let default = &setting.default;
    line!(out, "      <presentation id=\"{id}\">");
    match setting.kind {
        Kind::Bool => {}
        Kind::Int => line!(
            out,
            "        <decimalTextBox refId=\"{id}_value\" defaultValue=\"{}\">{title}:</decimalTextBox>",
            default.as_int().unwrap_or_default()
        ),
        Kind::Enum => {
            let default = default.as_str().unwrap_or_default();
            let index = setting.values.iter().position(|value| value == default).unwrap_or_default();
            line!(
                out,
                "        <dropdownList refId=\"{id}_value\" noSort=\"true\" \
                 defaultItem=\"{index}\">{title}:</dropdownList>"
            );
        }
        Kind::StringList => {
            line!(out, "        <text>{title}, one on each line:</text>");
            line!(out, "        <multiTextBox refId=\"{id}_value\" defaultHeight=\"8\" />");
        }
        Kind::String => {
            line!(out, "        <textBox refId=\"{id}_value\">");
            line!(out, "          <label>{title}:</label>");
            let default = default.as_str().unwrap_or_default();
            // Control characters such as a tab do not survive the policy editor.
            if !default.is_empty() && !default.chars().any(char::is_control) {
                line!(out, "          <defaultValue>{}</defaultValue>", escape(default));
            }
            line!(out, "        </textBox>");
        }
    }
    line!(out, "      </presentation>");
}

fn help(setting: &Setting, form: Form) -> String {
    let mut text = setting.description.clone();
    if let Some(note) = &setting.note {
        text.push_str("\n\n");
        text.push_str(note);
    }
    text.push_str("\n\nDefault: ");
    text.push_str(&shown(&setting.default));
    if fixed_list(setting) {
        let labelled = named(setting).any(|(_, label)| label.is_some());
        text.push_str("\nAllowed, each written exactly as shown");
        text.push_str(if labelled { " before the = sign:" } else { ":" });
        for (value, label) in named(setting) {
            text.push('\n');
            text.push_str(value);
            if let Some(label) = label {
                text.push_str(" = ");
                text.push_str(label);
            }
        }
    } else if let Some(allowed) = allowed(setting) {
        text.push_str("\nAllowed: ");
        text.push_str(&allowed);
    }
    if let Some(how) = example_help(setting) {
        text.push('\n');
        text.push_str(&how);
    }
    if fixed_list(setting) {
        text.push_str("\n\n");
        text.push_str(IF_WRONG);
    }
    text.push_str("\n\n");
    text.push_str(match (setting.tighten, form) {
        (Tighten::None, Form::Managed) => "When set, users cannot change it.",
        (_, Form::Managed) => "It can only make the user's own choice stricter.",
        (Tighten::None, Form::Recommended) => {
            "It only chooses the starting value: the user's own choice and managed policy outrank it."
        }
        (_, Form::Recommended) => {
            "It only makes the starting value stricter: the user's own choice and managed policy outrank it."
        }
    });
    text
}

/// What one wrong entry does to a list with fixed values (`Policy::load`).
const IF_WRONG: &str = "If any entry is misspelt, in the wrong case or not one of the allowed values, Shellglow \
ignores this whole policy, not only that entry. The policy then has no effect: what it was meant to limit is not \
limited by it. Other policies and the user's own choice still apply, and Shellglow still starts. To check, open \
Settings, About, Policies in Shellglow: the policy is listed there as Ignored, with the reason.";

/// Whether it is a list whose entries can only be certain values.
fn fixed_list(setting: &Setting) -> bool {
    setting.kind == Kind::StringList && !setting.values.is_empty()
}

/// Each allowed value, with what people see for it when that is different.
fn named(setting: &Setting) -> impl Iterator<Item = (&str, Option<&str>)> {
    setting.values.iter().enumerate().map(|(at, value)| {
        (value.as_str(), setting.labels.get(at).map(String::as_str).filter(|label| label != value))
    })
}

/// A value as people read it.
fn shown(value: &Value) -> String {
    match value {
        Value::Bool(true) => "on".to_owned(),
        Value::Bool(false) => "off".to_owned(),
        Value::Int(number) => number.to_string(),
        Value::Str(text) if text.is_empty() => "empty".to_owned(),
        Value::Str(text) => text.replace('\t', "\\t"),
        Value::List(items) if items.is_empty() => "empty".to_owned(),
        Value::List(items) => items.join(", "),
    }
}

/// A value an administrator could set, to show the syntax: the schema's own example, or one made from the
/// setting's type. Text and lists whose entries aren't fixed have none unless the schema gives one, and a test
/// makes sure it does.
#[must_use]
pub fn example(setting: &Setting) -> Option<Value> {
    if let Some(example) = &setting.example {
        return Some(example.clone());
    }
    let text = |t: &str| Some(Value::Str(t.to_owned()));
    match setting.kind {
        Kind::Bool => Some(Value::Bool(true)),
        Kind::Int => Some(setting.default.clone()),
        // The choice after the default, so it shows something to change it to.
        Kind::Enum => {
            let at = setting.values.iter().position(|v| setting.default == Value::Str(v.clone()));
            let next = at.map_or(0, |at| (at + 1) % setting.values.len().max(1));
            setting.values.get(next).map(|v| Value::Str(v.clone()))
        }
        Kind::String => match setting.format {
            Some(Format::HexColor) => text("#1E6FD9"),
            Some(Format::HttpsUrl) => text("https://help.example.com/shellglow"),
            Some(Format::Sha256) => text("9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08"),
            None => None,
        },
        Kind::StringList => (!setting.values.is_empty())
            .then(|| Value::List(setting.values.iter().take(2).cloned().collect())),
    }
}

/// The example as the policy's explanation says it, in the words of the Group Policy editor and Intune.
fn example_help(setting: &Setting) -> Option<String> {
    let example = example(setting)?;
    Some(match (setting.kind, &example) {
        (Kind::Bool, _) => "Example: Enabled (1) turns it on; Disabled (0) turns it off.".to_owned(),
        (_, Value::List(items)) => {
            format!("Enter each entry on its own line. Example:\n{}", items.join("\n").replace('\t', "\\t"))
        }
        (Kind::Enum, Value::Str(value)) => match setting.values.iter().position(|v| v == value) {
            Some(at) if !setting.labels.is_empty() => {
                format!("Example: {value} ({})", setting.labels.get(at).map_or("", String::as_str))
            }
            _ => format!("Example: {value}"),
        },
        _ => format!("Example: {}", shown(&example)),
    })
}

/// The example as the reference shows it: each value as code. On and off need none.
fn example_cell(setting: &Setting) -> Option<String> {
    let code = |t: &str| format!("`{}`", t.replace('\t', "\\t").replace('|', "\\|"));
    match example(setting)? {
        Value::Bool(_) => None,
        Value::Int(number) => Some(code(&number.to_string())),
        Value::Str(text) => Some(code(&text)),
        Value::List(items) => Some(items.iter().map(|i| code(i)).collect::<Vec<_>>().join(", ")),
    }
}

fn allowed(setting: &Setting) -> Option<String> {
    if !setting.values.is_empty() {
        return Some(setting.values.join(", "));
    }
    match (setting.min, setting.max, setting.format) {
        (Some(min), Some(max), _) => Some(format!("{min} to {max}")),
        (Some(min), None, _) => Some(format!("{min} or more")),
        (None, Some(max), _) => Some(format!("{max} or less")),
        (None, None, Some(Format::HexColor)) => Some("#RRGGBB or empty".to_owned()),
        (None, None, Some(Format::HttpsUrl)) => Some("an https:// address or empty".to_owned()),
        (None, None, Some(Format::Sha256)) => Some("64 hexadecimal characters or empty".to_owned()),
        (None, None, None) => None,
    }
}

/// The JSON Schema (2020-12) of the policy files read on Linux and macOS.
#[must_use]
pub fn json_schema(schema: &Schema) -> String {
    let mut properties: BTreeMap<&str, Json> =
        schema.settings().iter().map(|setting| (setting.key.as_str(), json_property(setting))).collect();
    properties.insert("$schema", json!({ "type": "string" }));
    let document = json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$comment": "SPDX-License-Identifier: GPL-3.0-only. Generated from policy/schema.toml.",
        "title": "Shellglow policy",
        "description": "A policy file in /etc/shellglow/policies/managed or /etc/shellglow/policies/recommended.",
        "type": "object",
        "additionalProperties": false,
        "properties": properties,
    });
    format!("{:#}\n", sorted(document))
}

fn json_property(setting: &Setting) -> Json {
    let mut property = BTreeMap::from([
        ("title", json!(setting.title)),
        ("description", json!(setting.description)),
        ("default", json!(setting.default)),
    ]);
    let kind = match setting.kind {
        Kind::Bool => "boolean",
        Kind::Int => "integer",
        Kind::String | Kind::Enum => "string",
        Kind::StringList => "array",
    };
    property.insert("type", json!(kind));
    if let Some(example) = example(setting) {
        property.insert("examples", json!([example]));
    }
    if let Some(min) = setting.min {
        property.insert("minimum", json!(min));
    }
    if let Some(max) = setting.max {
        property.insert("maximum", json!(max));
    }
    match setting.format {
        Some(Format::HexColor) => {
            property.insert("pattern", json!("^(#[0-9A-Fa-f]{6})?$"));
        }
        Some(Format::HttpsUrl) => {
            property.insert("pattern", json!("^(https://\\S+)?$"));
        }
        Some(Format::Sha256) => {
            property.insert("pattern", json!("^([0-9A-Fa-f]{64})?$"));
        }
        None => {}
    }
    match setting.kind {
        Kind::Bool | Kind::Int => {}
        Kind::Enum => {
            property.insert("enum", json!(setting.values));
        }
        Kind::String => {
            property.insert("maxLength", json!(MAX_TEXT));
        }
        Kind::StringList => {
            let items = if setting.values.is_empty() {
                json!({ "type": "string", "maxLength": MAX_TEXT })
            } else {
                json!({ "type": "string", "enum": setting.values })
            };
            property.insert("items", items);
        }
    }
    json!(property)
}

/// The same JSON with object keys in order, however `serde_json` was built.
fn sorted(value: Json) -> Json {
    match value {
        Json::Object(object) => {
            let ordered: BTreeMap<String, Json> =
                object.into_iter().map(|(key, value)| (key, sorted(value))).collect();
            Json::Object(ordered.into_iter().collect())
        }
        Json::Array(items) => Json::Array(items.into_iter().map(sorted).collect()),
        other => other,
    }
}

const REFERENCE_START: &str = r"<!-- SPDX-License-Identifier: GPL-3.0-only -->
<!-- Generated from policy/schema.toml by shellglow-policy-gen. Do not edit. -->

# Policy reference

## Where policy is read from

| Platform | Managed | Recommended |
|---|---|---|
| Windows | `HKLM` and `HKCU`, `SOFTWARE\Policies\Shellglow` | The `Recommended` key below it |
| Linux and macOS | `/etc/shellglow/policies/managed/*.json` | `/etc/shellglow/policies/recommended/*.json` |

On Windows, the value name is the setting's key. Use a DWORD for a number and for on (1) or off (0),
REG_SZ for text, and REG_MULTI_SZ for a list.

On Linux and macOS, each file holds one JSON object. Files are read in name order and later ones win, except that a later file can make a limit stricter, never looser.

## Which value applies

The first of these that is set:

1. Managed policy for the machine
2. Managed policy for the user
3. The user's own setting
4. Recommended policy for the machine
5. Recommended policy for the user
6. The default

Managed policy fixes a setting. Recommended policy only chooses its starting value: the user can change it in
Settings, and goes back to the recommended value by giving up their own.

A value that is not allowed is ignored and reported. It never stops Shellglow.

## Values must be exact

Write each value exactly as the Allowed column shows it, in code: spelling, hyphens, underscores and
upper or lower case all count. The name in brackets only explains it.

In a list with fixed values, **one wrong entry makes Shellglow ignore the whole policy**, not only that
entry. The policy then has no effect, so what it was meant to limit is not limited by it. Other policies
and the user's own choice still apply, and Shellglow still starts.

For example, to let only Claude Code reach Shellglow through MCP, set `ai_access.allowed_programs` to `claude-code` and
`ai_access.web_allowed` to off: the list doesn't limit assistants on the web, which have that setting of their own.
With `claude_code` in the list, that policy is ignored and every program on the computer stays allowed, unless another policy or the
user's own choice says otherwise.

That example doesn't limit AI Assist, which sends to AI apps itself: set `ai_assist.allowed_providers` for that, or
`ai_assist.enabled` to off.

Programs are told apart by a key in their own settings, which other software run by the same user can read. The
list keeps out programs that aren't approved; it is no protection against hostile software.

| Program | `ai_access.allowed_programs` (MCP) | `ai_assist.allowed_providers` (AI Assist) |
|---|---|---|
| Claude Code | `claude-code` | `claude_code` |
| Claude Desktop | `claude` | not available |

After deploying a policy, open Settings, About, Policies on one computer. Each value is listed as In effect,
Not in effect or Ignored, with the reason.

## AI access policies

AI access is different. Every policy that is set applies, and each can only make the user's own
setting stricter.
";

/// The reference for administrators.
#[must_use]
pub fn reference(schema: &Schema) -> String {
    let mut out = String::from(REFERENCE_START);
    let mut seen: Vec<&str> = Vec::new();
    for first in schema.settings() {
        if seen.contains(&first.category.as_str()) {
            continue;
        }
        seen.push(&first.category);
        line!(out, "\n## {}\n", first.category);
        line!(out, "| Key | Type | Default | Allowed | Policy | Description |");
        line!(out, "|---|---|---|---|---|---|");
        for setting in schema.settings().iter().filter(|other| other.category == first.category) {
            row(&mut out, setting);
        }
    }
    out
}

fn row(out: &mut String, setting: &Setting) {
    let kind = match setting.kind {
        Kind::Bool => "on/off",
        Kind::Int => "number",
        Kind::String => "text",
        Kind::Enum => "choice",
        Kind::StringList => "list",
    };
    let default = match &setting.default {
        Value::Str(text) if !text.is_empty() => {
            format!("`{}`", shown(&setting.default).replace('|', "\\|"))
        }
        default => cell(&shown(default)),
    };
    let policy = match (setting.enforced, setting.recommended) {
        _ if setting.tighten != Tighten::None => "tightens only",
        (true, true) => "managed, recommended",
        (true, false) => "managed",
        (false, true) => "recommended",
        (false, false) => "none",
    };
    let example = example_cell(setting).map(|e| format!(" Example: {e}")).unwrap_or_default();
    line!(
        out,
        "| `{}` | {kind} | {default} | {} | {policy} | {}{example} |",
        setting.key,
        allowed_cell(setting),
        cell(&match &setting.note {
            Some(note) => format!("{} {note}", setting.description),
            None => setting.description.clone(),
        })
    );
}

/// The allowed values for the reference: those of a list as code, each with its name.
fn allowed_cell(setting: &Setting) -> String {
    if !fixed_list(setting) {
        return cell(&allowed(setting).unwrap_or_default());
    }
    let one = |(value, label): (&str, Option<&str>)| match label {
        Some(label) => format!("`{value}` ({})", cell(label)),
        None => format!("`{value}`"),
    };
    named(setting).map(one).collect::<Vec<_>>().join(", ")
}

/// Text that is safe in a Markdown table.
fn cell(text: &str) -> String {
    text.replace('|', "\\|").replace('*', "\\*").replace('<', "&lt;").replace('\n', " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_escaped() {
        assert_eq!(escape("a<b>&\"c'"), "a&lt;b&gt;&amp;&quot;c&apos;");
        assert_eq!(cell("a|b\n*<c"), "a\\|b \\*&lt;c");
    }

    #[test]
    fn every_policy_explains_its_syntax_with_an_example() {
        for setting in Schema::embedded().settings() {
            let example = example(setting);
            assert!(example.is_some(), "{} needs an example in policy/schema.toml", setting.key);
            if let Some(Value::Str(text)) = &example {
                assert!(!text.trim().is_empty(), "{}", setting.key);
            }
            if let Some(Value::List(items)) = &example {
                assert!(!items.is_empty(), "{}", setting.key);
            }
            let help = help(setting, Form::Managed);
            assert!(help.contains("Example"), "{}", setting.key);
            if setting.kind == Kind::StringList {
                assert!(help.contains("on its own line"), "{}", setting.key);
            }
        }
    }

    #[test]
    fn a_list_with_fixed_values_names_each_and_says_what_a_wrong_one_does() {
        let lists = Schema::embedded().settings().iter().filter(|s| fixed_list(s));
        for setting in lists {
            let help = help(setting, Form::Managed);
            assert!(help.contains("ignores this whole policy"), "{}", setting.key);
            assert!(setting.values.iter().all(|v| help.lines().any(|l| l.split(" = ").next() == Some(v))));
        }
        let text = |key: &str| help(Schema::embedded().setting(key).unwrap(), Form::Managed);
        let programs = text("ai_access.allowed_programs");
        assert!(programs.contains("\nclaude-code = Claude Code\nclaude = Claude Desktop\n"), "{programs}");
        assert!(text("ai_assist.allowed_providers").contains("\nclaude_code = Claude Code\n"));
    }

    #[test]
    fn odd_text_in_a_schema_survives() {
        let schema = Schema::parse(
            "[[setting]]\nkey='a.b'\ntype='string'\ndefault='<&>'\ncategory='C & D'\ntitle='<t>'\ndescription='\"d\" & e'\nplatforms=['linux']\n",
        )
        .unwrap();
        let adml = adml(&schema);
        assert!(adml.contains("&lt;t&gt;") && adml.contains("&quot;d&quot; &amp; e"));
        assert!(!adml.contains("<t>"));
        assert!(admx(&schema).contains("Cat_C___D"));
    }
}
