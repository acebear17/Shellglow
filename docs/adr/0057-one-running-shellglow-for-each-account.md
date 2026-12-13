<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0057 — One running Shellglow for each account

- **Status:** Accepted
- **Date:** 2026-12-12
- **Relates to:** ADR 0014 (tray), ADR 0018 (AI pipe's access list), ADR 0019 (updates), ADR 0021 R9 (unsafe code), ADR 0034 (Windows installers)

## Context

Nothing stopped a second Shellglow from starting. Two of them share the account's one vault and, usually, one profile: each has its own lock screen, AI gate, scheduled work and idea of the settings. After an update, the earlier and the new version could run side by side.

## Decisions

### D1 — One for each account

Whichever copy (installed or portable) and whichever profile is started, an account runs one Shellglow. Other accounts of the computer are separate, also when they are signed in at the same time. These don't count, as they show nobody a window or aren't the application: `--help`, `--version`, `--screenshot`, `--startup-probe`, the update helper (`--finish-update`), the script worker and the `shellglow-mcp` bridge. A debug build has a lock of its own, so developers can work with a released Shellglow open. The performance job measures several at once, so its builds are compiled without the rule (`SHELLGLOW_MEASURED_BUILD`); nothing turns it off in a build that is shipped.

### D2 — A lock the system lets go of

The running one holds an operating-system lock on a file in the account's claims folder (`%LOCALAPPDATA%\shellglow\claims`, `~/.cache/shellglow/claims`), from before it touches the profile until the process ends. A crash therefore never leaves it locked. The folder must belong to the account alone. On Linux the file's name also holds the computer's id, because several computers may share one home folder.

Where no lock can be made at all (a read-only or damaged home folder), Shellglow runs without one. A person must still get at their servers.

### D3 — A second start hands over and ends

It sends what it was asked for to the running one and ends with exit code 0. The running one comes to the front, also from the tray, and does it. If it is locked, it shows the lock and waits until the person has unlocked, as a first start already does.

- **Way there:** on Windows a named pipe with a new random name for each run, which a file beside the lock tells; elsewhere a socket in the same folder. Each side checks that the other is the same account.
- **Request:** one line of JSON, at most 256 KiB: version, profile if one was named, `--hidden`, and the options. Files and folders are made whole paths first. The options are read by the command line's own parser, so nothing gets past its checks. It can ask for nothing that starting Shellglow couldn't.
- **Once:** a request that was sent is never sent again, so no command runs twice. Until it can be sent, the second start waits up to 10 seconds for one that is still starting or closing. If the lock comes free, it becomes the running one.

### D4 — What is refused, never run beside

The second start says why in the person's language, on standard error and as a notification, and ends with exit code 1, when the running one:

- uses another profile than the one named with `--profile` or `SHELLGLOW_PROFILE`;
- is in another sign-in session of the account (Windows), where nobody at this screen would see it;
- runs as administrator and this one doesn't. The account is the same, so the pipe's access list would let it in, and an ordinary program could have a command started with an administrator's rights. The pipe therefore carries the running one's integrity level, and Windows keeps everything below it out;
- doesn't answer or doesn't understand.

### D5 — After an update

A request from another version makes the running one say that Shellglow was updated and has to be closed and opened again. A Windows installer run by hand asks before it replaces anything instead: it closes the running one and has Windows open it again, or leaves it open until Windows restarts (ADR 0034).

## Why

A lock file is let go of by the system in every case, works the same on both systems and needs no service. Handing over keeps file associations, links and `shellglow ssh …` working with a window open. `%LOCALAPPDATA%` and the claims folder are already used for locks between processes.

## Costs and risks

- Two profiles can't be used at the same time any more.
- A version from before this record holds no lock, so it can still run beside a new one until it is closed.
- On Wayland a program can't bring itself to the front; the desktop points at it instead.

## Other options

- **One for each profile:** lets two run with one vault, which is what D1 rules out.
- **A named mutex on Windows:** would need a second way on Linux, and more `unsafe` code.
- **Only a message, without handing over:** `shellglow ssh host` and opening a file would stop working whenever a window is open.
