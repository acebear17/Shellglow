// SPDX-License-Identifier: GPL-3.0-only
//! The `shellglow` table: API version 1. Every function here is documented in `documentation.rs`; a test checks
//! the two agree.
//!
//! Conventions: a call that can fail for an ordinary reason returns `value` or `nil, err` with
//! `err = { code = "...", message = "..." }`. Cancellation and limits are raised instead, and can't be caught.

use super::convert::{NoCell, to_cell, to_json, to_lua};
use super::{Ctx, Place, Placed, halted, script_error_of};
use crate::error::{ScriptError, code};
use crate::protocol::{HostFilter, Interaction, Level, ReportData, ReportFormat, Request, VmEvent};
use mlua::{Function, Lua, MultiValue, Table, UserData, UserDataFields, UserDataMethods, Value};
use serde_json::Value as Json;
use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::Ordering;

pub(crate) fn ctx(lua: &Lua) -> mlua::Result<mlua::AppDataRef<'_, Ctx>> {
    lua.app_data_ref::<Ctx>().ok_or_else(|| mlua::Error::runtime("the scripting engine isn't set up"))
}

/// Raises a fatal error: the VM is stopped, and every enclosing `pcall` passes it on.
pub(crate) fn fatal(lua: &Lua, e: ScriptError) -> mlua::Error {
    if let Ok(c) = ctx(lua) {
        c.control.stop(e.clone());
    }
    mlua::Error::external(e)
}

/// The registry name of the metatable every error table has: its text is the message.
pub(crate) const ERROR: &str = "shellglow.error";

pub(crate) fn err_table(lua: &Lua, e: &ScriptError) -> mlua::Result<Value> {
    let t = lua.create_table()?;
    t.set("code", e.code.as_str())?;
    t.set("message", e.message.as_str())?;
    t.set_metatable(Some(lua.named_registry_value::<Table>(ERROR)?))?;
    Ok(Value::Table(t))
}

/// What `pcall` hands out: an error of the API as its table, anything else as it was raised.
pub(crate) fn plain(lua: &Lua, v: Value) -> mlua::Result<Value> {
    match &v {
        Value::Error(e) if !super::is_memory(e) => err_table(lua, &script_error_of(e)),
        _ => Ok(v),
    }
}

/// Raises an error table of the API again with its code. Returns for any other table.
pub(crate) fn raise(lua: &Lua, t: Table) -> mlua::Result<()> {
    if t.metatable() != Some(lua.named_registry_value::<Table>(ERROR)?) {
        return Ok(());
    }
    let (c, message): (String, String) = (t.raw_get("code")?, t.raw_get("message")?);
    Err(raised(&c, message))
}

/// An error a script raises. Codes the engine uses to stop a script are its own.
pub(crate) fn raised(c: &str, message: String) -> mlua::Error {
    let e = ScriptError::new(c, message);
    mlua::Error::external(if e.is_fatal() { ScriptError::new(&format!("script.{c}"), e.message) } else { e })
}

/// `value` on success; `nil, err` on an ordinary failure; raised when fatal.
pub(crate) fn respond(lua: &Lua, r: Result<Json, ScriptError>) -> mlua::Result<MultiValue> {
    match r {
        Ok(v) => Ok(MultiValue::from_iter([to_lua(lua, &v)?])),
        Err(e) if e.is_fatal() => Err(fatal(lua, e)),
        Err(e) => Ok(MultiValue::from_iter([Value::Nil, err_table(lua, &e)?])),
    }
}

/// Sends one request to the broker, counting it against the call limit.
pub(crate) async fn call(lua: &Lua, req: Request) -> Result<Json, ScriptError> {
    let (broker, control, max) = {
        let c = ctx(lua).map_err(|e| ScriptError::new(code::INTERNAL, e.to_string()))?;
        (c.broker.clone(), c.control.clone(), c.limits().max_calls)
    };
    if let Some(r) = control.reason() {
        return Err(r);
    }
    if control.calls.fetch_add(1, Ordering::Relaxed) >= max {
        return Err(ScriptError::new(code::LIMIT_CALLS, "the script made more calls than allowed"));
    }
    let place = Place::now(lua).map_err(|e| ScriptError::new(code::INTERNAL, e.to_string()))?;
    let fut = broker.call(req);
    drop(broker);
    match place {
        Some(p) => p.scope.wait(fut).await,
        None => fut.await,
    }
}

