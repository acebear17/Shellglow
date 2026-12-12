<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0057 — Windows setup: files in use without an administrator, and winget's scope

- **Status:** Proposed
- **Date:** 2026-12-12
- **Relates to:** ADR 0004 (M5 Windows packaging), ADR 0019 (updates, item 4), ADR 0034 (Windows setup)
- **Amends if accepted:** ADR 0034 items 5, 6, 9 and 10

## Context

Two parts of ADR 0034 can't work as written. The setup program isn't built yet, so nothing that ships is affected.

1. **Item 6 replaces a file still in use "at the next restart".** Windows keeps the list of files to replace at a restart (`MoveFileEx` with `MOVEFILE_DELAY_UNTIL_REBOOT`) in `HKEY_LOCAL_MACHINE`, so only an administrator can add to it. A "just you" install runs without one, and the updater always runs that kind. There, the step would fail, and exit code 3010 would promise something that never happens.
2. **Item 10 gives every winget entry the switches `/S` and `/passive`.** A silent setup without a scope installs for "just you" (item 5). The entry for everyone would therefore install for one person, in another folder, while winget records it as installed for everyone.

## Decisions

### D1 — An install for one person never waits for a restart

Windows lets a program file that is running be renamed inside its own volume, without an administrator. So a "just you" install moves a file still in use to its backup folder by renaming it, like every other file, and puts the new one in its place. The running program goes on with the old file until it ends.

- What can't be deleted from the backup folder stays there. The setup deletes it at its next run, and so does its uninstall. Only the folder the journal names is deleted, after checking that it is inside the install folder's parent, is the setup's own and is no link.
- A file that can't be renamed either (another program holds it open and doesn't share it) stops the install: the backup goes back and the setup ends with 1603. The message and the log name the file, and the program that holds it where Windows says which.
- The exit code 3010 and the replacement at a restart remain for an install for everyone, which has an administrator's rights. The updater, which only runs "just you" installs, no longer expects 3010.

### D2 — Every winget entry names its scope

| Entry | `Silent` | `SilentWithProgress` | `Custom` |
| --- | --- | --- | --- |
| `Scope: machine` | `/S` | `/passive` | `/machine` |
| `Scope: user` | `/S` | `/passive` | `/user` |

winget adds `Custom` to whichever of the others it uses, also when a person asks for an interactive install, so the scope is always given. The entries for everyone also say `ElevationRequirement: elevationRequired`, so that winget asks for the administrator's yes rather than a setup that was told to show nothing.

`packaging/windows/check.ps1` installs with the switches of each generated entry and checks that the uninstall entry is in `HKLM` for `machine` and in `HKCU` for `user`.

### D3 — `/S` without a scope stays `/user`

It is the choice that needs no rights and changes the least. Deployment tools give `/machine`, as the Intune guidance in ADR 0034 item 10 already does.

## Why

Renaming works with the rights a "just you" install has, uses the backup and journal the setup already needs, and leaves the person with the new version at the next start instead of a restart of Windows. Naming the scope keeps what winget records and what was installed the same.

## Costs and risks

- Until the old program ends, two versions can run side by side. The setup still asks for it to be closed first (or closes it with `/force-close`), so this is the exception. The single-instance check must not hand a new start over to a program of another version without saying so.
- A backup folder can stay on the disk until the next install or uninstall.

## Other options

- **Ask for an administrator in a "just you" install when a file is in use:** many people who choose it have no administrator's rights, and another administrator's account would see another person's folders.
- **`RunOnce` in the person's own registry, replacing the files at the next sign-in:** works without rights, but leaves a command waiting that other programs of the same person could change, and the install would be half done until then.
- **Failing whenever a file is in use:** simplest, but a `shellglow-mcp` bridge an assistant keeps starting would block every update.
