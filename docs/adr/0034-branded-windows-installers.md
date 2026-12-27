<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0034 — Branded Windows installers

- **Status:** Accepted (2026-12-13)
- **Date:** 2026-12-11, rewritten 2026-12-13
- **Amended:** 2026-12-20 — one MSI per architecture for both scopes, chosen on a page; the release's bills of
  materials in one archive, and the release checked as a whole (items 13 to 23).
- **Amended:** 2026-12-27 — v0.4.0 goes out without a publisher's signature on its Windows files, for that one
  release (*Costs and risks*). ADR 0007 R3 isn't changed.
- **Amended:** 2026-12-27 — the installer looks for Microsoft's C++ runtime and has a page for it (items 24 to 30).
  Proposed: the maintainer has to accept it before it is merged.
- **Relates to:** ADR 0004 (M5 Windows packaging, M6 updates), ADR 0007 (R3 release integrity, R5 translation), ADR 0019 (updates, items 4 and 5), ADR 0021 (R9 unsafe code, R11), ADR 0067 (macOS)
- **Replaces:** this ADR's first version, which put a setup program (`setup.exe`) of our own in place of the MSIs. None of it was built.

## Context
Windows is installed by two MSIs built with WiX (`packaging/windows`), one for everyone and one for one person. They
had no pages: opening one installed Shellglow without saying what it is, under which licence, or what it sends over
the network.

The first version of this ADR answered that with a setup program of our own. It would have looked just like
Shellglow, but Shellglow would then have had to do what Windows Installer does already: upgrade, roll back, uninstall
and replace files in use. A defect there can leave a computer half installed. Group Policy software installation,
which accepts only MSIs, would have been lost.

**Amended 2026-12-20.** Release 0.3.1 published 53 files, besides the two source archives GitHub adds. 36 of them were
software bills of materials, one CycloneDX file per crate on each of four platforms. The Mac builds added since bring
two disk images and 18 more of those files, so the next release would have had 73. Four were Windows installers: one
for everyone and one for one person, on x64 and on ARM64. People had to choose the scope from a file name before they
had read anything, and the bills of materials buried the files people actually download.

Windows Installer can make one package that installs either way (a dual-purpose package: `ALLUSERS=2` with
`MSIINSTALLPERUSER`). Since Windows 7 it installs for one person without asking for an administrator, and asks only
when someone chooses everyone. Copies already installed must keep their way forward:

- 0.3.1 for one person updates itself. Its updater (`Install::suffix`) takes only a file whose name ends in
  `-x64-user.msi` or `-arm64-user.msi`, carries the release's version and is listed in the signed `SHA256SUMS`. It
  runs that file with `msiexec /i <file> /passive /norestart` and no other property.
- 0.3.1 for everyone doesn't update itself (ADR 0004 M6, ADR 0021 R11). Whoever looks after the computer deploys
  the next MSI.
- The two old packages have different UpgradeCodes: 3f1e9b52-8c47-4f0a-b2d6-6a9e0c1d4b85 for one person and
  7d0c5f0e-6a5b-4d5e-9a0c-5e1d6c8b7a31 for everyone.

## Decision
1. **Windows ships MSIs, and no setup EXE.** The packages, their names, folders, properties and scopes stay as ADR
   0004 M5 and ADR 0019 have them. The portable zip stays too. **Amended 2026-12-20:** one MSI per architecture
   installs for either scope (items 13 to 17). There is still no setup program, bootstrapper or installer of our own.
2. **Opening an MSI shows pages**, in this order: welcome; the licence; what leaves your computer; ready to install;
   progress; done. Opening the MSI of the version that is installed offers to repair or remove it. **Amended
   2026-12-20:** who it is for comes right after the welcome page (item 14).
3. **The look** is Shellglow's logo, colours and Segoe UI on Windows Installer's own pages. The pictures are drawn at
   build time from the app's logo (`art.ps1`), so there is no second copy of it. Windows Installer draws the buttons and
   the text, which is black, so the text sits on the light colours. There is no dark look and no motion.
