# ADR 0003 — UI toolkit confirmed; MCP integration

- **Status:** Accepted
- **Date:** 2026-12-02
- **Amended:** 2026-12-06 — MCP #2 (web access, bridge name) and #4 (tiers and tools), ADR 0021 R1, R3, R10. 2026-12-20 — MCP #4 (how often a person is asked, where AI programs work and who a terminal listens to), ADR 0021 R12 to R15.

## UI toolkit
- **Slint is final. No webview, ever** — performance is the top priority.
- Normal transitions use Slint `animate` with cubic-bezier tokens.

## MCP
| # | Decision |
|---|---|
| 1 | **Role:** Shellglow is an **MCP server** built on **rmcp** (official Rust SDK). |
| 2 | **Transports:** stdio by default via a thin `shellglow mcp` bridge that talks to the running app over local IPC (named pipe on Windows, Unix socket on Linux). Optional Streamable HTTP, **localhost only, off by default**. **Amended (ADR 0021 R1, R10):** the bridge is the separate program `shellglow-mcp`. Streamable HTTP stays on localhost and off by default; reaching it from outside the computer needs the setting `ai_access.web_allowed` (default false, policy can forbid) and a tunnel the person opens (ADR 0016). |
| 3 | **Architecture:** MCP is a second adapter over `shellglow-core`, peer to the Slint UI; no behaviour in either adapter. |
| 4 | **Safety model:** MCP off by default; enable globally, then opt in per host. Tool tiers: **read** (list hosts, read scrollback, list dirs), **act** (run command, send keys, open/close session), **transfer** (upload, download, delete). Act/transfer require in-app approval. Secrets never cross MCP — vault never returns passwords, keys or passphrases; AI references hosts by ID. Every MCP call written to an in-app audit log. AI-driven sessions visibly marked in the UI. **Amended (ADR 0021 R3):** the full tool list per tier is in ADR 0021 R3, including `open_session`, `close_session`, `upload_file`, `download_file` and `delete_file`; local files for transfers must be inside `ai_access.local_folders`; policy `ai_access.allowed_tiers` can remove tiers. **Amended 2026-12-20 (ADR 0021 R12–R15):** a profile decides how often act and transfer tools are asked about and never gives more than the rules; limits pause a program that works on its own; a command can be shown in a read-only view while it runs; and a terminal listens to the person or to one AI program, which the tab says. |
| 5 | **Fine-grained permissions controllable in the app** (in addition to #4). Granularity defined in ADR 0004. |
| 6 | **App must be running** for MCP (approvals need a visible UI). |
