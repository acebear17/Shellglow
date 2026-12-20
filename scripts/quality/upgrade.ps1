# SPDX-License-Identifier: GPL-3.0-only
# Installs the last release, runs it, installs this build over it, and uninstalls that: the new version must be
# the only one installed, must start, and what the person had must survive both. For one person and for everyone.
# Up to 0.3.1 a release had an installer for each (-user.msi and .msi); since ADR 0068 one installer does both, chosen
# with Windows Installer's own properties.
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

# What Windows Installer lists as installed, for this account and for everyone.
function Get-Installed {
    $sids = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value, 'S-1-5-18'
    foreach ($sid in $sids) {
        Get-ItemProperty "HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Installer\UserData\$sid\Products\*\InstallProperties" -ErrorAction SilentlyContinue |
            Where-Object DisplayName -like 'Shellglow*'
    }
}

function Test-Kept([string[]] $Names, [string] $After) {
    foreach ($name in $Names) {
        $path = Join-Path $data $name
        if (-not (Test-Path -LiteralPath $path) -or (Get-Item -LiteralPath $path).Length -eq 0) { throw "$After lost $path" }
    }
    if ((Get-Content -Raw -LiteralPath $kept).Trim() -ne 'kept by the person') { throw "$After changed $kept" }
}

foreach ($scope in @(
        @{ Name = 'user'; Properties = @('ALLUSERS=2', 'MSIINSTALLPERUSER=1'); Folder = (Join-Path $env:LOCALAPPDATA 'Programs\Shellglow') },
        @{ Name = 'machine'; Properties = @('ALLUSERS=1'); Folder = (Join-Path $env:ProgramFiles 'Shellglow') })) {
    $exe = Join-Path $scope.Folder 'shellglow.exe'
    # The last release's installer for one person, as people have it: -user.msi run as it is, while a release
    # has one; then the one installer, told which.
    $oldMsi = Join-Path $Old "Shellglow-$OldVersion-$Arch-user.msi"
    $oldProperties = @()
    if ($scope.Name -eq 'machine' -or -not (Test-Path -LiteralPath $oldMsi)) {
        $oldMsi = Join-Path $Old "Shellglow-$OldVersion-$Arch.msi"
        $oldProperties = $scope.Properties
    }
    $oldMsi = (Resolve-Path $oldMsi).Path
    $newMsi = (Resolve-Path (Join-Path $New "Shellglow-$Version-$Arch.msi")).Path
    if (Test-Path -LiteralPath $data) { Remove-Item -Recurse -Force -LiteralPath $data }

    Invoke-Msi (@('/i', "`"$oldMsi`"") + $oldProperties + '/qn')
    Test-StaysOpen $exe
    $names = @(Get-ChildItem -File -LiteralPath $data -Filter *.db | ForEach-Object Name)
    if (-not $names) { throw "the last release kept no database in $data" }
    Set-Content -LiteralPath $kept -Value 'kept by the person'
    $names += Split-Path -Leaf $kept

    Invoke-Msi (@('/i', "`"$newMsi`"") + $scope.Properties + '/qn')
    $installed = @(Get-Installed)
    if ($installed.Count -ne 1 -or $installed[0].DisplayVersion -ne $numbers) {
        throw "expected only $numbers to be installed: $($installed | ForEach-Object { "$($_.DisplayName) $($_.DisplayVersion)" })"
    }
    Test-StaysOpen $exe
    Test-Kept $names 'the upgrade'

    Invoke-Msi @('/x', "`"$newMsi`"", '/qn')
    if (Test-Path -LiteralPath $exe) { throw "$exe stayed after uninstall" }
    Test-Kept $names 'uninstalling'
    Write-Output "$OldVersion to $Version ($Arch, $($scope.Name)): upgraded and uninstalled; the person's data is still there"
}
