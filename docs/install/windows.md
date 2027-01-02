<!-- SPDX-License-Identifier: GPL-3.0-only -->
# Installing Shellglow on Windows

Shellglow for Windows is one installer per kind of processor. It installs either for you alone or for everyone on
the computer, as you choose. A portable zip needs no installing at all. The decisions behind it are in
[ADR 0034](../adr/0034-branded-windows-installers.md) (amended 2026-12-20).

The single installer and `Shellglow-<version>-SBOM.zip` start with 0.4.0. In 0.3.1, `-<arch>-user.msi` installs for
you alone, `-<arch>.msi` installs for everyone, and bills of materials are separate files.

| Processor | Installer | Portable |
|---|---|---|
| Intel or AMD | `Shellglow-<version>-x64.msi` | `Shellglow-<version>-windows-x64.zip` |
| ARM (Snapdragon and others) | `Shellglow-<version>-arm64.msi` | `Shellglow-<version>-windows-arm64.zip` |

**Settings > System > About** shows which processor you have, under *System type*.

## Download and check it

Download the installer, `SHA256SUMS` and `SHA256SUMS.sig` from the
[latest release](https://github.com/acebear17/Shellglow/releases/latest), then follow
[Verify a download](../../README.md#verify-a-download). The installer isn't code-signed, so SmartScreen may warn
you when you open it.

## What Windows does with an unsigned program

The installer carries no publisher's signature, and neither do the three programs it installs, which the portable
zip holds too: `shellglow.exe`, `shellglow-mcp.exe` and `shellglow-script-worker.exe`. So nothing in a file tells
Windows who made it. What vouches for a download is the signed `SHA256SUMS`: a file that passes
[Verify a download](../../README.md#verify-a-download) is the one the project published.

This is what Microsoft says its protections do with such a file:

- **SmartScreen** can show *Windows protected your PC* when you open a file you downloaded. For a file that isn't
  signed it judges each version by itself, starting from nothing
  ([SmartScreen reputation](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/smartscreen-reputation)),
  so the warning can come again with each new version.
- **The question for an administrator**, which **Install for everyone** brings up, names no verified publisher
  ([How User Account Control works](https://learn.microsoft.com/en-us/windows/security/application-security/application-control/user-account-control/how-it-works)).
- **Smart App Control**, where it is on, blocks a program without a valid signature when it can't tell that the
  program is safe, and has no way to allow a single program
  ([its questions and answers](https://support.microsoft.com/en-us/windows/security/threat-malware-protection/smart-app-control-frequently-asked-questions)).
  Shellglow hasn't been tried on a computer with Smart App Control on: it may not start there.
- **An organisation's rules that allow programs by publisher** (AppLocker, App Control for Business) can't name
  Shellglow: such a rule
  [needs a signature](https://learn.microsoft.com/en-us/windows/security/application-security/application-control/app-control-for-business/applocker/understanding-the-publisher-rule-condition-in-applocker).
  A rule for the file itself works, and
  [is renewed for each version](https://learn.microsoft.com/en-us/windows/security/application-security/application-control/app-control-for-business/applocker/understanding-the-file-hash-rule-condition-in-applocker).

Shellglow doesn't ask you to turn any of these off.

## Install

These steps apply from 0.4.0; in 0.3.1, `-<arch>-user.msi` installs for you alone and `-<arch>.msi` installs for
everyone, with no scope page.

Open the installer. After the welcome page it asks who should use Shellglow:

- **Install just for me** puts Shellglow in `%LOCALAPPDATA%\Programs\Shellglow`. You don't need to be an
  administrator. Shellglow keeps itself up to date.
- **Install for everyone** puts Shellglow in `Program Files\Shellglow`, for every account on the computer. Windows asks
  for an administrator when you click **Install**. Shellglow doesn't update itself: whoever looks after the computer
  installs updates.

If Shellglow is already installed, the installer keeps it that way and shows which.

The installer won't make a second copy beside one it finds for your account or for everyone. To switch, uninstall
Shellglow in **Settings > Apps > Installed apps**, then install it the other way. Your hosts, settings and vault are
kept.

## Silent installs and deployment

These commands apply from 0.4.0; in 0.3.1, run `-<arch>-user.msi` for the current account and `-<arch>.msi` as an
administrator for everyone.

The installer is a standard Windows Installer package, so `msiexec` and deployment tools work as with any MSI.
Without a property it installs for the account that runs it.

| To | Run |
|---|---|
| Install for the current account | `msiexec /i Shellglow-<version>-x64.msi /qn` |
| Install for everyone | `msiexec /i Shellglow-<version>-x64.msi ALLUSERS=1 /qn` (as an administrator) |
| Install for everyone, with defaults | `msiexec /i Shellglow-<version>-x64.msi ALLUSERS=1 SHELLGLOW_UPDATES_CHECK=0 SHELLGLOW_AI_ACCESS=0 SHELLGLOW_LANGUAGE=de /qn` |
| Update | the same command with the newer installer, with `ALLUSERS=1` again for everyone |
| Repair | `msiexec /fa Shellglow-<version>-x64.msi /qn` |
| Uninstall | `msiexec /x Shellglow-<version>-x64.msi /qn` |

Add `/l*v install.log` to keep a log, or use `/passive` instead of `/qn` to show progress.

- **The defaults** (`SHELLGLOW_UPDATES_CHECK`, `SHELLGLOW_AI_ACCESS`, `SHELLGLOW_LANGUAGE`) are written as recommended
  policy only when installing for everyone. Give them again with each update, or set them by Group Policy instead.
  The [policy reference](../policy-reference.md) lists the values.
- **As SYSTEM** (Intune, Configuration Manager, a startup script), add `ALLUSERS=1`. Without it the installer refuses,
  because it would install for the SYSTEM account, which nobody signs in to.
- **Installed for everyone**, an update without `ALLUSERS=1` stops instead of making a second copy for the account
  that runs it.
- **An ordinary account** can install for itself, but not for everyone. Windows Server, unlike Windows 10 and 11,
  lets it install only what an administrator assigned it.
- **Intune:** as a Windows app (Win32), use the commands above, with install behaviour *System* and `ALLUSERS=1`, or
  *User* without it. To detect it, look for the value `App` = `1` under
  `HKEY_LOCAL_MACHINE\SOFTWARE\Shellglow\Installed` (everyone) or `HKEY_CURRENT_USER\Software\Shellglow\Installed`
  (one account). The product code changes with each version, so don't detect by product code.
- **Group Policy software installation** takes no command line. Give it a transform (`.mst`) that sets `ALLUSERS` to
  `1`, made with any MSI table editor (Orca, for example).
- **winget:** Each release carries winget manifests (`winget-manifests.zip`), to use with
  `winget install --manifest <folder>` or in a catalog of your own. An administrator allows manifests from a folder
  once, with `winget settings --enable LocalManifestFiles`. Add `--scope machine` to install for everyone, and again to
  update such a copy: without it winget tries to install for one person, and the installer refuses.

The release checks run the `msiexec` commands on throwaway machines (`packaging/windows/check.ps1`): as an
administrator, as SYSTEM, and the install for one account as an ordinary account. Separate winget checks
(`packaging/winget/check.ps1`) install, update, and remove Shellglow against a local catalog under the CI runner
account, not as SYSTEM or an ordinary account. Intune and Group Policy themselves aren't part of those checks.

## Coming from 0.3.1 or earlier

Up to 0.3.1 there were two installers, `-user.msi` for one person and `.msi` for everyone.

- **Installed for one person:** Shellglow offers the update itself for as long as releases carry its old file name
  (see ADR 0034), or run the new installer. It stays installed for
  you, with everything you had.
- **Installed for everyone:** run the new installer as an administrator with `ALLUSERS=1`, or open it and choose
  everyone. It replaces the old one in the same folder. Settings and the organisation's own policies stay. Defaults
  given to the old installer (`SHELLGLOW_UPDATES_CHECK` and the others) go with it: give them again. Deploy only the
  new installer from then on: an old installer for everyone run afterwards doesn't know the new one and would install
  beside it.

## Software bills of materials

Each release has `Shellglow-<version>-SBOM.zip`: a CycloneDX document for each part of Shellglow on each platform,
at `SBOM/<system>/<architecture>/<part>.cdx.json`. `SBOM/index.json` lists them with their SHA-256. The zip is listed
in the signed `SHA256SUMS` like every file, so [Verify a download](../../README.md#verify-a-download) covers it.

## Uninstall

Open **Settings > Apps > Installed apps**, select **Shellglow**, and choose **Uninstall**. Your hosts, settings, vault
and logs are kept in `%APPDATA%\Shellglow`. Delete that folder too to remove them.
