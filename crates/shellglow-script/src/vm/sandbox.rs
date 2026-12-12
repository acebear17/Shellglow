// SPDX-License-Identifier: GPL-3.0-only
//! The Lua state a script runs in: only safe standard libraries, a memory ceiling, an instruction hook that
//! enforces time, instruction and cancellation limits, and wrappers that keep those limits from being caught.
//!
//! What is left out: `io`, `os` (a small safe `os` is added back), `debug`, `package`, `load`, `loadfile`,
//! `dofile`, `string.dump`, `warn`, native modules and precompiled chunks. Removing functions is not the
//! security boundary on its own: the broker checks every capability, and the worker process contains the VM.

use super::VmControl;
use crate::error::{ScriptError, code};
use crate::limits::{HOOK_INTERVAL, Limits};
use mlua::{HookTriggers, Lua, LuaOptions, StdLib, Value, VmState};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Instant;

/// Run once in each new state, with private helpers as arguments. It keeps the raw functions as upvalues the
/// script can't reach, and puts guarded versions in their place.
const PRELUDE: &str = r#"
local tripped, check_pattern, check_mt, emit, plain, raise = ...
local raw_pcall, raw_xpcall, raw_resume = pcall, xpcall, coroutine.resume
local raw_setmetatable, raw_error, tostring, type = setmetatable, error, tostring, type
local concat, pack = table.concat, table.pack

-- Once the engine has stopped the script (cancelled, timed out, over a limit), nothing may catch that.
-- Errors raised by the API are caught as the `{ code, message }` the API returns elsewhere.
local function pass(ok, ...)
  if ok then return ok, ... end
  if tripped((...)) then raw_error((...), 0) end
  return ok, plain((...))
end
pcall = function(f, ...) return pass(raw_pcall(f, ...)) end
xpcall = function(f, h, ...)
  return pass(raw_xpcall(f, function(e)
    if tripped(e) then return e end
    return h(plain(e))
  end, ...))
end
coroutine.resume = function(co, ...) return pass(raw_resume(co, ...)) end
-- Such an error raised again keeps its code.
error = function(e, level)
  if type(e) == "table" then raise(e) end
  if level ~= 0 then level = (level or 1) + 1 end
  raw_error(e, level)
end

-- No finalizers: they run outside the script's own flow, where limits can't end them cleanly.
setmetatable = function(t, mt)
  check_mt(mt)
  return raw_setmetatable(t, mt)
end

-- Lua patterns backtrack in C, where the instruction hook can't reach. Very long subjects are refused.
local s = string
local find, match, gmatch, gsub = s.find, s.match, s.gmatch, s.gsub
s.find = function(str, pat, init, plain)
  if not plain then check_pattern(str, pat) end
  return find(str, pat, init, plain)
end
s.match = function(str, pat, init) check_pattern(str, pat) return match(str, pat, init) end
s.gmatch = function(str, pat, init) check_pattern(str, pat) return gmatch(str, pat, init) end
s.gsub = function(str, pat, repl, n) check_pattern(str, pat) return gsub(str, pat, repl, n) end
s.dump = nil

print = function(...)
  local t = pack(...)
  for i = 1, t.n do t[i] = tostring(t[i]) end
  emit(concat(t, "\t", 1, t.n))
end
"#;

/// Counts the backtracking quantifiers in a Lua pattern (`*`, `+`, `-`, `?` outside `%` escapes and sets).
fn quantifiers(pattern: &[u8]) -> usize {
    let mut n = 0;
    let mut i = 0;
    let mut in_set = false;
    while let Some(&c) = pattern.get(i) {
        match c {
            b'%' => i += 1,
            b'[' if !in_set => in_set = true,
            b']' if in_set => in_set = false,
            b'*' | b'+' | b'-' | b'?' if !in_set => n += 1,
            _ => {}
        }
        i += 1;
    }
    n
}

