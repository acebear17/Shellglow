// SPDX-License-Identifier: GPL-3.0-only
//! Values between Lua and JSON. Conversion is deterministic: object keys come out sorted, so the same table
//! always gives the same JSON, CSV and report.

use mlua::{Lua, Table, Value as Lua_};
use serde_json::{Map, Value};

const MAX_DEPTH: usize = 64;
const MAX_ITEMS: usize = 1_000_000;

/// A Lua value as JSON. Functions, coroutines and userdata can't be converted.
pub fn to_json(v: &Lua_) -> Result<Value, String> {
    let mut items = 0usize;
    convert(v, 0, &mut items)
}

fn number(f: f64) -> Result<Value, String> {
    serde_json::Number::from_f64(f)
        .map(Value::Number)
        .ok_or_else(|| "NaN and infinity have no JSON form".to_string())
}

fn convert(v: &Lua_, depth: usize, items: &mut usize) -> Result<Value, String> {
    if depth > MAX_DEPTH {
        return Err("the value is nested too deeply (or refers to itself)".into());
    }
    *items += 1;
    if *items > MAX_ITEMS {
        return Err("the value is too large".into());
    }
    Ok(match v {
        Lua_::Nil => Value::Null,
        Lua_::Boolean(b) => Value::Bool(*b),
        Lua_::Integer(i) => Value::from(*i),
        Lua_::Number(f) if f.fract() == 0.0 && f.abs() < 9.007e15 => Value::from(*f as i64),
        Lua_::Number(f) => number(*f)?,
        Lua_::String(s) => Value::String(s.to_string_lossy()),
        Lua_::Table(t) => table(t, depth, items)?,
        Lua_::Error(e) => Value::String(e.to_string()),
        Lua_::UserData(_) => return Err("a session, terminal or report can't be converted to data".into()),
        Lua_::Function(_) => return Err("a function can't be converted to data".into()),
        Lua_::Thread(_) => return Err("a coroutine can't be converted to data".into()),
        _ => return Err("that value can't be converted to data".into()),
    })
}

fn table(t: &Table, depth: usize, items: &mut usize) -> Result<Value, String> {
    let len = t.raw_len();
    let mut count = 0usize;
    let mut entries: Vec<(Lua_, Lua_)> = Vec::new();
    for pair in t.clone().pairs::<Lua_, Lua_>() {
        let (k, v) = pair.map_err(|e| e.to_string())?;
        count += 1;
        if count > MAX_ITEMS {
            return Err("the table is too large".into());
        }
        entries.push((k, v));
    }
    if len > 0 && count == len {
        let mut out = Vec::with_capacity(len);
        for i in 1..=len {
            let v: Lua_ = t.raw_get(i).map_err(|e| e.to_string())?;
            out.push(convert(&v, depth + 1, items)?);
        }
        return Ok(Value::Array(out));
    }
    let mut keyed: Vec<(String, Lua_)> = Vec::with_capacity(entries.len());
    for (k, v) in entries {
        let key = match k {
            Lua_::String(s) => s.to_string_lossy(),
            Lua_::Integer(i) => i.to_string(),
            Lua_::Number(f) => f.to_string(),
            Lua_::Boolean(b) => b.to_string(),
            _ => return Err("only text and number keys can be converted to data".into()),
        };
        keyed.push((key, v));
    }
    keyed.sort_by(|a, b| a.0.cmp(&b.0));
    let mut map = Map::new();
    for (k, v) in keyed {
        map.insert(k, convert(&v, depth + 1, items)?);
    }
    Ok(Value::Object(map))
}

/// JSON as a Lua value: null becomes nil, arrays become sequences.
pub fn to_lua(lua: &Lua, v: &Value) -> mlua::Result<Lua_> {
    Ok(match v {
        Value::Null => Lua_::Nil,
        Value::Bool(b) => Lua_::Boolean(*b),
        Value::Number(n) => match n.as_i64() {
            Some(i) => Lua_::Integer(i),
            None => Lua_::Number(n.as_f64().unwrap_or(0.0)),
        },
        Value::String(s) => Lua_::String(lua.create_string(s)?),
        Value::Array(a) => {
            let t = lua.create_table_with_capacity(a.len(), 0)?;
            for (i, x) in a.iter().enumerate() {
                t.raw_set(i + 1, to_lua(lua, x)?)?;
            }
            Lua_::Table(t)
        }
        Value::Object(m) => {
            let t = lua.create_table_with_capacity(0, m.len())?;
            for (k, x) in m {
                t.raw_set(k.as_str(), to_lua(lua, x)?)?;
            }
            Lua_::Table(t)
        }
    })
}

/// A value for a report cell or CSV field: scalars stay, anything else becomes its JSON text.
pub fn to_cell(v: &Lua_) -> Result<Value, String> {
    let j = to_json(v)?;
    Ok(match j {
        Value::Array(_) | Value::Object(_) => Value::String(j.to_string()),
        other => other,
    })
}
