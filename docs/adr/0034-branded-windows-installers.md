<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0034 — Branded Windows installers

- **Status:** Accepted (2026-12-13)
- **Date:** 2026-12-11, rewritten 2026-12-13
- **Relates to:** ADR 0004 (M5 Windows packaging, M6 updates), ADR 0007 (R3 release integrity, R5 translation), ADR 0019 (updates, item 4), ADR 0021 (R9 unsafe code)
- **Replaces:** this ADR's first version, which put a setup program (`setup.exe`) of our own in place of the MSIs. None of it was built.

## Context
Windows is installed by two MSIs built with WiX (`packaging/windows`), one for everyone and one for one person. They
had no pages: opening one installed Shellglow without saying what it is, under which licence, or what it sends over
the network.

The first version of this ADR answered that with a setup program of our own. It would have looked just like
Shellglow, but Shellglow would then have had to do what Windows Installer does already: upgrade, roll back, uninstall
and replace files in use. A defect there can leave a computer half installed. Group Policy software installation,
which accepts only MSIs, would have been lost.

## Decision
1. **Windows ships MSIs, and no setup EXE.** The packages, their names, folders, properties and scopes stay as ADR
   0004 M5 and ADR 0019 have them. The portable zip stays too.
2. **Opening an MSI shows pages**, in this order: welcome; the licence; what leaves your computer; ready to install;
   progress; done. Opening the MSI of the version that is installed offers to repair or remove it.
3. **The look** is Shellglow's logo, colours and Segoe UI on Windows Installer's own pages. The pictures are drawn at
   build time from the app's logo (`art.ps1`), so there is no second copy of it. Windows Installer draws the buttons and
   the text, which is black, so the text sits on the light colours. There is no dark look and no motion.
4. **The licence** is shown, not agreed to. The GPL asks nobody to accept it before running the program.
5. **What leaves your computer** names what Shellglow sends by itself: the update check, whether saved hosts answer,
   and what an organisation's administrator can set. It says where each is turned off and links to `PRIVACY.md`. The
   MSI for everyone says instead that it doesn't look for updates (ADR 0004 M6). The page informs; it changes no
   setting. It is kept in step with `docs/privacy/data-flows.md`.
6. **The last page** offers to start Shellglow. It doesn't when setup itself runs as an administrator, because
   Shellglow would start with those rights too. It starts through Explorer, as from the Start menu: Windows can't open
   a program again after a later install (item 8) when an installer started it.
7. **Silent installs and updates show no pages.** `/quiet`, Group Policy, Intune and winget work as before, and the
   updater's `/passive` (ADR 0019) shows only progress.
8. **Shellglow open during an install.** Windows Installer finds it (Windows' Restart Manager) and asks, before it
   replaces anything: close it and open it again afterwards, or leave it open and restart Windows later to finish. A
   silent install closes it and opens it again without asking. Shellglow's part, through `shellglow-osbind`:
   - It really closes, whatever the person chose for the window's X (the tray, or being asked).
   - It refuses while something would be lost: a connected session, a transfer under way, a server that runs, a form
     being filled in, or the vault being written. It then asks the person, unless it is locked. This holds even when
     they turned off being asked before closing with sessions open.
   - Windows opens it again with the same profile and size, never with an action such as a script. It does so only
     after an installer, not after a crash or a restart of Windows.

   The updater isn't affected: there Shellglow has already closed (ADR 0019).
9. **Uninstall** in Windows Settings removes straight away (`ARPNOMODIFY`): there are no parts to choose from. The
   profile (hosts, settings, vault, logs) stays, as before.
10. **The words** of our own pages are in `en-US.wxl`, apart from the pages, so they can be translated (ADR 0007 R5).
   An MSI has one language; for now that is English.
11. **One build-time dependency:** WiX's UI extension, with its standard pages. `build.ps1` pins it to the version of
    WiX in use and checks its SHA-256. It has WiX's own licence (MS-RL), and nothing is added to the app.
12. **Checks.** `check.ps1`, in the release workflow, opens the per-user MSI, goes through every page and installs. It
    then installs over an open Shellglow, which has to close and open again. It goes through the pages of the MSI for
    everyone up to the install. The silent checks stay. GitHub's machines run as an administrator, so there the last
    page must not start Shellglow; that it does for everyone else is tried by hand. Tests of `shellglow-osbind` close,
    refuse and reopen a program through the Restart Manager.

## Why
It tells people what they need to know before anything is installed, and leaves the risky part to Windows Installer.
Managed deployment doesn't change at all.

## Costs and risks
- The installer looks like Windows Installer with Shellglow's colours, not like Shellglow.
- There are still two downloads, one for everyone and one for one person.
- Silent installs, the portable zip and Linux don't show what leaves the computer. `PRIVACY.md` and the README do.
- Each MSI grows by about 2.5 MB, mostly the pictures, which Windows Installer needs uncompressed.
- The MSIs are still unsigned, so SmartScreen can warn (`ROADMAP.md`, "Code signing").

## Other options
- **A setup program of our own in place of the MSIs:** see Context.
- **A themed setup program with the MSIs inside:** looks just like Shellglow and leaves the installing to Windows
  Installer. It can be added later without changing the MSIs. For now it is one more program to build and test.
- **A custom interface inside the MSI** (an embedded UI handler): a library Windows Installer loads, rarely used and
  hard to debug.
- **MSIs without pages:** say nothing to the person who installs.
