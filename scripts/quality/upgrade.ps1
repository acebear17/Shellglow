# SPDX-License-Identifier: GPL-3.0-only
# Installs the last release, runs it, installs this build over it, and uninstalls that: the new version must be
# the only one installed, must start, and what the person had must survive both. For both installers.
# Runs on a throwaway CI machine: it installs and removes Shellglow.
param(
    [Parameter(Mandatory)] [string] $Old, # folder with the last release's installers
    [Parameter(Mandatory)] [string] $New, # folder with this build's
    [Parameter(Mandatory)] [string] $OldVersion,
    [Parameter(Mandatory)] [string] $Version,
    [ValidateSet('x64', 'arm64')] [string] $Arch = 'x64'
)
$ErrorActionPreference = 'Stop'
$numbers = ($Version -split '-')[0]
$data = Join-Path $env:APPDATA 'Shellglow'
$kept = Join-Path $data 'upgrade-check.txt'

function Invoke-Msi([string[]] $Arguments) {
    $p = Start-Process msiexec.exe -ArgumentList $Arguments -Wait -PassThru
    if ($p.ExitCode -ne 0) { throw "msiexec $($Arguments -join ' ') ended with $($p.ExitCode)" }
}

# Opens the window for a while: it must still be open when it is stopped.
function Test-StaysOpen([string] $Exe) {
    $p = Start-Process -FilePath $Exe -PassThru
    if ($p.WaitForExit(15000)) { throw "$Exe ended by itself with $($p.ExitCode)" }
    $p | Stop-Process -Force
    $p.WaitForExit()
}

function Get-Installed {
    $roots = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*', 'HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*'
    Get-ItemProperty $roots -ErrorAction SilentlyContinue | Where-Object DisplayName -like 'Shellglow*'
}

function Test-Kept([string[]] $Names, [string] $After) {
    foreach ($name in $Names) {
        $path = Join-Path $data $name
        if (-not (Test-Path -LiteralPath $path) -or (Get-Item -LiteralPath $path).Length -eq 0) { throw "$After lost $path" }
    }
    if ((Get-Content -Raw -LiteralPath $kept).Trim() -ne 'kept by the person') { throw "$After changed $kept" }
}

foreach ($scope in @(
        @{ Suffix = '-user'; Folder = (Join-Path $env:LOCALAPPDATA 'Programs\Shellglow') },
        @{ Suffix = ''; Folder = (Join-Path $env:ProgramFiles 'Shellglow') })) {
    $exe = Join-Path $scope.Folder 'shellglow.exe'
    $oldMsi = (Resolve-Path (Join-Path $Old "Shellglow-$OldVersion-$Arch$($scope.Suffix).msi")).Path
    $newMsi = (Resolve-Path (Join-Path $New "Shellglow-$Version-$Arch$($scope.Suffix).msi")).Path
    if (Test-Path -LiteralPath $data) { Remove-Item -Recurse -Force -LiteralPath $data }

    Invoke-Msi @('/i', "`"$oldMsi`"", '/qn')
    Test-StaysOpen $exe
    $names = @(Get-ChildItem -File -LiteralPath $data -Filter *.db | ForEach-Object Name)
    if (-not $names) { throw "the last release kept no database in $data" }
    Set-Content -LiteralPath $kept -Value 'kept by the person'
    $names += Split-Path -Leaf $kept

    Invoke-Msi @('/i', "`"$newMsi`"", '/qn')
    $installed = @(Get-Installed)
    if ($installed.Count -ne 1 -or $installed[0].DisplayVersion -ne $numbers) {
        throw "expected only $numbers to be installed: $($installed | ForEach-Object { "$($_.DisplayName) $($_.DisplayVersion)" })"
    }
    Test-StaysOpen $exe
    Test-Kept $names 'the upgrade'

    Invoke-Msi @('/x', "`"$newMsi`"", '/qn')
    if (Test-Path -LiteralPath $exe) { throw "$exe stayed after uninstall" }
    Test-Kept $names 'uninstalling'
    Write-Output "$OldVersion to $Version ($Arch$($scope.Suffix)): upgraded and uninstalled; the person's data is still there"
}
