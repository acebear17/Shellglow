# SPDX-License-Identifier: GPL-3.0-only
# Writes the winget manifests (version, installer, default locale) for the installers in <Dist> into <Out>. What they
# say comes from the MSIs themselves: the processor, the ProductCode, the UpgradeCodes and the SHA-256. The release
# workflow runs this and checks the result with `winget validate`; winget.yml runs it again on the published files,
# tries the result and sends it to winget-pkgs. See docs/dev/winget.md.
param(
    [Parameter(Mandatory)] [string] $Version,
    [string] $Dist = (Join-Path $PSScriptRoot '..\..\dist'),
    [string] $Out = (Join-Path $PSScriptRoot '..\..\dist\winget'),
    # Where the installers are downloaded from. Only the checks give another, to try installers that aren't published.
    [string] $Base = "https://github.com/acebear17/Shellglow/releases/download/v$Version"
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'msi.ps1')
if ($Version -notmatch '^\d+\.\d+\.\d+(-[0-9A-Za-z.]+)?$') { throw "unexpected version $Version" }
# These never change: winget knows the package by the first, and copies already installed by the others.
$id = 'Shellglow.Shellglow'
$name = 'Shellglow'
$publisher = 'Shellglow contributors'
$upgradeCode = '{3F1E9B52-8C47-4F0A-B2D6-6A9E0C1D4B85}'
# The installer for everyone up to 0.3.1, which this one replaces (ADR 0034 item 17).
$legacyUpgradeCode = '{7D0C5F0E-6A5B-4D5E-9A0C-5E1D6C8B7A31}'
# Not the newest: winget-pkgs takes this one too, and the winget on GitHub's machines (1.11) calls a newer one invalid,
# which would stop a release. The trials of winget.yml fail if that changes.
$manifest = '1.10.0'

# One installer for each processor there is, and no other: the names are those of a release (scripts/release/assets.py),
# without the copies under 0.3.1's names (-user.msi).
$pattern = '^Shellglow-' + [regex]::Escape($Version) + '-([0-9A-Za-z_]+)\.msi$'
$found = @(Get-ChildItem -LiteralPath $Dist -File | Where-Object Name -match $pattern | Sort-Object Name -Descending)
if (-not $found) { throw "no installer of $Version in $Dist" }
$installers = foreach ($file in $found) {
    $arch = [regex]::Match($file.Name, $pattern).Groups[1].Value
    $msi = Get-MsiFacts $file.FullName
    $numbers = ($Version -split '-')[0]
    $wrong = @(
        if ($msi.Architecture -cne $arch) { "it is for $($msi.Architecture)" }
        if ($msi.Version -ne $numbers) { "its version is $($msi.Version), not $numbers" }
        if ($msi.ProductName -cne $name) { "it installs '$($msi.ProductName)', not '$name'" }
        if ($msi.Publisher -cne $publisher) { "its publisher is '$($msi.Publisher)', not '$publisher'" }
        if ($msi.ProductCode -notmatch '^\{[0-9A-F]{8}(-[0-9A-F]{4}){3}-[0-9A-F]{12}\}$') { "its ProductCode is '$($msi.ProductCode)'" }
        if ($msi.UpgradeCode -ne $upgradeCode) { "its UpgradeCode is $($msi.UpgradeCode), so it wouldn't upgrade the copies installed" }
        if ($legacyUpgradeCode -notin $msi.RelatedUpgradeCodes) { "it doesn't replace the installer for everyone up to 0.3.1" }
        if (-not $msi.BothScopes) { 'it does not install for one person or for everyone, as asked (ADR 0034)' }
    )
    if ($wrong) { throw "$($file.Name): $($wrong -join '; ')" }
    $msi
}
if (@($installers.ProductCode | Select-Object -Unique).Count -ne @($installers).Count) { throw 'two installers have the same ProductCode' }

