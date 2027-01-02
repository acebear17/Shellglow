# SPDX-License-Identifier: GPL-3.0-only
# Release CI check of the installer for one architecture (ADR 0034), which installs for one person or for
# everyone. It installs, starts, upgrades, repairs and removes Shellglow in every way the release supports, and checks
# where each copy lands:
#   - silent installs of each scope, with the properties in docs/install/windows.md and ADR 0034, and with none
#     (what Shellglow 0.3.1 and older run to update themselves);
#   - the pages a person sees (pages.ps1): choosing a scope, going back and forth, a scope that is already installed,
#     repair and removal from the MSI;
#   - an ordinary account (no administrator) and the SYSTEM account (Intune, Configuration Manager, Group Policy);
#   - upgrades from the two installers of 0.3.1 (-Legacy) and to a later build (-Next); downgrades are refused;
#   - an install that would make a second copy in the other scope is refused, and changes nothing.
# Runs on a throwaway CI machine: it installs and removes Shellglow, and adds and removes a local account.
param(
    [Parameter(Mandatory)] [string] $Version,
    [ValidateSet('x64', 'arm64')] [string] $Arch = 'x64',
    [string] $Dist = (Join-Path $PSScriptRoot '..\..\dist'),
    # The two MSIs of 0.3.1, the last release with an installer for each scope: Shellglow-0.3.1-<arch>.msi and
    # Shellglow-0.3.1-<arch>-user.msi, as published.
    [Parameter(Mandatory)] [string] $Legacy,
    # This installer built with a later version (build.ps1 -Version), to upgrade to and downgrade from.
    [Parameter(Mandatory)] [string] $Next
)
$ErrorActionPreference = 'Stop'
$msi = (Resolve-Path (Join-Path $Dist "Shellglow-$Version-$Arch.msi")).Path
$Next = (Resolve-Path $Next).Path
$legacyUser = (Resolve-Path (Join-Path $Legacy "Shellglow-0.3.1-$Arch-user.msi")).Path
$legacyMachine = (Resolve-Path (Join-Path $Legacy "Shellglow-0.3.1-$Arch.msi")).Path
$logs = $env:RUNNER_TEMP
. (Join-Path $PSScriptRoot 'imports.ps1')
$userFolder = Join-Path $env:LOCALAPPDATA 'Programs\Shellglow'
$machineFolder = Join-Path $env:ProgramFiles 'Shellglow'
$userMenu = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Shellglow.lnk'
$machineMenu = Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs\Shellglow.lnk'
$recommended = 'HKLM:\SOFTWARE\Policies\Shellglow\Recommended'

