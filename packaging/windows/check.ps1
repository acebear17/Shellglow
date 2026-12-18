# SPDX-License-Identifier: GPL-3.0-only
# Release CI check of both installers for one architecture: silent install, start, uninstall for each scope; the
# pages a person sees (pages.ps1); the per-user package asks for no administrator; the per-machine properties land
# as recommended policy values.
# Runs on a throwaway CI machine: it installs and removes Shellglow.
param(
    [Parameter(Mandatory)] [string] $Version,
    [ValidateSet('x64', 'arm64')] [string] $Arch = 'x64',
    [string] $Dist = (Join-Path $PSScriptRoot '..\..\dist')
)
$ErrorActionPreference = 'Stop'

function Invoke-Msi([string[]] $Arguments) {
    $p = Start-Process msiexec.exe -ArgumentList $Arguments -Wait -PassThru
    if ($p.ExitCode -ne 0) { throw "msiexec $($Arguments -join ' ') ended with $($p.ExitCode)" }
}

function Test-Starts([string] $Exe) {
    if (-not (Test-Path -LiteralPath $Exe)) { throw "not installed: $Exe" }
    # Scripts run in the worker, which Shellglow looks for beside itself.
    $worker = Join-Path (Split-Path -Parent $Exe) 'shellglow-script-worker.exe'
    if (-not (Test-Path -LiteralPath $worker)) { throw "not installed: $worker" }
    # A windowed program: its output is only seen when redirected.
    $file = Join-Path $env:RUNNER_TEMP 'version.txt'
    $p = Start-Process -FilePath $Exe -ArgumentList '--version' -RedirectStandardOutput $file -Wait -PassThru -NoNewWindow
    $out = Get-Content -Raw -LiteralPath $file
    if ($p.ExitCode -ne 0 -or "$out" -notmatch [regex]::Escape(($Version -split '-')[0])) {
        throw "$Exe --version said '$out'"
    }
    # --version exits before loading the window system. Render a real window too, with made-up
    # screenshot data, so missing runtime libraries and packaging problems fail the release.
    $picture = Join-Path $env:RUNNER_TEMP ("shellglow-installed-" + [guid]::NewGuid() + '.png')
    $p = Start-Process -FilePath $Exe -ArgumentList @('--screenshot', "`"$picture`"") -PassThru -WindowStyle Hidden
    if (-not $p.WaitForExit(30000)) {
        $p.Kill()
        throw "$Exe did not render within 30 seconds"
    }
    if ($p.ExitCode -ne 0 -or -not (Test-Path -LiteralPath $picture) -or (Get-Item -LiteralPath $picture).Length -lt 100) {
        throw "$Exe could not render its installed window"
    }
}

# The policy templates sit where Group Policy expects them: policy\shellglow.admx and policy\en-US\shellglow.adml.
function Test-PolicyTemplates([string] $Folder) {
    foreach ($file in @('policy\shellglow.admx', 'policy\en-US\shellglow.adml')) {
        $path = Join-Path $Folder $file
        if (-not (Test-Path -LiteralPath $path)) { throw "not installed: $path" }
    }
}

# The per-user package: the "no elevation" flag (bit 8 of the Word Count summary property) is set.
$user = (Resolve-Path (Join-Path $Dist "Shellglow-$Version-$Arch-user.msi")).Path
$installer = New-Object -ComObject WindowsInstaller.Installer
$summary = $installer.GetType().InvokeMember('SummaryInformation', 'GetProperty', $null, $installer, @($user, 0))
$words = $summary.GetType().InvokeMember('Property', 'GetProperty', $null, $summary, @(15))
if (($words -band 8) -eq 0) { throw "the per-user package would ask for an administrator (Word Count $words)" }
Invoke-Msi @('/i', "`"$user`"", '/qn', '/l*v', "`"$env:RUNNER_TEMP\user.log`"")
Test-Starts (Join-Path $env:LOCALAPPDATA 'Programs\Shellglow\shellglow.exe')
Test-PolicyTemplates (Join-Path $env:LOCALAPPDATA 'Programs\Shellglow')
Invoke-Msi @('/x', "`"$user`"", '/qn')
if (Test-Path (Join-Path $env:LOCALAPPDATA 'Programs\Shellglow')) { throw 'the per-user folder stayed after uninstall' }

# The same package opened by a person: every page, up to the last. That one starts Shellglow only when setup isn't an
# administrator, so it would not start it with those rights. This machine's account always is one.
& (Join-Path $PSScriptRoot 'pages.ps1') -Msi $user -Until Done
$exe = Join-Path $env:LOCALAPPDATA 'Programs\Shellglow\shellglow.exe'
function Get-Open { Get-Process shellglow -ErrorAction SilentlyContinue | Where-Object Path -eq $exe }
Start-Sleep -Seconds 5
$me = [Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
$administrator = $me.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if ($administrator -eq [bool](Get-Open)) { throw "administrator: $administrator, but the last page started: $([bool](Get-Open))" }
if ($administrator) { Start-Process $exe }
$end = (Get-Date).AddSeconds(30)
while (-not ($open = Get-Open)) {
    if ((Get-Date) -gt $end) { throw 'Shellglow did not start' }
    Start-Sleep -Milliseconds 200
}
# Installed over while it is open: it closes by itself, and Windows opens it again.
Start-Sleep -Seconds 5
# Not Invoke-Msi: -Wait also waits for what the installer opens again, which stays open.
$arguments = @('/i', "`"$user`"", 'REINSTALL=ALL', 'REINSTALLMODE=amus', '/qn', '/l*v', "`"$env:RUNNER_TEMP\again.log`"")
$over = Start-Process msiexec.exe -ArgumentList $arguments -PassThru
$null = $over.Handle # Without it the exit code can be lost.
if (-not $over.WaitForExit(180000)) { throw 'installing over an open Shellglow did not end' }
if ($over.ExitCode -ne 0) { throw "installing over an open Shellglow ended with $($over.ExitCode)" }
$end = (Get-Date).AddSeconds(60)
while (-not ($again = Get-Open | Where-Object Id -notin $open.Id)) {
    if ((Get-Date) -gt $end) { throw "Shellglow wasn't closed and opened again; still open: $($open.Id | Where-Object { Get-Process -Id $_ -ErrorAction SilentlyContinue })" }
    Start-Sleep -Milliseconds 200
}
if (Get-Open | Where-Object Id -in $open.Id) { throw 'the first Shellglow stayed open beside the second' }
$again | Stop-Process -Force
$again | Wait-Process -Timeout 30 -ErrorAction SilentlyContinue
Invoke-Msi @('/x', "`"$user`"", '/qn')

# The per-machine package: its pages, up to the last one before Windows asks for an administrator; then a silent
# install with the three properties.
$machine = (Resolve-Path (Join-Path $Dist "Shellglow-$Version-$Arch.msi")).Path
& (Join-Path $PSScriptRoot 'pages.ps1') -Msi $machine
Invoke-Msi @('/i', "`"$machine`"", '/qn', 'SHELLGLOW_UPDATES_CHECK=0', 'SHELLGLOW_AI_ACCESS=1', 'SHELLGLOW_LANGUAGE=pt-PT',
    '/l*v', "`"$env:RUNNER_TEMP\machine.log`"")
Test-Starts (Join-Path $env:ProgramFiles 'Shellglow\shellglow.exe')
Test-PolicyTemplates (Join-Path $env:ProgramFiles 'Shellglow')
$key = 'HKLM:\SOFTWARE\Policies\Shellglow\Recommended'
$got = Get-ItemProperty -Path $key
if ($got.'updates.check' -ne 0 -or $got.'ai_access.enabled' -ne 1 -or $got.'ui.language' -ne 'pt-PT') {
    throw "the recommended values aren't what was given: $($got | Out-String)"
}
Invoke-Msi @('/x', "`"$machine`"", '/qn')
if (Test-Path (Join-Path $env:ProgramFiles 'Shellglow\shellglow.exe')) { throw 'the per-machine copy stayed after uninstall' }
if ((Get-ItemProperty -Path $key -ErrorAction SilentlyContinue).'updates.check' -ne $null) {
    throw 'the recommended values stayed after uninstall'
}
# The portable copy starts from wherever it is unpacked.
$portable = Join-Path $env:RUNNER_TEMP "portable-$Arch"
Expand-Archive -LiteralPath (Join-Path $Dist "Shellglow-$Version-windows-$Arch.zip") -DestinationPath $portable -Force
Test-Starts (Join-Path $portable 'Shellglow\shellglow.exe')
Write-Output "both $Arch installers install, start and uninstall; the portable copy starts"
