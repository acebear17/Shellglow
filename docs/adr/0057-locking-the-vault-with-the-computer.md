<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0057 — Locking the vault with the computer

- **Status:** Proposed
- **Date:** 2026-12-12
- **Relates to:** ADR 0020 (vault file), ADR 0021 R9 (unsafe code), ADR 0027 (PIN and idle lock), ADR 0004 (policy)

## Context

Shellglow locks the vault after a time without use. It doesn't notice when the person locks their computer or puts it to sleep, so the vault can stay open behind a locked screen until that time has passed. The keys are then still in memory, and a laptop that sleeps with an open vault carries them along.

Most people expect locking the computer to lock their passwords too. The help now says that it doesn't. Changing it needs a new setting and new calls to the operating system, so it is a decision for the maintainer.

## Proposed decisions

### D1 — Locking the computer, or putting it to sleep, locks the vault

Both do what **Lock now** does: `Core::lock`. Keys are wiped from memory, AI access that needs the vault stops, and open sessions and transfers go on. Unlocking the computer never unlocks the vault. The rules for the PIN don't change.

Without a vault, or with it locked already, nothing happens.

### D2 — A setting, on unless turned off

`vault.lock_with_system` (bool, default on, enforceable and recommendable) beside the time for locking. An organisation can require it. Where the system gives no such notice, the setting says so and the time still applies.

### D3 — Where the notices come from

| | Screen locked | Going to sleep |
|---|---|---|
| Windows | `WTSRegisterSessionNotification`, `WTS_SESSION_LOCK` | `WM_POWERBROADCAST`, `PBT_APMSUSPEND` |
| Linux | logind's `Lock` signal and `LockedHint` of the session | logind's `PrepareForSleep`, with a delay inhibitor held until the vault is locked |

Some Linux screen lockers don't tell logind. For those, `org.freedesktop.ScreenSaver`'s `ActiveChanged` is heard too, where it exists.

### D4 — Where the code lives

The Windows notices need a hidden window and unsafe calls, so they go to `shellglow-osbind`: one function that calls back with *locked* or *sleeping*. This adds to what that crate is for, which `AGENTS.md` has to say. Linux needs `zbus`, which is in the build through other crates and would become a dependency of our own. The source of notices is injected into the core like the clock, so tests use a fake one.

## Alternatives

| Alternative | Why not |
|---|---|
| Leave it, with the help saying so | Nothing to build, but an open vault behind a locked screen isn't what people expect. |
| A shorter time by default | Asks for the PIN more often while working, and still leaves a gap. |
| Read the time since the last input from the system | Says nothing about the lock, and differs between desktops. |
| End sessions as well | Loses work, and someone at a locked screen can't reach them. |

## How it would be checked

- Through the core with the fake source: *locked* and *sleeping* each lock an open vault, sessions stay, AI calls that need the vault are refused, and nothing happens with the setting off.
- On Windows 10 and 11, and on Arch, Debian and Fedora with GNOME and KDE: lock, sleep and wake.

## To decide

1. Is it on by default (proposed), or offered and off?
2. Should sleep be a separate setting? Proposed: no.
3. Should an unlocked vault also lock when a remote session to the computer is disconnected (`WTS_REMOTE_DISCONNECT`)? Proposed: yes, as a lock.