# Runs msiexec and gives its exit code, which must be one of `Expect`. Each run leaves its log in RUNNER_TEMP.
$script:run = 0
function Invoke-Msi([string[]] $Arguments, [int[]] $Expect = @(0), [string] $Name = 'msi') {
    $script:run++
    $log = Join-Path $logs ("{0:d2}-$Name.log" -f $script:run)
    $p = Start-Process msiexec.exe -ArgumentList ($Arguments + @('/l*v', "`"$log`"")) -Wait -PassThru
    if ($p.ExitCode -notin $Expect) { throw "msiexec $($Arguments -join ' ') ended with $($p.ExitCode), not $($Expect -join ' or ')" }
    Write-Output "msiexec $($Arguments -join ' '): $($p.ExitCode)"
    $script:lastLog = $log
}
# The last log has these words: the refusal that was meant, not another failure.
function Assert-Logged([string] $Words) {
    if (-not (Select-String -LiteralPath $script:lastLog -SimpleMatch $Words -Quiet)) { throw "$script:lastLog doesn't say '$Words'" }
}

# The Shellglow products Windows Installer lists in Settings, Apps, for this account ("user") and for everyone
# ("machine"). A product installed for one account has no Uninstall key: Windows Installer keeps both kinds here.
function Get-Entries([string] $Scope) {
    $sid = if ($Scope -eq 'user') { [Security.Principal.WindowsIdentity]::GetCurrent().User.Value } else { 'S-1-5-18' }
    @(Get-ChildItem "HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Installer\UserData\$sid\Products" -ErrorAction SilentlyContinue |
        ForEach-Object { Get-ItemProperty -Path (Join-Path $_.PSPath 'InstallProperties') -ErrorAction SilentlyContinue } |
        Where-Object DisplayName -eq 'Shellglow')
}

# Starts a program without input and gives what it wrote. It has to end by itself, with `Expect`. A windowed program's
# output is only seen when redirected.
function Invoke-Program([string] $Exe, [string[]] $Arguments = @(), [int] $Expect = 0, [int] $Seconds = 30) {
    $in = Join-Path $logs 'nothing.txt'
    $file = Join-Path $logs 'output.txt'
    [IO.File]::WriteAllText($in, '')
    $more = if ($Arguments) { @{ ArgumentList = $Arguments } } else { @{} }
    $p = Start-Process -FilePath $Exe @more -RedirectStandardInput $in -RedirectStandardOutput $file -PassThru -NoNewWindow
    $null = $p.Handle # Without it the exit code can be lost.
    if (-not $p.WaitForExit($Seconds * 1000)) {
        $p.Kill()
        $null = $p.WaitForExit(10000) # Until then it holds the two files.
        throw "$Exe $Arguments did not end within $Seconds seconds"
    }
    # 0xC0000135: Windows found no file for a library the program names.
    if ($p.ExitCode -eq -1073741515) { throw "$Exe did not start: a library it needs isn't on this computer" }
    if ($p.ExitCode -ne $Expect) { throw "$Exe $Arguments ended with $($p.ExitCode), not $Expect" }
    Get-Content -Raw -LiteralPath $file
}

# The three programs beside each other need only what Windows brings or the installer looks for, and start.
function Test-Starts([string] $Exe) {
    $folder = Split-Path -Parent $Exe
    $bridge = Join-Path $folder 'shellglow-mcp.exe'
    # Scripts run in the worker, which Shellglow looks for beside itself.
    $worker = Join-Path $folder 'shellglow-script-worker.exe'
    foreach ($program in $Exe, $bridge, $worker) {
        if (-not (Test-Path -LiteralPath $program)) { throw "not installed: $program" }
        # This machine has more than a new Windows: that the programs start here doesn't show what they need.
        Assert-Libraries $program $Arch
        # The same check without the runtime on its list has to find it: what it says is worth something.
        if ('vcruntime140.dll' -notin (Get-OtherLibraries $program $Arch -Runtime @())) { throw "${program}: Microsoft's runtime wasn't seen among its libraries" }
    }
    foreach ($program in $Exe, $bridge) {
        $out = Invoke-Program $program '--version'
        if ("$out" -notmatch [regex]::Escape(($Version -split '-')[0])) { throw "$program --version said '$out'" }
    }
    # Without a script to run it ends with 2 (shellglow_script::worker).
    $null = Invoke-Program $worker -Expect 2
    # --version exits before loading the window system. Render a real window too, with made-up
    # screenshot data, so packaging problems fail the release.
    $picture = Join-Path $logs ("shellglow-installed-" + [guid]::NewGuid() + '.png')
    $p = Start-Process -FilePath $Exe -ArgumentList @('--screenshot', "`"$picture`"") -PassThru -WindowStyle Hidden
    if (-not $p.WaitForExit(30000)) {
        $p.Kill()
        throw "$Exe did not render within 30 seconds"
    }
    if ($p.ExitCode -ne 0 -or -not (Test-Path -LiteralPath $picture) -or (Get-Item -LiteralPath $picture).Length -lt 100) {
        throw "$Exe could not render its installed window"
    }
    Remove-Item -LiteralPath $picture
}

# What is installed is exactly one copy of `Scope` ("user", "machine" or "none"), of `Version` when given: its
# files, the policy templates where Group Policy expects them, its Start menu shortcut, its mark in the registry and
# one entry in Add or Remove Programs; and nothing of the other scope. `-Legacy`: put there by one of 0.3.1's
# installers, which had no script worker (and the one for everyone no mark), so only the program, its shortcut and
# its entry are looked for.
function Assert-Installed([string] $Scope, [string] $Version, [switch] $Legacy) {
    $places = @{
        user = @{ Folder = $userFolder; Menu = $userMenu; Mark = 'HKCU:\Software\Shellglow\Installed' }
        machine = @{ Folder = $machineFolder; Menu = $machineMenu; Mark = 'HKLM:\SOFTWARE\Shellglow\Installed' }
    }
    foreach ($s in 'user', 'machine') {
        $p = $places[$s]
        $entries = Get-Entries $s
        if ($s -eq $Scope) {
            $files = if ($Legacy) { @('shellglow.exe') } else { @('shellglow.exe', 'shellglow-mcp.exe', 'shellglow-script-worker.exe', 'LICENSE', 'fonts\OFL-JetBrainsMono.txt', 'fonts\OFL-CascadiaMono.txt', 'fonts\OFL-FiraCode.txt', 'fonts\LICENSE-Hack.txt', 'fonts\OFL-SourceCodePro.txt', 'policy\shellglow.admx', 'policy\en-US\shellglow.adml') }
            foreach ($file in $files) {
                if (-not (Test-Path -LiteralPath (Join-Path $p.Folder $file))) { throw "$Scope copy: not installed: $file in $($p.Folder)" }
            }
            if (-not (Test-Path -LiteralPath $p.Menu)) { throw "$Scope copy: no Start menu shortcut at $($p.Menu)" }
            if (-not $Legacy -and (Get-ItemProperty -Path $p.Mark -ErrorAction SilentlyContinue).App -ne 1) { throw "$Scope copy: no mark at $($p.Mark)" }
            if ($entries.Count -ne 1) { throw "$Scope copy: $($entries.Count) entries in Add or Remove Programs: $($entries.DisplayVersion -join ', ')" }
            # Windows Installer keeps the numbers alone: 1.2.0-rc.1 is installed as 1.2.0 (build.ps1).
            $numbers = ($Version -split '-')[0]
            if ($Version -and $entries[0].DisplayVersion -ne $numbers) { throw "$Scope copy: version $($entries[0].DisplayVersion), not $numbers" }
        } else {
            if (Test-Path -LiteralPath $p.Folder) { throw "a $s copy is there too: $($p.Folder)" }
            if (Test-Path -LiteralPath $p.Menu) { throw "a $s shortcut is there too: $($p.Menu)" }
            if ($null -ne (Get-ItemProperty -Path $p.Mark -ErrorAction SilentlyContinue).App) { throw "a $s mark is there too: $($p.Mark)" }
            if ($entries.Count -ne 0) { throw "$s entries in Add or Remove Programs too: $($entries.DisplayVersion -join ', ')" }
        }
    }
    Write-Output "installed: $Scope $Version"
}

# Runs msiexec as another account and gives its exit code: SYSTEM through the task scheduler, as deployment tools
# do; an ordinary account with its password, its profile loaded.
function Invoke-MsiAs([string] $Account, [pscredential] $Credential, [string[]] $Arguments) {
    if ($Account -eq 'SYSTEM') {
        $name = 'shellglow-check-' + [guid]::NewGuid()
        $action = New-ScheduledTaskAction -Execute "$env:SystemRoot\System32\msiexec.exe" -Argument ($Arguments -join ' ')
        Register-ScheduledTask -TaskName $name -Action $action -User 'NT AUTHORITY\SYSTEM' -RunLevel Highest | Out-Null
        try {
            Start-ScheduledTask -TaskName $name
            $end = (Get-Date).AddMinutes(5)
            do {
                Start-Sleep -Seconds 2
                $info = Get-ScheduledTaskInfo -TaskName $name
                $state = (Get-ScheduledTask -TaskName $name).State
                if ((Get-Date) -gt $end) { throw "msiexec as SYSTEM did not end: $state" }
            } while ($state -eq 'Running' -or $info.LastTaskResult -in 267009, 267011)
            return $info.LastTaskResult
        } finally {
            Unregister-ScheduledTask -TaskName $name -Confirm:$false
        }
    }
    $p = Start-Process msiexec.exe -ArgumentList $Arguments -Credential $Credential -LoadUserProfile -Wait -PassThru -WorkingDirectory $env:SystemRoot
    return $p.ExitCode
}

# Made-up data where Shellglow keeps it (%APPDATA%\Shellglow): an install, upgrade or removal must leave it alone.
$data = Join-Path $env:APPDATA 'Shellglow'
New-Item -ItemType Directory -Force $data | Out-Null
$keep = Join-Path $data 'check-keep.txt'
Set-Content -LiteralPath $keep -Value 'made up by check.ps1'
function Assert-DataKept { if ((Get-Content -Raw -LiteralPath $keep).Trim() -ne 'made up by check.ps1') { throw "$keep changed" } }

# ---- The package -------------------------------------------------------------------------------------------------
# For one person by default (ALLUSERS=2, MSIINSTALLPERUSER=1), and a dual-purpose package can't say it never needs an
# administrator: the "no elevation" flag (bit 8 of Word Count) stays clear, and Windows asks only for everyone.
$installer = New-Object -ComObject WindowsInstaller.Installer
$summary = $installer.GetType().InvokeMember('SummaryInformation', 'GetProperty', $null, $installer, @($msi, 0))
$words = $summary.GetType().InvokeMember('Property', 'GetProperty', $null, $summary, @(15))
if (($words -band 8) -ne 0) { throw "the package says it never needs an administrator (Word Count $words)" }
Assert-Installed 'none'

# ---- Silent installs ---------------------------------------------------------------------------------------------
# For one person, as written down: the policy properties are ignored, since an ordinary account can't write policies.
Invoke-Msi @('/i', "`"$msi`"", 'ALLUSERS=2', 'MSIINSTALLPERUSER=1', 'SHELLGLOW_UPDATES_CHECK=0', '/qn', '/norestart') -Name user
Assert-Installed 'user' $Version
Test-Starts (Join-Path $userFolder 'shellglow.exe')
if (Test-Path $recommended) { throw "a per-user install wrote $recommended" }
if (Test-Path 'HKCU:\Software\Policies\Shellglow') { throw 'a per-user install wrote HKCU\Software\Policies\Shellglow' }
# Repair, of the same version.
Invoke-Msi @('/fa', "`"$msi`"", '/qn') -Name user-repair
Assert-Installed 'user' $Version
Invoke-Msi @('/x', "`"$msi`"", '/qn') -Name user-remove
Assert-Installed 'none'
Assert-DataKept

# With no property at all, exactly as Shellglow 0.3.1 and older start an update (update::installer): for one person.
Invoke-Msi @('/i', "`"$msi`"", '/passive', '/norestart') -Name default
Assert-Installed 'user' $Version
Invoke-Msi @('/x', "`"$msi`"", '/qn') -Name default-remove
Assert-Installed 'none'

# For everyone, both ways written down, with the three policy properties as recommended values.
foreach ($scope in @(@('ALLUSERS=1'), @('ALLUSERS=2', 'MSIINSTALLPERUSER=""'))) {
    Invoke-Msi (@('/i', "`"$msi`"") + $scope + @('/qn', '/norestart', 'SHELLGLOW_UPDATES_CHECK=0', 'SHELLGLOW_AI_ACCESS=1', 'SHELLGLOW_LANGUAGE=pt-PT')) -Name machine
    Assert-Installed 'machine' $Version
    $got = Get-ItemProperty -Path $recommended
    if ($got.'updates.check' -ne 0 -or $got.'ai_access.enabled' -ne 1 -or $got.'ui.language' -ne 'pt-PT') {
        throw "the recommended values aren't what was given: $($got | Out-String)"
    }
    Invoke-Msi @('/x', "`"$msi`"", '/qn') -Name machine-remove
    Assert-Installed 'none'
    if ($null -ne (Get-ItemProperty -Path $recommended -ErrorAction SilentlyContinue).'updates.check') {
        throw 'the recommended values stayed after uninstall'
    }
}
Invoke-Msi @('/i', "`"$msi`"", 'ALLUSERS=1', '/qn') -Name machine-plain
Test-Starts (Join-Path $machineFolder 'shellglow.exe')
Invoke-Msi @('/fa', "`"$msi`"", '/qn') -Name machine-repair
Assert-Installed 'machine' $Version

# ---- A second copy in the other scope is refused ------------------------------------------------------------------
# Installed for everyone: an install for one person stops, and says how to update instead.
Invoke-Msi @('/i', "`"$Next`"", '/qn') -Expect 1603 -Name beside-machine
Assert-Logged 'already installed for everyone on this computer. To update it, run this installer as an administrator with ALLUSERS=1.'
Assert-Installed 'machine' $Version
Invoke-Msi @('/x', "`"$msi`"", '/qn') -Name machine-remove
# Installed for one person: an install for everyone stops.
Invoke-Msi @('/i', "`"$msi`"", '/qn') -Name user
Invoke-Msi @('/i', "`"$Next`"", 'ALLUSERS=1', '/qn') -Expect 1603 -Name beside-user
Assert-Logged 'already installed just for this account. Remove it in Settings, Apps first, then install it for everyone, or update it without ALLUSERS=1.'
Assert-Installed 'user' $Version

# ---- Upgrades and downgrades -------------------------------------------------------------------------------------
Invoke-Msi @('/i', "`"$Next`"", '/passive', '/norestart') -Name user-upgrade
$nextVersion = (Get-Entries 'user')[0].DisplayVersion
if ($nextVersion -eq $Version) { throw "the later build didn't upgrade: still $Version" }
Assert-Installed 'user' $nextVersion
Assert-DataKept
# An older one is refused, this package's and the old installer for one person alike.
Invoke-Msi @('/i', "`"$msi`"", '/qn') -Expect 1603 -Name user-downgrade
Assert-Logged 'A newer Shellglow is installed'
Invoke-Msi @('/i', "`"$legacyUser`"", '/qn') -Expect 1603 -Name legacy-user-downgrade
Assert-Logged 'A newer Shellglow is installed'
Assert-Installed 'user' $nextVersion
Invoke-Msi @('/x', "`"$Next`"", '/qn') -Name user-remove
Invoke-Msi @('/i', "`"$msi`"", 'ALLUSERS=1', '/qn') -Name machine
Invoke-Msi @('/i', "`"$Next`"", 'ALLUSERS=1', '/qn') -Name machine-upgrade
Assert-Installed 'machine' $nextVersion
Invoke-Msi @('/i', "`"$msi`"", 'ALLUSERS=1', '/qn') -Expect 1603 -Name machine-downgrade
Assert-Logged 'A newer Shellglow is installed'
Assert-Installed 'machine' $nextVersion
Invoke-Msi @('/x', "`"$Next`"", '/qn') -Name machine-remove
Assert-Installed 'none'

# ---- From the two installers of 0.3.1 ----------------------------------------------------------------------------
# With a build newer than 0.3.1: Windows Installer upgrades only to a newer version, and Cargo.toml may still say 0.3.1
# before the next release.
$newer = if ([version]($Version -split '-')[0] -gt [version]'0.3.1') { $msi } else { $Next }
$newerVersion = if ($newer -eq $msi) { $Version } else { $nextVersion }
# For one person: Shellglow 0.3.1 updates itself with the file of the release named -<arch>-user.msi, and runs it with
# /passive /norestart and nothing else. The release keeps that name for this installer for a while (ADR 0034).
Invoke-Msi @('/i', "`"$legacyUser`"", '/qn') -Name legacy-user
Assert-Installed 'user' '0.3.1' -Legacy
$transitional = Join-Path $logs "Shellglow-$newerVersion-$Arch-user.msi"
Copy-Item -LiteralPath $newer -Destination $transitional -Force
Invoke-Msi @('/i', "`"$transitional`"", '/passive', '/norestart') -Name legacy-user-update
Assert-Installed 'user' $newerVersion
Assert-DataKept
Test-Starts (Join-Path $userFolder 'shellglow.exe')
Invoke-Msi @('/x', "`"$newer`"", '/qn') -Name user-remove
Assert-Installed 'none'
Assert-DataKept

# For everyone, with a value an organisation's own policy set: an install for one person is refused; the update
# for everyone replaces it and leaves the organisation's policy alone.
$managed = 'HKLM:\SOFTWARE\Policies\Shellglow'
New-Item -Path $managed -Force | Out-Null
New-ItemProperty -Path $managed -Name 'ui.theme' -Value 'dark' -PropertyType String -Force | Out-Null
Invoke-Msi @('/i', "`"$legacyMachine`"", '/qn') -Name legacy-machine
Assert-Installed 'machine' '0.3.1' -Legacy
Invoke-Msi @('/i', "`"$newer`"", '/qn') -Expect 1603 -Name beside-legacy-machine
Assert-Logged 'already installed for everyone on this computer'
if (-not (Test-Path (Join-Path $machineFolder 'shellglow.exe'))) { throw 'the refused install changed the copy for everyone' }
Invoke-Msi @('/i', "`"$newer`"", 'ALLUSERS=1', '/qn') -Name legacy-machine-update
Assert-Installed 'machine' $newerVersion
if ((Get-ItemProperty -Path $managed).'ui.theme' -ne 'dark') { throw "the organisation's policy changed" }
Invoke-Msi @('/x', "`"$newer`"", '/qn') -Name machine-remove
Assert-Installed 'none'
if ((Get-ItemProperty -Path $managed).'ui.theme' -ne 'dark') { throw "uninstalling removed the organisation's policy" }
Remove-Item -Path $managed -Recurse -Force

# Both copies of 0.3.1 side by side, which its installers allow: the update for one person, as 0.3.1 runs it, replaces
# only that copy. The copy for everyone stays as it is: Windows Installer finds the products to upgrade only in the
# scope being installed, even with the old UpgradeCode for everyone in the package.
Invoke-Msi @('/i', "`"$legacyMachine`"", '/qn') -Name both-legacy-machine
Invoke-Msi @('/i', "`"$legacyUser`"", '/qn') -Name both-legacy-user
Invoke-Msi @('/i', "`"$transitional`"", '/passive', '/norestart') -Name both-legacy-user-update
$user = Get-Entries 'user'
$machine = Get-Entries 'machine'
if ($user.Count -ne 1 -or $user[0].DisplayVersion -ne ($newerVersion -split '-')[0]) { throw "the copy for one person: $($user.DisplayVersion -join ', ')" }
if ($machine.Count -ne 1 -or $machine[0].DisplayVersion -ne '0.3.1') { throw "the copy for everyone changed: $($machine.DisplayVersion -join ', ')" }
if (-not (Test-Path (Join-Path $machineFolder 'shellglow.exe'))) { throw 'the update for one person removed the copy for everyone' }
Invoke-Msi @('/x', "`"$newer`"", '/qn') -Name both-user-remove
Invoke-Msi @('/x', "`"$legacyMachine`"", '/qn') -Name both-machine-remove
Assert-Installed 'none'

# ---- The SYSTEM account ------------------------------------------------------------------------------------------
# Without a scope it would install into SYSTEM's own profile: refused. With ALLUSERS=1, installed for everyone.
$code = Invoke-MsiAs 'SYSTEM' $null @('/i', "`"$msi`"", '/qn', '/l*v', "`"$logs\system-default.log`"")
if ($code -ne 1603) { throw "msiexec as SYSTEM without a scope ended with $code, not 1603" }
$script:lastLog = "$logs\system-default.log"
Assert-Logged "can't be installed for the SYSTEM account alone"
if (Test-Path (Join-Path $env:SystemRoot 'System32\config\systemprofile\AppData\Local\Programs\Shellglow')) { throw "installed in SYSTEM's profile" }
Assert-Installed 'none'
$code = Invoke-MsiAs 'SYSTEM' $null @('/i', "`"$msi`"", 'ALLUSERS=1', '/qn', '/l*v', "`"$logs\system-machine.log`"")
if ($code -ne 0) { throw "msiexec as SYSTEM with ALLUSERS=1 ended with $code" }
Assert-Installed 'machine' $Version
Invoke-Msi @('/x', "`"$msi`"", '/qn') -Name machine-remove
Assert-Installed 'none'

# ---- An ordinary account -----------------------------------------------------------------------------------------
# Installs for itself without an administrator; can't install for everyone. A made-up account, removed afterwards.
$account = 'sgcheck'
# A random password, made in place and never kept as text; uppercase, symbol and digit for the password rules.
$secure = [Security.SecureString]::new()
foreach ($c in ('Sg-' + [guid]::NewGuid().ToString('N').Substring(0, 20) + '!a1').ToCharArray()) { $secure.AppendChar($c) }
$secure.MakeReadOnly()
$credential = New-Object System.Management.Automation.PSCredential ".\$account", $secure
New-LocalUser -Name $account -Password $secure -AccountNeverExpires -PasswordNeverExpires | Out-Null
# Windows Server, unlike Windows 10 and 11, lets an ordinary account install only what an administrator assigned it
# (DisableMSI unset; the installer ends with 1625). The x64 machines run Windows Server: for this part, they get the
# setting Windows 10 and 11 have, and it is taken away again after.
$installerPolicy = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\Installer'
$server = (Get-CimInstance Win32_OperatingSystem).ProductType -ne 1
$hadPolicy = $null -ne (Get-ItemProperty -Path $installerPolicy -Name DisableMSI -ErrorAction SilentlyContinue)
if ($server -and -not $hadPolicy) {
    New-Item -Path $installerPolicy -Force | Out-Null
    New-ItemProperty -Path $installerPolicy -Name DisableMSI -Value 0 -PropertyType DWord -Force | Out-Null
}
try {
    Add-LocalGroupMember -Group (Get-LocalGroup -SID 'S-1-5-32-545').Name -Member $account
    # For everyone, first, while the account has nothing installed: afterwards the same package would only look at its
    # own copy and do nothing.
    $code = Invoke-MsiAs $account $credential @('/i', "`"$msi`"", 'ALLUSERS=1', '/qn', '/l*v', "`"$logs\standard-machine.log`"")
    if ($code -eq 0) { throw 'an ordinary account installed for everyone without an administrator' }
    if (Test-Path -LiteralPath $machineFolder) { throw "an ordinary account's refused install left $machineFolder" }
    Assert-Installed 'none'
    $code = Invoke-MsiAs $account $credential @('/i', "`"$msi`"", 'ALLUSERS=2', 'MSIINSTALLPERUSER=1', '/qn', '/l*v', "`"$logs\standard-user.log`"")
    if ($code -ne 0) { throw "an ordinary account's install for itself ended with $code" }
    $sid = (Get-LocalUser -Name $account).SID.Value
    $theirProfile = (Get-CimInstance Win32_UserProfile | Where-Object SID -eq $sid).LocalPath
    $theirs = Join-Path $theirProfile 'AppData\Local\Programs\Shellglow\shellglow.exe'
    if (-not (Test-Path -LiteralPath $theirs)) { throw "an ordinary account's install isn't in its own profile: $theirs" }
    # Only that account's: nothing for everyone, nothing in this account.
    Assert-Installed 'none'
    $code = Invoke-MsiAs $account $credential @('/x', "`"$msi`"", '/qn', '/l*v', "`"$logs\standard-remove.log`"")
    if ($code -ne 0) { throw "an ordinary account's uninstall ended with $code" }
    if (Test-Path -LiteralPath $theirs) { throw "an ordinary account's uninstall left $theirs" }
} finally {
    Get-CimInstance Win32_UserProfile | Where-Object { $_.LocalPath -like "*\$account" } | Remove-CimInstance -ErrorAction SilentlyContinue
    Remove-LocalUser -Name $account -ErrorAction SilentlyContinue
    if ($server -and -not $hadPolicy) { Remove-ItemProperty -Path $installerPolicy -Name DisableMSI -ErrorAction SilentlyContinue }
}

# ---- The pages ---------------------------------------------------------------------------------------------------
# Back and forth across the scope page, changing the choice, then cancelled at the last page: nothing installed.
& (Join-Path $PSScriptRoot 'pages.ps1') -Msi $msi -Wander -Until Ready -Log "$logs\pages-wander.log"
Assert-Installed 'none'
# For everyone, chosen on the page: in Program Files, though the pages first worked out the folder for one person.
& (Join-Path $PSScriptRoot 'pages.ps1') -Msi $msi -Scope machine -Until Done -Log "$logs\pages-machine.log"
Assert-Installed 'machine' $Version
# A later version opened by a person keeps the scope installed, and can't change it.
& (Join-Path $PSScriptRoot 'pages.ps1') -Msi $Next -Locked machine -Until Ready -Log "$logs\pages-locked-machine.log"
Invoke-Msi @('/x', "`"$msi`"", '/qn') -Name machine-remove
Get-Process shellglow -ErrorAction SilentlyContinue | Stop-Process -Force
Assert-Installed 'none'

# For one person, every page up to the last. That one starts Shellglow only when setup isn't an administrator, so it
# would not start it with those rights. This machine's account always is one.
& (Join-Path $PSScriptRoot 'pages.ps1') -Msi $msi -Scope user -Until Done -Log "$logs\pages-user.log"
Assert-Installed 'user' $Version
$exe = Join-Path $userFolder 'shellglow.exe'
function Get-Open { Get-Process shellglow -ErrorAction SilentlyContinue | Where-Object Path -eq $exe }
Start-Sleep -Seconds 5
$me = [Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
$administrator = $me.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if ($administrator -eq [bool](Get-Open)) { throw "administrator: $administrator, but the last page started: $([bool](Get-Open))" }
if ($administrator) { Start-Process $exe }
$end = (Get-Date).AddSeconds(30)
while (-not ($open = Get-Open)) {
    if ((Get-Date) -gt $end) { throw 'Shellglow did not start' }
    Start-Sleep -Milliseconds 200
}
# Installed over while it is open: it closes by itself, and Windows opens it again.
Start-Sleep -Seconds 5
# Not Invoke-Msi: -Wait also waits for what the installer opens again, which stays open.
$arguments = @('/i', "`"$msi`"", 'REINSTALL=ALL', 'REINSTALLMODE=amus', '/qn', '/l*v', "`"$logs\again.log`"")
$over = Start-Process msiexec.exe -ArgumentList $arguments -PassThru
$null = $over.Handle # Without it the exit code can be lost.
if (-not $over.WaitForExit(180000)) { throw 'installing over an open Shellglow did not end' }
if ($over.ExitCode -ne 0) { throw "installing over an open Shellglow ended with $($over.ExitCode)" }
$end = (Get-Date).AddSeconds(60)
while (-not ($again = Get-Open | Where-Object Id -notin $open.Id)) {
    if ((Get-Date) -gt $end) { throw "Shellglow wasn't closed and opened again; still open: $($open.Id | Where-Object { Get-Process -Id $_ -ErrorAction SilentlyContinue })" }
    Start-Sleep -Milliseconds 200
}
if (Get-Open | Where-Object Id -in $open.Id) { throw 'the first Shellglow stayed open beside the second' }
$again | Stop-Process -Force
$again | Wait-Process -Timeout 30 -ErrorAction SilentlyContinue
# A later version opened by a person keeps the scope installed; the same version offers repair and removal.
& (Join-Path $PSScriptRoot 'pages.ps1') -Msi $Next -Locked user -Until Ready -Log "$logs\pages-locked-user.log"
& (Join-Path $PSScriptRoot 'pages.ps1') -Msi $msi -Maintenance Repair -Log "$logs\pages-repair.log"
Assert-Installed 'user' $Version
& (Join-Path $PSScriptRoot 'pages.ps1') -Msi $msi -Maintenance Remove -Log "$logs\pages-remove.log"
Assert-Installed 'none'
Assert-DataKept
Remove-Item -Recurse -Force $data

# The portable copy starts from wherever it is unpacked.
$portable = Join-Path $logs "portable-$Arch"
Expand-Archive -LiteralPath (Join-Path $Dist "Shellglow-$Version-windows-$Arch.zip") -DestinationPath $portable -Force
Test-Starts (Join-Path $portable 'Shellglow\shellglow.exe')
Write-Output "the $Arch installer installs, upgrades, repairs and removes for one person and for everyone; the portable copy starts"
