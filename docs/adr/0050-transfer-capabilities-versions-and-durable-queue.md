<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0050 — Transfer capabilities, file versions and a durable queue

- **Status:** Accepted (2026-12-16)
- **Date:** 2026-12-12
- **Relates to:** ADR 0004 (#1 budgets), ADR 0020 (secrets), ADR 0051 (policy, limits, scheduling of slots),
  ADR 0052 (verification), ADR 0053 (scheduled transfers), AGENTS.md "Secrets", "Threading"

## Context
Shellglow should be able to replace a standalone SFTP client. The transfer queue already claimed destinations
across processes, wrote new files beside their place and only continued a file where its own bytes still were.
But it lived only in memory. A restart lost it, nobody could ask a place what it supports, and an editor had no
way to tell whether a remote file changed under it. Four places hold files today: this computer, SFTP, FTP/FTPS
and S3. They differ widely, and more will come.

## Decision
- **One interface, more methods.** Every place stays a `fs::FileSystem`. New methods have defaults, so a future
  protocol only overrides what it can really do: `capabilities`, `version`, `copy_within`, `read_link`, `space`,
  `writes_in_place`, `is_closed`. No second endpoint abstraction is added.
- **Capabilities are found, not assumed** (`transfer::capability`). Each capability is `Yes`, `No` or `Unknown`.
  `Unknown` means the only way to know is to try, such as an SFTP server's POSIX rename. The value then changes
  to what the server answered. An operation a place cannot do fails with the structured `Unavailable` error. It
  is never imitated: there is no copy by download-and-upload posing as a server-side copy, and no checksum posing
  as a native one. The matrix is in `docs/transfer/capabilities.md`.
- **File versions** (`transfer::version`). A `VersionToken` holds the strongest identity the place gives, plus a
  `Strength` that says how much a comparison proves: S3's ETag is `Strong`, and a local file's nanosecond date
  and file number are `Moderate`; both detect changes reliably. SFTP and FTP only give size and a date to the
  second (`Weak`), so detection is `Limited`. Callers never claim
  more than the strength allows. Documents for editors (`transfer::document`) save only over the version they
  read and return `SaveOutcome::Conflict` otherwise. No supported place offers a conditional replace, so a window
  between check and replace remains. It is documented, and destination claims narrow it within Shellglow.
- **The queue on disk** (`transfer::queue::persist`). This is a separate SQLite file (`transfers/queue.db` in the profile) in WAL
  mode, not the settings database, so progress writes never contend with it. There is one row per job and one
  per file. Each change writes only its own row; changes made close together share a transaction on a writer
  thread, so the queue never waits for the disk. Byte progress is **not** stored: on resume, the destination's
  real partial file is checked against the source (size, date and version) before a byte is appended. The
  layout is versioned with `PRAGMA user_version` and ordered migration steps. A file newer than the build is
  refused, not rewritten. If a batch fails, each change in it is written on its own, so one bad change cannot
  lose its neighbours. A change that still could not be written is held and tried again every few seconds, and
  the queue says until then that it is not all kept (`is_kept`). If the file cannot be opened at start-up, or
  another running copy holds it, transfers still work, unsaved, and the person is told; kept jobs that cannot be
  read are counted and said too.
- **Opened beside the first window.** The app opens the file on a thread of its own, because the first window need
  not wait for the disk (`Core::keep_transfers_soon`). A transfer added in that moment waits for it, so it gets a
  number and a place in the order after those in the file.
- **Keeping can change while the app runs.** When policy stops allowing it, unfinished jobs are removed from
  the file. When policy allows it again, every live job is written anew, also if the app was started while it
  was not allowed.
- **What is stored.** Places by an `EndpointRef` (kind, a key such as the saved host id, the identity the job was
  made against, and a label), paths, options and per-file outcomes. Never a password, key, token or file
  contents. A job that starts after another keeps that job's number, so the order survives a restart.
- **Restart and crash recovery** (`transfer::queue::restore`). Jobs that were running come back as
  `Interrupted`, with their places closed. Nothing resumes by itself. Resuming opens both places through an
  `EndpointResolver`. An `Auth` error leaves the job in `AwaitingAuthentication`. A place whose identity differs
  from the stored one is refused. Policy is applied again before the first file. A job is handed to the live queue
  in one step: it is never in both lists or in neither.
- **Quitting.** The queue first stops its workers where each file can go on later, then writes what is left and
  closes its file (`TransferQueue::stop`).
- **Safe resume.** A file goes on only if its source still has the size, date and version it had, and everything
  in the partial file is the beginning of the source. All of it is compared, not its last piece, while the job
  holds the claim on the destination. A complete file found under its final name after a crash counts as copied
  only if the whole of it equals the source. This costs reading the part that is already there once, at both
  ends. If a file cannot be resumed safely and starting over would throw away 16 MiB or more already copied, the
  job asks a `ResumeQuestion` (restart, rename, skip or cancel) first; below that it starts over, as copying so
  little again costs less than the question. A job can set another size (`ask_before_restart`; 0 always asks).
  An answer names the question it was shown with; an answer to an earlier
  question changes nothing.
- **Only its own leftovers are removed.** Cancelling and tidying up, also after a restart, take the claim on the
  destination and remove a partial file only when it is shown to be the job's: it is still the version the job let
  go of, it is empty, or it is nothing but the beginning of what the job copies. Anything else stays, and the
  person is told.
- **Lost connections.** A saved SFTP server is connected to again on the next use (`transfer::guarded`). A file
  that was being written when the connection was lost is not written on, or put in place, over the new
  connection until what arrived has been checked again.

## Consequences
- An app restart or crash keeps the queue, and continuing a file is always checked first. A destination is
  never replaced by a partial file.
- `transfers/queue.db` is a new storage format, so changes to it need migration steps.
- `Strength::Limited` is visible to callers. An editor has to say that conflict detection over SFTP or FTP
  cannot see a same-size change within one second.
- BLAKE3, SFTP `copy-data` and `check-file`, and S3 conditional writes are not used. Each would need either a
  new dependency or server-side behaviour that is not available everywhere.
