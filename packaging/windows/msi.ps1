# SPDX-License-Identifier: GPL-3.0-only
# What the checks do with an MSI besides installing it: reading a property, running its script, and copies with another
# script in them. tests.ps1 and without-runtime.ps1 use it.

# Windows PowerShell and PowerShell 7 don't know the methods of these objects by themselves.
function Invoke-Com($Object, [string] $Name, [string] $Kind, [object[]] $Arguments) { $Object.GetType().InvokeMember($Name, $Kind, $null, $Object, $Arguments) }
# The file stays open, and the session the only one, until each is let go.
function Clear-Com { foreach ($o in $args) { if ($o) { $null = [Runtime.InteropServices.Marshal]::FinalReleaseComObject($o) } } }

# A property as the MSI holds it. It has to be there.
function Get-MsiProperty([string] $Msi, [string] $Name) {
    $installer = New-Object -ComObject WindowsInstaller.Installer
    $database = Invoke-Com $installer 'OpenDatabase' 'InvokeMethod' @($Msi, 0 <# read only #>)
    $view = Invoke-Com $database 'OpenView' 'InvokeMethod' @("SELECT ``Value`` FROM ``Property`` WHERE ``Property`` = '$Name'")
    $null = Invoke-Com $view 'Execute' 'InvokeMethod' $null
    $record = Invoke-Com $view 'Fetch' 'InvokeMethod' $null
    $value = if ($record) { Invoke-Com $record 'StringData' 'GetProperty' @(1) }
    Clear-Com $record $view $database $installer
    if (-not $value) { throw "$Msi has no $Name" }
    $value
}
# Puts `Script` in the place of runtime.js in a copy of an MSI.
function Set-MsiScript([string] $Msi, [string] $Script) {
    $file = [IO.Path]::GetTempFileName()
    [IO.File]::WriteAllText($file, $Script)
    $installer = New-Object -ComObject WindowsInstaller.Installer
    $database = Invoke-Com $installer 'OpenDatabase' 'InvokeMethod' @($Msi, 1 <# written by Commit #>)
    $record = Invoke-Com $installer 'CreateRecord' 'InvokeMethod' @(1)
    $null = Invoke-Com $record 'SetStream' 'InvokeMethod' @(1, $file)
    $view = Invoke-Com $database 'OpenView' 'InvokeMethod' @('UPDATE `Binary` SET `Data` = ? WHERE `Name` = ''RuntimeScript''')
    $null = Invoke-Com $view 'Execute' 'InvokeMethod' @($record)
    $null = Invoke-Com $view 'Close' 'InvokeMethod' $null
    $null = Invoke-Com $database 'Commit' 'InvokeMethod' $null
    Clear-Com $record $view $database $installer
    Remove-Item -LiteralPath $file
}
# Runs the MSI's script as its pages do, with some properties set before, and gives the properties `Read` afterwards.
# Nothing is installed: the package is only opened. It is opened as an installation would, not with the option to leave
# the computer's state alone: Windows Installer runs no script then.
function Invoke-MsiScript([string] $Msi, [hashtable] $Properties = @{}, [string[]] $Read) {
    $installer = New-Object -ComObject WindowsInstaller.Installer
    $null = Invoke-Com $installer 'UILevel' 'SetProperty' @(2 <# none #>)
    $session = Invoke-Com $installer 'OpenPackage' 'InvokeMethod' @($Msi, 0)
    foreach ($name in $Properties.Keys) { $null = Invoke-Com $session 'Property' 'SetProperty' @($name, $Properties[$name]) }
    $null = Invoke-Com $session 'DoAction' 'InvokeMethod' @('LookAgain')
    $found = @{}
    foreach ($name in $Read) { $found[$name] = Invoke-Com $session 'Property' 'GetProperty' @($name) }
    Clear-Com $session $installer
    [GC]::Collect(); [GC]::WaitForPendingFinalizers()
    $found
}
