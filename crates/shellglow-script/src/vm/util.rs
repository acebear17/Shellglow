// SPDX-License-Identifier: GPL-3.0-only
//! Safe utilities: JSON, CSV, time, strings, regular expressions, Base64, UUIDs, hashes, sleep, timers and
//! structured errors. None reaches outside the VM, and each is bounded.

use super::api::{ctx, err_table, error_of, raised};
use super::convert::{to_json, to_lua};
use super::halted;
use crate::error::{ScriptError, code};
use crate::zone::Zone;
use base64::Engine as _;
use mlua::{Lua, MultiValue, Table, Value};
use sha2::{Digest, Sha256, Sha512};
use std::time::{Duration, Instant};
use time::{OffsetDateTime, UtcOffset};

fn bad(lua: &Lua, c: &str, msg: impl Into<String>) -> mlua::Result<MultiValue> {
    Ok(MultiValue::from_iter([Value::Nil, err_table(lua, &ScriptError::new(c, msg))?]))
}

fn regex(pattern: &str) -> Result<regex::Regex, String> {
    regex::RegexBuilder::new(pattern)
        .size_limit(1 << 20)
        .dfa_size_limit(1 << 20)
        .build()
        .map_err(|e| e.to_string())
}

fn offset_at(unix: i64) -> UtcOffset {
    UtcOffset::from_whole_seconds(crate::zone::LocalZone.offset_at(unix)).unwrap_or(UtcOffset::UTC)
}

fn date_of(ts: f64, utc: bool) -> mlua::Result<OffsetDateTime> {
    let secs = ts.floor() as i64;
    let d = OffsetDateTime::from_unix_timestamp(secs).map_err(|e| mlua::Error::runtime(e.to_string()))?;
    Ok(if utc { d } else { d.to_offset(offset_at(secs)) })
}

const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// The common `strftime` conversions.
pub(crate) fn strftime(d: OffsetDateTime, fmt: &str) -> Result<String, String> {
    let mut out = String::new();
    let mut it = fmt.chars();
    let day = DAYS.get(d.weekday().number_days_from_monday() as usize).copied().unwrap_or("");
    let month = MONTHS.get(usize::from(u8::from(d.month())).saturating_sub(1)).copied().unwrap_or("");
    let h12 = match d.hour() % 12 {
        0 => 12,
        h => h,
    };
    let off = d.offset();
    let (oh, om) = (off.whole_hours(), off.minutes_past_hour().abs());
    while let Some(c) = it.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        let s = match it.next() {
            Some('Y') => d.year().to_string(),
            Some('y') => format!("{:02}", d.year().rem_euclid(100)),
            Some('m') => format!("{:02}", u8::from(d.month())),
            Some('d') => format!("{:02}", d.day()),
            Some('e') => format!("{:2}", d.day()),
            Some('H') => format!("{:02}", d.hour()),
            Some('I') => format!("{h12:02}"),
            Some('M') => format!("{:02}", d.minute()),
            Some('S') => format!("{:02}", d.second()),
            Some('p') => if d.hour() < 12 { "AM" } else { "PM" }.to_string(),
            Some('j') => format!("{:03}", d.ordinal()),
            Some('a') => day.chars().take(3).collect(),
            Some('A') => day.to_string(),
            Some('b') => month.chars().take(3).collect(),
            Some('B') => month.to_string(),
            Some('F') => format!("{}-{:02}-{:02}", d.year(), u8::from(d.month()), d.day()),
            Some('T') | Some('X') => format!("{:02}:{:02}:{:02}", d.hour(), d.minute(), d.second()),
            Some('x') => format!("{:02}/{:02}/{:02}", u8::from(d.month()), d.day(), d.year().rem_euclid(100)),
            Some('c') => format!(
                "{} {} {:2} {:02}:{:02}:{:02} {}",
                day.chars().take(3).collect::<String>(),
                month.chars().take(3).collect::<String>(),
                d.day(),
                d.hour(),
                d.minute(),
                d.second(),
                d.year()
            ),
            Some('z') => format!("{}{:02}{:02}", if off.is_negative() { '-' } else { '+' }, oh.abs(), om),
            Some('Z') => {
                if off.is_utc() {
                    "UTC".into()
                } else {
                    format!("UTC{}{:02}:{:02}", if off.is_negative() { '-' } else { '+' }, oh.abs(), om)
                }
            }
            Some('%') => "%".into(),
            Some(o) => return Err(format!("'%{o}' isn't a supported date conversion")),
            None => return Err("a date format ends in '%'".into()),
        };
        out.push_str(&s);
    }
    Ok(out)
}

