<!-- SPDX-License-Identifier: GPL-3.0-only -->
# The transfer engine

Everything is in `shellglow-core` under `transfer/`. Decisions: ADR 0050 (capabilities, versions, durable
queue), ADR 0051 (policy, limits, automation), ADR 0052 (verification), ADR 0053 (scheduling). Also see
[capabilities.md](capabilities.md), [benchmarks.md](benchmarks.md) and [drag-and-drop.md](drag-and-drop.md).

## Where things are

| Module | What it does |
|---|---|
| `fs::FileSystem` | The one interface every place implements: this computer, SFTP, FTP/FTPS, S3 |
| `transfer::capability`, `transfer::version` | What a place can do; which version of a file is there |
| `transfer::queue` | The queue: jobs, states, slots, limits, retries, conflicts, resume questions, history |
| `transfer::queue::persist`, `::restore` | The queue on disk and back after a restart or crash |
| `transfer::queue::schedule` | Start times, quiet periods, missed starts |
| `transfer::verify` | Transfer digest and independent verification |
| `transfer::guarded` | Policy on every change made outside the queue; reconnecting a lost SFTP server |
| `transfer::diff` | Folder comparison and copy plans (dry run, never deletes) |
| `transfer::ops` | Metadata, links, bounded reads and writes, search, bulk rename, recursive permissions, sizes |
| `transfer::document` | Remote documents for an editor |
| `transfer::automation` | The narrow interface for scripts |
| `transfer::dnd` | The transfer side of drag and drop |

Every pair of places can be copied between, including remote to remote. Bytes stream through bounded buffers
without an intermediate local file. When both ends are the same server and it supports it (S3 `CopyObject`,
or a local copy), the server copies by itself (`JobOptions::server_side_copy`).

## Queue states

`Queued`, `Preparing`, `Running`, `Paused`, `Interrupted`, `AwaitingAuthentication`,
`AwaitingConflictResolution`, `AwaitingPolicyApproval`, `Verifying`, `Finalising`, then one of `Completed`,
`Skipped`, `Failed` or `Cancelled`. Controls on `TransferQueue`: `pause`, `resume`, `cancel`, and their `_all`
forms; `set_priority`, `move_to`, `retry`, `retry_selected`, `retry_failed`, `history`, and the statistics in
each `JobStatus` and `statistics()`.

## Names that are already there

- `JobStatus::asks` says what a waiting job asks: `Asked::Conflict` or `Asked::Resume`.
- A file over a file follows the job's policy, or asks: replace, keep both, skip, or the same for all the rest.
- A folder over a file asks the same way, for that one name. To replace, the file steps aside, the folder is made and
  only then is the file removed. If the folder can't be made the file comes back, also when the job is cancelled
  meanwhile. The slot is given back while the person is asked.
- A file over a folder never replaces the folder, whatever was answered for all files: it is kept beside it or skipped.
- What is said about a problem comes from `words::plain`, and every text has to be in all catalogues
  (`crates/shellglow-core/tests/words.rs`).

## Persistence and recovery

- The queue is kept in `transfers/queue.db` in the profile, unless policy turns `transfer.keep_queue` off. It is
  SQLite in WAL mode with one row per job and one per file. Progress bytes are not written, so a running
  transfer causes no writes until a file changes state.
- No credentials and no file contents are stored. Places are stored by kind, key (a saved host id) and the
  identity they had.
- After a restart or a crash, unfinished jobs come back as `Interrupted` and wait for the person. Resuming
  reopens both places, refuses a server whose identity changed, and goes to `AwaitingAuthentication` if a sign-in
  is needed. Current policy is then applied.
- Each half-copied file is checked before continuing: the source must have the same size, date and version, and
  the whole partial file must be the beginning of the source. Otherwise, when starting over would throw away
  16 MiB or more (`JobOptions::ask_before_restart`; 0 always asks), a `ResumeQuestion` asks whether to restart,
  rename, skip or cancel; a smaller file just starts over. `reply` takes the number of the question (`JobStatus::question`) with the
  answer, so an answer never goes to a later question.
- A partial file is always written beside the destination, as `.<name>.shellglow-part`
  (`local::partial_path`), never over it, wherever the place can hold one. The previous destination stays until the
  new file is complete and verified as the job requires. S3, server-side copies and files that must be written in
  place have no such file: there the check comes after, and a failure says that the earlier file is already
  replaced (ADR 0052). Removing the partial files of a job that is not resumed is an explicit call:
  `remove_partial`, or `remove_restored_partials` after a restart. Both leave what cannot be shown to be the job's.
