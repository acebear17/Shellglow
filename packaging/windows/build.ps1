# SPDX-License-Identifier: GPL-3.0-only
# Makes, for one architecture (x64 or arm64), the version read from Cargo.toml:
#   dist\Shellglow-<version>-<arch>.msi          installs for one person or for everyone (ADR 0034): the person
#                                                chooses on its pages, a silent install with properties
#   dist\Shellglow-<version>-windows-<arch>.zip  the same programs to run from any folder, without installing,
#                                                with a Shellglow-Data folder that keeps its settings beside it
# and, for x64 only, the Group Policy templates (they are the same for every architecture).
# Run after: cargo build --release; dotnet tool restore
param(
    [ValidateSet('x64', 'arm64')] [string] $Arch = 'x64',
    # The folder with the programs, when not target\release (a debug build, for example).
    [string] $Bin,
    # Another version than Cargo.toml's, only to try an upgrade from one build to the next.
    [string] $Version,
    # Where the files go.
    [string] $Out = (Join-Path $PSScriptRoot '..\..\dist')
)
$ErrorActionPreference = 'Stop'
# Folders given relative to where this was started from, before it moves to its own.
if ($Bin) { $Bin = (Resolve-Path $Bin).Path }
$Out = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Out)
Set-Location $PSScriptRoot
if ($Version) {
    $version = $Version
} else {
    $line = Select-String -Path ..\..\Cargo.toml -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1
    if (-not $line) { throw 'no version in Cargo.toml' }
    $version = $line.Matches[0].Groups[1].Value
}
$bin = if ($Bin) { $Bin } else { (Resolve-Path ..\..\target\release).Path }
# The installer's own version is numbers only: a pre-release (1.2.0-rc.1) installs as 1.2.0.
$numbers = ($version -split '-')[0]
if ($numbers -notmatch '^\d+\.\d+\.\d+$') { throw "unexpected version $version" }
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path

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

# One installer for both scopes. A file left from an earlier build, of this name or of the two installers before
# 0.4 (-user.msi), is removed first, so only what this build made can be uploaded.
Get-ChildItem $Out -Filter "Shellglow-*-$Arch*.msi" | Remove-Item -Force
$msi = Join-Path $Out "Shellglow-$version-$Arch.msi"
# The version of Microsoft's runtime the installer asks for (runtime.wxs): at least that of the compiler, says Microsoft,
# and each program carries its linker's in its header. Never written down here: it changes with GitHub's machines.
$needed = 'shellglow.exe', 'shellglow-mcp.exe', 'shellglow-script-worker.exe' | ForEach-Object {
    $head = New-Object byte[] 4096
    $file = [System.IO.File]::OpenRead((Join-Path $bin $_))
    try { $null = $file.Read($head, 0, $head.Length) } finally { $file.Dispose() }
    $pe = [BitConverter]::ToInt32($head, 0x3C)
    [version] "$($head[$pe + 26]).$($head[$pe + 27])"
} | Sort-Object -Descending | Select-Object -First 1
# The registry key, the file's name and Microsoft's addresses in runtime.wxs are those of version 14.
if ($needed.Major -ne 14 -or $needed.Minor -lt 1) { throw "the programs were linked by version ${needed}: look at runtime.wxs before going on" }
$runtime = @('-d', "RuntimeNeeded=$needed", '-d', "RuntimeBelow=14.$($needed.Minor - 1).65535.65535")
dotnet wix build shellglow.wxs pages.wxs runtime.wxs -loc en-US.wxl -loc runtime.wxl -culture en-US -ext $ui -arch $Arch -d Version=$numbers -d "Bin=$bin" -d Art=obj/art @runtime -o $msi
if ($LASTEXITCODE -ne 0) { throw 'wix build failed' }
Remove-Item -Force -ErrorAction SilentlyContinue ([System.IO.Path]::ChangeExtension($msi, '.wixpdb'))
# Windows Installer's own checks of the package, ICE105 among them: a package for both scopes must pass it.
dotnet wix msi validate $msi
if ($LASTEXITCODE -ne 0) { throw 'the installer did not pass validation' }

# The portable copy: what the installer puts in its folder, without the policy templates.
$stage = Join-Path ([System.IO.Path]::GetTempPath()) "shellglow-portable-$Arch"
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force "$stage\Shellglow\fonts" | Out-Null
Copy-Item "$bin\shellglow.exe", "$bin\shellglow-mcp.exe", "$bin\shellglow-script-worker.exe", ..\..\LICENSE "$stage\Shellglow\"
Copy-Item ..\..\assets\fonts\*.txt "$stage\Shellglow\fonts\"
# A Shellglow-Data folder beside the program makes the copy keep its settings there, not in the account.
New-Item -ItemType Directory -Force "$stage\Shellglow\Shellglow-Data" | Out-Null
$note = "This copy of Shellglow keeps its settings, hosts and logs in this folder, so it can be moved or run from a USB drive.`r`nPasswords and keys stay in the encrypted vault in your own account, never here.`r`nDelete this folder to keep the settings in your account instead.`r`n"
[System.IO.File]::WriteAllText("$stage\Shellglow\Shellglow-Data\README.txt", $note)
# Nothing checks for Microsoft's runtime here, and without it Windows only names a missing file.
$note = "If Windows says that VCRUNTIME140.dll wasn't found, this computer needs Microsoft's Visual C++ runtime.`r`n`r`n1. Download it from Microsoft: https://aka.ms/vc14/vc_redist.$Arch.exe`r`n2. Run it. Windows asks for an administrator.`r`n3. Start shellglow.exe again.`r`n`r`nShellglow needs version $needed or later (Microsoft Visual C++ v14 Redistributable, $Arch).`r`n"
[System.IO.File]::WriteAllText("$stage\Shellglow\If Shellglow doesn't start.txt", $note)
$zip = Join-Path $Out "Shellglow-$version-windows-$Arch.zip"
if (Test-Path $zip) { Remove-Item -Force $zip }
Compress-Archive -Path "$stage\Shellglow" -DestinationPath $zip
Remove-Item -Recurse -Force $stage

if ($Arch -eq 'x64') {
    Copy-Item ..\..\policy\shellglow.admx $Out
    New-Item -ItemType Directory -Force (Join-Path $Out 'en-US') | Out-Null
    Copy-Item ..\..\policy\en-US\shellglow.adml (Join-Path $Out 'en-US')
}