4. **The licence** is shown, not agreed to. The GPL asks nobody to accept it before running the program.
5. **What leaves your computer** names what Shellglow sends by itself: the update check, whether saved hosts answer,
   and what an organisation's administrator can set. It says where each is turned off and links to `PRIVACY.md`. The
   MSI for everyone says instead that it doesn't look for updates (ADR 0004 M6). **Amended 2026-12-20:** it says so
   when everyone was chosen. The page informs; it changes no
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
   An MSI has one language; for now that is English. **Amended 2026-12-27:** the page about Microsoft's runtime is in
   every language Shellglow has (item 26).
11. **One build-time dependency:** WiX's UI extension, with its standard pages. `build.ps1` pins it to the version of
    WiX in use and checks its SHA-256. It has WiX's own licence (MS-RL), and nothing is added to the app.
12. **Checks.** `check.ps1`, in the release workflow, opens the per-user MSI, goes through every page and installs. It
    then installs over an open Shellglow, which has to close and open again. It goes through the pages of the MSI for
    everyone up to the install. The silent checks stay. GitHub's machines run as an administrator, so there the last
    page must not start Shellglow; that it does for everyone else is tried by hand. Tests of `shellglow-osbind` close,
    refuse and reopen a program through the Restart Manager. **Amended 2026-12-20:** the installer's checks are item 23.

### Amended 2026-12-20 — one installer for both scopes, and fewer release files

13. **One MSI per architecture**, `Shellglow-<version>-x64.msi` and `Shellglow-<version>-arm64.msi`, built with WiX
    as before (`Scope="perUserOrMachine"`).
14. **The scope is a page**, right after the welcome page: *Install just for me* (the default) or *Install for
    everyone*. Each choice says where Shellglow goes and who updates it. Nothing asks for an administrator before
    then; the ready page says when Windows will. The ready page says which scope it will be, and what leaves your
    computer says, for that scope, whether Shellglow looks for updates itself. When Shellglow is already installed
    one way, that way is shown and can't be changed, so an upgrade keeps its scope. Items 2 to 11 stay: the pages,
    the look, starting Shellglow only when the installer doesn't run elevated, and Windows' Restart Manager. All the
    words are in `en-US.wxl`.
15. **Folders.** For one person, `%LOCALAPPDATA%\Programs\Shellglow` and the person's Start menu. For everyone,
    `Program Files\Shellglow` and the Start menu for all. Windows Installer moves the folders itself when it installs
    for one person. The Group Policy templates go beside the program either way. A value under
    `Software\Shellglow\Installed` in the scope's registry (HKCU or HKLM) records which scope it is, so the next
    installer can find it.
