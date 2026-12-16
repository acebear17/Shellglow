<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0053 — Transfers scheduled inside the app

- **Status:** Accepted (2026-12-16)
- **Date:** 2026-12-12
- **Relates to:** ADR 0050, ADR 0051 (`transfer.allow_scheduled`), ADR 0004 (#1 idle CPU)

## Context
Administrators schedule transfers at night or after another job finishes. An operating-system service or a
hosted scheduler would change Shellglow's security model and footprint.

## Decision
- **Only while Shellglow runs** (`queue::schedule`). Nothing is installed in the system and nothing is handed to
  a server to run later.
- **Start:** now, at a time, after another job, or after the queue is empty. Quiet periods (days and times of
  day) pause a job between files and resume it when they end. They are looked at again when a file gets its slot.
- **Missed starts** (the app was closed at the time): either run late, or skip once the time is more than a
  grace period past. A skipped job ends as `Skipped` with the reason, not as failed, and none of its files is
  touched. Only a job that never started can miss its start; one that was interrupted goes on.
- **Retry window:** no new attempt starts once the window after the first attempt has passed. It counts from when
  that attempt got its slot, not from when the job was queued.
- **Pure rules over an injected clock.** `waits(start, missed, now, others_over)` and `quiet_until` take time
  as an argument, so the tests are exact. The queue wakes at most every 30 s while something waits, and not at
  all otherwise.
- Scheduled and restored jobs need current authentication and pass current policy before they start, like any
  other job.

## Consequences
- A scheduled transfer does not run while Shellglow is closed. This is documented, not hidden.
- A system service can be added later in a separate ADR, without changing these rules.