fn date_table(lua: &Lua, d: OffsetDateTime) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    t.set("year", d.year())?;
    t.set("month", u8::from(d.month()))?;
    t.set("day", d.day())?;
    t.set("hour", d.hour())?;
    t.set("min", d.minute())?;
    t.set("sec", d.second())?;
    t.set("wday", d.weekday().number_days_from_sunday() + 1)?;
    t.set("yday", d.ordinal())?;
    t.set("isdst", false)?;
    Ok(t)
}

fn now() -> f64 {
    OffsetDateTime::now_utc().unix_timestamp_nanos() as f64 / 1e9
}

/// The most text one of these functions makes: it is made outside Lua's own memory, where its limit would
/// count it.
const MAX_TEXT: usize = 32 << 20;

/// Replaces the first `limit` matches, or every one.
fn replace(r: &regex::Regex, text: &str, with: &str, limit: Option<usize>) -> Result<String, String> {
    let too_long = || format!("the text would be longer than {MAX_TEXT} bytes");
    // Each reference adds at most the match it is about.
    let refs = with.matches('$').count();
    let mut out = String::new();
    let mut from = 0;
    for c in r.captures_iter(text).take(limit.unwrap_or(usize::MAX)) {
        let Some(m) = c.get(0) else { continue };
        let before = text.get(from..m.start()).unwrap_or_default();
        let most = refs.saturating_mul(m.len()).saturating_add(with.len() + before.len());
        if out.len().saturating_add(most) > MAX_TEXT {
            return Err(too_long());
        }
        out.push_str(before);
        c.expand(with, &mut out);
        from = m.end();
    }
    let rest = text.get(from..).unwrap_or_default();
    if out.len() + rest.len() > MAX_TEXT.max(text.len()) {
        return Err(too_long());
    }
    out.push_str(rest);
    Ok(out)
}

/// RFC 3339, or `YYYY-MM-DD[ HH:MM[:SS]]` read as UTC.
fn parse_time(text: &str) -> Option<i64> {
    let t = text.trim();
    if let Ok(d) = OffsetDateTime::parse(t, &time::format_description::well_known::Rfc3339) {
        return Some(d.unix_timestamp());
    }
    let (date, clock) = t.split_once([' ', 'T']).unwrap_or((t, "00:00:00"));
    let number = |p: &str| p.bytes().all(|b| b.is_ascii_digit()).then(|| p.parse::<i32>().ok()).flatten();
    let [y, m, d] = *date.split('-').map(number).collect::<Option<Vec<i32>>>()? else { return None };
    let clock = clock.strip_suffix('Z').unwrap_or(clock).split(':');
    let clock = clock.map(|p| u8::try_from(number(p)?).ok()).collect::<Option<Vec<u8>>>()?;
    let (hh, mm, ss) = match *clock {
        [h, m] => (h, m, 0),
        [h, m, s] => (h, m, s),
        _ => return None,
    };
    let date = time::Date::from_calendar_date(
        y,
        time::Month::try_from(u8::try_from(m).ok()?).ok()?,
        u8::try_from(d).ok()?,
    )
    .ok()?;
    let clock = time::Time::from_hms(hh, mm, ss).ok()?;
    Some(time::PrimitiveDateTime::new(date, clock).assume_utc().unix_timestamp())
}