- Before the app ends, `TransferQueue::stop` stops the workers where they can go on later and closes the file.
- Finished jobs are kept as history for `transfer.history_days`.

## For the editor (Agent 5)

`transfer::document::RemoteDocument`:

- `open(fs, path, limit)` reads a bounded file and takes its `VersionToken`.
- `contents()`, `version()`, `mode()`, and `detection()`. `detection()` returns `Reliable`, `Limited` or
  `Unavailable`; show the limitation when it is not `Reliable`.
- `changed()` returns `ChangeState` without reading the contents: `Unchanged`, `Changed`, `Deleted`, or
  `Unknown`, which is never taken as unchanged.
- `save(bytes, SaveOptions)` returns `Saved { version, atomic }`, `SavedUnconfirmed` or `Conflict`. `atomic` says whether
  the old file was replaced in one step. Before it writes, it compares the version there with the one that was read. A
  change it finds is a `Conflict`, unless `overwrite_changed` is set. The comparison can miss a change, and one made after
  it can be overwritten without a warning
  ([capabilities.md](capabilities.md#when-somebody-else-changes-the-file-meanwhile)). The version in `Saved` is read once
  the file is in place: it is for the next comparison and prevents nothing. Saves go through a file beside the
  destination and keep permissions.
- `save_as`, `reload`, and `diff_summary`. `version::compare_versions` compares two tokens.

## For scripts (Agent 3)

`transfer::automation::Automation` is built by the app with the queue and named `Grant`s (a place and a
folder). Its methods are `places`, `metadata`, `list`, `read(max)`, `start`, `status`, `wait`, `cancel`, `results` and
`verify`. Paths are relative to a grant, and escaping it is refused. Scripts never get a credential, a
connection or a `FileSystem`. Everything they start is a normal queue job under the same policy, limits and
audit. There is nothing to remove or rename. A folder a script copies comes without the links in it, because
they may lead out of the grant; the job lists each one it left out (`JobOptions::copy_links`).

## Comparing and copying what differs

`transfer::diff::compare` only reads. `diff::plan` turns its results into copies, never into a removal. Each
planned copy keeps the versions of both files as they were compared: if either has changed by the time the queue
reaches it, nothing is replaced. Where the place dates its files only to the second, a change could go unseen, so
the queue asks before it replaces that file (`PlannedOperation::asks`). A finer date still misses a second change
of the same size within the same few milliseconds. Links and entries that could not be
compared are listed as problems in the preview.

This is the only engine that compares folders. The Compare folders tool (`tools::run::compare_folders`) turns its
results into text.

## Remaining visual integration (not done here, by design)

The engine and its APIs are complete. These front-end pieces are still needed:

1. **Queue view.** Done on the Files page: each row names its state in words, with progress, speed, time left,
   retry waits and verification; pause, go on, retry and stop for one job or all; **Start next** (`move_to` 0) for
   a waiting job; and the history with a text filter and **Clear history** (`TransferQueue::clear_history`, which
   leaves unfinished jobs alone). Free reordering and priorities are not shown.
2. **Resume questions.** The transfer list offers Start over, Keep both (`ConflictPolicy::Rename`), Skip and Stop.
   A restored job whose place is not the same server or account any more waits for **Go on anyway…**
   (`resume_anyway`); stopping a restored job removes its own partial file first (`remove_restored_partials`).
3. **Options when starting a transfer.** Verification policy, priority, move or copy, schedule and quiet
   periods, bandwidth for the job, and server-side copy.
4. **Verification results.** Show `Verified` (SHA-256, independent or not), `Size` only, `Unsupported` and
   `Inconclusive` without overstating them.
5. **Comparison window.** Show `transfer::diff` results, let the person pick from the plan, and send it to the
   queue.
6. **File operations.** Search, bulk rename with preview and collisions, recursive permissions, folder size.
   Permissions of several chosen items (not recursive) are set from the file menu, only where the place reports
   `Capability::Permissions`.
7. **Settings.** Concurrency per protocol. Per-host concurrency, bandwidth limits, retries, verification,
   keeping the queue and history days are on the Settings page under File transfer.
8. **Drag and drop.** The platform work listed in [drag-and-drop.md](drag-and-drop.md).
9. **Capabilities.** Disable or explain actions a place reports as `No`, and warn before overwriting where atomic
   replace is not available.
