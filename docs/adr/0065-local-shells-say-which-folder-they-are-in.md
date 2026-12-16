<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0065 — Local shells say which folder they are in

- **Status:** Accepted
- **Date:** 2026-12-16
- **Relates to:** [ADR 0032](0032-in-terminal-ai-assist.md) (which keeps shell-integration scripts out of remote
  shells; that stays)

## Context

The pane beside a terminal shows a server's files and follows the terminal's folder. Beside a shell of this computer it
can show this computer's files, but it can follow only a shell that says where it is (OSC 7 or OSC 9;9, which the
terminal already reads). Over SSH, Shellglow asks the server when the shell says nothing. On this computer there is
nobody to ask on Windows, and the shells there say nothing by default:

- PowerShell doesn't change its process's folder on `cd`, so even reading the process would give the wrong answer.
- Command Prompt and Git Bash do, but reading another process's folder on Windows needs unsafe calls into undocumented
  structures.

## Decisions

1. **Shellglow asks the shells it starts itself to say their folder at each prompt.** Only those it knows, only in the
   tab it opens, and only through how the program is started. No file of the person's is read or changed.

   | Shell | How |
   |---|---|
   | PowerShell 5 and 7 | `-NoExit -Command` with a fixed line that wraps the `prompt` function after the profile has run: the person's own prompt first, then OSC 9;9 |
   | Command Prompt | the `PROMPT` variable: OSC 9;9 with `$P`, then the person's own `PROMPT`, or `$P$G` |
   | Git Bash | the `PROMPT_COMMAND` variable: the person's own, then OSC 9;9 with the folder as Windows writes it, looked up only when it changed: that starts a process, about 70 ms at each prompt |

   In PowerShell and Git Bash the person's own part runs first, so it still sees how the last command ended.

2. **On Linux nothing is added.** Shellglow reads `/proc/<pid>/cwd` of the shell it started, which is the person's own
   process. Bash, Zsh, Fish and other shells known to change it on `cd` are read this way, and what their
   terminal says isn't used while they run. PowerShell on Linux gets the line of decision 1. Any other shell is followed
   when it says its folder: Nushell, for one, does, and its process stays where it started.
3. **What a shell says is only a hint.** Anything shown in a terminal can send these sequences, a server reached from
   the local shell included. A folder counts only when it is a full path on a drive of this computer and exists. On
   Windows a network path is never looked at, because looking would sign in to whichever computer it names; nor is
   a device's name. The folder kept with the open tabs is checked the same way before a shell starts there.
4. **What is added is fixed text.** Nothing from a host, a setting or a path is put in it.
5. **A shell started with arguments or a command of the person's own is left alone.** So are scripts and the programs
   Shellglow runs for other features.
6. **It goes with "Follow terminal folder".** With `sftp.follow_terminal` off when the tab opens, nothing is added. No
   new setting or policy key.
7. **WSL waits.** Its files would need `\\wsl.localhost\…`, which decision 3 refuses as a network path, so it needs a
   design of its own.

## Consequences

- The pane follows `cd` in local shells as it does over SSH. AI Assist also learns the folder of the shells
  of decision 1 (ADR 0032 already gives it the folder a shell reports).
- If a profile or startup file sets `PROMPT_COMMAND` afresh, or replaces the PowerShell prompt later, the pane stays
  where it is. Nothing else breaks.
- Command-line records of the computer show the added PowerShell line. Where PowerShell is restricted and refuses it,
  the shell must still open as before; the tests have to cover constrained language mode.
- A server reached with `ssh` from a local shell may name a folder that also exists here, and the pane would go there.
  The terminal drops the computer's name that OSC 7 carries; keeping it would let Shellglow tell them apart.

- Programs started from Command Prompt inherit its `PROMPT`, so a batch file with echo on writes the sequence into its
  output too.

## Checked

On Windows 11: Windows PowerShell 5.1, Command Prompt and Git Bash are followed after `cd`, into a folder with spaces and an
accent in its name. PowerShell keeps a customised prompt, which still sees how the last command ended, in constrained
language mode too, and says nothing for a place that isn't a folder (`Env:`). On Ubuntu: Bash is followed. PowerShell 7
is covered by the tests on GitHub's Windows computers. Zsh and Fish haven't been tried.

## Alternatives

| Option | Why not |
|---|---|
| Ask people to change their own profile | Works today for whoever does, but most never will |
| Add the lines to the person's profile files | Changes files that aren't Shellglow's, and every other terminal with them |
| Read the process's folder on Windows | Wrong for PowerShell, and needs unsafe calls into undocumented structures |
| Type a command into the shell | Shows up in the terminal and in its history, and may land in a running program |