async fn call_respond(lua: Lua, req: Request) -> mlua::Result<MultiValue> {
    halted(&lua)?;
    let r = call(&lua, req).await;
    respond(&lua, r)
}

pub(crate) fn log(
    lua: &Lua,
    level: Level,
    message: String,
    host: Option<String>,
    fields: Option<Json>,
) -> mlua::Result<()> {
    halted(lua)?;
    let c = ctx(lua)?;
    c.broker.event(VmEvent::Log { level, message, host, fields });
    Ok(())
}

fn opt<T: mlua::FromLua>(t: &Option<Table>, key: &str) -> mlua::Result<Option<T>> {
    match t {
        Some(t) => t.get::<Option<T>>(key),
        None => Ok(None),
    }
}

/// Seconds from an options table, as milliseconds, with a default.
fn secs(t: &Option<Table>, key: &str, default: f64) -> mlua::Result<u64> {
    let s: f64 = opt(t, key)?.unwrap_or(default);
    if !s.is_finite() || s < 0.0 {
        return Err(mlua::Error::runtime(format!("{key} must be a positive number of seconds")));
    }
    Ok((s * 1000.0).min(u64::MAX as f64 / 2.0) as u64)
}

/// A host given as a host table (its `id`) or as an id or name.
fn host_key(v: &Value) -> mlua::Result<String> {
    match v {
        Value::String(s) => Ok(s.to_str()?.to_string()),
        Value::Table(t) => t
            .get::<Option<String>>("id")?
            .ok_or_else(|| mlua::Error::runtime("that table isn't a host (it has no id)")),
        _ => Err(mlua::Error::runtime("expected a host, or a host's name or id")),
    }
}

fn handle_of(v: &Json) -> u64 {
    v.get("handle").and_then(Json::as_u64).unwrap_or(0)
}

// ---- sessions ----

pub(crate) struct Session {
    handle: u64,
    host: Json,
}

impl UserData for Session {
    fn add_fields<F: UserDataFields<Self>>(f: &mut F) {
        f.add_field_method_get("host", |lua, this| to_lua(lua, &this.host));
        f.add_field_method_get("id", |_, this| Ok(this.handle));
    }
    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        m.add_async_method("execute", |lua, this, (command, o): (String, Option<Table>)| {
            let session = this.handle;
            async move {
                let timeout_ms = secs(&o, "timeout", 60.0)?;
                call_respond(lua, Request::Execute { session, command, timeout_ms }).await
            }
        });
        m.add_async_method("status", |lua, this, ()| {
            let session = this.handle;
            async move { call_respond(lua, Request::SessionStatus { session }).await }
        });
        m.add_async_method("disconnect", |lua, this, ()| {
            let session = this.handle;
            async move { call_respond(lua, Request::Disconnect { session }).await }
        });
        m.add_method("files", |_, this, ()| Ok(Files { session: this.handle }));
        m.add_meta_method("__tostring", |_, this, ()| {
            Ok(format!(
                "session {} ({})",
                this.handle,
                this.host.get("name").and_then(Json::as_str).unwrap_or("")
            ))
        });
    }
}

pub(crate) struct Files {
    session: u64,
}

