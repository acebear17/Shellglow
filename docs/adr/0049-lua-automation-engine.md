<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0049 — Lua automation engine

- **Status:** Accepted
- **Date:** 2026-12-12
- **Relates to:** ADR 0002 (platforms), ADR 0003, ADR 0004 (policy, budgets), ADR 0013 (audit record), ADR 0020 (vault), ADR 0021 R9 (unsafe code), ADR 0029 (snippets)

## Context

Snippets and macros send text to a terminal. They can't read an answer, decide anything, or work across hosts. People fill that gap with scripts outside Shellglow, which need the servers' logins a second time. A script inside Shellglow can use the saved hosts without ever seeing a login, but scripts are shared and copied, so each one has to be treated as untrusted code.

## Decisions

### D1 — Lua 5.4, built in through `mlua`

`mlua` 0.12 (MIT), pinned exactly, with `lua54`, `vendored`, `async` and `serialize`. Lua (MIT) is compiled from source into Shellglow, so there is no system Lua to find.

What decided it: it has an instruction hook, a memory limit, async functions called from Lua, and typed errors, and it builds with the C compiler the build already needs, on x86_64 and ARM64, Windows and Linux. Its unsafe code stays inside the dependency; `shellglow-script` forbids unsafe code, so R9 of ADR 0021 holds.

| Alternative | Why not |
|---|---|
| Luau through `mlua` | The stronger sandbox, and interrupts in more places. But it is another dialect: no standard language server setup, and a C++ build. Worth another look if D3's pattern limit becomes a problem. |
| LuaJIT | Lua 5.1, weaker ARM64 Windows support, and hooks don't run in compiled code. |
| `piccolo` or other Lua in Rust | No C at all, but incomplete and pre-release. |
| `rlua` | Retired in favour of `mlua`. |
| Rhai, Starlark | Good sandboxes, but a language administrators would have to learn for Shellglow alone. |
| WebAssembly | The best isolation, but every author would need a toolchain. |

### D2 — A crate of its own

`shellglow-script` sits beside the UI and MCP adapters, over `shellglow-core`. Core doesn't depend on it. It holds behaviour, unlike the other adapters: putting a C interpreter and a script library inside core would make every core user build them.

### D3 — The interpreter holds no capability

Every call that touches anything outside the script becomes a `Request` to a broker written in Rust. The broker checks policy, the granted capability, the scope and the limits, then asks a provider. The sandbox removes `io`, `package`, `debug`, `load` and the like, but that isn't what protects the person: a script that got hold of the whole Lua state still has only what it was granted.

The same protocol runs over a pipe, so a script can run in a **worker process** without other changes.

| | In the app | In a worker |
|---|---|---|
| Permissions, scope, time, memory and call limits | enforced | enforced |
| Endless Lua loop | stopped | stopped |
| A slow match inside Lua's own C code | the run ends after 3 seconds; its thread goes on until the match does | the process is ended after 2 seconds |
| A crash or memory bug in the interpreter | takes the app down, or could reach its memory, where secrets are | stays in the worker |
| Cost | none | a process start for each run |

**The worker is shut in by the operating system** ([ADR 0056](0056-containing-the-script-worker.md)): someone who breaks out of Lua there can't open a file, connect, start a program or reach another process. A system that can't do that runs no worker. In the app's own process there is no such wall, so only the person's own scripts and the built-in ones run there.

In-process is the default until installers ship the signed worker. From then on the worker is the default. `scripts.require_process_isolation` already insists on it.

### D4 — Permissions are for exact text

A script asks for capabilities in its header; the header grants nothing. A person allows them for this run, or keeps the approval. A kept approval matches only the same script text, module texts, requested capabilities and policy, and hosts and folders no wider than before. What runs is the text that was validated, not the file read again. During a run, reaching outside the scope asks again, or is refused when nobody is there. The answer holds for that run, and only for the capability that was asked about.

The vault, the profile folder and the script library can't be reached through any approval. `sessions.execute` is marked as high authority and described as "any command": a read-only script is a promise by its author, not something Shellglow can check.

### D5 — Sessions belong to whoever opened them

