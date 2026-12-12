// SPDX-License-Identifier: GPL-3.0-only
//! `shellglow.parallel(items, options, fn)`: one coroutine per item, in the same VM, at most `concurrency` at
//! once. Lua state is never shared between OS threads: items take turns at their waits (connections, commands),
//! which is where scripts spend their time. Results come back in the order of the items, whatever order they
//! finish in.

use super::api::{ctx, err_table, fatal};
use super::{Place, Placed, halted, script_error_of};
use crate::error::{ScriptError, code};
use crate::protocol::VmEvent;
use mlua::{Function, Lua, Table, Value};
use std::future::{Future, poll_fn};
use std::pin::Pin;
use std::task::Poll;
use std::time::Duration;

type Running = Pin<Box<dyn Future<Output = (usize, Ended)>>>;

enum Ended {
    Value(Value),
    Error(ScriptError),
    TimedOut,
}

pub(super) fn install(lua: &Lua, sg: &Table) -> mlua::Result<()> {
    sg.set("parallel", lua.create_async_function(parallel)?)
}

/// Seconds as a duration. Longer than time can be counted is no limit at all.
fn duration(name: &str, seconds: Option<f64>) -> mlua::Result<Option<Duration>> {
    match seconds {
        Some(s) if s.is_nan() => Err(mlua::Error::runtime(format!("{name} must be a number of seconds"))),
        Some(s) if s > 0.0 => Ok(Duration::try_from_secs_f64(s).ok()),
        _ => Ok(None),
    }
}

async fn parallel(lua: Lua, (items, o, f): (Table, Option<Table>, Function)) -> mlua::Result<(Table, Table)> {
    halted(&lua)?;
    let limits = ctx(&lua)?.limits().clone();
    let here = Place::now(&lua)?;
    let depth = here.as_ref().map_or(0, |p| p.depth) + 1;
    if depth > limits.max_nesting {
        return Err(fatal(
            &lua,
            ScriptError::new(code::LIMIT_NESTING, "shellglow.parallel is nested too deeply"),
        ));
    }
    let n = items.raw_len();
    if n > limits.max_targets {
        return Err(fatal(
            &lua,
            ScriptError::new(
                code::LIMIT_TARGETS,
                format!("{n} items is more than the {} allowed", limits.max_targets),
            ),
        ));
    }
    let get = |k: &str| -> mlua::Result<Option<Value>> {
        match &o {
            Some(t) => t.get(k),
            None => Ok(None),
        }
    };
    let num = |v: Option<Value>| -> Option<f64> {
        match v {
            Some(Value::Integer(i)) => Some(i as f64),
            Some(Value::Number(f)) => Some(f),
            _ => None,
        }
    };
    let sequential = matches!(get("sequential")?, Some(Value::Boolean(true)));
    let stop_on_error = matches!(get("stop_on_error")?, Some(Value::Boolean(true)));
    let width = if sequential {
        1
    } else {
        num(get("concurrency")?).map_or(5, |c| c.max(1.0) as usize).min(limits.max_concurrency).max(1)
    };
    let per_item = duration("timeout", num(get("timeout")?))?;
    let overall = duration("overall_timeout", num(get("overall_timeout")?))?
        .and_then(|d| tokio::time::Instant::now().checked_add(d));

    let mut slots: Vec<Option<Value>> = vec![None; n];
    let mut running: Vec<Running> = Vec::new();
    let (mut next, mut stopping, mut overall_hit) = (0usize, false, false);
    let (mut ok, mut failed, mut timed_out, mut done) = (0u64, 0u64, 0u64, 0u64);
    loop {
        while !stopping && running.len() < width && next < n {
            let item: Value = items.raw_get(next + 1)?;
            let th = lua.create_thread(f.clone())?;
            let place = Place {
                depth,
                module: here.as_ref().and_then(|p| p.module.clone()),
                scope: here.as_ref().map(|p| p.scope.child()).unwrap_or_default(),
            };
            let placed = Placed::new(&lua, &th, place)?;
            let fut = th.into_async::<Value>(item)?;
            let idx = next;
            running.push(Box::pin(async move {
                let _placed = placed;
                let end = match per_item {
                    Some(d) => match tokio::time::timeout(d, fut).await {
                        Ok(Ok(v)) => Ended::Value(v),
                        Ok(Err(e)) => Ended::Error(script_error_of(&e)),
                        Err(_) => Ended::TimedOut,
                    },
                    None => match fut.await {
                        Ok(v) => Ended::Value(v),
                        Err(e) => Ended::Error(script_error_of(&e)),
                    },
                };
                (idx, end)
            }));
            next += 1;
        }
        if running.is_empty() {
            break;
        }
        let one = poll_fn(|cx| {
            for (pos, r) in running.iter_mut().enumerate() {
                if let Poll::Ready(out) = r.as_mut().poll(cx) {
                    return Poll::Ready((pos, out));
                }
            }
            Poll::Pending
        });
        let finished = match overall {
            Some(at) => tokio::select! {
                f = one => Some(f),
                () = tokio::time::sleep_until(at) => None,
            },
            None => Some(one.await),
        };
        halted(&lua)?;
        let Some((pos, (idx, end))) = finished else {
            // The whole call ran out of time: what is still running is dropped, which cancels its waits.
            running.clear();
            stopping = true;
            overall_hit = true;
            continue;
        };
        drop(running.swap_remove(pos));
        done += 1;
        let value = match end {
            Ended::Value(v) => {
                ok += 1;
                match v {
                    Value::Nil => {
                        let t = lua.create_table()?;
                        t.set("ok", true)?;
                        Value::Table(t)
                    }
                    v => v,
                }
            }
            Ended::Error(e) if e.is_fatal() => return Err(fatal(&lua, e)),
            Ended::Error(e) => {
                failed += 1;
                if stop_on_error {
                    stopping = true;
                    running.clear();
                }
                failure(&lua, idx, &e)?
            }
            Ended::TimedOut => {
                timed_out += 1;
                failure(&lua, idx, &ScriptError::new(code::TIMEOUT, "the item took longer than its timeout"))?
            }
        };
        if let Some(s) = slots.get_mut(idx) {
            *s = Some(value);
        }
        ctx(&lua)?.broker.event(VmEvent::Progress { done, total: Some(n as u64), message: None });
    }
    let results = lua.create_table_with_capacity(n, 0)?;
    let mut cancelled = 0u64;
    for (i, s) in slots.into_iter().enumerate() {
        let v = match s {
            Some(v) => v,
            None => {
                cancelled += 1;
                failure(&lua, i, &ScriptError::new(code::CANCELLED, "the item didn't run to its end"))?
            }
        };
        results.raw_set(i + 1, v)?;
    }
    let summary = lua.create_table()?;
    summary.set("total", n)?;
    summary.set("completed", ok)?;
    summary.set("failed", failed)?;
    summary.set("timed_out", timed_out)?;
    summary.set("cancelled", cancelled)?;
    summary.set("overall_timed_out", overall_hit)?;
    Ok((results, summary))
}

fn failure(lua: &Lua, idx: usize, e: &ScriptError) -> mlua::Result<Value> {
    let t = lua.create_table()?;
    t.set("ok", false)?;
    t.set("index", idx + 1)?;
    t.set("error", err_table(lua, e)?)?;
    Ok(Value::Table(t))
}