impl UserData for Files {
    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        m.add_async_method("list", |lua, this, path: String| {
            let session = this.session;
            async move { call_respond(lua, Request::FilesList { session, path }).await }
        });
        m.add_async_method("stat", |lua, this, path: String| {
            let session = this.session;
            async move { call_respond(lua, Request::FilesStat { session, path }).await }
        });
        m.add_async_method("read_text", |lua, this, (path, o): (String, Option<Table>)| {
            let session = this.session;
            async move {
                let max = opt::<usize>(&o, "max")?.unwrap_or(usize::MAX);
                call_respond(lua, Request::FilesRead { session, path, max }).await
            }
        });
        m.add_async_method(
            "write_text",
            |lua, this, (path, text, o): (String, mlua::LuaString, Option<Table>)| {
                let session = this.session;
                async move {
                    let overwrite = opt::<bool>(&o, "overwrite")?.unwrap_or(false);
                    let text = text.to_str()?.to_string();
                    call_respond(lua, Request::FilesWrite { session, path, text, overwrite }).await
                }
            },
        );
        m.add_async_method("mkdir", |lua, this, path: String| {
            let session = this.session;
            async move { call_respond(lua, Request::FilesMkdir { session, path }).await }
        });
        m.add_async_method("rename", |lua, this, (from, to): (String, String)| {
            let session = this.session;
            async move { call_respond(lua, Request::FilesRename { session, from, to }).await }
        });
        m.add_async_method("checksum", |lua, this, path: String| {
            let session = this.session;
            async move { call_respond(lua, Request::FilesChecksum { session, path }).await }
        });
        m.add_async_method("download", |lua, this, (remote, local, o): (String, String, Option<Table>)| {
            let session = this.session;
            async move {
                let overwrite = opt::<bool>(&o, "overwrite")?.unwrap_or(false);
                call_respond(lua, Request::Download { session, remote, local, overwrite }).await
            }
        });
        m.add_async_method("upload", |lua, this, (local, remote, o): (String, String, Option<Table>)| {
            let session = this.session;
            async move {
                let overwrite = opt::<bool>(&o, "overwrite")?.unwrap_or(false);
                call_respond(lua, Request::Upload { session, local, remote, overwrite }).await
            }
        });
    }
}

// ---- terminals ----

pub(crate) struct Terminal {
    handle: u64,
    id: String,
}

impl UserData for Terminal {
    fn add_fields<F: UserDataFields<Self>>(f: &mut F) {
        f.add_field_method_get("id", |_, this| Ok(this.id.clone()));
    }
    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        m.add_async_method("send", |lua, this, text: String| {
            let terminal = this.handle;
            async move { call_respond(lua, Request::TerminalSend { terminal, text }).await }
        });
        m.add_async_method("send_line", |lua, this, text: String| {
            let terminal = this.handle;
            async move { call_respond(lua, Request::TerminalSend { terminal, text: format!("{text}\r") }).await }
        });
        m.add_async_method("read", |lua, this, o: Option<Table>| {
            let terminal = this.handle;
            async move {
                let lines = opt::<usize>(&o, "lines")?.unwrap_or(50).min(5000);
                call_respond(lua, Request::TerminalRead { terminal, lines }).await
            }
        });
        m.add_async_method("wait_for", |lua, this, (needle, o): (String, Option<Table>)| {
            let terminal = this.handle;
            async move {
                let timeout_ms = secs(&o, "timeout", 30.0)?;
                call_respond(lua, Request::TerminalWait { terminal, needle, regex: false, timeout_ms }).await
            }
        });
        m.add_async_method("wait_for_pattern", |lua, this, (needle, o): (String, Option<Table>)| {
            let terminal = this.handle;
            async move {
                let timeout_ms = secs(&o, "timeout", 30.0)?;
                call_respond(lua, Request::TerminalWait { terminal, needle, regex: true, timeout_ms }).await
            }
        });
        m.add_async_method("release", |lua, this, ()| {
            let terminal = this.handle;
            async move { call_respond(lua, Request::TerminalRelease { terminal }).await }
        });
    }
}

// ---- reports ----

/// A report being put together. What is copied into it isn't in Lua's own memory, where its limit would count it,
/// so everything is counted here before it is copied: one long text may be in a script's table many times.
#[derive(Default)]
pub(crate) struct Report {
    data: ReportData,
    /// What the rows take as JSON.
    rows: usize,
    /// What the title and the names of the columns take.
    head: usize,
}

const MAX_REPORT_BYTES: usize = 16 << 20;

fn too_big(lua: &Lua) -> mlua::Error {
    fatal(lua, ScriptError::new(code::LIMIT_SIZE, "the report is larger than 16 MiB"))
}

