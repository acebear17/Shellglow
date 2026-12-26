# SPDX-License-Identifier: GPL-3.0-only
# Tries the winget manifests in <Manifests> with winget itself, on this machine's processor: installs, updates and
# removes Shellglow silently in both scopes, and looks at what Windows Installer then lists. What the installer does
# with every property and page is packaging/windows/check.ps1's to check; this is what winget makes of it.
# Runs on a throwaway CI machine: it installs and removes Shellglow, and lets winget take manifests from files.
param(
    [Parameter(Mandatory)] [string] $Manifests,
    # The installer the manifests name for this processor: Shellglow-<version>-<arch>.msi.
    [Parameter(Mandatory)] [string] $Msi,
    # Folders with the installers of earlier versions to update from: one MSI for either scope, or 0.3.1's two.
    [string[]] $From = @()
)
$ErrorActionPreference = 'Stop'
if (-not $env:GITHUB_ACTIONS) { throw 'this installs and removes Shellglow: it only runs on a throwaway CI machine' }
. (Join-Path $PSScriptRoot 'msi.ps1')
$Manifests = (Resolve-Path -LiteralPath $Manifests).Path
$new = Get-MsiFacts $Msi
$folders = @{ user = Join-Path $env:LOCALAPPDATA 'Programs\Shellglow'; machine = Join-Path $env:ProgramFiles 'Shellglow' }

# The Shellglow products Windows Installer has for this account ("user") and for everyone ("machine").
function Get-Products([string] $Scope) {
    $sid = if ($Scope -eq 'user') { [Security.Principal.WindowsIdentity]::GetCurrent().User.Value } else { 'S-1-5-18' }
    @(Get-ChildItem "HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Installer\UserData\$sid\Products" -ErrorAction SilentlyContinue | ForEach-Object {
        $p = Get-ItemProperty -Path (Join-Path $_.PSPath 'InstallProperties') -ErrorAction SilentlyContinue
        if ($p.DisplayName -eq 'Shellglow') { [pscustomobject]@{ Version = $p.DisplayVersion; ProductCode = ($p.UninstallString -replace '^.*(\{.*\}).*$', '$1').ToUpperInvariant() } }
    })
}
# Exactly one Shellglow, the one this MSI installs, in `Scope`; or none at all.
function Assert-Only([string] $Scope, $Facts) {
    foreach ($s in 'user', 'machine') {
        $products = Get-Products $s
        $wanted = if ($s -eq $Scope) { @($Facts.ProductCode) } else { @() }
        if (($products.ProductCode -join ' ') -ne ($wanted -join ' ')) { throw "$s copies: '$($products.ProductCode -join ' ')', not '$($wanted -join ' ')'" }
        if ((Test-Path -LiteralPath (Join-Path $folders[$s] 'shellglow.exe')) -ne [bool]$wanted) { throw "$s folder: $($folders[$s]) is wrong" }
        if ($wanted -and $products[0].Version -ne $Facts.Version) { throw "$s copy: version $($products[0].Version), not $($Facts.Version)" }
    }
    Write-Host "  now installed: $Scope $(if ($Facts) { "$($Facts.Version) $($Facts.ProductCode)" })"
}
function Invoke-Winget([string[]] $Arguments, [string] $Expect = '0x00000000') {
    Write-Host "> winget $($Arguments -join ' ')"
    # A progress bar is one line for each step of it.
    & winget @Arguments | Where-Object { $_ -match '\w' -and $_ -notmatch '[\u2588\u2592]|\d (KB|MB) /' } | ForEach-Object { Write-Host "  $_" }
    $code = '0x{0:X8}' -f $LASTEXITCODE
    if ($code -notmatch "^($Expect)$") { throw "winget $($Arguments[0]) ended with $code, not $Expect" }
}
function Invoke-Msiexec([string[]] $Arguments) {
    $p = Start-Process msiexec.exe -ArgumentList ($Arguments + @('/qn', '/norestart')) -Wait -PassThru
    if ($p.ExitCode -ne 0) { throw "msiexec $($Arguments -join ' ') ended with $($p.ExitCode)" }
}
$quiet = '--silent', '--disable-interactivity', '--accept-source-agreements'
$agree = '--accept-package-agreements'
$failed = '0x8A150006' # the installer said no
$wrongHash = '0x8A150011'
$nothingNewer = '0x8A15002B'

