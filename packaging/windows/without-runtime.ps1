# SPDX-License-Identifier: GPL-3.0-only
# What the installer does on a Windows without Microsoft's Visual C++ runtime, or with an older one (ADR 0034). GitHub's
# machines have the runtime, so it is taken away first; 0.3.1, which says nothing about it, then has to fail to start:
# that shows it is really gone. It comes back as a person would bring it: from the address in the installer, while the
# installer's page is open. If Microsoft offers less there than the installer asks for, this fails. It also goes away
# while the installer's last page is open, whole or its registration alone, and the installer has to notice before it
# changes anything. Or its registration alone is gone from the start.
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
. (Join-Path $PSScriptRoot 'msi.ps1')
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
# An update that is refused, here inside `Do`, changes nothing.
function Assert-Unchanged([string] $Folder, [scriptblock] $Do) {
    $before = @(Get-Copy $Folder)
    if ($before.Count -lt 4) { throw "too little to compare in $($Folder): $before" }
    & $Do
    $changed = Compare-Object $before @(Get-Copy $Folder)
    if ($changed) { throw "a refused update changed the copy: $($changed | Out-String)" }
    Write-Output "unchanged after a refused update: $Folder"
}
# `Words` are what the updater in Shellglow looks for, in the log it asks for.
function Assert-Refused([string[]] $Update, [string] $Folder, [string] $Words) {
    Assert-Unchanged $Folder { Invoke-Msi (@('/i', "`"$Next`"") + $Update) 1603 $Words '/le' }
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
# Only what says that Microsoft's package for this processor is there. The library stays, new enough.
function Remove-Mark {
    Rename-Item $mark "$Arch-away"
    if (-not (Test-Path -LiteralPath $library)) { throw 'the library went too' }
    Write-Host "renamed: $mark"
}
function Restore-Mark { if (Test-Path "$mark-away") { Rename-Item "$mark-away" $Arch } }
# One of several cases that don't need each other: they all run, and the end of this script says which failed.
$script:failed = @()
function Test-Case([string] $Name, [scriptblock] $Do) {
    Write-Output "case: $Name"
    try { & $Do } catch {
        Write-Output "FAILED: $($Name): $_"
        $script:failed += $Name
        # The installer was stopped in the middle: Windows Installer needs a moment to end it.
        Start-Sleep -Seconds 10
    } finally { Restore-Mark }
}

$os = Get-CimInstance Win32_OperatingSystem
Write-Output "$($os.Caption) $($os.Version), $env:PROCESSOR_ARCHITECTURE; vcruntime140.dll $((Get-Item -LiteralPath $library).VersionInfo.FileVersionRaw)"
# What the installer itself says it needs, and where it sends people.
$needed = Get-MsiProperty $msi 'SHELLGLOW_RUNTIME_NEEDED'
$address = Get-MsiProperty $msi 'RuntimeAddress'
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
# Nothing of this can be typed instead: there is no way to install anyway, and no other address or version in the log.
$typed = 'SHELLGLOW_RUNTIME_FILE=1', 'SHELLGLOW_RUNTIME_MARK=#1', 'SHELLGLOW_RUNTIME_NEEDED=14.0', 'SHELLGLOW_RUNTIME_ARCH=none', 'SHELLGLOW_RUNTIME_ANY=1',
    'SHELLGLOW_RUNTIME_VERSION=v98.76', 'SHELLGLOW_RUNTIME_LOOK=ready', 'SHELLGLOW_RUNTIME_FOUND=v98.76', 'RUNTIMEFOUND=v98.76', 'RUNTIMEADDRESS=https://example.invalid/',
    'RUNTIMESAID=01', 'RUNTIMEAGAIN=1', 'RUNTIMELATER=1', 'CCP_SUCCESS=1', 'RUNTIMELANGUAGE=de'
# As if the pages had run: Windows Installer then searches nothing itself, and opened by hand it shows no pages.
$believed = $typed + 'SHELLGLOW_RUNTIME_PAGES=[CLIENTPROCESSID]' + 'CLIENTPROCESSID=1' + 'SECONDSEQUENCE=1'
foreach ($scope in 'ALLUSERS=2', 'ALLUSERS=1') {
    Invoke-Msi (@('/i', "`"$msi`"", $scope) + $believed + '/qn') 1603 "$($refusal)none. Nothing was changed. Install it as an administrator from $address, then try again."
    foreach ($how in '/qn', '/passive') { Invoke-Msi (@('/i', "`"$msi`"", $scope) + $typed + $how) 1603 "$($refusal)none. Nothing was changed. Install it as an administrator from $address, then try again." }
}
Assert-NothingInstalled
Invoke-Msi @('/i', "`"$oldUser`"", '/qn')
Assert-Refused @('/passive', '/norestart') $userFolder "$($refusal)none."
Invoke-Msi @('/x', "`"$oldUser`"", '/qn')

# Somebody there: cancelled at the page; then an older runtime and the current one, each installed while it is open.
& $pages -Msi $msi -Until Runtime -Address $address -Log "$work\page-cancel.log"
& $pages -Msi $msi -Until Runtime -Address $address -Typed $typed -Log "$work\page-typed.log"
Assert-NothingInstalled
# The same installers with a script that stops when all it lacks is its answer. Nobody gets past the page, not even once the
# runtime is there: from the first page, or at "Check Again". Opened again, Windows Installer finds it without the script.
$script = [IO.File]::ReadAllText((Join-Path $PSScriptRoot 'runtime.js'))
$last = $script.LastIndexOf('Session.Property("SHELLGLOW_RUNTIME_LOOK")')
$broken, $brokenNext = foreach ($m in $msi, $Next) {
    $copy = Join-Path $work "broken-$(Split-Path $m -Leaf)"
    Copy-Item -LiteralPath $m $copy
    Set-ItemProperty -LiteralPath $copy IsReadOnly $false
    Set-MsiScript $copy $script.Insert($last, 'throw new Error("stopped"); ')
    $copy
}
# Typed as if the pages had run, with and without an answer of the script, which can't correct it here. The installer has
# to refuse by itself: Windows Installer would fail a little later too, with the same 1603, opened by hand.
$trusted = 'SECONDSEQUENCE=1', 'SHELLGLOW_RUNTIME_FILE=1', 'SHELLGLOW_RUNTIME_MARK=#1'
foreach ($scope in 'ALLUSERS=2', 'ALLUSERS=1') {
    foreach ($given in $trusted, $believed) {
        foreach ($how in '/qn', '/passive') { Invoke-Msi (@('/i', "`"$broken`"", $scope) + $given + $how) 1603 "$($refusal)none." }
        $log = "$work\refused-$($scope[-1])-$($given.Count).log"
        & $pages -Msi $broken -Until Refused -Typed ($given + $scope) -Log $log
        if (-not (Select-String -LiteralPath $log -SimpleMatch "$($refusal)none." -Quiet)) { throw "$log doesn't say why it refused" }
    }
}
Assert-NothingInstalled
& $pages -Msi $broken -Until Runtime -Blocked -Address $address -Log "$work\page-blocked.log"
& $pages -Msi $broken -Until Runtime -Blocked -Address $address -AtWelcome { Install-Package $current } -Log "$work\page-blocked-later.log"
Assert-NothingInstalled
& $pages -Msi $broken -Until Done -Log "$work\page-without-script.log"
Get-Process shellglow -ErrorAction SilentlyContinue | Stop-Process -Force
Assert-Start $userFolder 'starts'
Invoke-Msi @('/x', "`"$broken`"", '/qn')
Remove-Runtime
# It comes while the first page is open: no page about it.
& $pages -Msi $msi -Until Ready -AtWelcome { Install-Package $current } -Log "$work\page-welcome.log"
Remove-Runtime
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
Invoke-Msi (@('/i', "`"$msi`"") + $believed + '/qn') 1603 "$($refusal)none."
Assert-NothingInstalled
foreach ($copy in @{ Msi = $oldUser; Update = @('/passive', '/norestart'); Folder = $userFolder }, @{ Msi = $oldMachine; Update = @('ALLUSERS=1', '/qn'); Folder = $machineFolder }) {
    Invoke-Msi @('/i', "`"$($copy.Msi)`"", '/qn')
    Assert-Refused $copy.Update $copy.Folder "$($refusal)v14."
    Assert-Start $copy.Folder 'starts'
    Invoke-Msi @('/fa', "`"$($copy.Msi)`"", '/qn')
    Invoke-Msi @('/x', "`"$($copy.Msi)`"", '/qn')
}
Assert-NothingInstalled

# The runtime goes while the last page is open: for a new copy and for an update, in either scope. Once it came while the
# installer was open too. What the installer found before doesn't count then.
Remove-Runtime
& $pages -Msi $msi -Runtime { Install-Package $current } -AtReady { Remove-Runtime } -Log "$work\ready-user.log"
Assert-NothingInstalled
Install-Package $current
& $pages -Msi $msi -Scope machine -AtReady { Remove-Runtime } -Log "$work\ready-machine.log"
Assert-NothingInstalled
Install-Package $current
& $pages -Msi $msi -AtReady { Remove-Mark } -Log "$work\ready-mark.log"
Restore-Mark
# The registration alone is missing before the installer is opened, as where only another processor's runtime is there.
Test-Case 'not registered from the start' { Remove-Mark; & $pages -Msi $msi -Until Runtime -Address $address -Log "$work\page-mark.log" }
Assert-NothingInstalled
# Where the script never answers, Windows Installer's own search waits until Install is pressed. It needs both the library
# and its registration then, whatever was there when the pages opened. Without them the page about the runtime comes, and
# nobody gets past it: the library alone, known since the pages opened, doesn't count any more, and that search doesn't
# look twice.
foreach ($scope in 'user', 'machine') {
    Test-Case "script fails, not registered from the start, $scope" { Remove-Mark; & $pages -Msi $broken -Blocked -Scope $scope -Until RuntimeLate -Address $address -Log "$work\late-mark-$scope.log" }
    Test-Case "script fails, registration gone at the last page, $scope" { & $pages -Msi $broken -Blocked -Scope $scope -Until RuntimeLate -Address $address -AtReady { Remove-Mark } -Log "$work\ready-blocked-mark-$scope.log" }
    Test-Case "script fails, runtime gone at the last page, $scope" { & $pages -Msi $broken -Blocked -Scope $scope -Until RuntimeLate -Address $address -AtReady { Remove-Runtime } -Log "$work\ready-blocked-$scope.log" }
    Assert-NothingInstalled
    Install-Package $current
}
Test-Case 'script fails, an older runtime at the last page' { & $pages -Msi $broken -Blocked -Until RuntimeLate -Address $address -AtReady { Remove-Runtime; Install-Package $older } -Log "$work\ready-blocked-older.log" }
Assert-NothingInstalled
Install-Package $current
# It is registered while that page is open: not even then does anybody get past it, but the installer opened again installs.
Test-Case 'script fails, registered while the late page is open, then opened again' {
    Remove-Mark
    & $pages -Msi $broken -Blocked -Until RuntimeLate -Address $address -Runtime { Restore-Mark } -Log "$work\late-mark-back.log"
    Assert-NothingInstalled
    & $pages -Msi $broken -Blocked -Until Done -Log "$work\late-mark-again.log"
    Get-Process shellglow -ErrorAction SilentlyContinue | Stop-Process -Force
    Assert-Start $userFolder 'starts'
    Invoke-Msi @('/x', "`"$broken`"", '/qn')
}
Assert-NothingInstalled
foreach ($copy in @{ Msi = $oldUser; Scope = 'user'; Folder = $userFolder }, @{ Msi = $oldMachine; Scope = 'machine'; Folder = $machineFolder }) {
    Install-Package $current
    Invoke-Msi @('/i', "`"$($copy.Msi)`"", '/qn')
    Assert-Unchanged $copy.Folder { & $pages -Msi $Next -Locked $copy.Scope -AtReady { Remove-Runtime } -Log "$work\ready-update-$($copy.Scope).log" }
    Install-Package $current
    # Where scripts are blocked the pages don't know which copies are there: the scope is chosen by hand. Who chooses the
    # other one is told which to choose, by the name it has on the scope page.
    $other, $choose = if ($copy.Scope -eq 'machine') { 'user', 'Install for everyone' } else { 'machine', 'Install just for me' }
    Test-Case "update, script fails, the other scope chosen, $($copy.Scope)" { Assert-Unchanged $copy.Folder { & $pages -Msi $brokenNext -Blocked -Scope $other -Refusal "open this installer again and choose $choose." -Log "$work\update-blocked-beside-$($copy.Scope).log" } }
    Test-Case "update, script fails, not registered from the start, $($copy.Scope)" { Remove-Mark; Assert-Unchanged $copy.Folder { & $pages -Msi $brokenNext -Blocked -Scope $copy.Scope -Until RuntimeLate -Address $address -Log "$work\late-update-mark-$($copy.Scope).log" } }
    Test-Case "update, script fails, registration gone at the last page, $($copy.Scope)" { Assert-Unchanged $copy.Folder { & $pages -Msi $brokenNext -Blocked -Scope $copy.Scope -Until RuntimeLate -Address $address -AtReady { Remove-Mark } -Log "$work\ready-update-blocked-mark-$($copy.Scope).log" } }
    Test-Case "update, script fails, runtime gone at the last page, $($copy.Scope)" { Assert-Unchanged $copy.Folder { & $pages -Msi $brokenNext -Blocked -Scope $copy.Scope -Until RuntimeLate -Address $address -AtReady { Remove-Runtime } -Log "$work\ready-update-blocked-$($copy.Scope).log" } }
    Install-Package $current
    Assert-Start $copy.Folder 'starts'
    Invoke-Msi @('/x', "`"$($copy.Msi)`"", '/qn')
}
Assert-NothingInstalled
if ($script:failed) { throw "$($script:failed.Count) cases failed: $($script:failed -join '; ')" }
Write-Output "without Microsoft's runtime the $Arch installer says so, waits for it, and goes on once it is there"
