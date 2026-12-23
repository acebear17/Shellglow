<!-- SPDX-License-Identifier: GPL-3.0-only -->
# Integrating the scripting engine

For whoever connects `shellglow-script` to the app, the editor or the transfer engine. The app does it in `crates/shellglow-ui/src/scripts.rs`. The decisions are in [ADR 0049](../adr/0049-lua-automation-engine.md). What is done and what is left is in [the plan](implementation-plan.md).

## The parts

| Module | Owns |
|---|---|
| `execution` | `ScriptEngine`: every run from request to result. Start here. |
| `registry` | `ScriptLibrary`: scripts, modules, versions, presets, import and export. |
| `scheduler` | `Scheduler`: runs at set times while the app is open. |
| `permissions` | Capabilities, scopes, kept approvals. |
| `broker` | The trusted side of every call a script makes. All checks are here. |
| `providers` | What the engine needs from the app. `core::CoreProviders` is the real one, `mock::MockWorld` the one for tests. |
| `vm` | The Lua state. Holds no capability: it sends a `Request` and gets an answer. |
| `worker` | The same VM in another process. |
| `documentation` | The API as data. |

## Setting it up

```rust
let dir = profile.join("scripts");
let policy: Arc<dyn PolicySource> = Arc::new(AppPolicy(core.settings.clone()));
let engine = ScriptEngine::new(EngineParts {
    library: Arc::new(ScriptLibrary::open(dir.clone(), policy.clone())?),
    providers: CoreProviders::new(core.clone()).providers(interact, None),
    policy,
    approvals: ApprovalStore::open(dir.join("approvals.json"))?,
    history: History::open(dir.join("history.jsonl"))?,
    audit: ScriptAudit::new(Arc::new(FileSink::open(&dir.join("audit.jsonl"))?)),
    scrub: core.secrets.clone(),
    forbidden: Forbidden(vec![profile.clone(), vault_folder]),
    limits: Limits::default(),
    worker: Some(WorkerCommand { program: next_to_the_app("shellglow-script-worker"), args: vec![] }),
    approver: Some(approver),
    app_version: env!("CARGO_PKG_VERSION").into(),
    runtime: core_runtime_handle,
    max_running: 8,
});
engine.prune_history()?;
let schedules = Scheduler::open(engine.clone(), Some(dir.join("schedules.json")))?;
let running = schedules.run();
```

`AppPolicy` is two lines: `current()` returns `ScriptPolicy::read(&self.0)`. The engine asks again before each validation and each start, so a change of policy applies at once, also to runs that wait for their turn. A run that has started keeps the policy it started under; call `cancel_all` if it has to end.

`forbidden` must name every folder with Shellglow's own data. No approval reaches into it. The library's folder is added by the engine.

Keep `running` for as long as schedules should run: dropping it stops them, and starts of `run()` add up, so call it once. When the app closes: `running.abort()`, then `engine.shutdown(Duration::from_secs(5)).await`. When the vault locks, nothing new starts and calls that need a host fail with `vault.locked`.

## Running a script

```
create → validate ─┬→ PolicyDenied / Failed
                   ├→ AwaitingPermission → decide → Pending
                   └→ Pending → start → Running → Completed / Failed / TimedOut
                                         └ cancel → Cancelling → Cancelled
```

```rust
let mut events = engine.subscribe();
let (id, v) = engine.launch(ExecutionRequest { hosts, params, ..ExecutionRequest::script(&script_id) })?;
if let Some(request) = v.request {
    // Show it. Then, with the person's answer:
    engine.decide(&id, Decision::AllowVersion, &optional_ones_they_ticked)?;
    engine.start(&id)?;
}
let record = engine.wait(&id).await?;
```

The permission dialog shows everything in `PermissionRequest`: each capability's `description` and `authority`, the hosts, terminals and folders, `notes`, `signed_by`, and the content hash for those who want it. Offer "allow this version" only when `can_persist` is true. Give `Authority::High` its own look: `sessions.execute` is not a read.

`engine.cancel(&id)` and `engine.cancel_all()` (the emergency stop) answer at once; the run ends shortly after. Say next to the button that what a server already did stays done.

`subscribe` drops events for a listener that falls behind. `get`, `logs` and `reports` always have the state, so read those again after a `Lagged`.

## What the UI provides