Invoke-Winget @('--version')
Invoke-Winget @('settings', '--enable', 'LocalManifestFiles')
Invoke-Winget @('validate', '--manifest', $Manifests)
Assert-Only 'none'
# What an install, update or removal must leave alone (made up).
$keep = Join-Path $env:APPDATA 'Shellglow\winget-check.txt'
New-Item -ItemType Directory -Force (Split-Path -Parent $keep) | Out-Null
Set-Content -LiteralPath $keep -Value 'made up by check.ps1'

Write-Host '== A file that is not the one named is refused'
$bad = Join-Path $env:RUNNER_TEMP ('winget-bad-' + [guid]::NewGuid())
Copy-Item -Recurse -LiteralPath $Manifests -Destination $bad
$file = Join-Path $bad 'Shellglow.Shellglow.installer.yaml'
(Get-Content -Raw -LiteralPath $file) -replace 'InstallerSha256: [0-9A-F]{64}', "InstallerSha256: $('0' * 64)" | Set-Content -NoNewline -LiteralPath $file
Invoke-Winget (@('install', '--manifest', $bad) + $quiet + $agree) -Expect $wrongHash
Assert-Only 'none'

Write-Host '== Installed and removed: with no scope, for one person, for everyone'
foreach ($case in @(@('user'), @('user', '--scope', 'user'), @('machine', '--scope', 'machine'))) {
    $scope, $asked = $case
    Invoke-Winget (@('install', '--manifest', $Manifests) + @($asked | Where-Object { $_ }) + $quiet + $agree)
    Assert-Only $scope $new
    # Installed already: winget looks for an update, finds none and changes nothing.
    Invoke-Winget (@('upgrade', '--manifest', $Manifests) + $quiet + $agree) -Expect $nothingNewer
    Assert-Only $scope $new
    Invoke-Winget @('list', '--name', 'Shellglow', '--accept-source-agreements')
    # As a person removes it, by the product Windows lists; and through the manifest.
    if ($asked) { Invoke-Winget (@('uninstall', '--manifest', $Manifests) + $quiet) } else { Invoke-Winget (@('uninstall', '--product-code', $new.ProductCode) + $quiet) }
    Assert-Only 'none'
}

foreach ($folder in $From) {
    $old = @(Get-ChildItem -LiteralPath $folder -Filter "Shellglow-*-$($new.Architecture)*.msi" | ForEach-Object { Get-MsiFacts $_.FullName })
    # One for either scope has each scope's properties; 0.3.1's two take none.
    $both = $old | Where-Object BothScopes | Select-Object -First 1
    $starts = if ($both) {
        @{ Scope = 'user'; Facts = $both; Switches = @('ALLUSERS=2', 'MSIINSTALLPERUSER=1') }, @{ Scope = 'machine'; Facts = $both; Switches = @('ALLUSERS=1') }
    } else {
        @{ Scope = 'user'; Facts = $old | Where-Object UpgradeCode -eq $new.UpgradeCode; Switches = @() }, @{ Scope = 'machine'; Facts = $old | Where-Object UpgradeCode -ne $new.UpgradeCode; Switches = @() }
    }
    foreach ($start in $starts) {
        $scope = $start.Scope
        Write-Host "== Updated from $($start.Facts.Version), installed for $scope"
        Invoke-Msiexec (@('/i', "`"$($start.Facts.Path)`"") + $start.Switches)
        Assert-Only $scope $start.Facts
        if ($scope -eq 'machine') {
            # winget can't tell the scope of a copy an MSI installed (make.ps1): without --scope the installer says
            # no, rather than make a second copy, and what is installed stays.
            Invoke-Winget (@('upgrade', '--manifest', $Manifests) + $quiet + $agree) -Expect $failed
            Assert-Only $scope $start.Facts
            Invoke-Winget (@('upgrade', '--manifest', $Manifests, '--scope', 'machine') + $quiet + $agree)
        } else {
            Invoke-Winget (@('upgrade', '--manifest', $Manifests) + $quiet + $agree)
        }
        Assert-Only $scope $new
        Invoke-Winget (@('uninstall', '--manifest', $Manifests) + $quiet)
        Assert-Only 'none'
    }
}
if ((Get-Content -Raw -LiteralPath $keep).Trim() -ne 'made up by check.ps1') { throw "$keep changed" }
Remove-Item -LiteralPath $keep
Write-Host "winget installs, updates and removes Shellglow $($new.Version) ($($new.Architecture)) in both scopes"