impl Report {
    /// With the title and the columns from an options table.
    fn new(lua: &Lua, o: &Option<Table>) -> mlua::Result<Self> {
        let mut report = Self::default();
        if let Some(title) = opt::<mlua::LuaString>(o, "title")? {
            report.head = title.as_bytes().len();
            if report.head > MAX_REPORT_BYTES {
                return Err(too_big(lua));
            }
            report.data.title = title.to_str()?.to_owned();
        }
        if let Some(columns) = opt::<Table>(o, "columns")? {
            report.set_columns(lua, &columns)?;
        }
        Ok(report)
    }
    fn set_columns(&mut self, lua: &Lua, names: &Table) -> mlua::Result<()> {
        // The ones it had go.
        let mut head = self.data.title.len();
        let mut columns = Vec::new();
        for name in names.sequence_values::<mlua::LuaString>() {
            let name = name?;
            // With its quotes and comma, as in a row: an empty name counts too.
            head = head.saturating_add(name.as_bytes().len()).saturating_add(3);
            if self.rows.saturating_add(head) > MAX_REPORT_BYTES {
                return Err(too_big(lua));
            }
            columns.push(name.to_str()?.to_owned());
        }
        (self.data.columns, self.head) = (columns, head);
        Ok(())
    }
    fn add(&mut self, lua: &Lua, row: &Table) -> mlua::Result<()> {
        let mut out = serde_json::Map::new();
        // As JSON: the two braces, then the quotes, colon and comma of each cell.
        let mut left = MAX_REPORT_BYTES.checked_sub(self.rows + self.head + 2).ok_or_else(|| too_big(lua))?;
        for pair in row.pairs::<Value, Value>() {
            let (k, v) = pair?;
            let key = match k {
                Value::String(s) => s,
                Value::Integer(_) | Value::Number(_) => {
                    lua.coerce_string(k)?.ok_or_else(|| mlua::Error::runtime("a column has no name"))?
                }
                _ => return Err(mlua::Error::runtime("report columns are named with text")),
            };
            left = left.checked_sub(key.as_bytes().len() + 4).ok_or_else(|| too_big(lua))?;
            let cell = to_cell(&v, left).map_err(|e| match e {
                NoCell::TooLong => too_big(lua),
                NoCell::Other(e) => mlua::Error::runtime(e),
            })?;
            left = left.checked_sub(cell.to_string().len()).ok_or_else(|| too_big(lua))?;
            out.insert(key.to_string_lossy(), cell);
        }
        self.rows = MAX_REPORT_BYTES - self.head - left;
        self.data.rows.push(out);
        Ok(())
    }
    fn columns(&self) -> ReportData {
        let mut d = self.data.clone();
        if d.columns.is_empty() {
            d.columns = columns(&d.rows);
        }
        d
    }
}

/// Every column any row has, in order.
pub(super) fn columns(rows: &[serde_json::Map<String, Json>]) -> Vec<String> {
    let all: BTreeSet<&String> = rows.iter().flat_map(|r| r.keys()).collect();
    all.into_iter().cloned().collect()
}

async fn export(
    lua: Lua,
    data: ReportData,
    format: ReportFormat,
    path: Option<String>,
) -> mlua::Result<MultiValue> {
    call_respond(lua, Request::ExportReport { report: data, format, path }).await
}

impl UserData for Report {
    fn add_fields<F: UserDataFields<Self>>(f: &mut F) {
        f.add_field_method_get("title", |_, this| Ok(this.data.title.clone()));
        f.add_field_method_get("count", |_, this| Ok(this.data.rows.len()));
    }
    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        m.add_method_mut("add", |lua, this, row: Table| {
            halted(lua)?;
            this.add(lua, &row)?;
            Ok(this.data.rows.len())
        });
        m.add_method_mut("columns", |lua, this, names: Table| this.set_columns(lua, &names));
        m.add_method("rows", |lua, this, ()| {
            to_lua(lua, &Json::Array(this.data.rows.iter().cloned().map(Json::Object).collect()))
        });
        m.add_async_method("show", |lua, this, ()| {
            let report = this.columns();
            async move { call_respond(lua, Request::ShowReport { report }).await }
        });
        for (name, format) in [
            ("export_csv", ReportFormat::Csv),
            ("export_json", ReportFormat::Json),
            ("export_markdown", ReportFormat::Markdown),
            ("export_html", ReportFormat::Html),
        ] {
            m.add_async_method(name, move |lua, this, path: Option<String>| {
                let data = this.columns();
                async move { export(lua, data, format, path).await }
            });
        }
    }
}