16. **Silent installs** are for one person unless the command line has `ALLUSERS=1` (or `ALLUSERS=2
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
17. **Upgrades.** The new package keeps the UpgradeCode of the installer for one person, so 0.3.1 and earlier copies
    for one person upgrade in place. An older MSI for one person refuses to install over a newer one, as before. When
    it installs for everyone, the package also removes the old installer for everyone (its UpgradeCode in the
    `Upgrade` table). The folder, the settings and the organisation's own policy stay; the recommended values the old
    installer wrote go with it unless the properties are given again, as on any upgrade. Components have new GUIDs:
    the old packages' don't fit a package that installs either way.
18. **The updater** of this version and later takes `-<arch>.msi` in both scopes, and runs it with the scope it is in:
    `ALLUSERS=2 MSIINSTALLPERUSER=1` for one person, `ALLUSERS=1` for everyone (ADR 0019 item 4). `finish_update`
    works out the scope from where the program is, instead of assuming everyone. A copy for everyone is managed and
    doesn't update itself today; the property keeps it in its scope should that change.
19. **For 0.3.1, the installer is published a second time** under the name it looks for,
    `Shellglow-<version>-<arch>-user.msi`. It is the same file byte for byte (the release check compares them), listed
    in `SHA256SUMS`, signed and attested like every file. Run as 0.3.1 runs it, with no property, it installs for one
    person and upgrades that copy in place. The copies stop when **all** of these hold:
    - at least six months have passed since the first release with one installer;
    - at least three releases since then have carried them;
    - the last release that carries them says so in its notes.

    Then `OLD_NAMES` in `release.yml` becomes `"false"`, and this ADR gets a line with the date. A copy of 0.3.1 for
    one person then finds no file for itself and says the release has nothing to install on this computer yet. The
    installer downloaded from the release page still upgrades it in place, so nobody is left without a way forward.
20. **The bills of materials are one archive**, `Shellglow-<version>-SBOM.zip`, with each document unchanged at
    `SBOM/<os>/<arch>/<crate>.cdx.json` and `SBOM/index.json` (ADR 0007 R3). The index lists the release, and each
    document's crate, platform, architecture, path and SHA-256. Entries are sorted and carry no time of their own, so
    the same documents make the same archive. `scripts/release/assets.py` builds it in `release.yml`'s `assemble`
    job, after every platform's files are gathered and before the `sign` job writes `SHA256SUMS`, so the archive is
    listed, signed and attested like the rest. The `sign` job still runs only fixed commands: nothing from the
    repository runs where the signing key is. It refuses a missing, unexpected, doubled or invalid document. What it
    expects is every workspace crate (read from `Cargo.toml`) on every platform it lists, not a count. The loose
    documents stay in the build's own artifacts and are never published.
21. **The release is checked as a whole**, before and after signing (`assets.py check`, in the `assemble` and
    `complete` jobs; `publish` waits for `complete`). It must hold exactly the files of a release, with no loose bill
    of materials. The copies under 0.3.1's name must be the installers themselves. `SHA256SUMS` must list every other
    file with its SHA-256. A release then has 20 files of its own, 22 while item 19's copies last: two installers, two
    portable zips, two AppImages, two `.deb`, two `.rpm`, two Flatpaks ([ADR 0017](0017-linux-x11-first-and-desktop-integration.md) item 6), the Arch recipe, two disk images, the policy templates, the
    winget manifests, the bills of materials, `SHA256SUMS` and its signature.
22. **winget** lists each architecture's installer twice, once per scope, with the properties that choose it, and
    both UpgradeCodes, so winget recognises a copy installed by either old package.
23. **Checks.** `windows.yml` builds the installer and `check.ps1` runs it on throwaway machines, x64 and ARM64. The
    workflow runs for every release, every week, and on any pull request that changes the installer. It covers:
    silent installs in each scope, with and without the properties; repair and removal; the refusals; upgrades and
    downgrades; both migrations from 0.3.1's published installers, checked against its `SHA256SUMS` (and its
    signature where the release key is available), including 0.3.1's own update file name and both of its copies
    side by side; SYSTEM; an ordinary account; every page in both scopes, locked and open; repair and removal from
    the pages; installing over an open Shellglow; and the portable zip. The updater's tests check the choice of file
    against the files a release publishes, both as this version chooses and as 0.3.1 chooses.

### Amended 2026-12-27 — Microsoft's C++ runtime

24. **The programs stay linked to Microsoft's Visual C++ runtime**, which Windows doesn't include: on a computer without
    it, 0.3.1 installed and then didn't start. The installer now looks for it. It never downloads, contains or starts
    Microsoft's installer, and no package of ours has a file of Microsoft's runtime in it. There is still no setup
    program around the MSI.
25. **What it looks for** is `vcruntime140.dll` in System32, of at least the version of the linker that made the
    programs, and the mark Microsoft's package for this processor leaves in the registry. A program's header names its
    linker in two numbers (14.52), those of Microsoft's build tools it came with, and Microsoft supports no runtime
    older than the tools. `build.ps1` reads them from the three programs and takes the highest, so nobody has to keep a
    number up to date. It builds nothing if a header can't be read, a file is cut short, or a program is for another
    processor or names a linker other than 14.1 to 14.255. Only the two numbers are compared: Microsoft's current
    package can have a lower build number than the tools. The file alone isn't enough, because on ARM64 it could be
    another processor's; the mark alone isn't, because it outlives the file. `check.ps1` fails if a program ever needs
    a library that isn't on a list of names: Windows' own and this one.
26. **Without it nothing is installed and nothing is updated**, whoever starts the installer. It stops before anything
    is changed, so an installed copy stays whole. An older runtime counts as none: that a program starts with it
    doesn't mean Microsoft supports it. Nothing offers to install anyway, and nothing given as a property counts as an
    answer: what the installer looks for, finds and says has a name that can't be given, or is set or emptied before it
    searches. What its pages found counts only if they ran. The pages leave the number of their process for that, which
    Windows Installer sets itself. Repair and removal never require the runtime.
    - Opened by hand, a page comes after the welcome page: *Download from Microsoft* opens Microsoft's address in the
      person's own browser, *Check Again* looks anew, *Cancel* ends. With the runtime there, there is no page. It is in
      every language Shellglow has, unlike the others, because people have to do something there; it follows the
      language Windows is shown in. Microsoft's installer can run while the page is open.
    - The pages can stay open for hours, so what was found when they opened never counts for the installation: it looks
      again at their end, before anything is changed (item 27 says when). If the library or its registration is missing
      then, nothing is installed. A message says so, or that same page where the look is made before the pages close.
    - Silently (item 7) it ends with 1603. The log and the event log say what is needed, what was found and where it
      is.
27. **Which look counts.** Windows Installer's usual search (`AppSearch`) finds both, the library and its registration.
    But it runs once: its first answer is repeated from then on, and after the pages it isn't run at all in the
    installation itself. So opened by hand, the installer looks in one of two ways:
    - **With a script in the MSI** (`runtime.js`), run by Windows' own script engine. It reads the same two places with
      Windows Installer's own functions: when the installer opens, before the page about the runtime comes, at *Check
      Again*, and after the last page, each time as the person who opened the installer. That last answer decides, right
      before anything is changed and after an administrator has agreed. The script uses no network, starts nothing, asks
      for no rights and writes nothing. Its last answer is forgotten before each run, and it gives the new one as the
      last thing it does. What can't be read counts as no runtime, and the log calls it unknown. A registry key that may
      not be read is the exception: Windows Installer gives the same answer for it as for one that isn't there. If the
      script answered while the pages were open and doesn't any more, nothing is installed.
    - **Where the script gives no answer,** because it is blocked or fails, Windows Installer's search waits until
      *Install* is pressed on the last page, and that answer decides: the library has to be there and new enough at that
      moment, and registered. So people can still install by hand where scripts are blocked. Until then the installer
      only knows whether the library is there and new enough, from another search of Windows Installer's own
      (`CCPSearch`), which answers for one file and isn't used for anything else here. Without the library the page
      about the runtime comes after the welcome page. If only the registration is missing, or either went while the
      pages were open, the same page comes when *Install* is pressed. Nobody gets past it: it says at once that this
      computer didn't let the installer look, and to open it again once the runtime is there. *Check Again* counts
      neither the library alone nor the search that has run, which would only repeat its answer. The script finds the
      language too, so the page is in English where scripts are blocked; a script that fails may have found it before.
    - **An exception to item 14, for the second way alone.** The installed copies of Shellglow are found by the same
      search, so until *Install* is pressed the scope page can't show which scope is installed, nor keep it. It starts
      with *Install just for me*, and either can be chosen. Whoever chooses the other scope than the installed one is
      refused before anything is changed, so an upgrade still keeps its scope. The message names the choice to make when
      the installer is opened again: *Install for everyone*, or *Install just for me*. Silent installs keep the messages
      of item 16, which name the properties.

    Silent installs, and those with `/passive`, have no pages and never run the script: Windows Installer's search runs
    in the installation itself, right before it goes on.
28. **Shellglow's own updater** asks the installer for its errors in a log beside the download. If the runtime was the
    reason, Shellglow says so and offers Microsoft's address. It names a version only if the log has the installer's
    whole sentence, for a processor and with the address that belongs to it, and asks for 14.1 to 14.255; otherwise it
    tells the exit code. The processor is kept with the answer, up to the button: on an ARM64 computer the window that
    tells it can be a copy for the other processor than the installer that was refused. The button opens one of
    Microsoft's two addresses, which are in the program, never one read from a file.
    - **The profile keeps which attempts wait to be told**, each with a name of its own, from before the installer runs.
      The files an attempt leaves carry its name. The window that tells its answer needn't be the one opened after it:
      it can be one that was already open, or one started later. It looks every 20 seconds while it is open. An answer
      the person should hear goes off that record right before the window shows it, so closing Shellglow earlier loses
      nothing. One with nothing to say goes off it when it is read: the update went in, or the person said no when
      Windows asked for an administrator. If another profile is open then, the answer waits until its own is.
    - **What isn't on the record is never told**, whatever is left in the folder: not the answer of an earlier attempt
      whose file couldn't be removed, nor one that was told already. Updaters up to 0.3.1 leave an exit code without a
      name. It is told once, and not after an attempt with a name.
    - **Two things are removed.** When an attempt goes off the record, its own files, and no others. And once while
      Shellglow is open, everything earlier updates left in the folder, but for the answers nobody was told yet. That
      isn't done while any attempt on the record has no answer, because its installer may still have to open the
      download.
    - **It says nothing** when the answer couldn't be written or couldn't be read for a day after the attempt began, or
      when Windows stopped the copy that runs the installer.
    - The updaters up to 0.3.1 can only say that the installer stopped with 1603; the release notes, which they show
      before installing, and the install page name the runtime.
29. **winget** gets the runtime as a dependency of each architecture. The portable zip has a text file that says what to
    do, named so that it answers Windows' own message.
30. **Checks.** On GitHub's machines, x64 and ARM64, `without-runtime.ps1` takes the runtime away and tries the
    installer and the zip, with Microsoft's package from the address the installer shows: silently and by hand, for one
    person and for everyone, with properties typed, with a script that fails, with the runtime or only its registration
    gone at the last page, with the registration missing from the start, and with each of these and the failing script
    together, where it also chooses the other scope than the installed one. It tries the combinations written there, not
    every one there could be. It compares an installed copy before and after a refused update. `tests.ps1` tries what no
    whole installer shows: programs with damaged headers or unknown libraries, and the script stopped at each of its
    steps. winget itself and the updater's window aren't part of them; the updater's own steps have tests in
    `shellglow-core`.

## Why
It tells people what they need to know before anything is installed, and leaves the risky part to Windows Installer.
Managed deployment doesn't change at all.

**Amended 2026-12-20.** One download per architecture, and the scope is chosen on a page that explains it instead of in
a file name. It stays an MSI, which Group Policy, Intune, winget and every deployment tool already handle. A release
goes from 73 files to 20, and to 18 once the copies for 0.3.1 stop, and nothing is lost: the bills of materials are all
there, checked, and covered by the same signature.

## Costs and risks
- The installer looks like Windows Installer with Shellglow's colours, not like Shellglow.
- There are still two downloads, one for everyone and one for one person. **Amended 2026-12-20:** one per
  architecture (item 13).
- Silent installs, the portable zip and Linux don't show what leaves the computer. `PRIVACY.md` and the README do.
- Each MSI grows by about 2.5 MB, mostly the pictures, which Windows Installer needs uncompressed.
- The MSIs are still unsigned, so SmartScreen can warn (`ROADMAP.md`, "Code signing").
- **Amended 2026-12-27: v0.4.0 goes out without a publisher's signature on its Windows files.**
  By the maintainer's decision of 2026-12-26, accepted the day after, the Windows files of v0.4.0 carry none, as
  those of 0.3.1 carried none: the installer for each architecture, and `shellglow.exe`, `shellglow-mcp.exe` and
  `shellglow-script-worker.exe` in each installer and each portable zip. Certificates and signing services from
  outside aren't part of v0.4.0. This is an exception to ADR 0007 R3 for that one release. R3 isn't changed and stays
  the aim, and a later release goes out this way only if the maintainer says so again.
  - **What covers the files meanwhile.** `SHA256SUMS`, which is signed with the project's Ed25519 key, lists each
    download that holds them: the installer for each architecture, its copy under 0.3.1's name, and each portable
    zip. The three programs have no line of their own. The list covers them through the installer or zip they come
    in, so a program already installed or unpacked can't be checked against it. The updater of a build made with the
    release key fetches the list and its signature first. When the signature doesn't check out it doesn't fetch the
    installer, and it keeps no installer that differs from its line in the list (ADR 0019 item 5). A build made
    without the key has no signature to check: it compares the download with the list and never installs it from
    the app (ADR 0019 item 4). The copy under 0.3.1's name is compared with the installer byte for byte (item 19,
    where "signed" means the signed list, which has a line for that name too, not a signature in the file). The
    release is checked as a whole (item 21) and attested, with its bills of materials (item 20), and the winget
    manifests carry each installer's SHA-256.
  - **What people meet.** SmartScreen can warn when a downloaded installer or program is opened, and starts again
    with each version. Where Windows asks for an administrator, it names no verified publisher. Smart App Control
    can block the programs, and has no way to allow a single one. An organisation's rules by publisher can't name
    Shellglow. `docs/install/windows.md` says what each of them does, and how to check a download.
- **Amended 2026-12-20:**
  - An old MSI for everyone (0.3.1 or earlier) run over a newer copy installed for everyone isn't refused. Its
    UpgradeCode is not the new one, so it doesn't see it. Those MSIs are run by administrators.
    `docs/install/windows.md` tells them to deploy only the new one.
  - One account can't have both its own copy and the copy for everyone, which the two packages allowed. The installer
    only sees the account running it: installing for everyone isn't refused where another account has its own copy,
    and a copy for one person put in a folder of its own (`INSTALLFOLDER`) isn't seen.
  - Recommended policy written by the installer is removed on upgrade unless the properties are given again. That was
    already so. Managed policy (Group Policy, Intune) is never touched.
  - For a while each release carries the Windows installer twice. Those two files cost download space, not trust:
    they are the same bytes, under the same signature.
  - WiX warns (WIX1008) that the scope page suppresses `FindRelatedProducts` before the scope is known. It runs once
    the scope is chosen. `wix msi validate` (ICE) passes.
- **Amended 2026-12-27:**
  - On a computer without the runtime, somebody without an administrator's rights can't install Shellglow, not even for
    themselves, nor use the portable zip. An update can need a newer runtime than the installed copy did.
  - Two builds of one version, such as 14.52, aren't told apart, because a program's header doesn't say which built it.
    An early 14.52 passes for programs built with a later one. They would most likely start, but could lack a fix they
    count on, and the installer can't vouch for more. That was so when this was written: GitHub's machines had
    14.52.37029, and Microsoft offered 14.52.37025, with which the programs started on x64 and ARM64.
  - Where the script gives no answer, *Install* is the last moment the installer looks. It doesn't notice a library or a
    registration that goes after that, which can only be longer than a moment while Windows asks for an administrator.
    Windows Installer has no later look to offer: once pages have run, it skips its searches in the installation itself.
  - The pages also know less there until *Install* is pressed. A missing registration is only noticed then, so the page
    about the runtime comes after the others instead of before them. And the scope page doesn't know which copies of
    Shellglow are installed (item 27's exception to item 14): somebody with a copy for everyone who leaves *Install just
    for me* chosen goes through the pages, is told what to choose, and has to open the installer again.
  - Somebody who gives Windows Installer's internal properties, as if the pages had run, is told that the runtime is
    missing, even where it is there. No ordinary way to install does that.
  - If GitHub's machines get a compiler whose first two numbers are above those of the runtime Microsoft offers,
    `without-runtime.ps1` fails and nothing is released until Microsoft offers it: nobody could install such a version.
    A later build with the same two numbers stops nothing.

## Other options
- **A setup program of our own in place of the MSIs:** see Context.
- **A themed setup program with the MSIs inside:** looks just like Shellglow and leaves the installing to Windows
  Installer. It can be added later without changing the MSIs. For now it is one more program to build and test.
- **A custom interface inside the MSI** (an embedded UI handler): a library Windows Installer loads, rarely used and
  hard to debug.
- **MSIs without pages:** say nothing to the person who installs.
- **Amended 2026-12-20:**
  - **Keep two MSIs.** Leaves the choice in the file name and four downloads.
  - **Install for everyone only, or for one person only.** One drops people without administrator rights, the other
    drops organisations.
  - **Give the new package the UpgradeCode for everyone.** Then 0.3.1 for one person, which updates itself, wouldn't
    upgrade in place, and an old MSI for one person wouldn't refuse a downgrade.
  - **Leave the bills of materials loose, or publish one per platform.** Loose was the problem. One per platform is
    still six files for something few people open.
- **Amended 2026-12-27:**
  - **Link the runtime into the programs, or put its files beside them.** Shellglow would distribute Microsoft's runtime
    itself, and every fix to it would need a release of ours.
  - **A setup program that installs the runtime first.** One more program to build, test and explain, and it still needs
    an administrator.
  - **Let an update go on with an older runtime.** It would often start, and nobody supports it.
  - **Only the script to look again.** Where it can't run, either the first answer would have to do, however old it is,
    or nobody could install by hand.
  - **Windows' own `reg.exe` to read the registration** where scripts are blocked. The installer would start a program,
    a console window would flash up, and it doesn't run where an organisation has blocked the registry tools.
  - **A program or library of our own to look again,** instead of a script: more unsigned code in the installer, one for
    each processor, to read two places.
