# SPDX-License-Identifier: GPL-3.0-only
# Builds the installer from its real source (packaging/windows) around made-up programs, for both processors and in two
# versions, into <Out>\9.0.0 and <Out>\9.0.1: something for check.ps1 to try winget with when there is no release.
# Building installs nothing. Run after: dotnet tool restore, in packaging/windows.
param([Parameter(Mandatory)] [string] $Out)
$ErrorActionPreference = 'Stop'
$Out = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Out)
$build = Join-Path $PSScriptRoot '..\windows\build.ps1'
$bin = Join-Path $Out 'bin'
New-Item -ItemType Directory -Force $bin | Out-Null
# Any program will do: nothing starts it.
foreach ($name in 'shellglow', 'shellglow-mcp', 'shellglow-script-worker') {
    Copy-Item (Join-Path $env:SystemRoot 'System32\whoami.exe') (Join-Path $bin "$name.exe")
}
$here = Get-Location
try {
    foreach ($version in '9.0.0', '9.0.1') {
        foreach ($arch in 'x64', 'arm64') { & $build -Arch $arch -Bin $bin -Version $version -Out (Join-Path $Out $version) }
    }
} finally { Set-Location $here }