// ---- installing ----

fn set_async<F, A, FR>(lua: &Lua, t: &Table, name: &str, f: F) -> mlua::Result<()>
where
    F: Fn(Lua, A) -> FR + 'static,
    A: mlua::FromLuaMulti,
    FR: std::future::Future<Output = mlua::Result<MultiValue>> + 'static,
{
    t.set(name, lua.create_async_function(f)?)
}

pub(super) fn install(lua: &Lua) -> mlua::Result<()> {
    let sg = lua.create_table()?;
    let (info, params, interactive) = {
        let c = ctx(lua)?;
        let info = lua.create_table()?;
        info.set("id", c.job.script_id.as_str())?;
        info.set("name", c.job.script_name.as_str())?;
        info.set("version", c.job.script_version.as_str())?;
        info.set("execution_id", c.job.execution_id.as_str())?;
        (info, to_lua(lua, &Json::Object(c.job.params.clone()))?, c.job.interactive)
    };
    sg.set("api_version", crate::metadata::API_VERSION)?;
    sg.set("version", env!("CARGO_PKG_VERSION"))?;
    sg.set("script", info)?;
    sg.set("params", params)?;
    sg.set("interactive", interactive)?;

    // hosts and groups
    let hosts = lua.create_table()?;
    set_async(lua, &hosts, "list", |lua, ()| call_respond(lua, Request::HostsList))?;
    set_async(lua, &hosts, "find", |lua, filter: Option<Table>| async move {
        let filter: HostFilter = match filter {
            Some(t) => lua_filter(&lua, t)?,
            None => HostFilter::default(),
        };
        call_respond(lua, Request::HostsFind { filter }).await
    })?;
    set_async(lua, &hosts, "get", |lua, name: String| call_respond(lua, Request::HostsGet { name }))?;
    set_async(lua, &hosts, "selected", |lua, ()| call_respond(lua, Request::HostsSelected))?;
    sg.set("hosts", hosts)?;
    let groups = lua.create_table()?;
    set_async(lua, &groups, "list", |lua, ()| call_respond(lua, Request::GroupsList))?;
    sg.set("groups", groups)?;

    // sessions
    let sessions = lua.create_table()?;
    sessions.set(
        "connect",
        lua.create_async_function(|lua, (host, o): (Value, Option<Table>)| async move {
            halted(&lua)?;
            let host = host_key(&host)?;
            let reuse = opt::<bool>(&o, "reuse")?.unwrap_or(false);
            let timeout_ms = secs(&o, "timeout", 30.0)?;
            match call(&lua, Request::Connect { host, reuse, timeout_ms }).await {
                Ok(v) => {
                    let s =
                        Session { handle: handle_of(&v), host: v.get("host").cloned().unwrap_or(Json::Null) };
                    Ok(MultiValue::from_iter([Value::UserData(lua.create_userdata(s)?)]))
                }
                Err(e) => respond(&lua, Err(e)),
            }
        })?,
    )?;
    sg.set("sessions", sessions)?;

    // terminals the person selected
    let terminal = lua.create_table()?;
    set_async(lua, &terminal, "list", |lua, ()| call_respond(lua, Request::TerminalsList))?;
    terminal.set(
        "attach",
        lua.create_async_function(|lua, id: String| async move {
            halted(&lua)?;
            match call(&lua, Request::TerminalAttach { id: id.clone() }).await {
                Ok(v) => {
                    let t = Terminal { handle: handle_of(&v), id };
                    Ok(MultiValue::from_iter([Value::UserData(lua.create_userdata(t)?)]))
                }
                Err(e) => respond(&lua, Err(e)),
            }
        })?,
    )?;
    sg.set("terminal", terminal)?;

    // local files
    let fs = lua.create_table()?;
    set_async(lua, &fs, "list", |lua, path: String| call_respond(lua, Request::LocalList { path }))?;
    set_async(lua, &fs, "read_text", |lua, (path, o): (String, Option<Table>)| async move {
        let max = opt::<usize>(&o, "max")?.unwrap_or(usize::MAX);
        call_respond(lua, Request::LocalRead { path, max }).await
    })?;
    set_async(
        lua,
        &fs,
        "write_text",
        |lua, (path, text, o): (String, mlua::LuaString, Option<Table>)| async move {
            let overwrite = opt::<bool>(&o, "overwrite")?.unwrap_or(false);
            let text = text.to_str()?.to_string();
            call_respond(lua, Request::LocalWrite { path, text, overwrite }).await
        },
    )?;
    sg.set("fs", fs)?;

    // user interaction
    let ui = lua.create_table()?;
    set_async(lua, &ui, "input", |lua, (prompt, default): (String, Option<String>)| {
        ask(lua, Interaction::Text { prompt, default })
    })?;
    set_async(
        lua,
        &ui,
        "number",
        |lua, (prompt, default, o): (String, Option<f64>, Option<Table>)| async move {
            let (min, max) = (opt::<f64>(&o, "min")?, opt::<f64>(&o, "max")?);
            if [default, min, max].into_iter().flatten().any(|n| !n.is_finite()) {
                return Err(mlua::Error::runtime("ui.number: default, min and max must be finite numbers"));
            }
            ask(lua, Interaction::Number { prompt, default, min, max }).await
        },
    )?;
    set_async(
        lua,
        &ui,
        "select",
        |lua, (prompt, options, default): (String, Vec<String>, Option<String>)| {
            ask(lua, Interaction::Select { prompt, options, default })
        },
    )?;
    set_async(
        lua,
        &ui,
        "multi_select",
        |lua, (prompt, options, default): (String, Vec<String>, Option<Vec<String>>)| {
            ask(lua, Interaction::MultiSelect { prompt, options, default: default.unwrap_or_default() })
        },
    )?;
    set_async(lua, &ui, "checkbox", |lua, (prompt, default): (String, Option<bool>)| {
        ask(lua, Interaction::Checkbox { prompt, default: default.unwrap_or(false) })
    })?;
    set_async(lua, &ui, "confirm", |lua, prompt: String| ask(lua, Interaction::Confirm { prompt }))?;
    set_async(lua, &ui, "file", |lua, prompt: String| ask(lua, Interaction::OpenFile { prompt }))?;
    set_async(lua, &ui, "save_file", |lua, (prompt, suggested): (String, Option<String>)| {
        ask(lua, Interaction::SaveFile { prompt, suggested: suggested.unwrap_or_default() })
    })?;
    set_async(lua, &ui, "directory", |lua, prompt: String| ask(lua, Interaction::Directory { prompt }))?;
    set_async(lua, &ui, "notify", |lua, message: String| call_respond(lua, Request::Notify { message }))?;
    set_async(lua, &ui, "table", |lua, (rows, o): (Table, Option<Table>)| async move {
        let mut report = Report::new(&lua, &o)?;
        for row in rows.sequence_values::<Table>() {
            report.add(&lua, &row?)?;
        }
        call_respond(lua, Request::ShowReport { report: report.columns() }).await
    })?;
    ui.set("progress", lua.create_function(progress)?)?;
    sg.set("ui", ui)?;
    sg.set("progress", lua.create_function(progress)?)?;

    // logging
    let logt = lua.create_table()?;
    for (name, level) in
        [("debug", Level::Debug), ("info", Level::Info), ("warn", Level::Warn), ("error", Level::Error)]
    {
        logt.set(
            name,
            lua.create_function(move |lua, (msg, fields): (Value, Option<Table>)| {
                let text = match &msg {
                    Value::String(s) => s.to_string_lossy(),
                    other => to_json(other).map(|j| j.to_string()).unwrap_or_else(|_| format!("{other:?}")),
                };
                let (host, fields) = match fields {
                    Some(t) => {
                        let host: Option<String> = t.get("host")?;
                        (host, Some(to_json(&Value::Table(t)).map_err(mlua::Error::runtime)?))
                    }
                    None => (None, None),
                };
                log(lua, level, text, host, fields)
            })?,
        )?;
    }
    sg.set("log", logt)?;

    // reports
    let report = lua.create_table()?;
    report.set(
        "new",
        lua.create_function(|lua, o: Option<Table>| {
            halted(lua)?;
            lua.create_userdata(Report::new(lua, &o)?)
        })?,
    )?;
    sg.set("report", report)?;

    // modules
    lua.globals().set("require", lua.create_async_function(require)?)?;

    super::parallel::install(lua, &sg)?;
    super::util::install(lua, &sg)?;
    lua.globals().set("shellglow", sg)?;
    Ok(())
}