/// RFC 4180 CSV into rows of fields.
pub(crate) fn csv_rows(text: &str, sep: char) -> Result<Vec<Vec<String>>, String> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut it = text.chars().peekable();
    let mut any = false;
    while let Some(c) = it.next() {
        any = true;
        if quoted {
            match c {
                '"' if it.peek() == Some(&'"') => {
                    field.push('"');
                    it.next();
                }
                '"' => quoted = false,
                c => field.push(c),
            }
            continue;
        }
        match c {
            '"' if field.is_empty() => quoted = true,
            c if c == sep => row.push(std::mem::take(&mut field)),
            '\r' if it.peek() == Some(&'\n') => {}
            '\n' | '\r' => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
                any = false;
            }
            c => field.push(c),
        }
    }
    if quoted {
        return Err("a quoted field isn't closed".into());
    }
    if any {
        row.push(field);
        rows.push(row);
    }
    Ok(rows)
}

pub(super) fn install(lua: &Lua, sg: &Table) -> mlua::Result<()> {
    // json
    let json = lua.create_table()?;
    json.set(
        "encode",
        lua.create_function(|lua, (v, o): (Value, Option<Table>)| {
            halted(lua)?;
            let pretty = o.map(|t| t.get::<Option<bool>>("pretty")).transpose()?.flatten().unwrap_or(false);
            let j = to_json(&v).map_err(mlua::Error::runtime)?;
            let text = if pretty { serde_json::to_string_pretty(&j) } else { serde_json::to_string(&j) };
            text.map_err(|e| mlua::Error::runtime(e.to_string()))
        })?,
    )?;
    json.set(
        "decode",
        lua.create_function(|lua, text: mlua::LuaString| {
            halted(lua)?;
            match serde_json::from_slice::<serde_json::Value>(&text.as_bytes()) {
                Ok(v) => Ok(MultiValue::from_iter([to_lua(lua, &v)?])),
                Err(e) => bad(lua, code::INVALID_ARGUMENT, format!("not valid JSON: {e}")),
            }
        })?,
    )?;
    sg.set("json", json)?;

    // csv
    let csv = lua.create_table()?;
    csv.set(
        "parse",
        lua.create_function(|lua, (text, o): (String, Option<Table>)| {
            halted(lua)?;
            let header =
                o.as_ref().map(|t| t.get::<Option<bool>>("header")).transpose()?.flatten().unwrap_or(true);
            let sep = o
                .as_ref()
                .map(|t| t.get::<Option<String>>("separator"))
                .transpose()?
                .flatten()
                .and_then(|s| s.chars().next())
                .unwrap_or(',');
            let rows = match csv_rows(&text, sep) {
                Ok(r) => r,
                Err(e) => return bad(lua, code::INVALID_ARGUMENT, e),
            };
            let out = lua.create_table()?;
            let mut it = rows.into_iter();
            let names = if header { it.next().unwrap_or_default() } else { Vec::new() };
            for (i, r) in it.enumerate() {
                let t = lua.create_table()?;
                for (j, f) in r.into_iter().enumerate() {
                    match names.get(j) {
                        Some(n) if header => t.set(n.as_str(), f)?,
                        _ => t.raw_set(j + 1, f)?,
                    }
                }
                out.raw_set(i + 1, t)?;
            }
            Ok(MultiValue::from_iter([Value::Table(out)]))
        })?,
    )?;
    csv.set(
        "encode",
        lua.create_function(|lua, (rows, o): (Table, Option<Table>)| {
            halted(lua)?;
            let mut data = crate::protocol::ReportData::default();
            if let Some(cols) = o.map(|t| t.get::<Option<Vec<String>>>("columns")).transpose()?.flatten() {
                data.columns = cols;
            }
            let mut size = 0usize;
            for r in rows.sequence_values::<Value>() {
                let serde_json::Value::Object(m) = to_json(&r?).map_err(mlua::Error::runtime)? else {
                    let m = "csv.encode takes a list of rows whose keys are the column names";
                    return Err(mlua::Error::runtime(m));
                };
                size += m.iter().map(|(k, v)| k.len() + v.as_str().map_or(8, str::len)).sum::<usize>();
                if size > MAX_TEXT {
                    return Err(mlua::Error::runtime(format!("the rows have more than {MAX_TEXT} bytes")));
                }
                data.rows.push(m);
            }
            if data.columns.is_empty() {
                data.columns = super::api::columns(&data.rows);
            }
            crate::report::to_csv(&data, MAX_TEXT)
                .map_err(|_| mlua::Error::runtime(format!("the CSV would be longer than {MAX_TEXT} bytes")))
        })?,
    )?;
    sg.set("csv", csv)?;

    // time
    let t = lua.create_table()?;
    t.set("now", lua.create_function(|_, ()| Ok(now()))?)?;
    t.set("unix", lua.create_function(|_, ()| Ok(OffsetDateTime::now_utc().unix_timestamp()))?)?;
    t.set(
        "format",
        lua.create_function(|_, (ts, fmt, o): (Option<f64>, Option<String>, Option<Table>)| {
            let utc = o.map(|t| t.get::<Option<bool>>("utc")).transpose()?.flatten().unwrap_or(false);
            let d = date_of(ts.unwrap_or_else(now), utc)?;
            strftime(d, fmt.as_deref().unwrap_or("%Y-%m-%d %H:%M:%S")).map_err(mlua::Error::runtime)
        })?,
    )?;
    t.set(
        "iso",
        lua.create_function(|_, ts: Option<f64>| {
            let d = date_of(ts.unwrap_or_else(now), true)?;
            d.format(&time::format_description::well_known::Rfc3339)
                .map_err(|e| mlua::Error::runtime(e.to_string()))
        })?,
    )?;
    t.set(
        "parse",
        lua.create_function(|lua, text: String| match parse_time(&text) {
            Some(ts) => Ok(MultiValue::from_iter([Value::Integer(ts)])),
            None => bad(lua, code::INVALID_ARGUMENT, format!("'{text}' isn't a date and time")),
        })?,
    )?;
    sg.set("time", t)?;

    // strings
    let s = lua.create_table()?;
    s.set(
        "split",
        lua.create_function(|_, (text, sep): (String, Option<String>)| {
            let sep = sep.unwrap_or_else(|| ",".into());
            let parts: Vec<String> = if sep.is_empty() {
                text.chars().map(String::from).collect()
            } else {
                text.split(sep.as_str()).map(str::to_string).collect()
            };
            Ok(parts)
        })?,
    )?;
    s.set("trim", lua.create_function(|_, t: String| Ok(t.trim().to_string()))?)?;
    s.set("ltrim", lua.create_function(|_, t: String| Ok(t.trim_start().to_string()))?)?;
    s.set("rtrim", lua.create_function(|_, t: String| Ok(t.trim_end().to_string()))?)?;
    s.set("starts_with", lua.create_function(|_, (t, p): (String, String)| Ok(t.starts_with(&p)))?)?;
    s.set("ends_with", lua.create_function(|_, (t, p): (String, String)| Ok(t.ends_with(&p)))?)?;
    s.set("contains", lua.create_function(|_, (t, p): (String, String)| Ok(t.contains(&p)))?)?;
    s.set(
        "lines",
        lua.create_function(|_, t: String| Ok(t.lines().map(str::to_string).collect::<Vec<_>>()))?,
    )?;
    s.set(
        "pad",
        lua.create_function(|_, (t, width, right): (String, usize, Option<bool>)| {
            let n = t.chars().count();
            let fill = " ".repeat(width.min(10_000).saturating_sub(n));
            Ok(if right.unwrap_or(true) { format!("{t}{fill}") } else { format!("{fill}{t}") })
        })?,
    )?;
    sg.set("str", s)?;

    // regular expressions (linear time)
    let re = lua.create_table()?;
    re.set(
        "is_match",
        lua.create_function(|_, (p, text): (String, String)| {
            regex(&p).map(|r| r.is_match(&text)).map_err(mlua::Error::runtime)
        })?,
    )?;
    re.set(
        "find",
        lua.create_function(|lua, (p, text): (String, String)| {
            let r = regex(&p).map_err(mlua::Error::runtime)?;
            match r.find(&text) {
                Some(m) => {
                    let t = lua.create_table()?;
                    t.set("start", m.start() + 1)?;
                    t.set("stop", m.end())?;
                    t.set("text", m.as_str())?;
                    Ok(Value::Table(t))
                }
                None => Ok(Value::Nil),
            }
        })?,
    )?;
    re.set(
        "find_all",
        lua.create_function(|_, (p, text, limit): (String, String, Option<usize>)| {
            let r = regex(&p).map_err(mlua::Error::runtime)?;
            Ok(r.find_iter(&text)
                .take(limit.unwrap_or(100_000))
                .map(|m| m.as_str().to_string())
                .collect::<Vec<_>>())
        })?,
    )?;
    re.set(
        "captures",
        lua.create_function(|lua, (p, text): (String, String)| {
            let r = regex(&p).map_err(mlua::Error::runtime)?;
            let Some(c) = r.captures(&text) else { return Ok(Value::Nil) };
            let t = lua.create_table()?;
            for (i, m) in c.iter().enumerate().skip(1) {
                if let Some(m) = m {
                    t.raw_set(i, m.as_str())?;
                }
            }
            for name in r.capture_names().flatten() {
                if let Some(m) = c.name(name) {
                    t.set(name, m.as_str())?;
                }
            }
            if let Some(m) = c.get(0) {
                t.set("match", m.as_str())?;
            }
            Ok(Value::Table(t))
        })?,
    )?;
    re.set(
        "replace",
        lua.create_function(|_, (p, text, with, limit): (String, String, String, Option<usize>)| {
            let r = regex(&p).map_err(mlua::Error::runtime)?;
            replace(&r, &text, &with, limit).map_err(mlua::Error::runtime)
        })?,
    )?;
    re.set(
        "split",
        lua.create_function(|_, (p, text): (String, String)| {
            let r = regex(&p).map_err(mlua::Error::runtime)?;
            Ok(r.split(&text).map(str::to_string).collect::<Vec<_>>())
        })?,
    )?;
    sg.set("re", re)?;

    // base64, uuid, hashes
    let b64 = lua.create_table()?;
    b64.set(
        "encode",
        lua.create_function(|_, s: mlua::LuaString| {
            Ok(base64::engine::general_purpose::STANDARD.encode(&*s.as_bytes()))
        })?,
    )?;
    b64.set(
        "decode",
        lua.create_function(|lua, s: String| {
            match base64::engine::general_purpose::STANDARD.decode(s.trim()) {
                Ok(b) => Ok(MultiValue::from_iter([Value::String(lua.create_string(b)?)])),
                Err(e) => bad(lua, code::INVALID_ARGUMENT, format!("not valid Base64: {e}")),
            }
        })?,
    )?;
    sg.set("base64", b64)?;
    sg.set("uuid", lua.create_function(|_, ()| uuid().map_err(mlua::Error::runtime))?)?;
    let hash = lua.create_table()?;
    hash.set(
        "sha256",
        lua.create_function(|_, s: mlua::LuaString| Ok(crate::policy::hex(&Sha256::digest(&*s.as_bytes()))))?,
    )?;
    hash.set(
        "sha512",
        lua.create_function(|_, s: mlua::LuaString| Ok(crate::policy::hex(&Sha512::digest(&*s.as_bytes()))))?,
    )?;
    sg.set("hash", hash)?;

    // sleep and timers
    sg.set(
        "sleep",
        lua.create_async_function(|lua, seconds: f64| async move {
            halted(&lua)?;
            let max = ctx(&lua)?.limits().max_sleep_ms;
            let ms = if seconds.is_finite() && seconds > 0.0 {
                (seconds * 1000.0).min(max as f64) as u64
            } else {
                0
            };
            tokio::time::sleep(Duration::from_millis(ms)).await;
            halted(&lua)
        })?,
    )?;
    sg.set(
        "timer",
        lua.create_function(|lua, ()| {
            let start = Instant::now();
            let t = lua.create_table()?;
            t.set(
                "elapsed",
                lua.create_function(move |_, _: MultiValue| Ok(start.elapsed().as_secs_f64()))?,
            )?;
            t.set(
                "elapsed_ms",
                lua.create_function(move |_, _: MultiValue| {
                    Ok(u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX))
                })?,
            )?;
            Ok(t)
        })?,
    )?;

    // structured errors
    sg.set(
        "error",
        lua.create_function(|_, (c, message): (String, Option<String>)| -> mlua::Result<()> {
            Err(raised(&c, message.unwrap_or_default()))
        })?,
    )?;
    let errors = lua.create_table()?;
    errors.set("of", lua.create_function(error_of)?)?;
    sg.set("errors", errors)?;

    // A small, safe `os`.
    let os = lua.create_table()?;
    os.set(
        "time",
        lua.create_function(|_, t: Option<Table>| {
            let Some(t) = t else { return Ok(OffsetDateTime::now_utc().unix_timestamp()) };
            let field = |k: &str, d: i64| -> mlua::Result<i64> { Ok(t.get::<Option<i64>>(k)?.unwrap_or(d)) };
            let date = time::Date::from_calendar_date(
                i32::try_from(field("year", 1970)?).unwrap_or(1970),
                time::Month::try_from(u8::try_from(field("month", 1)?).unwrap_or(1))
                    .unwrap_or(time::Month::January),
                u8::try_from(field("day", 1)?).unwrap_or(1),
            )
            .map_err(|e| mlua::Error::runtime(e.to_string()))?;
            let clock = time::Time::from_hms(
                u8::try_from(field("hour", 12)?).unwrap_or(0),
                u8::try_from(field("min", 0)?).unwrap_or(0),
                u8::try_from(field("sec", 0)?).unwrap_or(0),
            )
            .map_err(|e| mlua::Error::runtime(e.to_string()))?;
            let wall = time::PrimitiveDateTime::new(date, clock).assume_utc().unix_timestamp();
            Ok(crate::zone::to_unix(&crate::zone::LocalZone, wall))
        })?,
    )?;
    let started = ctx(lua)?.started;
    os.set("clock", lua.create_function(move |_, ()| Ok(started.elapsed().as_secs_f64()))?)?;
    os.set(
        "date",
        lua.create_function(|lua, (fmt, ts): (Option<String>, Option<f64>)| {
            let fmt = fmt.unwrap_or_else(|| "%c".into());
            let (utc, fmt) = match fmt.strip_prefix('!') {
                Some(f) => (true, f.to_string()),
                None => (false, fmt),
            };
            let d = date_of(ts.unwrap_or_else(now), utc)?;
            if fmt.starts_with("*t") {
                return Ok(Value::Table(date_table(lua, d)?));
            }
            Ok(Value::String(lua.create_string(strftime(d, &fmt).map_err(mlua::Error::runtime)?)?))
        })?,
    )?;
    lua.globals().set("os", os)?;
    Ok(())
}

/// A random (version 4) UUID.
pub(crate) fn uuid() -> Result<String, String> {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).map_err(|e| e.to_string())?;
    if let Some(x) = b.get_mut(6) {
        *x = (*x & 0x0f) | 0x40;
    }
    if let Some(x) = b.get_mut(8) {
        *x = (*x & 0x3f) | 0x80;
    }
    let h = crate::policy::hex(&b);
    let part = |r: std::ops::Range<usize>| h.get(r).unwrap_or("");
    Ok(format!("{}-{}-{}-{}-{}", part(0..8), part(8..12), part(12..16), part(16..20), part(20..32)))
}
