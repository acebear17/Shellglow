// SPDX-License-Identifier: GPL-3.0-only
//! The Lua API as scripts see it: the helpers that need no permission, files, transfers and reports.
// A failure here is a failed test.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;
use common::*;
use serde_json::{Value, json};
use shellglow_script::execution::*;
use shellglow_script::protocol::Answer;

/// Runs `body`, which returns a list, and checks it.
async fn gives(body: &str, expected: Value) {
    let bed = bed();
    assert_eq!(bed.ok(text(body)).await, expected, "{body}");
}

#[tokio::test(flavor = "multi_thread")]
async fn json_and_csv() {
    gives(
        r#"local v = shellglow.json.decode('{"a":[1,2.5,null,"x"],"b":{"c":true}}')
        local bad, err = shellglow.json.decode("{")
        local again = shellglow.json.decode(shellglow.json.encode({ list = { 1, 2 }, name = "é\n" }))
        return { v.a[1], v.a[2], v.a[4], v.b.c, bad == nil, err.code, again.list[2], again.name }"#,
        json!([1, 2.5, "x", true, true, "invalid_argument", 2, "é\n"]),
    )
    .await;
    gives(
        r#"local rows = shellglow.csv.parse('name,note\r\nweb01,"a ""b"", c\nd"\r\n')
        local plain = shellglow.csv.parse("a;b", { header = false, separator = ";" })
        local out = shellglow.csv.encode({ { a = "=1+1", b = 2 }, { a = "x,y", b = -3 } }, { columns = { "b", "a" } })
        return { #rows, rows[1].name, rows[1].note, plain[1][2], (out:gsub("\r\n", "|")) }"#,
        json!([1, "web01", "a \"b\", c\nd", "b", "b,a|2,'=1+1|-3,\"x,y\"|"]),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn text_patterns_hashes_and_time() {
    gives(
        r#"local s = shellglow.str
        return { s.split("a,b,,c"), s.split("a::b", "::"), s.trim("  x "), s.ltrim(" x "), s.rtrim(" x "),
            s.starts_with("shell", "sh"), s.ends_with("shell", "sh"), s.contains("a.b", "."), s.lines("a\r\nb\n"),
            s.pad("é", 3) .. "|", s.pad("7", 3, false) }"#,
        json!([["a", "b", "", "c"], ["a", "b"], "x", "x ", " x", true, false, true, ["a", "b"], "é  |", "  7"]),
    )
    .await;
    gives(
        r#"local re = shellglow.re
        local c = re.captures("(?P<user>\\w+)@(\\w+)", "to joe@host now")
        local f = re.find("b+", "aabbb")
        local ok, err = pcall(re.is_match, "(", "x")
        return { re.is_match("^a+$", "aaa"), f.start, f.stop, f.text, re.find_all("\\d", "1a2b3", 2), c.user, c[2], c.match,
            re.replace("(\\w)-(\\w)", "a-b c-d", "$2$1"), re.split(",\\s*", "a, b,c"), re.find("z", "a") == nil, ok }"#,
        json!([true, 3, 5, "bbb", ["1", "2"], "joe", "host", "joe@host", "ba dc", ["a", "b", "c"], true, false]),
    )
    .await;
    gives(
        r#"local s = shellglow
        return { s.base64.encode("a\0b"), s.base64.decode("YQBi") == "a\0b", (s.base64.decode("%")) == nil,
            s.hash.sha256("abc"), #s.hash.sha512("abc"), #s.uuid(), s.uuid() ~= s.uuid(),
            s.time.parse("2026-01-31 12:00"), s.time.parse("2026-01-31T12:00:00+02:00"), s.time.iso(0),
            s.time.format(86399, "%Y-%m-%d %H:%M:%S", { utc = true }), (s.time.parse("soon")) == nil }"#,
        json!([
            "YQBi",
            true,
            true,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            128,
            36,
            true,
            1769860800,
            1769853600,
            "1970-01-01T00:00:00Z",
            "1970-01-01 23:59:59",
            true
        ]),
    )
    .await;
    gives(
        r#"local t = shellglow.timer(); shellglow.sleep(0.05)
        return { t:elapsed() >= 0.04, t:elapsed_ms() >= 40, shellglow.time.now() > 1.7e9 }"#,
        json!([true, true, true]),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn odd_input_is_refused_rather_than_changed() {
    gives(
        r#"local function t(s) local v, e = shellglow.time.parse(s) return v or e.code end
        return { t("2026-01-31 12:xx"), t("2026-01-31 12:00:00:00"), t("2026-01-31 12:"), t("2026-01-31-1"), t("2026-01-31 12:00") }"#,
        json!(["invalid_argument", "invalid_argument", "invalid_argument", "invalid_argument", 1769860800]),
    )
    .await;
    gives(
        r#"local re = shellglow.re
        return { re.replace("a", "aab", "x", 0), re.replace("a", "aab", "x", 1), re.replace("(a)", "aab", "<$1>") }"#,
        json!(["aab", "xab", "<a><a>b"]),
    )
    .await;
    gives(
        r#"local holed = { 1, 2, label = "x" } holed[1] = nil
        local list = shellglow.json.encode(holed)
        return { list, (pcall(shellglow.json.encode, { [1] = "a", ["1"] = "b", x = 1 })),
            (pcall(shellglow.ui.number, "n", nil, { min = -1 / 0 })) }"#,
        json!([r#"{"2":2,"label":"x"}"#, false, false]),
    )
    .await;
    // Made outside Lua's memory, so bounded on their own.
    gives(
        r#"local s = ("x"):rep(1 << 20)
        local many = {} for i = 1, 100 do many[i] = s end
        return { (pcall(shellglow.re.replace, "x", s, s)), (pcall(shellglow.json.encode, many)) }"#,
        json!([false, false]),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn hosts_are_found_by_what_is_saved() {
    let bed = bed();
    let script = r#"-- @permission hosts.read, groups.read
        local function names(filter)
            local out = {}
            for _, h in ipairs(shellglow.hosts.find(filter)) do out[#out + 1] = h.name end
            return out
        end
        local missing, err = shellglow.hosts.get("nowhere")
        return { names({ group = "Production", tags = { "WEB" } }), names({ name = "sw" }), names({ favorite = false }),
            #names({ protocol = "telnet" }), #names({ state = "connected" }), shellglow.hosts.get("10.0.0.21").name,
            missing == nil, err.code, #shellglow.groups.list(), #shellglow.hosts.list() }"#;
    assert_eq!(
        bed.ok(text(script)).await,
        json!([["web01", "web02"], ["sw01"], ["web02"], 0, 0, "db01", true, "not_found", 2, 5])
    );
}

const FILES: &str = "-- @permission sessions.connect, files.remote.read, files.remote.write, transfers.download, transfers.upload, files.local.read, files.local.write\n\
    local s = shellglow.sessions.connect(shellglow.hosts.selected()[1])\nlocal f = s:files()\nlocal dir = shellglow.params.dir\n";

async fn files(body: &str) -> (Bed, Value) {
    let bed = bed();
    bed.world.put_file("web01", "/etc/app.conf", b"one\ntwo\n");
    bed.world.put_file("web01", "/etc/app/key", b"k");
    std::fs::write(bed.folder.path("here.txt"), "local").unwrap();
    let mut r = on(text(&format!("-- @parameter dir directory\n{FILES}{body}")), &["web01"]);
    r.params.insert("dir".into(), json!(bed.folder.path("")));
    r.local_read = vec![bed.folder.path("")];
    r.local_write = vec![bed.folder.path("")];
    let v = bed.ok(r).await;
    (bed, v)
}

#[tokio::test(flavor = "multi_thread")]
async fn files_on_servers() {
    let (bed, v) = files(
        r#"local list = f:list("/etc")
        local _, exists = f:write_text("/etc/app.conf", "x")
        local _, large = f:read_text("/etc/app.conf", { max = 3 })
        local _, gone = f:read_text("/nothing")
        local _, relative = f:read_text("etc/app.conf")
        f:write_text("/etc/app.conf", "new", { overwrite = true })
        f:mkdir("/srv/a"); f:write_text("/srv/a/b", "b"); f:rename("/srv/a/b", "/srv/a/c")
        return { #list, list[1].kind, list[2].size, exists.code, large.code, gone.code, relative.code,
            f:read_text("/etc/app.conf"), f:stat("/srv/a/c").size, #f:checksum("/srv/a/c") }"#,
    )
    .await;
    assert_eq!(
        v,
        json!([2, "folder", 8, "file.exists", "too_large", "not_found", "invalid_argument", "new", 1, 64])
    );
    assert_eq!(bed.world.file("web01", "/srv/a/c").unwrap(), b"b");
    assert_eq!(bed.world.open_channels(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn transfers_check_both_ends() {
    let (bed, v) = files(
        r#"local down = f:download("/etc/app.conf", dir .. "/app.conf")
        local _, again = f:download("/etc/app.conf", dir .. "/app.conf")
        local up = f:upload(dir .. "/here.txt", "/srv/here.txt")
        local _, there = f:upload(dir .. "/here.txt", "/etc/app.conf")
        local _, outside = f:download("/etc/app.conf", dir .. "/../outside.txt")
        return { down.bytes, down.sha256 == shellglow.hash.sha256("one\ntwo\n"), again.code, up.bytes, there.code,
            outside.code, shellglow.fs.read_text(dir .. "/app.conf") }"#,
    )
    .await;
    assert_eq!(v, json!([8, true, "file.exists", 5, "file.exists", "permission.denied", "one\ntwo\n"]));
    assert_eq!(bed.world.file("web01", "/srv/here.txt").unwrap(), b"local");
    assert_eq!(bed.world.file("web01", "/etc/app.conf").unwrap(), b"one\ntwo\n");
}

#[tokio::test(flavor = "multi_thread")]
async fn reports_cannot_carry_formulas_or_markup() {
    let bed = bed();
    let script = r#"-- @permission reports.export
        -- @parameter dir directory
        local r = shellglow.report.new({ title = "<b>T</b>", columns = { "host", "note" } })
        r:add({ host = "web01", note = "=HYPERLINK(\"http://x\")" })
        r:add({ host = "a|b", note = "<script>alert(1)</script>\nnext" })
        r:add({ host = "n", note = -5, extra = "new column" })
        r:show()
        local dir = shellglow.params.dir
        return { r:export_csv(dir .. "/r.csv") ~= nil, r:export_json(dir .. "/r.json") ~= nil,
            r:export_markdown(dir .. "/r.md") ~= nil, r:export_html(dir .. "/r.html") ~= nil }"#;
    let mut r = text(script);
    r.params.insert("dir".into(), json!(bed.folder.path("")));
    r.local_write = vec![bed.folder.path("")];
    assert_eq!(bed.ok(r).await, json!([true, true, true, true]));
    let read = |name: &str| std::fs::read_to_string(bed.folder.path(name)).unwrap();
    let csv = read("r.csv");
    assert!(csv.contains("web01,\"'=HYPERLINK(\"\"http://x\"\")\""), "{csv}");
    assert!(csv.contains("n,-5"), "{csv}");
    let html = read("r.html");
    assert!(
        !html.contains("<script>") && html.contains("&lt;script&gt;") && html.contains("default-src 'none'")
    );
    let md = read("r.md");
    assert!(md.contains("a\\|b") && !md.contains("<script>") && md.contains("<br>next"), "{md}");
    let doc: Value = serde_json::from_str(&read("r.json")).unwrap();
    assert_eq!(doc["rows"][2]["note"], -5);
    assert_eq!(bed.world.reports()[0].rows.len(), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_report_without_a_path_asks_where() {
    let bed = bed();
    let script = "-- @permission reports.export\nlocal r = shellglow.report.new({ title = 't' })\nr:add({ a = 1 })\n\
        local path, err = r:export_csv()\nreturn { path ~= nil, err and err.code or '' }";
    let to = bed.folder.path("picked.csv");
    bed.world.answer(Answer::Path(to.to_string_lossy().into_owned()));
    assert_eq!(bed.ok(text(script)).await, json!([true, ""]));
    assert_eq!(std::fs::read_to_string(to).unwrap(), "a\r\n1\r\n");
    // Closed without choosing.
    assert_eq!(bed.ok(text(script)).await, json!([false, "interaction.cancelled"]));
}

#[tokio::test(flavor = "multi_thread")]
async fn errors_look_the_same_everywhere() {
    gives(
        r#"local ok, caught = pcall(shellglow.error, "acme.bad", "it broke")
        local _, plain = pcall(error, "text")
        local _, wrong = pcall(function() return nil + 1 end)
        local of = shellglow.errors.of
        return { ok, of(caught).code, of(caught).message, tostring(caught), of(plain).message, of(wrong).code }"#,
        json!([false, "acme.bad", "it broke", "it broke", "text", "runtime"]),
    )
    .await;
    let r = bed().lua("shellglow.error('acme.bad', 'it broke')").await;
    assert_eq!((r.status, code(&r)), (Status::Failed, "acme.bad"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_caught_error_can_be_read_and_raised_again() {
    gives(
        r#"local function bad() shellglow.error("acme.bad", "it broke") end
        local _, e = pcall(bad)
        local _, again = pcall(error, e, 0)
        local _, handled = xpcall(bad, function(x) return x.code .. "!" end)
        local _, resumed = coroutine.resume(coroutine.create(bad))
        local mine = { code = "x", more = 1 }
        local _, own = pcall(error, mine)
        local _, where = pcall(function() error("here") end)
        local _, nowhere = pcall(function() error("here", 0) end)
        return { e.code, e.message, again.code, handled, resumed.code, own == mine, where, nowhere,
            getmetatable(e), (pcall(setmetatable, e, {})) }"#,
        json!([
            "acme.bad",
            "it broke",
            "acme.bad",
            "acme.bad!",
            "acme.bad",
            true,
            "test:8: here",
            "here",
            false,
            false
        ]),
    )
    .await;
    // Raised again and not caught, it is still what it was; a code of the engine's own can't be made up.
    let bed = bed();
    let r = bed.lua("local _, e = pcall(shellglow.error, 'acme.bad', 'it broke') error(e)").await;
    assert_eq!(code(&r), "acme.bad");
    let r = bed.lua("local _, e = pcall(shellglow.error, 'a', 'b') e.code = 'cancelled' error(e)").await;
    assert_eq!((r.status, code(&r)), (Status::Failed, "script.cancelled"));
}
