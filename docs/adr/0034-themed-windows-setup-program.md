<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0034 â€” A themed Windows setup program with the data-transfer disclosure

- **Status:** Proposed (2026-12-11)
- **Date:** 2026-12-11
- **Relates to:** ADR 0004 (M5 Windows packaging, M6 updates), ADR 0019 (updater), ADR 0020/0021 (unsafe code only in `shellglow-osbind`), `docs/design-principles.md`, AGENTS.md "UI", "Dependencies", "Policy"

## Context
Shellglow is preparing for SignPath Foundation code signing. SignPath expects an application that sends data
off the machine to say so when it is installed. `docs/privacy/data-flows.md` lists those flows and `PRIVACY.md`
states them. The Windows installers are two MSIs built with WiX (`packaging/windows/shellglow.wxs`): per-machine
and per-user. They have no user interface, so nothing is disclosed at install time.

The maintainer proposed replacing the MSI with a custom EXE that offers a per-user or per-machine install,
accepts the flags needed for managed deployment and silent installs, shows the disclosure, and looks like
Shellglow.

What the MSI gives today (ADR 0004 M5): silent install with `msiexec /qn`, policy defaults as properties
(`SHELLGLOW_UPDATES_CHECK`, `SHELLGLOW_AI_ACCESS`, `SHELLGLOW_LANGUAGE`), Intune wrapping as `.intunewin`,
Group Policy software installation, a winget manifest of type `msi`, repair, rollback, and uninstall from
Windows Settings. An EXE that replaces the MSI must either reproduce these or give them up.

## Options
1. **Keep the MSIs, add a stock WiX UI.** Smallest change; a licence/notice page is cheap. The look is the
   Windows Installer dialogs: it cannot follow `Theme`, motion tokens or the design principles.
2. **A themed setup EXE that replaces the MSIs.** Matches the maintainer's request and looks like Shellglow. It
   takes over everything the MSI did: file copy, shortcuts, uninstall entry, upgrades, rollback on failure,
   the policy-default properties, and the winget manifest type. Intune and Group Policy software installation
   lose their native MSI path (Intune can still run an EXE with a detection rule).
3. **A themed setup EXE that drives the MSIs (recommended).** `Shellglow-<version>-setup.exe` is a front end:
   it shows the disclosure, asks per-user or per-machine, then runs the embedded MSI with the chosen scope and
   properties. The MSIs stay as the deployment artefacts and keep working on their own for administrators
   (`msiexec`, Intune, Group Policy, winget). People who download get the themed program; managed fleets lose
   nothing. Uninstall stays in Windows Settings through the MSI.

## Proposed decision (Option 3, for the maintainer to confirm)
- **Artefacts.** Per architecture: `Shellglow-<version>-<arch>-setup.exe` plus the two existing MSIs and the
  zip. The EXE embeds both MSIs of its architecture and extracts them to a private temporary folder, verifies
  them against hashes compiled in, and removes them afterwards.
- **Crate.** A new crate `shellglow-setup`, a Slint front end that uses the same `Theme` global and the Shellglow
  fonts, with no behaviour of its own beyond launching `msiexec` and reading its exit code. It does not link
  `shellglow-core`. The new crate is a crate boundary, so it needs this ADR accepted first. It adds no new
  third-party dependency beyond those already in `Cargo.lock` unless the build step needs one (to be listed
  here before it is added). It contains no `unsafe`; elevation uses `ShellExecute` with `runas` through the
  existing `shellglow-osbind` if a binding is needed.
- **Pages.** Welcome and licence (GPL-3.0-only); **what leaves your computer** (the disclosure, below);
  per-user or per-machine (per-machine asks for administrator approval through the Windows prompt); progress;
  finish with a "start Shellglow" choice. Motion follows restraint: only the progress and page change animate,
  using the named motion tokens, and the reduced-motion and reduced-transparency settings are honoured.
- **Disclosure text** (translatable with `@tr()`), short and linking to `PRIVACY.md`: Shellglow checks GitHub for
  updates and checks whether saved hosts answer; nothing else is sent unless you use a feature that connects;
  AI features are off until you turn them on. Each default has its switch named. The page offers the two
  switches that decide those defaults (**Check for updates**, **Check whether saved hosts answer**), written
  as recommended values for the person, who can change them later in Settings.
- **Flags** (documented in `docs/` and `--help`): `/S` or `/quiet` (silent), `/user` or `/machine`,
  `/dir=<path>` (per-machine only), `/log=<file>`, and the existing properties as
  `/UPDATES_CHECK=0|1`, `/AI_ACCESS=0|1`, `/LANGUAGE=<tag>`, plus `/accept-disclosure` for unattended installs
  (silent mode shows nothing; the flag records that an administrator has read it). Exit codes are the MSI's
  (0, 3010 reboot required, 1602 cancelled, and so on) so deployment tools keep working. Unknown flags fail with
  a non-zero code and a message; they are never ignored.
- **Policy.** The flags write the same recommended-policy registry values the MSI properties write now, so the
  policy schema is unchanged. Enterprise policy still outranks them (ADR 0004).
- **Signing.** The EXE is built by the existing release workflow. When SignPath is added, the EXE and the
  MSIs are signed as separate artefacts; no signing step is added by this ADR.
- **Tests.** `packaging/windows/check.ps1` also installs, repairs-by-reinstall and uninstalls through the EXE
  silently on both scopes in CI, and a screenshot check renders each page in the Slint test backend.

## Consequences
- A person who downloads Shellglow sees the disclosure and a themed installer; administrators keep the MSIs.
- More to build and sign: one more binary per architecture, one more crate, one more CI check.
- The unsigned EXE will trigger SmartScreen like the MSIs do until SignPath signing is in place.
- The disclosure must be kept in step with `docs/privacy/data-flows.md`; a test compares the flows named on
  the page with the flows listed in that file.
- If the maintainer prefers Option 2, ADR 0004 M5 and the winget manifest type must be amended and Intune and
  Group Policy deployment re-documented.

## Open questions for the maintainer
1. Option 1, 2 or 3?
2. Should silent installs require `/accept-disclosure`, or is that unnecessary friction for administrators?
3. Should the EXE offer to remove the profile (hosts, settings, vault) on uninstall, or stay as now (never)?
4. Is a themed uninstaller wanted too, or is Windows Settings enough?
