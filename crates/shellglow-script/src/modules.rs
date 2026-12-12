// SPDX-License-Identifier: GPL-3.0-only
//! Reusable Lua modules, found before a run. `require("net.parse")` names `modules/net/parse.lua` in the script
//! library and nothing else: no search path, no native modules, no absolute paths. What a script can load is
//! fixed and hashed before anyone approves it, so a module can't change underneath an approval.

use crate::lexer::{Token, tokens};
use crate::permissions::content_hash;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet, VecDeque};

/// The most modules one script may bring in, its modules' own included.
pub const MAX_MODULES: usize = 64;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Module {
    pub source: String,
    /// The text of its `.sig` file, when it has one.
    pub signature: Option<String>,
}

/// Dot-separated parts of letters, digits and `_`: nothing that could climb out of the modules folder.
pub fn valid_name(name: &str) -> bool {
    name.len() <= 200
        && name.split('.').all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
}

/// The names a source asks for, in order, once each: `require("a.b")` and `require "a.b"`, wherever the lines
/// break, outside comments and text. A name worked out at run time isn't found, and `require` refuses it then.
///
/// It stops looking after one more than [`MAX_MODULES`], which is already too many.
pub fn required(source: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut seen: HashSet<&str> = HashSet::new();
    let mut code = tokens(source).map(|(_, t)| t).peekable();
    // The two tokens before this one. `x.require` is something else; `a .. require` isn't.
    let mut before = [None, None];
    while let Some(t) = code.next() {
        let member = match before {
            [Some(Token::Sign('.')) | Some(Token::Name("_G")), Some(Token::Sign('.'))] => false,
            [_, last] => matches!(last, Some(Token::Sign('.' | ':'))),
        };
        before = [before[1], Some(t)];
        if t != Token::Name("require") || member {
            continue;
        }
        let bracket = code.next_if_eq(&Token::Sign('(')).is_some();
        let Some(Token::Text(name)) = code.next_if(|t| matches!(t, Token::Text(_))) else { continue };
        before = [None, Some(Token::Text(name))];
        // `require("a" .. b)` is worked out at run time.
        if bracket && code.peek() != Some(&Token::Sign(')')) {
            continue;
        }
        // The API itself is there already.
        if name != "shellglow" && seen.insert(name) {
            out.push(name.to_string());
            if out.len() > MAX_MODULES {
                break;
            }
        }
    }
    out
}

/// Everything a source needs, and what that needs in turn. `find` gives a module by name.
pub fn resolve(
    source: &str,
    find: &dyn Fn(&str) -> Option<Module>,
) -> Result<BTreeMap<String, Module>, String> {
    let mut out = BTreeMap::new();
    let mut todo: VecDeque<String> = required(source).into();
    while let Some(name) = todo.pop_front() {
        if out.contains_key(&name) {
            continue;
        }
        if !valid_name(&name) {
            return Err(format!(
                "'{name}' isn't a module name (letters, digits and '_', parts joined by '.')"
            ));
        }
        let m = find(&name).ok_or_else(|| format!("there is no module '{name}' in the library"))?;
        todo.extend(required(&m.source));
        out.insert(name, m);
        if out.len() > MAX_MODULES {
            return Err(format!("the script needs more than {MAX_MODULES} modules"));
        }
    }
    Ok(out)
}

/// Module name → content hash, as approvals keep it.
pub fn hashes(modules: &BTreeMap<String, Module>) -> BTreeMap<String, String> {
    modules.iter().map(|(n, m)| (n.clone(), content_hash(m.source.as_bytes()))).collect()
}