- **`Interact`**: shows a script's questions, notifications and tables. Every call carries a `ScriptOrigin`; show the script's name so nobody takes the question for Shellglow's own. Return `Answer::Dismissed` when the question is closed. A chosen path comes back as `Answer::Path` and is approved for that run.
- **`RuntimeApprover`**: asked when a script reaches for a host or folder outside what was approved. Without one, such calls are refused.
- **The mark on a controlled terminal**: `EventKind::TerminalControl { terminal, active }`. `active: false` comes only when the last script that used the terminal lets go of it, so the last event says how it is.

Neither is asked during a scheduled run.

## The editor

`feat/editor` defines a catalogue format. This crate writes it, so no conversion is needed:

```rust
provider.add(ApiCatalog::from_json(&shellglow_script::documentation::editor_catalog())?);
```

Diagnostics need a small adapter, which belongs where both crates are known:

```rust
impl DiagnosticsProvider for LuaDiagnostics {
    fn diagnostics(&self, ctx: &DocumentContext<'_>) -> Vec<Diagnostic> {
        self.engine.check(&ctx.text.to_string()).into_iter().map(|d| {
            let line = d.line.saturating_sub(1) as usize; // 0 is the whole script
            Diagnostic { range: ctx.text.line_start(line)..ctx.text.line_end(line), /* severity, message, code */ }
        }).collect()
    }
}
```

`check` parses and compiles; it runs nothing. Other editors can use `api/shellglow-api.json` and `types/shellglow.lua`.

To save, pass `ScriptLibrary::save` the content hash the editor loaded. `Error::Conflict` means the file changed since, and nothing was written. "Run" on unsaved text is `ScriptSource::Text`; its approval can't be kept.

## The transfer engine

`FileTransfers` in `providers` is the seam. Until it is given, the broker copies through the host's SFTP channel itself: whole files up to 16 MiB, held in memory, with no resuming.

An adapter over `feat/transfer-engine` maps:

| `FileTransfers` | `TransferQueue` |
|---|---|
| `overwrite: false` | a conflict policy that fails. Not `Skip`: a script has to see `file.exists`. |
| `max_bytes` | check the size before adding |
| `TransferOutcome::sha256` | the verified checksum |
| dropping the future | cancel that job |

Map a policy refusal to `policy.denied`. That branch also has `transfer::automation::Automation`, which grants named places and leaves approval to its caller. The broker's scopes do the same work with paths, so use the queue below it rather than both.

## Schedules

```rust
let s = schedules.create(NewSchedule { /* ... */ })?;
let (run, v) = engine.launch(schedules.request(&s.id)?)?; // to ask for approval, at a time someone is there
```

A schedule runs only with a kept approval for its exact text and scope; a script that asks for no permission needs none. Otherwise it reports `approval.required` through `Scheduler::subscribe`, and nothing runs. `Scheduler::confirm` accepts changed text; the permission is still asked. Nothing runs while the app is closed. `Missed` says what happens to runs that were due then. A stored schedule whose time isn't valid is turned off when it is read, and its `last` outcome says why.

## The worker program

With `worker: None` a script runs on a thread of its own. With a `WorkerCommand` it runs in `shellglow-script-worker`, which is built with this crate. Installers have to ship it beside the app, signed like the app. `scripts.require_process_isolation` refuses to run anything without it.

The system shuts the worker in ([ADR 0056](../adr/0056-containing-the-script-worker.md)): no files, no network, no other programs or processes. Where that can't be done the run fails and says why; there is no way to run it otherwise. On Windows the program must be readable by restricted app packages, which `icacls <file> /grant *S-1-15-2-2:(RX)` does outside `Program Files`. The app does that itself the first time it needs the worker, on that one file.

Without a worker, a script that was imported, or found in the library's folder, doesn't run: it fails with `unsupported`. `Origin::is_own` tells which those are.

## Testing against it

`MockWorld::fleet()` is a small set of hosts with no network. `reply` sets what a command prints, `log` says what the script did. `tests/common/mod.rs` builds an engine on it, `tests/examples.rs` shows fixtures, `tests/hostile_worker.rs` puts a program that breaks the rules in the worker's place, and `tests/app.rs` runs scripts through the real core and an SSH server on this computer.

After changing the API, edit `src/api.txt` and the code in `src/vm/`, then run:

```
SHELLGLOW_WRITE_API=1 cargo test -p shellglow-script --test documentation
```

The tests fail when the description and the VM disagree.
