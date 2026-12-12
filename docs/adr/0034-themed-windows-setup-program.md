<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0034 — A themed Windows setup program in place of the MSI

- **Status:** Accepted (2026-12-11)
- **Date:** 2026-12-11
- **Relates to:** ADR 0004 (M5 Windows packaging, M6 updates), ADR 0007 (R3 release integrity), ADR 0019 (updates, item 4), ADR 0020/0021 (unsafe code only in `shellglow-osbind`), `docs/design-principles.md`, AGENTS.md "UI", "Dependencies", "Policy"
- **Amends if accepted:** ADR 0004 M5 and M6, ADR 0007 R3, ADR 0019 item 4
- **Amended:** 2026-12-12 — exit codes (item 5), files still in use (items 6 and 9) and the scope in winget's entries (item 10)

## Context
Windows is installed today by two MSIs built with WiX (`packaging/windows/shellglow.wxs`): per-machine and
per-user. They have no user interface, so a person is told nothing about the app's network use when installing
it. `docs/privacy/data-flows.md` lists what Shellglow sends and `PRIVACY.md` says so, but the installer itself
discloses nothing, and it cannot look like Shellglow.

Replacing them with one setup program, themed like Shellglow, offers a per-user or per-machine install,
accepts flags for managed deployment and silent installs, and shows the data-transfer disclosure. Group Policy
software installation is the one deployment path that only accepts MSI, so Shellglow would no longer support
it. Intune (as a Win32 app with a detection rule), winget (installer type `exe`), SCCM and scripts all accept
an EXE.

What the MSI gives today and the EXE must therefore reproduce: file copy, Start menu shortcut, uninstall entry
in Windows Settings, major upgrade and refusal to downgrade, rollback of a failed install, silent install, and
policy defaults given at install (`SHELLGLOW_UPDATES_CHECK`, `SHELLGLOW_AI_ACCESS`, `SHELLGLOW_LANGUAGE`,
written as recommended values, per-machine only).

## Decision
1. **One setup program per architecture:** `Shellglow-<version>-<arch>-setup.exe` (`x64`, `arm64`). It carries
   the application files as a compressed payload with a SHA-256 manifest compiled in, checks every file
   before writing it, and does not need the network. The portable zip stays as it is. The two MSIs are no
   longer built after the transition release (item 12).
2. **A new crate, `shellglow-setup`.** A Slint front end. It reuses the application's `Theme` by including
   `crates/shellglow-ui/ui/theme.slint` (and the bundled fonts); it does not link `shellglow-ui` or
   `shellglow-core`. It holds the installer's behaviour, since an installer has no core to delegate to, but no
   Shellglow application logic. It contains no `unsafe` code: elevation, shortcuts and files in use go through a
   new `installer` module of `shellglow-osbind` (ADR 0021 R9), with a `// SAFETY:` comment per block. Registry
   access uses `winreg`, already a workspace dependency. **No new third-party dependency** is proposed; one
   found necessary during the work is added to this ADR before it is used.
3. **Pages**, in this order, each reachable by keyboard, with text from `@tr()`: Welcome and licence
   (GPL-3.0-only); **What leaves your computer** (item 4); Where to install (just you, or everyone; everyone
   asks for administrator approval through the Windows prompt, and shows the shield); Progress; Finished, with a
   "Start Shellglow" choice. Motion follows restraint: only the page change and the progress bar animate, using
   the named motion tokens, and reduced-motion and reduced-transparency settings are honoured.
4. **The disclosure** is short and links to `PRIVACY.md`: Shellglow checks GitHub for updates (once a day, with
   its version as the only identifying text) and checks whether saved hosts answer; an organisation's
   administrator can also set a host list or branding images that are fetched in the background; nothing else is
   sent unless the person uses a feature that connects; AI features are off until turned on. It names where the update and
   host checks are switched off (**Settings**, **Updates**; **Settings**, **Hosts**) and says that only the
   administrator can stop an enforced managed source. It is informational: the setup does not
   change settings, because a per-user install cannot write policy (ADR 0004 M5) and the person's own choices
   belong in the application. A test compares the flows named on the page with `docs/privacy/data-flows.md`.
