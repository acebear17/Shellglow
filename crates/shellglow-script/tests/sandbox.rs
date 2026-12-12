// SPDX-License-Identifier: GPL-3.0-only
//! What a script can't do, and what stops it.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use shellglow_script::execution::Status;
use shellglow_script::limits::Limits;
use std::time::{Duration, Instant};

fn small(change: impl FnOnce(&mut Limits)) -> Options {
    let mut limits = Limits::default();
    change(&mut limits);
    Options { limits, ..Options::default() }
}

#[tokio::test(flavor = "multi_thread")]
async fn dangerous_globals_are_gone() {
    let b = bed();
    let r = b
        .ok(text(
            r#"
            local found = {}
            if string.dump then found[#found + 1] = "string.dump" end
            for _, n in ipairs({ "execute", "getenv", "remove", "rename", "exit", "tmpname", "setlocale" }) do
                if os[n] then found[#found + 1] = "os." .. n end
            end
            local names = {}
            for k in pairs(_G) do names[#names + 1] = k end
            table.sort(names)
            return { found = #found, names = table.concat(names, " ") }
            "#,
        ))
        .await;
    assert_eq!(r["found"], 0, "{r}");
    // A new global is a new thing scripts can reach: think before adding it here.
    assert_eq!(
        r["names"],
        "_G _VERSION assert collectgarbage coroutine error getmetatable ipairs math next os pairs pcall print \
         rawequal rawget rawlen rawset require select setmetatable shellglow string table tonumber tostring type \
         utf8 xpcall"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn bytecode_native_modules_and_paths_are_refused() {
    let b = bed();
    assert_eq!(b.lua("\u{1b}Lua").await.status, Status::Failed);
    for m in ["os", "socket.core", "../escape", "C:/x", "/etc/passwd"] {
        let r = b.lua(&format!("return pcall(function() return require(\"{m}\") end)")).await;
        assert_eq!((r.status, code(&r)), (Status::Failed, "script.invalid"), "{m}");
    }
    // A name made at run time isn't found before the run, and not during it either.
    let r =
        b.ok(text("local ok, e = pcall(require, 'so' .. 'cket') return { ok = ok, e = tostring(e) }")).await;
    assert_eq!(r["ok"], false);
    assert!(r["e"].as_str().unwrap().contains("isn't available"), "{r}");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_infinite_loop_times_out_and_cannot_be_caught() {
    for body in [
        "while true do end",
        "while true do pcall(function() while true do end end) end",
        "while true do xpcall(function() while true do end end, function() return 1 end) end",
        "local co = coroutine.wrap(function() while true do end end) while true do pcall(co) end",
        "while true do local co = coroutine.create(function() while true do end end) coroutine.resume(co) end",
        "local t = setmetatable({}, { __index = function() while true do end end }) while true do pcall(function() return t.x end) end",
        "table.sort({ 3, 2, 1, 5, 4 }, function(a, b) while true do end end)",
        "string.gsub(('a'):rep(100), 'a', function() while true do end end)",
        "shellglow.parallel({ 1, 2 }, {}, function() while true do end end)",
        "while true do shellglow.sleep(0.01) end",
    ] {
        let b = with(small(|l| l.max_duration_ms = 300));
        let t = Instant::now();
        let r = b.lua(body).await;
        assert_eq!(r.status, Status::TimedOut, "{body}: {:?}", r.error);
        assert!(t.elapsed() < Duration::from_secs(3), "{body} took {:?}", t.elapsed());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn memory_is_bounded() {
    let b = with(small(|l| l.memory_bytes = 8 << 20));
    for body in [
        "local t = {} while true do t[#t + 1] = ('x'):rep(100000) .. #t end",
        "local s = 'x' while true do s = s .. s end",
        "return ('x'):rep(1 << 40)",
        "local t = {} for i = 1, 1e9 do t[i] = i end",
    ] {
        let r = b.lua(body).await;
        assert_eq!(r.status, Status::Failed, "{body}");
        assert!(["limit.memory", "runtime"].contains(&code(&r)), "{body}: {:?}", r.error);
        assert!(r.usage.peak_memory_bytes <= 9 << 20, "{body}: {}", r.usage.peak_memory_bytes);
    }
    // Other executions aren't touched.
    assert_eq!(b.ok(text("return 1")).await, 1);
    // Catching it doesn't make it a success.
    let r = b.lua("pcall(function() local s = 'x' while true do s = s .. s end end) return 1").await;
    assert_eq!((r.status, code(&r)), (Status::Failed, "limit.memory"));
}

#[tokio::test(flavor = "multi_thread")]
async fn instructions_output_and_calls_are_bounded() {
    let b = with(small(|l| l.max_instructions = 1_000_000));
    let r = b.lua("pcall(function() while true do end end) return 'went on'").await;
    assert_eq!((r.status, code(&r)), (Status::Failed, "limit.instructions"));

    let b = with(small(|l| l.max_output_bytes = 10_000));
    let r = b.lua("while true do pcall(print, ('x'):rep(100)) end").await;
    assert_eq!((r.status, code(&r)), (Status::Failed, "limit.output"));
    assert!(b.output(&r.id).len() <= 100);
    let r = b.lua("return ('x'):rep(20000)").await;
    assert_eq!((r.status, code(&r)), (Status::Failed, "limit.output"));

    let b = with(small(|l| l.max_calls = 50));
    let r = b.lua("while true do pcall(shellglow.hosts.selected) end").await;
    assert_eq!((r.status, code(&r)), (Status::Failed, "limit.calls"));

    let b = with(small(|l| l.max_events = 10));
    let r = b.lua("for i = 1, 50 do print(i) end").await;
    assert_eq!((r.status, r.dropped_lines), (Status::Completed, 40));
    assert_eq!(b.output(&r.id).len(), 10);

    let b = with(small(|l| l.max_nesting = 2));
    let nest = "local function f(n) return function() if n > 0 then shellglow.parallel({ 1 }, {}, f(n - 1)) end end end shellglow.parallel({ 1 }, {}, f(DEPTH)) return 1";
    assert_eq!(b.lua(&nest.replace("DEPTH", "1")).await.status, Status::Completed);
    assert_eq!(code(&b.lua(&nest.replace("DEPTH", "2")).await), "limit.nesting");
}

#[tokio::test(flavor = "multi_thread")]
async fn recursion_ends_as_an_error() {
    let b = bed();
    for body in [
        "local function f() return 1 + f() end return f()",
        "local function f() return (('x'):gsub('x', f)) end return f()",
        "local t = {} t.t = t return t",
        "local t = {} t.t = t return shellglow.json.encode(t)",
    ] {
        assert_eq!(b.lua(body).await.status, Status::Failed, "{body}");
    }
    let deep = format!("return {}1{}", "(".repeat(5000), ")".repeat(5000));
    assert_eq!(b.lua(&deep).await.status, Status::Failed);
}

#[tokio::test(flavor = "multi_thread")]
async fn finalizers_and_metatables_stay_harmless() {
    let b = bed();
    assert_eq!(b.ok(text("return (pcall(setmetatable, {}, { __gc = function() end }))")).await, false);
    // Adding __gc after the metatable was set does nothing in Lua 5.4.
    let late = "local ran = false local mt = {} do setmetatable({}, mt) end mt.__gc = function() ran = true end collectgarbage() return ran";
    assert_eq!(b.ok(text(late)).await, false);
    // The string metatable is this VM's own.
    assert_eq!(b.ok(text("getmetatable('').__index = nil return true")).await, true);
    assert_eq!(b.ok(text("return ('x'):upper()")).await, "X");
    // Objects of the API don't hand out their methods.
    assert_ne!(b.ok(text("return type(getmetatable(shellglow.report.new()))")).await, "table");
}

#[tokio::test(flavor = "multi_thread")]
async fn executions_share_nothing() {
    let b = bed();
    b.ok(text("leak = 1 shellglow.extra = 1 string.extra = 1 _G.print = nil return 1")).await;
    let r =
        b.ok(text("return { leak == nil, shellglow.extra == nil, string.extra == nil, print ~= nil }")).await;
    assert_eq!(r, serde_json::json!([true, true, true, true]));
}

#[tokio::test(flavor = "multi_thread")]
async fn many_run_at_once() {
    let b = bed();
    let ids: Vec<String> = (0..20)
        .map(|i| b.engine.launch(text(&format!("local n = {i} shellglow.sleep(0.05) return n"))).unwrap().0)
        .collect();
    for (i, id) in ids.iter().enumerate() {
        assert_eq!(b.engine.wait(id).await.unwrap().result, Some(serde_json::json!(i)));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_match_nothing_can_interrupt_still_ends_the_execution() {
    // In this process a C function can't be stopped, only left behind. (A worker process is killed: worker.rs.)
    let b = with(small(|l| l.max_duration_ms = 300));
    let t = Instant::now();
    let r = b.lua("return (('a'):rep(400)):find(('.-'):rep(4) .. 'b')").await;
    assert_eq!(r.status, Status::TimedOut);
    assert!(t.elapsed() < Duration::from_secs(6));
}

/// What goes into a report is copied out of Lua's memory: one long text in many cells counts each time.
#[tokio::test(flavor = "multi_thread")]
async fn a_table_or_report_holds_no_more_than_its_limit() {
    let b = with(small(|l| l.memory_bytes = 32 << 20));
    let long = "local s = ('x'):rep(4 * 1024 * 1024) ";
    for body in [
        "local rows = {} for i = 1, 100 do rows[i] = { a = s } end shellglow.ui.table(rows)",
        "local row = {} for i = 1, 100 do row['c' .. i] = s end shellglow.ui.table({ row })",
        "local row = {} for i = 1, 100 do row['c' .. i] = s end shellglow.report.new():add(row)",
        "shellglow.report.new():add({ a = { s, s, s, s, s } })",
        "local names = {} for i = 1, 100 do names[i] = s end shellglow.report.new({ columns = names })",
        "local names = {} for i = 1, 100 do names[i] = s end shellglow.report.new():columns(names)",
        "shellglow.report.new({ title = s .. s .. s .. s .. s })",
    ] {
        let r = b.lua(&format!("{long} pcall(function() {body} end) return 'went on'")).await;
        assert_eq!((r.status, code(&r)), (Status::Failed, "too_large"), "{body}: {:?}", r.error);
    }
    assert!(b.world.reports().is_empty());
    // Naming the columns again lets go of the names before, and what fits is kept whole.
    let fits = "local r = shellglow.report.new({ title = 't' })
        s = s:sub(1, 64 * 1024) for i = 1, 300 do r:columns({ s }) end r:columns({ 'a' })
        r:add({ a = s, [2] = 1 }) r:add({ a = { 1, 'x' } }) r:show()
        local all = r:rows() return { #all, #all[1].a, all[1]['2'], all[2].a }";
    assert_eq!(b.ok(text(&format!("{long}{fits}"))).await, serde_json::json!([2, 64 << 10, 1, "[1,\"x\"]"]));
}
