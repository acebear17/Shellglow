<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0051 — Transfer policy, fair limits and a narrow automation interface

- **Status:** Proposed
- **Date:** 2026-12-12
- **Relates to:** ADR 0050, ADR 0053, AGENTS.md "Policy", "MCP and AI access", `docs/policy-reference.md`

## Context
Administrators need to restrict what transfers may do and how much network they may use. Scripts (the Lua
work) and editors need files, but must not get credentials or raw connections. Thousands of queued files must
not starve a single small one.

## Decision
- **Policy keys** (`transfer.*` in `policy/schema.toml`, policy only, not shown in Settings): uploads, downloads,
  remote to remote, remote changes, remote deletion, permission changes, keeping the queue, history days,
  scheduled transfers, dragging out of the app, per-host concurrency, bandwidth (total, upload, download, per
  host), minimum verification, retries, and audit. Policy only tightens.
- **Applied when the work runs, not only when it is queued.** `TransferPolicy` arrives through a `watch` channel.
  The queue checks it before each file. A refused job waits in `AwaitingPolicyApproval` and goes on by itself
  if policy later allows it. Restored and scheduled jobs are checked the same way. Everything that reaches a
  server outside the queue (the file manager, the editor, assistants, scripts) goes through `Guarded`, which
  checks the current policy on every change.
- **Fair slots** (`queue::slots`). Each file being copied takes one slot. Slots are handed out by priority, then
  to the job with the fewest running, then by queue position, within limits for everything, per host and per
  protocol; this computer counts as a protocol of its own. A job with many files cannot take every slot from a
  one-file job. The number of tasks is bounded by the slots, not by the number of files. Policy, pauses and quiet
  periods are looked at again once a slot is granted, because waiting for one can take long. Comparing a partial
  file before going on with it also takes a slot.
- **Bandwidth** (`queue::limit`). Token buckets for everything, upload, download, each host and each job. A
  bucket may run into debt, so a large piece goes through and the next waits, which keeps the average exact
  without splitting reads. A wait is worked out again when a limit changes, and a wait that is given up returns
  what it took. It runs on tokio's clock, so tests use paused time.
- **Back-pressure.** Reader and writer pass bounded buffers. Memory per running file is a small fixed number of
  buffers, whatever the file's size.
- **Retries.** These are per job: a number of attempts, then exponential backoff from 2 s up to 5 min, with an
  optional window after which no new attempt starts. Only failures another attempt might get past are retried
  (connection loss, timeouts). Refusals, full disks and conflicts are not.
- **Audit** (`transfer.audit`). Each job's outcome is recorded in `transfer-audit.jsonl` in the profile, with places,
  paths, sizes, outcome and verification. Never contents or credentials.
- **Automation** (`transfer::automation`). The app grants a script named places, each confined below one folder.
  The script asks by name and relative path; it never receives a `FileSystem`, a host or a credential. It can
  read metadata, list, read a bounded amount, start transfers into the queue, watch them, cancel them, read
  their results and ask for verification. There is nothing to remove or rename. Links inside a folder it copies
  are left out and listed, as they may lead out of what was granted. No script language is a
  dependency of the engine.

## Consequences
- An administrator's change reaches pending and restored transfers before their next file, without a restart.
- Policy is checked in two places (the queue and `Guarded`), and both have tests.
- Scripts are as limited as a person using the queue, never more capable.