5. **Flags** (case-insensitive, `/` or `--`; documented in `docs/` and shown by `/?`):

   | Flag | Meaning |
   | --- | --- |
   | `/S`, `/quiet` | No window and no questions |
   | `/passive` | Progress window only, no questions (the updater uses it) |
   | `/user`, `/machine` | Scope. Neither: ask on the page, or `/user` when silent |
   | `/dir=<path>` | Install folder, under Program Files (per-machine only) |
   | `/UPDATES_CHECK=0\|1`, `/AI_ACCESS=0\|1`, `/LANGUAGE=<tag>` | Recommended policy defaults, per-machine only, the same values the MSI properties wrote; a per-user install ignores them and says so in the log (ADR 0004 M5) |
   | `/log=<file>` | Write a log |
   | `/force-close` | Close an open Shellglow first, instead of asking at the end (item 6) |
   | `/no-start` | Do not start Shellglow at the end, nor ask to restart an open one |
   | `/restart` | Restart Windows when the install needs it to finish (per-machine only). Without it the setup never restarts Windows |
   | `/uninstall` | Remove (item 8) |
   | `/purge-profile` | With `/uninstall`: also delete the profile |

   An unknown flag, or a value that is not valid, stops the program with exit code 2 and a message. Flags are
   never ignored silently.

   **Exit codes** are Windows Installer's numbers, so deployment tools' existing handling keeps working. The
   five marked are Intune's own list for a Win32 app and need no setting up there:

   | Code | Intune | Meaning |
   | --- | --- | --- |
   | 0 | Success | Installed, updated or removed |
   | 1707 | Success | This version was already installed whole, so nothing had to change |
   | 3010 | Soft reboot | Done, but Windows must restart to finish (per-machine only, item 6) |
   | 1641 | Hard reboot | Done, and the setup has started the restart, because `/restart` was given |
   | 1618 | Retry | Not now, and nothing was changed: another setup is running (Shellglow's or Windows Installer's) |
   | 2 | | A flag that is unknown or not valid |
   | 1602 | | Cancelled by the person |
   | 1603 | | Failed; what was there before is back |
   | 1638 | | A newer version is already installed |

   A silent install shows nothing and does not require any acceptance flag.
   A folder outside Program Files is refused (exit code 2): the application tells the kind of install from its
   folder, and anywhere else it would not know it was installed for everyone. A folder that holds anything is
   also refused unless it is already a Shellglow install: install, rollback and uninstall never move or delete
   another program's files.