fn lua_filter(lua: &Lua, t: Table) -> mlua::Result<HostFilter> {
    let j = to_json(&Value::Table(t)).map_err(mlua::Error::runtime)?;
    let _ = lua;
    serde_json::from_value(j).map_err(|e| mlua::Error::runtime(format!("hosts.find: {e}")))
}

async fn ask(lua: Lua, interaction: Interaction) -> mlua::Result<MultiValue> {
    halted(&lua)?;
    let r = call(&lua, Request::Ask { interaction }).await;
    match r {
        // A dismissed question is nil, with the reason.
        Ok(Json::Null) => Ok(MultiValue::from_iter([
            Value::Nil,
            err_table(&lua, &ScriptError::new(code::INTERACTION_CANCELLED, "the question was dismissed"))?,
        ])),
        other => respond(&lua, other),
    }
}

fn progress(lua: &Lua, (done, total, message): (f64, Option<f64>, Option<String>)) -> mlua::Result<()> {
    halted(lua)?;
    let c = ctx(lua)?;
    let (done, total) = match total {
        Some(t) => (done.max(0.0) as u64, Some(t.max(0.0) as u64)),
        // A fraction from 0 to 1.
        None if (0.0..=1.0).contains(&done) => ((done * 1000.0) as u64, Some(1000)),
        None => (done.max(0.0) as u64, None),
    };
    c.broker.event(VmEvent::Progress { done, total, message });
    Ok(())
}

