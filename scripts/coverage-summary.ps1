# SPDX-License-Identifier: GPL-3.0-only
# Read cargo llvm-cov report --json --summary-only. Keep raw totals (including
# ungrouped paths) and weight each group by counts, never by file percentages.
param([Parameter(Mandatory)][string]$Path)
$ErrorActionPreference = 'Stop'
$report = Get-Content -LiteralPath $Path -Raw -Encoding UTF8 | ConvertFrom-Json
if ($report.type -ne 'llvm.coverage.json.export' -or $report.data.Count -ne 1) {
    throw 'Expected one LLVM coverage export'
}
$files = foreach ($file in $report.data[0].files) {
    $name = $file.filename.Replace('\','/')
    $crate = 'other'
    $module = 'other'
    if ($name -match '(?:^|/)crates/(shellglow-[^/]+)/(.*)$') {
        $crate = $Matches[1]
        $module = ($Matches[2] -replace '^src/', '' -split '/')[0] -replace '\.rs$', ''
    }
    [pscustomobject]@{ crate = $crate; module = "$crate/$module"; summary = $file.summary }
}
if (!$files) { throw 'No source files in report' }
function Get-CoverageGroups([string]$Property) {
    foreach ($group in ($files | Group-Object -Property $Property | Sort-Object Name)) {
        $row = [ordered]@{ name = $group.Name }
        foreach ($metric in 'lines','functions','regions') {
            $values = $group.Group.summary.$metric
            $count = ($values | Measure-Object count -Sum).Sum
            $covered = ($values | Measure-Object covered -Sum).Sum
            $percent = if ($count) { [Math]::Round(100 * $covered / $count, 2) }
            $row[$metric] = [ordered]@{ count = $count; covered = $covered; percent = $percent }
        }
        [pscustomobject]$row
    }
}
[ordered]@{
    totals = $report.data[0].totals
    crates = @(Get-CoverageGroups crate)
    modules = @(Get-CoverageGroups module)
} | ConvertTo-Json -Depth 6
