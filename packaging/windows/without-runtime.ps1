# SPDX-License-Identifier: GPL-3.0-only
# What the installer does on a Windows without Microsoft's Visual C++ runtime, or with an older one (ADR 0034). GitHub's
# machines have the runtime, so it is taken away first; 0.3.1, which says nothing about it, then has to fail to start:
# that shows it is really gone. It comes back as a person would bring it: from the address in the installer, while the
# installer's page is open. If Microsoft offers less there than the installer asks for, this fails.
# Only for a machine that is thrown away; it refuses to run on any other than GitHub's own.
param(
    [Parameter(Mandatory)] [string] $Version,
    [Parameter(Mandatory)] [ValidateSet('x64', 'arm64')] [string] $Arch,
    [string] $Dist = (Join-Path $PSScriptRoot '..\..\dist'),
    # Shellglow-0.3.1-windows-<arch>.zip, Shellglow-0.3.1-<arch>-user.msi and Shellglow-0.3.1-<arch>.msi, as published.
    [Parameter(Mandatory)] [string] $Old,
    # This installer built with a later version, as for check.ps1: Cargo.toml may still say 0.3.1.
    [Parameter(Mandatory)] [string] $Next
)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') { throw 'this removes a part of Windows programs need: only for a machine GitHub throws away' }
$work = Join-Path $env:RUNNER_TEMP 'without-runtime'
New-Item -ItemType Directory $work | Out-Null
$msi = (Resolve-Path (Join-Path $Dist "Shellglow-$Version-$Arch.msi")).Path
$Next = (Resolve-Path $Next).Path
$oldUser = (Resolve-Path (Join-Path $Old "Shellglow-0.3.1-$Arch-user.msi")).Path
$oldMachine = (Resolve-Path (Join-Path $Old "Shellglow-0.3.1-$Arch.msi")).Path
$pages = Join-Path $PSScriptRoot 'pages.ps1'
$userFolder = Join-Path $env:LOCALAPPDATA 'Programs\Shellglow'
$machineFolder = Join-Path $env:ProgramFiles 'Shellglow'
$library = Join-Path $env:SystemRoot 'System32\vcruntime140.dll'
$mark = "HKLM:\SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\$Arch"
# Shellglow's own files alone: Windows also looks in the current folder and in PATH, where Git and Python keep copies.
$plain = "$env:SystemRoot\System32;$env:SystemRoot"