# Windows Installer's own properties for each scope. Three entries, and their order matters:
# - `user` and `machine` answer --scope. Without it, winget takes `user`, as the installer itself does.
# - The one between them is what updates a copy installed for one person. Windows lists every copy an MSI installed
#   under HKLM, so winget takes them all for `machine` and leaves `user` out of an upgrade; the first entry left that
#   fits wins. Without this one that would be ALLUSERS=1, which the installer refuses beside a copy for one person.
#   A copy for everyone is updated with `winget upgrade --scope machine`; without it the installer refuses, and
#   nothing changes. winget allows a second entry for a processor without a scope only with another type: `msi` is
#   as true as `wix`, which only says what the MSI was built with.
$one = 'ALLUSERS=2 MSIINSTALLPERUSER=1'
$entries = @(
    @{ Type = 'wix'; Scope = 'user'; Switches = $one }
    @{ Type = 'msi'; Switches = $one }
    # Installing for everyone asks Windows for an administrator itself.
    @{ Type = 'wix'; Scope = 'machine'; Switches = 'ALLUSERS=1'; Elevation = 'elevatesSelf' }
)
$lines = foreach ($msi in $installers) {
    foreach ($entry in $entries) {
        "- Architecture: $($msi.Architecture)"
        "  InstallerType: $($entry.Type)"
        if ($entry.Scope) { "  Scope: $($entry.Scope)" }
        "  InstallerUrl: $Base/$(Split-Path -Leaf $msi.Path)"
        "  InstallerSha256: $($msi.Sha256)"
        '  InstallerSwitches:'
        "    Custom: $($entry.Switches)"
        "  ProductCode: '$($msi.ProductCode)'"
        # winget knows a copy installed by this installer, by an earlier one, or by one for everyone up to 0.3.1.
        '  AppsAndFeaturesEntries:'
        "  - ProductCode: '$($msi.ProductCode)'"
        "    UpgradeCode: '$upgradeCode'"
        "  - UpgradeCode: '$legacyUpgradeCode'"
        if ($entry.Elevation) { "  ElevationRequirement: $($entry.Elevation)" }
    }
}
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path -LiteralPath $Out).Path
$utf8 = New-Object System.Text.UTF8Encoding $false
# With the same line ends wherever it runs, so the same installers give the same files.
$write = { param($name, $text) [System.IO.File]::WriteAllText((Join-Path $Out $name), "$text`n".Replace("`r`n", "`n"), $utf8) }
& $write "$id.yaml" @"
# yaml-language-server: `$schema=https://aka.ms/winget-manifest.version.$manifest.schema.json
PackageIdentifier: $id
PackageVersion: $Version
DefaultLocale: en-US
ManifestType: version
ManifestVersion: $manifest
"@
& $write "$id.installer.yaml" @"
# yaml-language-server: `$schema=https://aka.ms/winget-manifest.installer.$manifest.schema.json
PackageIdentifier: $id
PackageVersion: $Version
InstallModes:
- interactive
- silent
- silentWithProgress
UpgradeBehavior: install
Installers:
$($lines -join "`n")
ManifestType: installer
ManifestVersion: $manifest
"@
& $write "$id.locale.en-US.yaml" @"
# yaml-language-server: `$schema=https://aka.ms/winget-manifest.defaultLocale.$manifest.schema.json
PackageIdentifier: $id
PackageVersion: $Version
PackageLocale: en-US
Publisher: $publisher
PublisherUrl: https://github.com/acebear17/Shellglow
PublisherSupportUrl: https://github.com/acebear17/Shellglow/issues
PrivacyUrl: https://github.com/acebear17/Shellglow/blob/v$Version/PRIVACY.md
PackageName: $name
PackageUrl: https://github.com/acebear17/Shellglow
License: GPL-3.0-only
LicenseUrl: https://github.com/acebear17/Shellglow/blob/v$Version/LICENSE
ShortDescription: A modern, open-source remote connection manager built for professionals who value performance, privacy and control.
Tags:
- ssh
- terminal
- sftp
ReleaseNotesUrl: https://github.com/acebear17/Shellglow/releases/tag/v$Version
ManifestType: defaultLocale
ManifestVersion: $manifest
"@
Write-Output "wrote $Out for $(@($installers.Architecture) -join ' and ')"
