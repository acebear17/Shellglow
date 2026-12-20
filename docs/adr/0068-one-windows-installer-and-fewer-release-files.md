<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0068 — One Windows installer for both scopes, and fewer release files

- **Status:** Proposed
- **Date:** 2026-12-20
- **Relates to:** [ADR 0004](0004-runtime-data-and-enterprise-management.md) (M5 Windows packaging, M6 updates),
  [ADR 0019](0019-updates-from-github-releases.md) (updates, items 4 and 5),
  [ADR 0021](0021-amendments-to-the-founding-adrs.md) (R11), [ADR 0034](0034-branded-windows-installers.md)
  (branded installers), [ADR 0067](0067-shellglow-on-macos.md) (macOS)
- **Supersedes, once accepted:** ADR 0004 M5's two MSIs, one per scope; ADR 0034 item 1's "scopes stay", item 12's
  checks and its cost "there are still two downloads"; ADR 0019 item 4's Windows file name for a copy installed for
  one person. Those ADRs aren't rewritten. Each gets a line pointing here when this one is accepted.

## Context

Release 0.3.1 published 53 files, besides the two source archives GitHub adds. 36 of them were software bills of
materials, one CycloneDX file per crate on each of four platforms. The Mac builds added since bring two disk images
and 18 more of those files, so the next release would have had 73. Four were Windows installers: one for everyone and
one for one person, on x64 and on ARM64. People had to choose the scope from a file name before they had read
anything. The bills of materials buried the files people actually download.

Windows Installer can make one package that installs either way (a dual-purpose package: `ALLUSERS=2` with
`MSIINSTALLPERUSER`). Since Windows 7 it installs for one person without asking for an administrator, and asks only
when someone chooses everyone.

Copies already installed must keep their way forward:

- 0.3.1 for one person updates itself. Its updater (`Install::suffix`) takes only a file whose name ends in
  `-x64-user.msi` or `-arm64-user.msi`, carries the release's version and is listed in the signed `SHA256SUMS`. It
  runs that file with `msiexec /i <file> /passive /norestart` and no other property.
- 0.3.1 for everyone doesn't update itself (ADR 0004 M6, ADR 0021 R11). Whoever looks after the computer deploys
  the next MSI.
- The two old packages have different UpgradeCodes: 3f1e9b52-8c47-4f0a-b2d6-6a9e0c1d4b85 for one person and
  7d0c5f0e-6a5b-4d5e-9a0c-5e1d6c8b7a31 for everyone.

## Decisions

1. **One MSI per architecture**, `Shellglow-<version>-x64.msi` and `Shellglow-<version>-arm64.msi`, built with WiX
   as before (`Scope="perUserOrMachine"`). The portable zip stays. There is still no setup program, bootstrapper or
   installer of our own (ADR 0034 item 1).
2. **The scope is a page**, right after the welcome page: *Install just for me* (the default) or *Install for
   everyone*. Each choice says where Shellglow goes and who updates it. Nothing asks for an administrator before
   then. The Install button carries Windows' shield only when everyone was chosen and the installer isn't already
   running as an administrator. The ready page says which scope it will be. What-leaves-your-computer says, for that
   scope, whether Shellglow looks for updates itself. When Shellglow is already installed one way, that way is shown
   and can't be changed, so an upgrade keeps its scope. The rest of ADR 0034 stays: the pages, the look, starting
   Shellglow only when the installer doesn't run elevated, and Windows' Restart Manager. All the words are in
   `en-US.wxl`.
3. **Folders.** For one person, `%LOCALAPPDATA%\Programs\Shellglow` and the person's Start menu. For everyone,
   `Program Files\Shellglow` and the Start menu for all. Windows Installer moves the folders itself when it installs
   for one person. The Group Policy templates go beside the program either way. A value under
   `Software\Shellglow\Installed` in the scope's registry (HKCU or HKLM) records which scope it is, so the next
   installer can find it.
4. **Silent installs** are for one person unless the command line has `ALLUSERS=1` (or `ALLUSERS=2
   MSIINSTALLPERUSER=""`). `SHELLGLOW_UPDATES_CHECK`, `SHELLGLOW_AI_ACCESS` and `SHELLGLOW_LANGUAGE` are written as
   recommended policy only when installing for everyone, as before (ADR 0004 M5). The installer refuses, with a
   message that says what to do instead:
   - to install for the SYSTEM account alone. A deployment tool running as SYSTEM without `ALLUSERS=1` would put
     Shellglow in the system profile, where nobody would see it;
   - to install for one person where Shellglow is installed for everyone, or for everyone where the account running
     it has its own copy. Windows Installer only finds earlier versions in the same scope, so allowing it would leave
     two copies that update separately. An account's own copy is its mark under `HKCU\Software\Shellglow\Installed`
     together with the program in its folder: with a roaming profile the mark alone would follow the account to
     computers where Shellglow was never installed.
5. **Upgrades.** The new package keeps the UpgradeCode of the installer for one person, so 0.3.1 and earlier copies
   for one person upgrade in place. An older MSI for one person refuses to install over a newer one, as before. When
   it installs for everyone, the package also removes the old installer for everyone (its UpgradeCode in the
   `Upgrade` table). The folder, the settings and the organisation's own policy stay; the recommended values the old
   installer wrote go with it unless the properties are given again, as on any upgrade. Components have new GUIDs:
   the old packages' don't fit a package that installs either way.
