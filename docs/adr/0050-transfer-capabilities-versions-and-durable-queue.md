<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0050 — Transfer capabilities, file versions and a durable queue

- **Status:** Proposed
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
  lose its neighbours. If the file cannot be opened at start-up, transfers still work, unsaved, and the problem
  is noted.
- **What is stored.** Places by an `EndpointRef` (kind, a key such as the saved host id, the identity the job was
  made against, and a label), paths, options and per-file outcomes. Never a password, key, token or file
  contents.
- **Restart and crash recovery** (`transfer::queue::restore`). Jobs that were running come back as
  `Interrupted`, with their places closed. Nothing resumes by itself. Resuming opens both places through an
  `EndpointResolver`. An `Auth` error leaves the job in `AwaitingAuthentication`. A place whose identity differs
  from the stored one is refused. Policy is applied again before the first file.
- **Safe resume.** A file goes on only if its source still has the size, date and version it had, and the
  partial file beside the destination is a plain file of exactly the expected length that this job wrote. If a
  file cannot be resumed safely, the job asks a `ResumeQuestion` (restart, rename, skip or cancel) instead of
  silently starting over.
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
