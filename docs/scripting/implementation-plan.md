<!-- SPDX-License-Identifier: GPL-3.0-only -->
# Scripting: implementation plan

## In this change

| Step | Where | Checked by |
|---|---|---|
| Sandboxed Lua 5.4, limits, stops that can't be caught | `vm/`, `limits.rs` | `tests/sandbox.rs` |
| The same in a worker process | `worker.rs`, `bin/worker.rs` | `tests/worker.rs`, `tests/hostile_worker.rs` |
| Broker, capabilities, scopes, approvals | `broker.rs`, `permissions.rs` | `tests/engine.rs`, `tests/local_files.rs` |
| Executions, events, history, audit record | `execution.rs`, `events.rs`, `history.rs`, `audit.rs` | `tests/engine.rs`, `tests/library.rs` |
| Library, modules, versions, presets, signatures | `registry.rs`, `modules.rs`, `signing.rs` | `tests/library.rs`, `tests/signing.rs` |
| Schedules | `scheduler.rs`, `zone.rs` | `tests/scheduler.rs` |
| The Lua API, its reference, annotations and editor catalogue | `vm/`, `api.txt`, `documentation.rs` | `tests/api.rs`, `tests/documentation.rs` |
| Policy keys | `policy/schema.toml`, `policy.rs` | `tests/policy.rs` |
| Providers over the real app | `providers/core.rs` | `tests/app.rs` |
| 20 read-only examples | `library/` | `tests/examples.rs` |

## Left to do

0. **Shipping the worker.** It is built and contained ([ADR 0056](../adr/0056-containing-the-script-worker.md)), but no installer has it. Beside the app, signed, readable by restricted app packages on Windows (D4), and its AppContainer profile deleted by uninstalling. Until then imported scripts don't run.
1. **App wiring.** Nothing in the app makes a `ScriptEngine` yet: `shellglow-ui` doesn't depend on this crate. It needs the setup in the [integration guide](integration.md), an `Interact`, a `RuntimeApprover`, and stopping at exit. The `scripts.*` policies say they have no effect yet: take that out of `policy/schema.toml` in the same change.
2. **Screens.** Library, permission dialog, run output, schedules. The words in the engine's messages are English and have to become translatable there.
3. **Editor.** Register the catalogue and the diagnostics adapter once `feat/editor` is merged.
4. **Transfers.** The `FileTransfers` adapter once `feat/transfer-engine` is merged.
5. **Packaging.** Ship and sign `shellglow-script-worker`, and make the worker the default in the same change (ADR 0049, D3).
