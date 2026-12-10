# SPDX-License-Identifier: GPL-3.0-only
# Checks a downloaded Skia binaries file against skia-binaries.sha256 and points this session's builds at it.
# Usage: pwsh benches/renderer/check-skia.ps1 C:\path\to\skia-binaries-....tar.gz
param([Parameter(Mandatory = $true)][string]$File)
$ErrorActionPreference = 'Stop'
if (-not (Test-Path -LiteralPath $File -PathType Leaf)) { throw "no such file: $File" }
$full = (Resolve-Path -LiteralPath $File).Path
$sum = (Get-FileHash -LiteralPath $full -Algorithm SHA256).Hash.ToLowerInvariant()
$listed = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'skia-binaries.sha256') |
    Where-Object { $_ -notmatch '^#' -and $_.Trim() -ne '' } |
    ForEach-Object { ($_ -split '\s+')[0].ToLowerInvariant() }
if ($listed -notcontains $sum) {
    throw "SHA-256 $sum of $(Split-Path -Leaf $full) is not listed in benches/renderer/skia-binaries.sha256; refusing it"
}
$env:SKIA_BINARIES_URL = 'file:///' + ($full -replace '\\', '/')
Write-Output "SKIA_BINARIES_URL=$env:SKIA_BINARIES_URL"
