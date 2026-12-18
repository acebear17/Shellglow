# SPDX-License-Identifier: GPL-3.0-only
# Makes, for one architecture (x64 or arm64), the version read from Cargo.toml:
#   dist\Shellglow-<version>-<arch>.msi        for everyone, needs an administrator
#   dist\Shellglow-<version>-<arch>-user.msi   for one person, no administrator
#   dist\Shellglow-<version>-windows-<arch>.zip  the same programs to run from any folder, without installing,
#                                                with a Shellglow-Data folder that keeps its settings beside it
# and, for x64 only, the Group Policy templates (they are the same for every architecture).
# Run after: cargo build --release; dotnet tool restore
param([ValidateSet('x64', 'arm64')] [string] $Arch = 'x64')
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$line = Select-String -Path ..\..\Cargo.toml -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1
if (-not $line) { throw 'no version in Cargo.toml' }
$version = $line.Matches[0].Groups[1].Value
# The installer's own version is numbers only: a pre-release (1.2.0-rc.1) installs as 1.2.0.
$numbers = ($version -split '-')[0]
if ($numbers -notmatch '^\d+\.\d+\.\d+$') { throw "unexpected version $version" }
New-Item -ItemType Directory -Force ..\..\dist | Out-Null

# The pages' pictures and licence text, and WiX's standard pages (its UI extension, the version of wix in
# dotnet-tools.json), checked against its SHA-256: update the two with wix.
./art.ps1 -Out obj\art
$uiVersion = '5.0.2'
$uiHash = '5EF2C707614B9F70B6BBADD2D4ABCB4124EFEE215E9B16BFBC80113079A604C7'
$package = "obj\wix-ui-$uiVersion.zip"
if (-not (Test-Path $package) -or (Get-FileHash -Algorithm SHA256 $package).Hash -ne $uiHash) {
    Invoke-WebRequest "https://api.nuget.org/v3-flatcontainer/wixtoolset.ui.wixext/$uiVersion/wixtoolset.ui.wixext.$uiVersion.nupkg" -OutFile $package -UseBasicParsing
}
$sha = (Get-FileHash -Algorithm SHA256 $package).Hash
if ($sha -ne $uiHash) { throw "unexpected WiX UI extension $sha" }
Expand-Archive -LiteralPath $package -DestinationPath obj\wix-ui -Force
$ui = (Resolve-Path obj\wix-ui\wixext5\WixToolset.UI.wixext.dll).Path

foreach ($scope in @(@{ Name = 'perMachine'; Suffix = '' }, @{ Name = 'perUser'; Suffix = '-user' })) {
    $out = "..\..\dist\Shellglow-$version-$Arch$($scope.Suffix).msi"
    dotnet wix build shellglow.wxs pages.wxs -loc en-US.wxl -culture en-US -ext $ui -arch $Arch -d Version=$numbers -d Scope=$($scope.Name) -d Art=obj/art -o $out
    if ($LASTEXITCODE -ne 0) { throw "wix build failed for $($scope.Name)" }
}

# The portable copy: what the installer puts in its folder, without the policy templates.
$stage = Join-Path ([System.IO.Path]::GetTempPath()) "shellglow-portable-$Arch"
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force "$stage\Shellglow\fonts" | Out-Null
Copy-Item ..\..\target\release\shellglow.exe, ..\..\target\release\shellglow-mcp.exe, ..\..\target\release\shellglow-script-worker.exe, ..\..\LICENSE "$stage\Shellglow\"
Copy-Item ..\..\assets\fonts\OFL.txt "$stage\Shellglow\fonts\"
# A Shellglow-Data folder beside the program makes the copy keep its settings there, not in the account.
New-Item -ItemType Directory -Force "$stage\Shellglow\Shellglow-Data" | Out-Null
$note = "This copy of Shellglow keeps its settings, hosts and logs in this folder, so it can be moved or run from a USB drive.`r`nPasswords and keys stay in the encrypted vault in your own account, never here.`r`nDelete this folder to keep the settings in your account instead.`r`n"
[System.IO.File]::WriteAllText("$stage\Shellglow\Shellglow-Data\README.txt", $note)
$zip = "..\..\dist\Shellglow-$version-windows-$Arch.zip"
if (Test-Path $zip) { Remove-Item -Force $zip }
Compress-Archive -Path "$stage\Shellglow" -DestinationPath $zip
Remove-Item -Recurse -Force $stage

if ($Arch -eq 'x64') {
    Copy-Item ..\..\policy\shellglow.admx ..\..\dist\
    New-Item -ItemType Directory -Force ..\..\dist\en-US | Out-Null
    Copy-Item ..\..\policy\en-US\shellglow.adml ..\..\dist\en-US\
}