/// A module being loaded.
pub(crate) struct Loading {
    /// The modules its code waits for now.
    needs: Vec<String>,
    /// Closed once it is loaded, or failed to.
    done: tokio::sync::watch::Receiver<()>,
}

/// Ends a module's loading however it ends, dropped halfway too.
struct Load {
    lua: Lua,
    name: String,
    _done: tokio::sync::watch::Sender<()>,
}

impl Drop for Load {
    fn drop(&mut self) {
        if let Ok(c) = ctx(&self.lua) {
            c.loading.borrow_mut().remove(&self.name);
        }
    }
}

/// Notes that the code of `module` waits for another module, until it doesn't.
struct Need {
    lua: Lua,
    module: Option<String>,
    name: String,
}

impl Need {
    fn new(lua: &Lua, module: Option<String>, name: &str) -> mlua::Result<Self> {
        if let Some(m) = &module
            && let Some(l) = ctx(lua)?.loading.borrow_mut().get_mut(m)
        {
            l.needs.push(name.to_string());
        }
        Ok(Self { lua: lua.clone(), module, name: name.to_string() })
    }
}

impl Drop for Need {
    fn drop(&mut self) {
        let (Some(m), Ok(c)) = (&self.module, ctx(&self.lua)) else { return };
        if let Some(l) = c.loading.borrow_mut().get_mut(m)
            && let Some(i) = l.needs.iter().position(|n| *n == self.name)
        {
            l.needs.swap_remove(i);
        }
    }
}

