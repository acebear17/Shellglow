# SPDX-License-Identifier: GPL-3.0-only
# Puts winget on a CI machine that has none, as GitHub's Windows machines on ARM: Microsoft's own release, pinned with
# its SHA-256 (update the version and the three sums together: https://github.com/microsoft/winget-cli/releases).
$ErrorActionPreference = 'Stop'
if (Get-Command winget -ErrorAction SilentlyContinue) { Write-Output "winget $(winget --version) is here"; return }
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') { throw 'this installs winget for everyone: only for a machine GitHub throws away' }
$version = 'v1.30.320'
$files = @{
    'Microsoft.DesktopAppInstaller_8wekyb3d8bbwe.msixbundle' = 'B2E5161A4E767B18965712A709DDB1B9C01E277A315DEB0E125637FA2E627A3C'
    'DesktopAppInstaller_Dependencies.zip' = '30201A7A84D2204EC2F22729794F86F726CDE5C6F33437D1E54A2BC113B500A0'
    'e53e159d00e04f729cc2180cffd1c02e_License1.xml' = 'BCB15118EC47DF24E3E6013A7006147C3A15B3A8104ED660FE87C8B4ED01F485'
}
$folder = Join-Path $env:RUNNER_TEMP 'winget-client'
New-Item -ItemType Directory -Force $folder | Out-Null
$ProgressPreference = 'SilentlyContinue'
foreach ($name in $files.Keys) {
    $file = Join-Path $folder $name
    Invoke-WebRequest "https://github.com/microsoft/winget-cli/releases/download/$version/$name" -OutFile $file
    $sha = (Get-FileHash -Algorithm SHA256 -LiteralPath $file).Hash
    if ($sha -ne $files[$name]) { throw "unexpected $name $sha" }
}
Expand-Archive -LiteralPath (Join-Path $folder 'DesktopAppInstaller_Dependencies.zip') -DestinationPath "$folder\needs"
$arch = if ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64') { 'arm64' } else { 'x64' }
$needs = @(Get-ChildItem -LiteralPath "$folder\needs\$arch" -File | ForEach-Object FullName)
$bundle = Join-Path $folder 'Microsoft.DesktopAppInstaller_8wekyb3d8bbwe.msixbundle'
Add-AppxProvisionedPackage -Online -PackagePath $bundle -DependencyPackagePath $needs -LicensePath (Join-Path $folder 'e53e159d00e04f729cc2180cffd1c02e_License1.xml') | Out-Null
# For the account that is signed in already.
Add-AppxPackage -RegisterByFamilyName -MainPackage Microsoft.DesktopAppInstaller_8wekyb3d8bbwe
$apps = Join-Path $env:LOCALAPPDATA 'Microsoft\WindowsApps'
if ($env:PATH -notlike "*$apps*") {
    $env:PATH += ";$apps"
    $apps | Out-File -Append -Encoding utf8 $env:GITHUB_PATH
}
Write-Output "winget $(winget --version) installed"
if ($LASTEXITCODE -ne 0) { throw 'winget does not start' }