6. **How it installs.** Files go to `%ProgramFiles%\Shellglow` (everyone) or `%LOCALAPPDATA%\Programs\Shellglow`
   (just you), the same folders as the MSIs, so the updater's detection of the install kind is unchanged. The
   setup stages the new files beside the target, verifies them, moves the old ones to a backup folder, moves the
   new ones in, writes the shortcut and registry entries, and only then deletes the backup. Any failure puts the
   backup back (rollback). A journal in the temporary folder lets a crashed run be undone by the next one.
   **An update is always in place,** and for a "just you" install it never needs an administrator: same folder, no
   uninstall first, no question from Windows, no restart. The profile, the vault, the settings, the shortcuts and
   what is pinned to the taskbar stay as they are. This holds on an account that has no administrator's rights at
   all. An install for everyone is updated in place too, but Program Files needs an administrator (or the
   organisation's deployment tool), as item 9 says.
   Only one setup runs at a time on a computer; a second one ends with 1618.
   **An older Shellglow that is open doesn't stop the install, and the setup never opens a second one beside it.**
   When the files are in place, the last page asks to restart it:
   - "Restart Shellglow" asks the open one to close, as its own close button does (so it still warns about open
     sessions and transfers), waits for it, and starts the new version.
   - "Later" leaves it open and starts nothing. The next start of Shellglow after it is closed is the new version.
     Until then, starting Shellglow brings the open one to the front, which says it must restart to finish the
     update. It doesn't use the helper programs beside it (the script worker), which are already the new version.
   - A silent install asks nothing, starts nothing beside the open one, and ends with 0.
   - `/force-close` closes it before anything is replaced. The built-in updater uses this, because the person has
     already agreed to the restart there, and opens the new version afterwards.

   Only one Shellglow runs for each account (a rule of the application itself, not of the setup). An install for
   everyone can meet open ones of other people who are signed in: it leaves those alone, and they say the same.

   Files still in use, by Shellglow or by a `shellglow-mcp` bridge an assistant started, are replaced like this:
   - **Just you.** Replacing a file at the next restart needs an administrator, which this install doesn't have.
     Windows does let a running program's file be renamed on the same drive, so it is moved to the backup folder
     like every other file and the new one takes its place. What can't be deleted from the backup yet goes at the
     setup's next run or at uninstall. A file that can't be renamed either stops the install: the backup goes back,
     and the message and log name the file (1603).
   - **Everyone.** The same, but a file that can't be renamed is replaced at the next restart, and the setup exits
     with 3010, or restarts Windows and exits with 1641 when `/restart` was given.

   A left-over backup folder is deleted only when the journal names it, it is the setup's own, and it is no link.
7. **Registration.** An uninstall entry under `HKLM\Software\Microsoft\Windows\CurrentVersion\Uninstall`
   (everyone) or `HKCU\...` (just you) named `Shellglow`, with the display name, version, publisher, install
   folder, size, help link, `UninstallString` and `QuietUninstallString`. An existing install of the same scope
   is upgraded in place; an older setup never replaces a newer install (1638).
8. **Uninstall.** The setup copies itself to `<install folder>\uninstall.exe`, which the entry runs. In Windows
   Settings it opens a themed page that lists what is removed and asks whether to also delete the profile
   (hosts, settings, vault, logs). **Keep is the default**; deleting the vault shows a second confirmation.
   Silent uninstall (`/uninstall /S`) keeps the profile unless `/purge-profile` is given. It removes the program
   files, shortcut and registry entries (including recommended policy the setup wrote) and then itself, after
   the process ends. Terminal logs in a folder chosen with `terminal.log_folder` are not deleted, and the page
   says so.
9. **The updater (ADR 0019 item 4, Windows).** A per-user install downloads `-x64-setup.exe` or
   `-arm64-setup.exe` instead of the `-user.msi`, verifies it against the signed hash list as before, and the
   `--finish-update` copy runs `<file> /passive /user /force-close`, waits, reopens Shellglow, and reads the
   exit code: 0 and 1707 are done, 1618 is tried again later, and anything else is shown as a failure. 3010 and
   1641 never come from a per-user install. `Install::Msi` and `Install::MsiUser` become `Install::Setup` and
   `Install::SetupUser`; the install kind is still taken from the install folder. As today, a per-machine
   install never runs the built-in updater (the organisation updates it), and a policy that turns
   `updates.check` off stops it for every install.
10. **Winget and Intune.** The winget manifests become `InstallerType: exe`, one installer per scope and
    architecture, with the uninstall entry name as the product code. `InstallerSwitches` are `/S` (`Silent`),
    `/passive` (`SilentWithProgress`) and, as `Custom`, the scope of the entry: `/machine` or `/user`. winget adds
    `Custom` to every install, so the entry for everyone never installs for one person only (a silent setup without
    a scope does). That entry also has `ElevationRequirement: elevationRequired`. 1707 is listed under
    `InstallerSuccessCodes`, and 3010, 1641, 1618, 1602 and 1638 under `ExpectedReturnCodes`.
    Intune guidance in the policy help is rewritten for a Win32 app: install command
    `Shellglow-<version>-x64-setup.exe /S /machine`, uninstall command
    `"%ProgramFiles%\Shellglow\uninstall.exe" /uninstall /S`, detection rule on the uninstall registry key
    and its `DisplayVersion`. Intune's own list of return codes stays as it is (item 5).
11. **Release and checks.** `packaging/windows/build.ps1` builds the setup instead of running `wix build`;
    `.github/workflows/release.yml` builds it on the same `windows` runners and adds it to `SHA256SUMS` and the
    signed list. `packaging/windows/check.ps1` installs, upgrades, downgrades (refused), rolls back a forced
    failure, and uninstalls through the EXE, silently, in both scopes; it also checks every exit
    code of item 5 but 1641, that each winget entry's switches install in the scope it names, and an update in
    place from a standard account with Shellglow open, which must not start a second one; the screenshot job renders every page in the
    Slint testing backend. ADR 0007 R3 ("signed Windows MSI/exe") is unchanged in intent: nothing here adds
    signing, and the SHA-256 and Ed25519 checks of ADR 0019 are what vouch for the file.
12. **Transition.** The updater of a 0.1.0 per-user install looks for `-x64-user.msi` and `-arm64-user.msi`
    assets and cannot use a setup (per-machine installs do not self-update). The first release with the setup therefore ships **both** the MSIs and the setup, and from the
    release after that MSIs are no longer built. A 0.1.0 per-user install that misses that release is still told of a
    newer version but finds no file to download; its person runs the setup by hand, and the release notes say
    so. For that reason every later setup, not only the first, handles an MSI-installed Shellglow:
    - It stages and verifies all its files before it touches the MSI install, so a damaged setup or a full disk
      changes nothing.
    - It reads the recommended policy values the per-machine MSI wrote, removes the MSI with `msiexec /x` (same
      scope, profile untouched) and writes those values back. A policy flag given to the setup wins over the
      value read.
    - The removed Windows Installer registration is not restored. If the install fails after the removal, the
      setup keeps the staged files, the values read and its journal, and the next run finishes the install.

## Why
One themed program gives the disclosure a place at install time, matches the application's look, and gives
managed deployments explicit, documented flags. Keeping the folders, the uninstall name, the exit codes, the
policy keys and the updater's flow means little else changes.

## Costs and risks
- Shellglow now owns install, upgrade, rollback and uninstall, which Windows Installer did before. These are
  covered by the checks in item 11; a defect here can leave a machine half installed, which is why the
  journal, backup and rollback are part of the decision and not later work.
- No repair command and no native MSI deployment: Group Policy software installation accepts only MSI packages,
  so it is no longer supported. Deploy with Intune, SCCM, winget or a startup script instead; the help for
  policies will say so.
- A larger new crate and one more thing to keep in step with `data-flows.md` (item 4's test).
- The setup, like the MSIs, is unsigned, so SmartScreen warns on first run (`ROADMAP.md`, "Code signing").

## Other options
- **Keep the MSIs and add a stock WiX user interface:** simplest, but cannot follow `Theme` or the motion
  rules.
- **Wrap the MSIs in a themed bootstrapper:** keeps native MSI features, but the uninstall entry would stay
  the MSI's, so the themed uninstall and the profile question (item 8) would need extra plumbing, and two
  installers would be kept in step.
- **A different installer toolkit (NSIS, Inno Setup, WiX Burn):** each is a new build-time dependency with a
  look of its own, and none can use the Slint `Theme` directly.