6. **The updater** of this version and later takes `-<arch>.msi` in both scopes, and runs it with the scope it is in:
   `ALLUSERS=2 MSIINSTALLPERUSER=1` for one person, `ALLUSERS=1` for everyone. `finish_update` works out the scope
   from where the program is, instead of assuming everyone. A copy for everyone is managed and doesn't update itself
   today; the property keeps it in its scope should that change.
7. **For 0.3.1, the installer is published a second time** under the name it looks for,
   `Shellglow-<version>-<arch>-user.msi`. It is the same file byte for byte (the release check compares them), listed
   in `SHA256SUMS`, signed and attested like every file. Run as 0.3.1 runs it, with no property, it installs for one
   person and upgrades that copy in place. The copies stop when **all** of these hold:
   - at least six months have passed since the first release with one installer;
   - at least three releases since then have carried them;
   - the last release that carries them says so in its notes.

   Then `OLD_NAMES` in `release.yml` becomes `"false"`, and this ADR gets a line with the date. A copy of 0.3.1 for
   one person then finds no file for itself and says the release has nothing to install on this computer yet. The
   installer downloaded from the release page still upgrades it in place, so nobody is left without a way forward.
8. **The bills of materials are one archive**, `Shellglow-<version>-SBOM.zip`, with each document unchanged at
   `SBOM/<os>/<arch>/<crate>.cdx.json` and `SBOM/index.json`. The index lists the release, and each document's
   crate, platform, architecture, path and SHA-256. Entries are sorted and carry no time of their own, so the same
   documents make the same archive. `scripts/release/assets.py` builds it in `release.yml`'s `assemble` job, after
   every platform's files are gathered and before the `sign` job writes `SHA256SUMS`, so the archive is listed, signed
   and attested like the rest. The `sign` job still runs only fixed commands: nothing from the repository runs where
   the signing key is. It refuses a missing, unexpected, doubled or invalid document. What it expects is every workspace
   crate (read from `Cargo.toml`) on every platform it lists, not a count. The loose documents stay in the build's
   own artifacts and are never published.
9. **The release is checked as a whole**, before and after signing (`assets.py check`, in the `assemble` and
   `complete` jobs; `publish` waits for `complete`). It must hold exactly the
   files of a release, with no loose bill of materials. The copies under 0.3.1's name must be the installers
   themselves. `SHA256SUMS` must list every other file with its SHA-256. A release then has 18 files of its own,
   20 while item 7's copies last: two installers, two portable zips, two AppImages, two `.deb`, two `.rpm`, the
   Arch recipe, two disk images, the policy templates, the winget manifests, the bills of materials, `SHA256SUMS` and
   its signature.
10. **winget** lists each architecture's installer twice, once per scope, with the properties that choose it, and
    both UpgradeCodes, so winget recognises a copy installed by either old package.
11. **Checks.** `windows.yml` builds the installer and `check.ps1` runs it on throwaway machines, x64 and ARM64. The
    workflow runs for every release, every week, and on any pull request that changes the installer. It covers: silent
    installs in each scope, with and without the properties; repair and removal; the refusals; upgrades and
    downgrades; both migrations from 0.3.1's published installers, checked against its `SHA256SUMS` (and its signature
    where the release key is available), including 0.3.1's own update file name; SYSTEM; an ordinary account; every
    page in both scopes, locked and open; repair and removal from the pages; installing over an open Shellglow; and
    the portable zip. The updater's tests check the choice of file against the files a release publishes, both as this
    version chooses and as 0.3.1 chooses.

## Why

One download per architecture, and the scope is chosen on a page that explains it instead of in a file name. It stays
an MSI, which Group Policy, Intune, winget and every deployment tool already handle. A release goes from 73 files to
20, and to 18 once the copies for 0.3.1 stop, and nothing is lost: the bills of materials are all there, checked, and
covered by the same signature.

## Costs and risks

- An old MSI for everyone (0.3.1 or earlier) run over a newer copy installed for everyone isn't refused. Its
  UpgradeCode is not the new one, so it doesn't see it. Those MSIs are run by administrators. `docs/install/windows.md`
  tells them to deploy only the new one.
- One account can't have both its own copy and the copy for everyone, which the two packages allowed. The installer
  only sees the account running it: installing for everyone isn't refused where another account has its own copy,
  and a copy for one person put in a folder of its own (`INSTALLFOLDER`) isn't seen.
- Recommended policy written by the installer is removed on upgrade unless the properties are given again. That was
  already so. Managed policy (Group Policy, Intune) is never touched.
- For a while each release carries the Windows installer twice. Those two files cost download space, not trust: they
  are the same bytes, under the same signature.
- WiX warns (WIX1008) that the scope page suppresses `FindRelatedProducts` before the scope is known. It runs once
  the scope is chosen. `wix msi validate` (ICE) passes.

## Other options

- **Keep two MSIs.** Leaves the choice in the file name and four downloads.
- **A setup program or bootstrapper that runs one of the two MSIs.** Ruled out by ADR 0034, and it would hide the MSI
  from deployment tools.
- **Install for everyone only, or for one person only.** One drops people without administrator rights, the other
  drops organisations.
- **Give the new package the UpgradeCode for everyone.** Then 0.3.1 for one person, which updates itself, wouldn't
  upgrade in place, and an old MSI for one person wouldn't refuse a downgrade.
- **Leave the bills of materials loose, or publish one per platform.** Loose was the problem. One per platform is still
  six files for something few people open.