/// Whether loading `from` waits, however indirectly, for `to`.
fn waits_for(all: &HashMap<String, Loading>, from: &str, to: &str) -> bool {
    let (mut seen, mut left) = (BTreeSet::new(), vec![from]);
    while let Some(n) = left.pop() {
        if n == to {
            return true;
        }
        if seen.insert(n)
            && let Some(l) = all.get(n)
        {
            left.extend(l.needs.iter().map(String::as_str));
        }
    }
    false
}

/// `require(name)`: only modules the engine resolved, checked and hashed before the run.
async fn require(lua: Lua, name: String) -> mlua::Result<Value> {
    halted(&lua)?;
    if name == "shellglow" {
        return lua.globals().raw_get("shellglow");
    }
    let loaded: Table = match lua.named_registry_value::<Option<Table>>("shellglow.loaded")? {
        Some(t) => t,
        None => {
            let t = lua.create_table()?;
            lua.set_named_registry_value("shellglow.loaded", &t)?;
            t
        }
    };
    let place = Place::now(&lua)?;
    let module = place.as_ref().and_then(|p| p.module.clone());
    loop {
        if let Some(v) = loaded.get::<Option<Value>>(name.as_str())? {
            return Ok(v);
        }
        let mut done = {
            let c = ctx(&lua)?;
            let all = c.loading.borrow();
            let Some(l) = all.get(&name) else { break };
            // Two that wait for each other would wait for ever. In a coroutine the script made, nobody knows
            // what it is part of, so it never waits.
            if place.is_none() || module.as_ref().is_some_and(|m| waits_for(&all, &name, m)) {
                return Err(mlua::Error::runtime(format!("module '{name}' requires itself")));
            }
            l.done.clone()
        };
        // Another item of `shellglow.parallel` is loading it: wait for that. If it fails, this one tries too.
        let need = Need::new(&lua, module.clone(), &name)?;
        while done.changed().await.is_ok() {}
        drop(need);
        halted(&lua)?;
    }
    let source = {
        let c = ctx(&lua)?;
        match c.job.modules.get(&name) {
            Some(s) => s.clone(),
            None => {
                return Err(mlua::Error::runtime(format!(
                    "module '{name}' isn't available: modules come from the script library's modules folder"
                )));
            }
        }
    };
    let _need = Need::new(&lua, module, &name)?;
    let (tx, done) = tokio::sync::watch::channel(());
    ctx(&lua)?.loading.borrow_mut().insert(name.clone(), Loading { needs: Vec::new(), done });
    let load = Load { lua: lua.clone(), name: name.clone(), _done: tx };
    let f: Function = lua
        .load(source)
        .set_name(format!("=module:{name}"))
        .set_mode(mlua::chunk::ChunkMode::Text)
        .into_function()?;
    let th = lua.create_thread(f)?;
    let inner = Place {
        depth: place.as_ref().map_or(0, |p| p.depth),
        module: Some(name.clone()),
        scope: place.map(|p| p.scope.child()).unwrap_or_default(),
    };
    let _placed = Placed::new(&lua, &th, inner)?;
    let v = match th.into_async::<Value>(name.clone())?.await? {
        Value::Nil => Value::Boolean(true),
        v => v,
    };
    loaded.set(name.as_str(), v.clone())?;
    drop(load);
    Ok(v)
}

/// `shellglow.errors.of(e)`: any caught error as `{ code, message }`.
pub(crate) fn error_of(lua: &Lua, v: Value) -> mlua::Result<Value> {
    let e = match &v {
        Value::Error(e) => script_error_of(e),
        Value::String(s) => ScriptError::new(code::RUNTIME, s.to_string_lossy()),
        Value::Table(t) => {
            let code: Option<String> = t.get("code")?;
            let message: Option<String> = t.get("message")?;
            ScriptError::new(code.as_deref().unwrap_or(code::RUNTIME), message.unwrap_or_default())
        }
        Value::UserData(_) => {
            ScriptError::new(code::RUNTIME, v.to_string().unwrap_or_else(|_| "error".into()))
        }
        other => ScriptError::new(code::RUNTIME, format!("{other:?}")),
    };
    err_table(lua, &e)
}
