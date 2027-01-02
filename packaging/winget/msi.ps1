# SPDX-License-Identifier: GPL-3.0-only
# Reads what an MSI says about itself, without installing it, for the winget manifests (make.ps1) and their check
# (check.ps1). Dot-source it, then: Get-MsiFacts <file>. Windows only: it asks Windows Installer.

function Get-MsiFacts([Parameter(Mandatory)] [string] $Path) {
    $ErrorActionPreference = 'Stop'
    $full = (Resolve-Path -LiteralPath $Path).Path
    $installer = New-Object -ComObject WindowsInstaller.Installer
    $call = { param($object, $name, $kind, $arguments) $object.GetType().InvokeMember($name, $kind, $null, $object, $arguments) }
    $opened = New-Object System.Collections.ArrayList
    try {
        # 0: read only.
        $database = & $call $installer 'OpenDatabase' 'InvokeMethod' @($full, 0)
        [void] $opened.Add($database)
        # The rows a query gives, each a list of its first `$Columns` columns as text.
        $query = {
            param($sql, $columns)
            $view = & $call $database 'OpenView' 'InvokeMethod' @(, $sql)
            [void] $opened.Add($view)
            [void] (& $call $view 'Execute' 'InvokeMethod' $null)
            while ($record = & $call $view 'Fetch' 'InvokeMethod' $null) {
                [void] $opened.Add($record)
                $row = for ($column = 1; $column -le $columns; $column++) { & $call $record 'StringData' 'GetProperty' @(, $column) }
                , @($row)
            }
            [void] (& $call $view 'Close' 'InvokeMethod' $null)
        }
        $properties = @{}
        & $query 'SELECT `Property`, `Value` FROM `Property`' 2 | ForEach-Object { $properties[$_[0]] = $_[1] }
        # Every product this one replaces, its own earlier versions among them.
        $related = @(& $query 'SELECT `UpgradeCode` FROM `Upgrade`' 1 | ForEach-Object { $_[0].ToUpperInvariant() } | Select-Object -Unique)
        $summary = & $call $database 'SummaryInformation' 'GetProperty' @(, 0)
        [void] $opened.Add($summary)
        # Template: "x64;1033", the processor and the language.
        $template = "$(& $call $summary 'Property' 'GetProperty' @(, 7))"
    } finally {
        # The file stays open, and can't be deleted, until each object is let go.
        for ($i = $opened.Count - 1; $i -ge 0; $i--) { [void] [Runtime.InteropServices.Marshal]::ReleaseComObject($opened[$i]) }
        [void] [Runtime.InteropServices.Marshal]::ReleaseComObject($installer)
    }
    $platform = ($template -split ';')[0]
    $known = @{ 'x64' = 'x64'; 'Arm64' = 'arm64'; 'Intel' = 'x86' }
    if (-not $known.ContainsKey($platform)) { throw "$full is for an unknown processor: '$template'" }
    [pscustomobject]@{
        Path = $full
        Sha256 = (Get-FileHash -Algorithm SHA256 -LiteralPath $full).Hash.ToUpperInvariant()
        Architecture = $known[$platform]
        ProductName = $properties['ProductName']
        Publisher = $properties['Manufacturer']
        Version = $properties['ProductVersion']
        ProductCode = "$($properties['ProductCode'])".ToUpperInvariant()
        UpgradeCode = "$($properties['UpgradeCode'])".ToUpperInvariant()
        RelatedUpgradeCodes = $related
        # One package for either scope, for one person unless told otherwise (ADR 0034 items 13 and 16).
        BothScopes = $properties['ALLUSERS'] -eq '2' -and $properties['MSIINSTALLPERUSER'] -eq '1'
    }
}