# How a program ended: 'starts' with the exit code it is expected to give, or why it didn't.
function Get-Start([string] $Exe, [string] $Arguments, [int] $Expect = 0) {
    $s = New-Object Diagnostics.ProcessStartInfo $Exe, $Arguments
    $s.UseShellExecute = $false; $s.CreateNoWindow = $true
    $s.RedirectStandardInput = $s.RedirectStandardOutput = $s.RedirectStandardError = $true
    $s.WorkingDirectory = $env:SystemRoot
    $s.EnvironmentVariables['PATH'] = $plain
    $p = [Diagnostics.Process]::Start($s)
    $p.StandardInput.Close(); $null = $p.StandardOutput.ReadToEndAsync(), $p.StandardError.ReadToEndAsync()
    if (-not $p.WaitForExit(60000)) { $p.Kill(); $null = $p.WaitForExit(10000); return "didn't end within a minute" }
    # 0xC0000135: Windows found no file for a library the program names.
    if ($p.ExitCode -eq -1073741515) { return 'a library is missing' }
    if ($p.ExitCode -ne $Expect) { return 'ended with 0x{0:X8}' -f $p.ExitCode }
    'starts'
}
# The programs in `Folder` all end as `Expected` says. 0.3.1 had no program for scripts in its installer.
function Assert-Start([string] $Folder, [string] $Expected) {
    foreach ($p in @{ Name = 'shellglow.exe'; Arguments = '--version'; End = 0 }, @{ Name = 'shellglow-mcp.exe'; Arguments = '--version'; End = 0 }, @{ Name = 'shellglow-script-worker.exe'; Arguments = ''; End = 2 }) {
        $exe = Join-Path $Folder $p.Name
        if (-not (Test-Path -LiteralPath $exe)) { if ($p.Name -eq 'shellglow-script-worker.exe') { continue } else { throw "not there: $exe" } }
        $was = Get-Start $exe $p.Arguments $p.End
        if ($was -ne $Expected) { throw "$($exe): $was, not: $Expected" }
    }
    Write-Output "$($Expected): the programs in $Folder"
}
# Runs msiexec, which has to end with `Expect`, and to have written `Words` in its log.
$script:run = 0
function Invoke-Msi([string[]] $Arguments, [int] $Expect = 0, [string] $Words = '', [string] $Log = '/l*v') {
    $script:run++
    $file = Join-Path $work ('{0:d2}.log' -f $script:run)
    $p = Start-Process msiexec.exe -ArgumentList ($Arguments + @($Log, "`"$file`"")) -PassThru
    $null = $p.Handle # Without it the exit code can be lost.
    # A silent install waits for nobody.
    if (-not $p.WaitForExit(300000)) { $p.Kill(); throw "msiexec $Arguments didn't end" }
    if ($p.ExitCode -ne $Expect) { throw "msiexec $Arguments ended with $($p.ExitCode), not $Expect; see $file" }
    if ($Words -and -not (Select-String -LiteralPath $file -SimpleMatch $Words -Quiet)) { throw "$file doesn't say '$Words'" }
    Write-Output "msiexec $($Arguments): $Expect"
}
function Assert-NothingInstalled {
    foreach ($f in $userFolder, $machineFolder) { if (Test-Path -LiteralPath $f) { throw "something was installed in $f" } }
}
# What an installed copy is: its files, its shortcuts, and what Windows lists.
function Get-Copy([string] $Folder) {
    $menus = [Environment]::GetFolderPath('Programs'), [Environment]::GetFolderPath('CommonPrograms')
    @(Get-ChildItem -LiteralPath $Folder -Recurse -File) + @(Get-ChildItem -LiteralPath $menus -Recurse -File -Filter 'Shellglow*') |
        ForEach-Object { "$($_.FullName) $((Get-FileHash -LiteralPath $_.FullName).Hash)" }
    Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*', 'HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*' -ErrorAction SilentlyContinue |
        Where-Object DisplayName -eq 'Shellglow' | ForEach-Object { "$($_.PSChildName) $($_.DisplayVersion)" }
}
# An update that is refused changes nothing. `Words` are what the updater in Shellglow looks for, in the log it asks for.
function Assert-Refused([string[]] $Update, [string] $Folder, [string] $Words) {
    $before = @(Get-Copy $Folder)
    if ($before.Count -lt 4) { throw "too little to compare in $($Folder): $before" }
    Invoke-Msi (@('/i', "`"$Next`"") + $Update) 1603 $Words '/le'
    $changed = Compare-Object $before @(Get-Copy $Folder)
    if ($changed) { throw "a refused update changed the copy: $($changed | Out-String)" }
    Write-Output "unchanged after a refused update: $Folder"
}
# What the installer itself says it needs, and where it sends people.
function Get-MsiProperty([string] $Name) {
    $installer = New-Object -ComObject WindowsInstaller.Installer
    $call = { param($object, $method, $kind, $arguments) $object.GetType().InvokeMember($method, $kind, $null, $object, $arguments) }
    $database = & $call $installer 'OpenDatabase' 'InvokeMethod' @($msi, 0)
    $view = & $call $database 'OpenView' 'InvokeMethod' @(, "SELECT ``Value`` FROM ``Property`` WHERE ``Property`` = '$Name'")
    $null = & $call $view 'Execute' 'InvokeMethod' $null
    $record = & $call $view 'Fetch' 'InvokeMethod' $null
    if (-not $record) { throw "$msi has no $Name" }
    & $call $record 'StringData' 'GetProperty' @(, 1)
    $record, $view, $database, $installer | ForEach-Object { $null = [Runtime.InteropServices.Marshal]::ReleaseComObject($_) }
}
# Fetches one of Microsoft's packages and makes sure it is theirs.
function Get-Package([string] $Address, [string] $Name) {
    $file = Join-Path $work $Name
    & curl.exe --silent --show-error --fail --location --proto '=https' --proto-redir '=https' --retry 3 --output $file $Address
    if ($LASTEXITCODE -ne 0) { throw "$Address couldn't be fetched" }
    $signature = Get-AuthenticodeSignature -LiteralPath $file
    if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch '(^|, )O=Microsoft Corporation(,|$)') { throw "$Address gave a file that isn't signed by Microsoft: $($signature.Status)" }
    Write-Host "$($Address): $((Get-Item -LiteralPath $file).VersionInfo.FileVersion)"
    $file
}
function Install-Package([string] $File) {
    $p = Start-Process -FilePath $File -ArgumentList '/install', '/quiet', '/norestart' -PassThru -Wait
    # 1618 would mean that the open page of Shellglow's installer keeps others waiting. 3010: Windows wants a restart.
    if ($p.ExitCode -notin 0, 3010) { throw "$File ended with $($p.ExitCode)" }
    Write-Host "installed: $File; System32 has $((Get-Item -LiteralPath $library).VersionInfo.FileVersionRaw)"
}
# As Windows Settings would remove it: Microsoft's setup, or a newer one would keep an older one out. Then its packages
# in Windows Installer, by their UpgradeCodes, which stay when Visual Studio put them there. What is left is moved away.
function Remove-Runtime {
    Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*', 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*' -ErrorAction SilentlyContinue |
        Where-Object { $_.DisplayName -match '^Microsoft Visual C\+\+ .*Redistributable \((x64|arm64)\)' -and $_.BundleCachePath } | ForEach-Object {
            $p = Start-Process -FilePath $_.BundleCachePath -ArgumentList '/uninstall', '/quiet', '/norestart' -PassThru -Wait
            Write-Output "removed: $($_.DisplayName): $($p.ExitCode)"
        }
    $installer = New-Object -ComObject WindowsInstaller.Installer
    foreach ($code in '{36F68A90-239C-34DF-B58C-64B30153CE35}', '{DC9BAE42-810B-423A-9E25-E4073F1C7B00}') {
        foreach ($product in @($installer.RelatedProducts($code))) {
            $p = Start-Process msiexec.exe -ArgumentList '/x', $product, 'IGNOREDEPENDENCIES=ALL', '/qn', '/norestart' -PassThru -Wait
            Write-Output "removed Microsoft's $($product): $($p.ExitCode)"
        }
    }
    if (Test-Path -LiteralPath $library) {
        # On the same disk a file in use can be moved too.
        Move-Item -LiteralPath $library -Destination "$library.$([guid]::NewGuid()).away"
        Write-Output 'moved away: vcruntime140.dll'
    }
    if (Test-Path $mark) { Remove-Item $mark -Recurse; Write-Output "removed: $mark" }
}

$os = Get-CimInstance Win32_OperatingSystem
Write-Output "$($os.Caption) $($os.Version), $env:PROCESSOR_ARCHITECTURE; vcruntime140.dll $((Get-Item -LiteralPath $library).VersionInfo.FileVersionRaw)"
$needed = Get-MsiProperty 'SHELLGLOW_RUNTIME_NEEDED'
$address = Get-MsiProperty 'RUNTIMEADDRESS'
if ($address -ne "https://aka.ms/vc14/vc_redist.$Arch.exe") { throw "the installer sends people to $address" }
$current = Get-Package $address 'current.exe'
# The last one of Visual Studio 2022, which Microsoft keeps at an address of its own: too old for these programs.
$older = Get-Package "https://aka.ms/vs/17/release/vc_redist.$Arch.exe" 'older.exe'
$name = if ($Arch -eq 'arm64') { 'ARM64' } else { 'x64' }
$refusal = "Shellglow needs the Microsoft Visual C++ v14 Redistributable ($name) $needed or later. Found: "
Expand-Archive -LiteralPath (Join-Path $Old "Shellglow-0.3.1-windows-$Arch.zip") -DestinationPath "$work\old"
Expand-Archive -LiteralPath (Join-Path $Dist "Shellglow-$Version-windows-$Arch.zip") -DestinationPath "$work\new"
Assert-Start "$work\old\Shellglow" 'starts'

Remove-Runtime
Assert-Start "$work\old\Shellglow" 'a library is missing'
Assert-Start "$work\new\Shellglow" 'a library is missing'
# The zip can only say so in words.
if (-not (Select-String -Path "$work\new\Shellglow\If Shellglow doesn't start.txt" -SimpleMatch $address -Quiet)) { throw "the zip doesn't say where the runtime is" }

# Nobody there: it stops, says why in the log, and leaves nothing.
Invoke-Msi @('/i', "`"$msi`"", 'ALLUSERS=2', 'MSIINSTALLPERUSER=1', '/qn') 1603 "$($refusal)none. Nothing was changed. Install it as an administrator from $address"
Invoke-Msi @('/i', "`"$msi`"", '/passive', '/norestart') 1603 "$($refusal)none."
Invoke-Msi @('/i', "`"$msi`"", 'ALLUSERS=1', '/qn') 1603 "$($refusal)none."
# What the installer looks for can't be typed instead: there is no way to install anyway.
$typed = 'SHELLGLOW_RUNTIME_FILE=1', 'SHELLGLOW_RUNTIME_MARK=#1', 'SHELLGLOW_RUNTIME_NEEDED=14.0'
foreach ($how in '/qn', '/passive') { Invoke-Msi (@('/i', "`"$msi`"") + $typed + $how) 1603 "$($refusal)none." }
Assert-NothingInstalled
Invoke-Msi @('/i', "`"$oldUser`"", '/qn')
Assert-Refused @('/passive', '/norestart') $userFolder "$($refusal)none."
Invoke-Msi @('/x', "`"$oldUser`"", '/qn')

# Somebody there: cancelled at the page; then an older runtime and the current one, each installed while it is open.
& $pages -Msi $msi -Until Runtime -Log "$work\page-cancel.log"
Assert-NothingInstalled
& $pages -Msi $msi -Runtime { Install-Package $older }, { Install-Package $current } -Until Done -Log "$work\page.log"
$found = (Get-Item -LiteralPath $library).VersionInfo.FileVersionRaw
if ($found -lt [version]"$needed.0.0") { throw "Microsoft offers $found, less than the $needed the programs were built with" }
Get-Process shellglow -ErrorAction SilentlyContinue | Stop-Process -Force
Assert-Start $userFolder 'starts'
# The runtime goes: repair and removal never look at it.
Remove-Runtime
Invoke-Msi @('/fa', "`"$msi`"", '/qn')
Invoke-Msi @('/x', "`"$msi`"", '/qn')
Assert-NothingInstalled

# An older runtime isn't enough either, for a new copy or an update, in either scope. The copy that is there stays as it
# was, starts, and can be repaired and removed.
Install-Package $older
Invoke-Msi @('/i', "`"$msi`"", '/qn') 1603 "$($refusal)v14."
Invoke-Msi (@('/i', "`"$msi`"") + $typed + '/qn') 1603 "$($refusal)v14."
Assert-NothingInstalled
foreach ($copy in @{ Msi = $oldUser; Update = @('/passive', '/norestart'); Folder = $userFolder }, @{ Msi = $oldMachine; Update = @('ALLUSERS=1', '/qn'); Folder = $machineFolder }) {
    Invoke-Msi @('/i', "`"$($copy.Msi)`"", '/qn')
    Assert-Refused $copy.Update $copy.Folder "$($refusal)v14."
    Assert-Start $copy.Folder 'starts'
    Invoke-Msi @('/fa', "`"$($copy.Msi)`"", '/qn')
    Invoke-Msi @('/x', "`"$($copy.Msi)`"", '/qn')
}
Assert-NothingInstalled
Install-Package $current
Write-Output "without Microsoft's runtime the $Arch installer says so, waits for it, and goes on once it is there"
