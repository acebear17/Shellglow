// SPDX-License-Identifier: GPL-3.0-only
//! Values between Lua and JSON. Conversion is deterministic: object keys come out sorted, so the same table
//! always gives the same JSON, CSV and report.

use mlua::{Lua, Table, Value as Lua_};
use serde_json::{Map, Value};

const MAX_DEPTH: usize = 64;
const MAX_ITEMS: usize = 1_000_000;
/// Text copied out of Lua for one value. The copies aren't in Lua's own memory, where its limit would count
/// them, and one long string may be in a table many times.
const MAX_TEXT: usize = 64 << 20;

/// What one conversion may still take.
struct Budget {
    items: usize,
    text: usize,
    /// Something had more text than was left.
    full: bool,
}

impl Budget {
    fn item(&mut self) -> Result<(), String> {
        self.items = self.items.checked_sub(1).ok_or("the value is too large")?;
        Ok(())
    }
    fn text(&mut self, s: &mlua::LuaString) -> Result<String, String> {
        let Some(left) = self.text.checked_sub(s.as_bytes().len()) else {
            self.full = true;
            return Err(format!("the value has more than {MAX_TEXT} bytes of text"));
        };
        self.text = left;
        Ok(s.to_string_lossy())
    }
}

/// A Lua value as JSON. Functions, coroutines and userdata can't be converted.
pub fn to_json(v: &Lua_) -> Result<Value, String> {
    convert(v, 0, &mut Budget { items: MAX_ITEMS, text: MAX_TEXT, full: false })
}

fn number(f: f64) -> Result<Value, String> {
    serde_json::Number::from_f64(f)
        .map(Value::Number)
        .ok_or_else(|| "NaN and infinity have no JSON form".to_string())
}

fn convert(v: &Lua_, depth: usize, left: &mut Budget) -> Result<Value, String> {
    if depth > MAX_DEPTH {
        return Err("the value is nested too deeply (or refers to itself)".into());
    }
    left.item()?;
    Ok(match v {
        Lua_::Nil => Value::Null,
        Lua_::Boolean(b) => Value::Bool(*b),
        Lua_::Integer(i) => Value::from(*i),
        Lua_::Number(f) if f.fract() == 0.0 && f.abs() < 9.007e15 => Value::from(*f as i64),
        Lua_::Number(f) => number(*f)?,
        Lua_::String(s) => Value::String(left.text(s)?),
        Lua_::Table(t) => table(t, depth, left)?,
        Lua_::Error(e) => Value::String(e.to_string()),
        Lua_::UserData(_) => return Err("a session, terminal or report can't be converted to data".into()),
        Lua_::Function(_) => return Err("a function can't be converted to data".into()),
        Lua_::Thread(_) => return Err("a coroutine can't be converted to data".into()),
        _ => return Err("that value can't be converted to data".into()),
    })
}

fn table(t: &Table, depth: usize, left: &mut Budget) -> Result<Value, String> {
    let len = t.raw_len();
    let mut count = 0usize;
    // A list has exactly the keys 1 to its length. Its length alone doesn't say so: a table with a hole may
    // have as many other keys as are missing.
    let mut list = len > 0;
    let mut entries: Vec<(Lua_, Lua_)> = Vec::new();
    for pair in t.clone().pairs::<Lua_, Lua_>() {
        let (k, v) = pair.map_err(|e| e.to_string())?;
        count += 1;
        if count > MAX_ITEMS {
            return Err("the table is too large".into());
        }
        list &= matches!(k, Lua_::Integer(i) if usize::try_from(i).is_ok_and(|i| (1..=len).contains(&i)));
        entries.push((k, v));
    }
    if list && count == len {
        let mut out = Vec::with_capacity(len);
        for i in 1..=len {
            let v: Lua_ = t.raw_get(i).map_err(|e| e.to_string())?;
            out.push(convert(&v, depth + 1, left)?);
        }
        return Ok(Value::Array(out));
    }
    let mut keyed: Vec<(String, Lua_)> = Vec::with_capacity(entries.len());
    for (k, v) in entries {
        let key = match k {
            Lua_::String(s) => left.text(&s)?,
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
        // 1 and "1" are two keys in Lua and one in JSON.
        if map.contains_key(&k) {
            return Err(format!("two keys of a table are both '{k}' as text"));
        }
        map.insert(k, convert(&v, depth + 1, left)?);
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

/// Why a value is no report cell.
pub enum NoCell {
    /// It has more text than there was room for.
    TooLong,
    Other(String),
}

/// A value for a report cell: scalars stay, anything else becomes its JSON text. No more than `room` bytes of
/// text are copied for it.
pub fn to_cell(v: &Lua_, room: usize) -> Result<Value, NoCell> {
    let most = room.min(MAX_TEXT);
    let mut left = Budget { items: MAX_ITEMS, text: most, full: false };
    let j = match convert(v, 0, &mut left) {
        Ok(j) => j,
        Err(_) if left.full => return Err(NoCell::TooLong),
        Err(e) => return Err(NoCell::Other(e)),
    };
    Ok(match j {
        Value::Array(_) | Value::Object(_) => Value::String(j.to_string()),
        other => other,
    })
}