pub(super) fn new_state(limits: &Limits, control: Arc<VmControl>, deadline: Instant) -> mlua::Result<Lua> {
    let libs = StdLib::COROUTINE | StdLib::TABLE | StdLib::STRING | StdLib::UTF8 | StdLib::MATH;
    let lua = Lua::new_with(libs, LuaOptions::new())?;
    lua.set_memory_limit(limits.memory_bytes)?;

    let max_instructions = limits.max_instructions;
    let c = control.clone();
    lua.set_global_hook(HookTriggers::new().every_nth_instruction(HOOK_INTERVAL), move |lua, _| {
        let step = u64::from(HOOK_INTERVAL);
        let n = c.instructions.fetch_add(step, Ordering::Relaxed).saturating_add(step);
        c.peak_memory.fetch_max(lua.used_memory() as u64, Ordering::Relaxed);
        if n > max_instructions {
            c.stop(ScriptError::new(
                code::LIMIT_INSTRUCTIONS,
                "the script ran more instructions than allowed",
            ));
        }
        if Instant::now() >= deadline {
            c.stop(ScriptError::new(code::TIMED_OUT, "the script ran longer than allowed"));
        }
        match c.reason() {
            Some(r) => Err(mlua::Error::external(r)),
            None => Ok(VmState::Continue),
        }
    })?;

    let g = lua.globals();
    for name in ["load", "loadfile", "dofile", "require", "collectgarbage", "warn", "print", "loadstring"] {
        g.raw_set(name, Value::Nil)?;
    }

    let c = control.clone();
    let tripped = lua.create_function(move |_, e: Value| {
        // Out of memory is a limit like the others, only it is Lua that notices.
        let memory = match &e {
            Value::Error(e) => super::is_memory(e),
            // Lua's own words for it, when it raises the error itself.
            Value::String(s) => *s.as_bytes() == *b"not enough memory",
            _ => false,
        };
        if memory {
            c.stop(ScriptError::new(code::LIMIT_MEMORY, "the script used more memory than allowed"));
        }
        Ok(c.is_stopped())
    })?;
    let max_subject = limits.max_pattern_subject;
    let check_pattern = lua.create_function(move |_, (s, p): (Value, Value)| {
        let len = match &s {
            Value::String(s) => s.as_bytes().len(),
            _ => return Ok(()),
        };
        if len > max_subject {
            return Err(mlua::Error::runtime(format!(
                "text of {len} bytes is too long for Lua patterns; use shellglow.re, which runs in linear time"
            )));
        }
        if let Value::String(p) = &p
            && len > 64 * 1024
            && quantifiers(&p.as_bytes()) >= 3
        {
            return Err(mlua::Error::runtime(
                "that pattern could take too long on this much text; use shellglow.re instead",
            ));
        }
        Ok(())
    })?;
    let check_mt = lua.create_function(|_, mt: Value| {
        if let Value::Table(t) = &mt
            && !t.raw_get::<Value>("__gc")?.is_nil()
        {
            return Err(mlua::Error::runtime("finalizers (__gc) aren't available to scripts"));
        }
        Ok(())
    })?;
    let mt = lua.create_table()?;
    mt.set("__tostring", lua.create_function(|_, t: mlua::Table| t.raw_get::<Value>("message"))?)?;
    mt.set("__metatable", false)?;
    lua.set_named_registry_value(super::api::ERROR, mt)?;
    let plain = lua.create_function(super::api::plain)?;
    let raise = lua.create_function(super::api::raise)?;
    let emit = lua.create_function(|lua, text: String| {
        super::api::log(lua, crate::protocol::Level::Info, text, None, None)
    })?;
    lua.load(PRELUDE).set_name("=sandbox").set_mode(mlua::chunk::ChunkMode::Text).call::<()>((
        tripped,
        check_pattern,
        check_mt,
        emit,
        plain,
        raise,
    ))?;

    // A garbage collector a script may run, but not stop or tune.
    let gc = lua.create_function(|lua, opt: Option<String>| -> mlua::Result<Value> {
        match opt.as_deref().unwrap_or("collect") {
            "collect" => {
                lua.gc_collect()?;
                Ok(Value::Integer(0))
            }
            "step" => Ok(Value::Boolean(lua.gc_step()?)),
            "count" => Ok(Value::Number(lua.used_memory() as f64 / 1024.0)),
            other => {
                Err(mlua::Error::runtime(format!("collectgarbage('{other}') isn't available to scripts")))
            }
        }
    })?;
    g.raw_set("collectgarbage", gc)?;
    Ok(lua)
}
