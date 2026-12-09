# SPDX-License-Identifier: GPL-3.0-only
# Makes dist\Shellglow-<version>-x64.msi (for everyone, needs an administrator) and
# dist\Shellglow-<version>-x64-user.msi (for one person, no administrator), the version read from Cargo.toml.
# Run after: cargo build --release; dotnet tool restore
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$line = Select-String -Path ..\..\Cargo.toml -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1
if (-not $line) { throw 'no version in Cargo.toml' }
$version = $line.Matches[0].Groups[1].Value
# The installer's own version is numbers only: a pre-release (1.2.0-rc.1) installs as 1.2.0.
$numbers = ($version -split '-')[0]
if ($numbers -notmatch '^\d+\.\d+\.\d+$') { throw "unexpected version $version" }
New-Item -ItemType Directory -Force ..\..\dist | Out-Null
foreach ($scope in @(@{ Name = 'perMachine'; Suffix = '' }, @{ Name = 'perUser'; Suffix = '-user' })) {
    $out = "..\..\dist\Shellglow-$version-x64$($scope.Suffix).msi"
    dotnet wix build shellglow.wxs -arch x64 -d Version=$numbers -d Scope=$($scope.Name) -o $out
    if ($LASTEXITCODE -ne 0) { throw "wix build failed for $($scope.Name)" }
}
Copy-Item ..\..\policy\shellglow.admx ..\..\dist\
New-Item -ItemType Directory -Force ..\..\dist\en-US | Out-Null
Copy-Item ..\..\policy\en-US\shellglow.adml ..\..\dist\en-US\
