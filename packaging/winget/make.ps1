# SPDX-License-Identifier: GPL-3.0-only
# Writes the winget manifests (version, installer, default locale) for the four installers (x64 and arm64, for
# everyone and for one person) into <Out>, with the real SHA-256 of each MSI in <Dist>. The release workflow
# runs it and checks the result with `winget validate`; sending them to winget-pkgs stays the maintainer's step
# (ADR 0004 M5).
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
$installers = foreach ($arch in @('x64', 'arm64')) {
    @{ Arch = $arch; Scope = 'machine'; File = "Shellglow-$Version-$arch.msi" }
    @{ Arch = $arch; Scope = 'user'; File = "Shellglow-$Version-$arch-user.msi" }
}
$lines = @()
foreach ($i in $installers) {
    $path = Join-Path $Dist $i.File
    if (-not (Test-Path -LiteralPath $path)) { throw "missing $($i.File)" }
    $sha = (Get-FileHash -Algorithm SHA256 -LiteralPath $path).Hash.ToUpperInvariant()
    $lines += "- Architecture: $($i.Arch)"
    $lines += "  Scope: $($i.Scope)"
    $lines += "  InstallerUrl: $base/$($i.File)"
    $lines += "  InstallerSha256: $sha"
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
