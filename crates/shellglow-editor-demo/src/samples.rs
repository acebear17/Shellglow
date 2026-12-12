// SPDX-License-Identifier: GPL-3.0-only
//! What the demo opens, and example language providers. Nothing here runs anything.

use shellglow_editor::catalog::{ApiCatalog, CatalogProvider};
use shellglow_editor::language::{
    DefinitionProvider, Diagnostic, DiagnosticsProvider, DocumentContext, FormattingProvider,
    LanguageServices, Location, Severity, TextEdit,
};
use std::sync::Arc;

pub const SCRIPT: &str = r#"-- Copies last night's report and checks it. Nothing here runs: it is an example to edit.
local fs = example.fs
local RETRIES, FACTOR = 3, 1.5

--[[ A long comment
     over two lines. ]]
local function describe(path, options)
  options = options or { trim = true, "naïve café", "日本語", "👩‍🚀 crew" }
  if not path or path == "" then
    return nil, "no path given"
  end
  local body = example.fs.readall(path)
  return string.format("%s: %d characters\n", path, #body)
end

for attempt = 1, RETRIES do
  local report, problem = describe("/var/log/report.txt", { trim = false })
  if report then
    example.log.info(report)
    break
  end
  -- TODO wait longer each time, by FACTOR
  example.log.error("attempt " .. attempt .. ": " .. problem)
end

describe("/etc/hosts")
"#;

pub const CONFIG: &str = r#"# Served by the demo's pretend server.
[server]
host = "db-1.example.net"
port = 5432
tls = true

[[backup]]
name = "nightly"
keep = 14
paths = ["/srv/data", "/etc"]

[limits]
connections = 200
timeout = 30.0
started = 2026-01-31T04:15:00Z
"#;

pub const OLD: &str = "\
# nginx
worker_processes 2;

events {
    worker_connections 512;
}

http {
    sendfile on;
    keepalive_timeout 65;
    gzip off;

    server {
        listen 80;
        server_name example.net;
        root /srv/www;
    }
}
";

pub const NEW: &str = "\
# nginx
worker_processes auto;

events {
    worker_connections 1024;
}

http {
    sendfile on;
    tcp_nopush on;
    keepalive_timeout 65;

    server {
        listen 443 ssl;
        server_name example.net www.example.net;
        ssl_certificate /etc/ssl/example.pem;
        root /srv/www;
    }
}
";

pub fn log_line(n: usize) -> String {
    let (level, what) = match n % 9 {
        4 => ("WARN ", "slow answer from 10.0.4.17 in 1830 ms"),
        7 => ("ERROR", "could not write /var/spool/queue/118: no space left on device"),
        2 => ("DEBUG", "cache hit for https://example.net/status"),
        _ => ("INFO ", "GET /api/hosts 200 in 12 ms"),
    };
    format!("2026-01-31T04:{:02}:{:02}Z {level} worker-{} {what}\n", n / 60 % 60, n % 60, n % 4)
}

/// Bytes that aren't text.
pub fn bytes() -> Vec<u8> {
    let mut v = b"\x7fELF\x02\x01\x01\0\0\0\0\0\0\0\0\0".to_vec();
    let mut x = 0x2545_f491u32;
    for _ in 0..6000 {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        v.extend_from_slice(&x.to_le_bytes());
    }
    v.extend_from_slice(b"\0\0end of the example\0");
    v
}

/// Completion, signatures and hover from the example API; problems, definitions and tidying up from below.
pub fn services(words: [String; 3]) -> LanguageServices {
    let mut s = LanguageServices::new();
    if let Ok(catalog) =
        ApiCatalog::from_json(include_str!("../../shellglow-editor/examples/lua-api.example.json"))
    {
        let api = Arc::new(CatalogProvider::with(catalog));
        s.register_completion("lua", api.clone());
        s.register_signature("lua", api.clone());
        s.register_hover("lua", api);
    }
    let lua = Arc::new(Example { words });
    s.register_diagnostics("lua", lua.clone());
    s.register_definition("lua", lua.clone());
    s.register_formatting("lua", lua);
    s
}

/// A few lines standing in for a real language server.
struct Example {
    /// What it says of `TODO`, `readall` and `goto`, in the person's language.
    words: [String; 3],
}

impl DiagnosticsProvider for Example {
    fn diagnostics(&self, ctx: &DocumentContext<'_>) -> Vec<Diagnostic> {
        let mut found = Vec::new();
        for line in 0..ctx.text.len_lines() {
            let start = ctx.text.line_start(line);
            let text = ctx.text.slice_string(start..ctx.text.line_end(line));
            let [left, deprecated, refused] = &self.words;
            for (what, severity, message) in [
                ("TODO", Severity::Information, left),
                ("readall", Severity::Warning, deprecated),
                ("goto", Severity::Error, refused),
            ] {
                if let Some(at) = text.find(what) {
                    let from = start + text.get(..at).map_or(0, |t| t.chars().count());
                    found.push(Diagnostic {
                        range: from..from + what.len(),
                        severity,
                        message: message.clone(),
                        source: Some("example".into()),
                        code: None,
                    });
                }
            }
        }
        found
    }
}

impl DefinitionProvider for Example {
    fn definition(&self, ctx: &DocumentContext<'_>, pos: usize) -> Vec<Location> {
        let name = ctx.text.slice_string(ctx.text.word_at(pos));
        let whole = ctx.text.to_string();
        let found = (!name.is_empty()).then(|| whole.find(&format!("function {name}("))).flatten();
        let at = found.map(|b| whole.get(..b).map_or(0, |t| t.chars().count()) + "function ".len());
        at.map(|p| Location { uri: None, range: p..p + name.chars().count() }).into_iter().collect()
    }
}

impl FormattingProvider for Example {
    /// Takes the spaces off the ends of lines.
    fn format(&self, ctx: &DocumentContext<'_>) -> Option<Vec<TextEdit>> {
        let mut edits = Vec::new();
        for line in 0..ctx.text.len_lines() {
            let (start, end) = (ctx.text.line_start(line), ctx.text.line_end(line));
            let kept = ctx.text.slice_string(start..end).trim_end().chars().count();
            if start + kept < end {
                edits.push((start + kept..end, String::new()));
            }
        }
        Some(edits)
    }
}