A script's connections are its own and end with it. An open terminal can be used only if the person chose it for that run, is marked until the last script using it lets go, is never closed by the script, and can't be read or typed into while the line with its cursor looks like a question for a password. That goes by the words, in English and about twenty-five other languages: a server doesn't say when it hides what is typed, so a question in words of its own isn't recognised. Host keys and sign-in questions go to the person. In a run with nobody there they aren't asked: the connection fails. With `reuse`, a script may share a connection the app already has, and doesn't close it.

### D6 — Limits and stopping

Every limit is enforced in Rust. Policy lowers limits and can't raise them. Cancelling, timing out or passing a limit raises an error that the script's own `pcall` can't swallow. Text longer than 1 MiB is refused by Lua patterns, and repeated wildcards are refused earlier; the regular expressions offered instead run in linear time.

### D7 — Storage

Everything is under `scripts/` in the profile: scripts as plain `.lua` files under `library/` and `modules/`, earlier versions under `versions/`, and `index.json`, `approvals.json`, `history.json`, `schedules.json` and `audit.jsonl`. Files are replaced whole. A damaged one is set aside, and for approvals that means asking again. One that can't be read is an error, so it is never taken for an empty one and written over. A change that couldn't be saved didn't happen.

Plain files, not the database: people keep scripts in version control and edit them elsewhere. A text changed on disk has another hash, so it needs a new approval.

The audit record follows ADR 0013 and is a separate file. It holds who ran what, where, with which permissions, and how it ended. It never holds commands, parameters or output. A run that can't be recorded doesn't start. History keeps the same for people, for `scripts.history_days`. Of an error both keep the code and words of our own, never the script's message: it may quote a server, whatever code the script gave it.

### D8 — Signatures

A detached Ed25519 signature (RFC 8032) over the script's bytes, checked with `ring`, which is already in use. It vouches for a script and grants nothing. Trusted keys come from policy. Where policy requires signatures, a key a person added doesn't count.

### D9 — Schedules run only while the app is open

No service and no system scheduler. A due script needs a kept approval that covers it, and never asks anyone. A script that asks for no permission has nothing to approve: it reaches no host, file or terminal, and runs as scheduled. Either way it runs only the text it was scheduled with. A due time that was dealt with isn't repeated when the clock is set back. Times follow the computer's time zone through clock changes: a time that is skipped runs at the first moment after, and one that happens twice runs once. On Linux the rules come from the system's time zone files through `tz-rs` (MIT or Apache-2.0, pure Rust), because the `time` crate can't read them safely there. Core's crontab parser works in a fixed offset from UTC, so the scheduler has its own.

### D10 — Policy

20 new `scripts.*` keys, listed in `docs/policy-reference.md`. Their defaults allow scripting. They change the list of settings, not the schema's shape.

### D11 — The API has a version

A script names the API version it was written for. Version 1 doesn't change meaning. `src/api.txt` is the one description, from which the reference, the language server annotations and the editor's catalogue are written; a test compares it with what the interpreter really offers.

`schedules.create` is a reserved name: no function of version 1 uses it.

## Consequences

- A C interpreter joins the build: new crates are `mlua`, `mlua-sys`, `lua-src`, `luajit-src` (a build dependency of `mlua-sys`, not compiled), `bstr`, `erased-serde`, `serde-value`, `typeid`, `maybe-dangling`, `which` and, on Linux, `tz-rs`.
- Security fixes in Lua reach people only through a new Shellglow.
- In-process, an approved script that finds a memory bug in Lua could reach the app's memory. So scripts from others run only in the worker, and organisations can require it for all.
- On Windows a script can't use a name that means something else there: a device, an alternate data stream, or a name ending in a dot or a space. It can't name a network share either, unless a person chose something on that share for it, since Windows signs in to a server as soon as a path names it. Shares of this computer under its own name or a loopback address are never reachable; its other addresses are not recognised.
- Local paths are resolved first; the resolved path is the one approved, checked and opened, and what was opened is compared with it afterwards. Writing and listing can only compare just before. Another program running as the same user could still change a link in that moment. Such a program already has that user's files.
- Policy is read when a run starts, after it has waited for its turn. A change doesn't end a run in progress.
