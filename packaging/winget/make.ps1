# SPDX-License-Identifier: GPL-3.0-only
# Writes the winget manifests (version, installer, default locale) for the installers (x64 and arm64) into <Out>, with
# the real SHA-256 of each MSI in <Dist>. One installer installs for one person or for everyone (ADR 0034), so each
# architecture is listed twice, once per scope, with the properties that choose it. The release workflow runs this
# and checks the result with `winget validate`; sending them to winget-pkgs stays the maintainer's step (ADR 0004 M5).
param(
    [Parameter(Mandatory)] [string] $Version,
    [string] $Dist = (Join-Path $PSScriptRoot '..\..\dist'),
    [string] $Out = (Join-Path $PSScriptRoot '..\..\dist\winget')
)
$ErrorActionPreference = 'Stop'
if ($Version -notmatch '^\d+\.\d+\.\d+(-[0-9A-Za-z.]+)?$') { throw "unexpected version $Version" }
$id = 'Shellglow.Shellglow'
$manifest = '1.9.0'
$base = "https://github.com/acebear17/Shellglow/releases/download/v$Version"
# Windows Installer's own properties for each scope. Installing for everyone asks Windows for an administrator itself.
$scopes = [ordered]@{
    user = @{ Switches = 'ALLUSERS=2 MSIINSTALLPERUSER=1'; Elevation = $null }
    machine = @{ Switches = 'ALLUSERS=1'; Elevation = 'elevatesSelf' }
}
$lines = @()
foreach ($arch in @('x64', 'arm64')) {
    $file = "Shellglow-$Version-$arch.msi"
    $path = Join-Path $Dist $file
    if (-not (Test-Path -LiteralPath $path)) { throw "missing $file" }
    $sha = (Get-FileHash -Algorithm SHA256 -LiteralPath $path).Hash.ToUpperInvariant()
    foreach ($scope in $scopes.Keys) {
        $lines += "- Architecture: $arch"
        $lines += "  Scope: $scope"
        $lines += "  InstallerUrl: $base/$file"
        $lines += "  InstallerSha256: $sha"
        $lines += '  InstallerSwitches:'
        $lines += "    Custom: $($scopes[$scope].Switches)"
        if ($scopes[$scope].Elevation) { $lines += "  ElevationRequirement: $($scopes[$scope].Elevation)" }
    }
}
New-Item -ItemType Directory -Force $Out | Out-Null
$utf8 = New-Object System.Text.UTF8Encoding $false
$write = { param($name, $text) [System.IO.File]::WriteAllText((Join-Path $Out $name), "$text`n", $utf8) }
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
InstallerType: wix
UpgradeBehavior: install
# The installer's own, and that of the installers for everyone up to 0.3.1, which it replaces: winget knows a copy
# installed by either as this package.
AppsAndFeaturesEntries:
- UpgradeCode: '{3F1E9B52-8C47-4F0A-B2D6-6A9E0C1D4B85}'
- UpgradeCode: '{7D0C5F0E-6A5B-4D5E-9A0C-5E1D6C8B7A31}'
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
Publisher: Shellglow contributors
PublisherUrl: https://github.com/acebear17/Shellglow
PackageName: Shellglow
PackageUrl: https://github.com/acebear17/Shellglow
License: GPL-3.0-only
LicenseUrl: https://github.com/acebear17/Shellglow/blob/main/LICENSE
ShortDescription: A modern, open-source remote connection manager built for professionals who value performance, privacy and control.
Tags:
- ssh
- terminal
- sftp
ManifestType: defaultLocale
ManifestVersion: $manifest
"@
Write-Output "wrote $Out"
