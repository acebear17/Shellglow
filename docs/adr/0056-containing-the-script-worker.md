<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0056 — Containing the script worker

- **Status:** Accepted
- **Date:** 2026-12-12
- **Relates to:** ADR 0002 (platforms), ADR 0021 R9 (unsafe code), ADR 0034 (Windows installers), ADR 0049 (Lua automation engine)

## Context

ADR 0049 D3 runs a script in a worker process and leaves restricting that process to a later decision. This is that decision. It is needed before the app runs scripts from strangers.

The app already treats the worker as hostile: `tests/hostile_worker.rs` replaces it with a program that breaks the rules, and that program gets nothing from Shellglow that the script wasn't granted. But the worker runs as the person. Someone who breaks out of Lua there doesn't need Shellglow: they can read the person's files, keys in `~/.ssh` included, open connections, and start programs that outlive the run.

The worker needs almost nothing. It reads standard input, writes standard output, allocates memory and looks at the clock. It opens no file, connects to nothing and starts nothing. So it can be shut in tightly without any exceptions for scripts.

## Decisions

### D1 — The worker is contained by the operating system, or it doesn't run

| | Windows | Linux |
|---|---|---|
| Files, registry | less privileged AppContainer without capabilities | Landlock: no access at all. seccomp: no call that opens one |
| Network | the same: no network capability | seccomp: no `socket` |
| Other programs | job object: one process. Child processes forbidden by process policy | seccomp: no `execve`, no `fork`; threads stay allowed |
| Other processes of the person | AppContainer | seccomp: no `ptrace`, `process_vm_*`, `kill` of others |
| Memory | job object limit, above the script's own | `RLIMIT_AS` |
| Ends with the app | job object, closed with the app | `PR_SET_PDEATHSIG`, and end of input as now |
| Put in place by | the app, as it starts the process | memory, open files and the end with the app: the app. The rest: the worker, before it reads the job |

seccomp lists the calls that are allowed, not those that aren't, so a call that a later Linux adds is refused too.

A plain AppContainer isn't enough on Windows: it may use whatever is open to "all application packages", and some programs open the person's folder for temporary files that way. The less privileged kind isn't counted among those.

On Linux the worker can do it itself, because it is still ours until the script's text arrives. On Windows an AppContainer can only be chosen when a process is made.

A system that can't do this (a Linux kernel without Landlock, a Windows folder the AppContainer can't read) is an error that says so. It never falls back to a worker that isn't contained.

### D2 — Only a person's own scripts may run in the app's process

Scripts that were imported run in a contained worker or not at all. So do scripts found in the library's folder that Shellglow didn't put there, copies of either, and unsaved changes to them. `scripts.require_process_isolation` keeps its meaning for all others and comes to mean the contained worker. Once installers ship the worker, it is the default for every script, as ADR 0049 says.

### D3 — Where the code lives

Making the process on Windows needs unsafe calls, so it goes to `shellglow-osbind`, beside the pipe access list: one function that starts a contained process with its pipes. So do the three things the app sets on Linux (the memory limit, no files left open, the end with the app), for which the two crates below have no safe function. `shellglow-script` keeps forbidding unsafe code. This widens what that crate is for, which ADR 0021 R9 and `AGENTS.md` have to say.

Linux needs two crates, which have to pass `deny.toml`: `landlock` (MIT or Apache-2.0) and `seccompiler` (Apache-2.0 or BSD-3-Clause). Both offer safe functions.

### D4 — Packaging

The worker's program must be readable by restricted app packages (`S-1-15-2-2`). Folders under `Program Files` are; a per-user or portable folder isn't, so setup grants it there, on that one file. Until then the worker doesn't start there, and the error says why. **As built (2026-12-18):** no setup runs for a portable copy, so Shellglow makes the grant itself, with `icacls`, the first time it needs the worker in a folder outside `Program Files`: read and run, on that one file. The packages ship the worker beside the app.

Windows needs a registered profile for an AppContainer. Shellglow makes one per account, `Shellglow.Contained`, the first time a script runs in a worker; uninstalling should delete it. The workers share it, and a list on each process keeps them out of one another.

### D5 — How it is checked

`tests/hostile_worker.rs` has a worker that tries to open a file of the person's, connect, start a program, open the app's process and outlive it. Each must fail on Windows and on Arch, Debian and Fedora. Opening a process on Windows takes unsafe code, so `shellglow-osbind` tests that.

## Alternatives

| Alternative | Why not |
|---|---|
| Leave it as it is | Enough for scripts a person wrote. Not for scripts from strangers. |
| A restricted token or low integrity on Windows | Still reads most of the person's files and reaches the network. |
| Bubblewrap or Firejail on Linux | A program that may be missing, and needs user namespaces, which some distributions turn off. |
| WebAssembly | The strongest, and another language or another Lua (ADR 0049, D1). |
| Only signed scripts from others | A signature says who wrote a script, not that it is safe. |

## Consequences

- The engine is built this way. Installers don't ship the worker yet, so in the app imported scripts don't run until they do.
- Before a script runs, the app reads its header and checks its syntax in its own process, with Lua's own parser. Nothing is run there, but a fault in that parser could be reached by a script from a stranger.
- A module has no record of where it came from. A person's own script that uses a stranger's module runs where the person's scripts run, so importing modules needs the same rule before the app offers it.
- The AppContainer's own folder under `%LOCALAPPDATA%\Packages` is the one place a worker that was broken open could write to on Windows.
- Two new crates on Linux, and unsafe code for one more purpose on Windows.
- A run costs a little more to start, once for each run.

## Accepted as proposed

The maintainer accepted on 2026-12-12 that there is no fallback, though it leaves out Linux kernels older than 5.13; that the Windows code goes to `shellglow-osbind`; and that `landlock` and `seccompiler` come in on Linux.
