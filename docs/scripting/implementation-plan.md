<!-- SPDX-License-Identifier: GPL-3.0-only -->
# Scripting: implementation plan

## In this change

| Step | Where | Checked by |
|---|---|---|
| Sandboxed Lua 5.4, limits, stops that can't be caught | `vm/`, `limits.rs` | `tests/sandbox.rs` |
| The same in a worker process | `worker.rs`, `bin/worker.rs` | `tests/worker.rs`, `tests/hostile_worker.rs` |
| Broker, capabilities, scopes, approvals | `broker.rs`, `permissions.rs` | `tests/engine.rs`, `tests/local_files.rs` |
| Executions, events, history, audit record | `execution.rs`, `events.rs`, `history.rs`, `audit.rs` | `tests/engine.rs`, `tests/library.rs`, `tests/history.rs` |
| Library, modules, versions, presets, signatures | `registry.rs`, `modules.rs`, `signing.rs` | `tests/library.rs`, `tests/signing.rs` |
| Schedules | `scheduler.rs`, `zone.rs` | `tests/scheduler.rs` |
| The Lua API, its reference, annotations and editor catalogue | `vm/`, `api.txt`, `documentation.rs` | `tests/api.rs`, `tests/documentation.rs` |
| Policy keys | `policy/schema.toml`, `policy.rs` | `tests/policy.rs` |
| Providers over the real app | `providers/core.rs` | `tests/app.rs` |
| 20 read-only examples | `library/` | `tests/examples.rs` |

## In the app

| Step | Where | Checked by |
|---|---|---|
| The library and the engine, made when first needed, off the window's thread; stopped when Shellglow closes | `shellglow-ui/src/scripts.rs` | `shellglow-ui/src/tests/scripts.rs` |
| The Scripts page: list, search, new, rename, duplicate, import, export, remove | `ui/pages.slint`, `scripts.rs` | the same tests |
| A script in a tab of the editor: Lua colours, completion from the API catalogue, mistakes found without running, Run and Stop, output below the text | `scripts.rs`, `execution::check_source` | the same tests |
| One dialog for a run's values and hosts, the permission request, a script's questions and approvals during a run | `ui/pages.slint` (`ScriptForm`), `ui/script-words.slint` | the same tests |
| The `scripts.*` policies in effect; seven of them on a page of Settings | `policy/schema.toml`, `shellglow-ui/src/nav.rs` | `shellglow-policy/tests/settings_used.rs` |
| The worker program in every package, and readable by restricted app packages where no setup ran (ADR 0056 D4) | `packaging/`, `shellglow-ui/Cargo.toml`, `scripts.rs` | the release's package checks |
| 7 getting-started scripts that reach nothing | `library/starters/` | `tests/starters.rs` |
| Help in four languages | `shellglow-ui/help/*/scripts.md` | the help tests |

## Left to do

1. **Schedules.** The app doesn't start the `Scheduler`, and has no screen to make a schedule. `scripts.allow_scheduled` decides it ahead of time.
2. **Past runs.** `history.jsonl` is written and pruned; nothing lists it.
3. **Open terminals.** A run can't be given a terminal that is already open, so `sessions.terminal` scripts have nothing to use, and `EventKind::TerminalControl` isn't shown.
4. **Transfers.** The `FileTransfers` adapter over the transfer queue. Until then a script's copies go through its own SFTP channel: whole files up to 16 MiB, no resuming.
5. **The engine's words.** Its messages (refusals, errors, what a permission means) are English and have to become translatable there. The app's own words around them are translated.
6. **The worker for every script.** Only imported scripts, and every script when `scripts.require_process_isolation` is set, run in the worker. Making it the default is ADR 0049 D3.
7. **Windows uninstall.** The worker's AppContainer profile stays after uninstalling. The worker is signed when the app is (see the roadmap's code signing).
8. **macOS.** No contained worker there, so imported scripts fail with `unsupported`.
9. **Longer runs.** The app gives the engine `Limits::default()`, and policy only lowers a limit (ADR 0049 D6), so ten minutes, 64 MiB and 100 hosts are the most. Raising them is a decision for an ADR.
