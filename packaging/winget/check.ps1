# SPDX-License-Identifier: GPL-3.0-only
# Tries the winget manifests in <Manifests> with winget itself, on this machine's processor: installs, updates and
# removes Shellglow silently in both scopes, and looks at what Windows Installer then lists. What the installer does
# with every property and page is packaging/windows/check.ps1's to check; this is what winget makes of it.
# winget gets the manifests from a catalog, as it will from its own, only this one is on this machine and has nothing
# else in it but what they depend on (scripts/release/winget_source.py; GH_TOKEN is only for that).
# Microsoft's C++ runtime is taken away too, or an older one put in its place, to see winget bring what is needed.
# Runs on a machine GitHub throws away, and on no other: it installs and removes Shellglow and Microsoft's runtime,
# trusts a certificate it makes, and adds a catalog.
param(
    [Parameter(Mandatory)] [string] $Manifests,
    # The installer the manifests name for this processor: Shellglow-<version>-<arch>.msi.
    [Parameter(Mandatory)] [string] $Msi,
    # Folders with the installers of earlier versions to update from: one MSI for either scope, or 0.3.1's two.
    [string[]] $From = @(),
    # The folder of the installers when they aren't published: manifests made with -Base https://localhost:8765/files.
    [string] $Files,
    # The manifests don't name Microsoft's runtime, and nothing about it is tried. Without this they have to name it.
    [switch] $NoRuntimeYet
)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') { throw 'this removes a part of Windows that programs need: only for a machine GitHub throws away' }
. (Join-Path $PSScriptRoot 'msi.ps1')
$Manifests = (Resolve-Path -LiteralPath $Manifests).Path
$new = Get-MsiFacts $Msi
$arch = $new.Architecture
$scripts = (Resolve-Path (Join-Path $PSScriptRoot '..\..\scripts\release')).Path
if (-not $NoRuntimeYet) {
    # Refused if a single entry doesn't name it, or names another processor's.
    $said = python (Join-Path $scripts 'winget.py') runtime --manifests $Manifests
    if ($LASTEXITCODE -ne 0) { throw "the manifests don't name the runtime the programs need" }
    $least = [version]($said | ConvertFrom-Json).$arch
    if (-not $least) { throw "the manifests name no runtime for $arch" }
}
$folders = @{ user = Join-Path $env:LOCALAPPDATA 'Programs\Shellglow'; machine = Join-Path $env:ProgramFiles 'Shellglow' }

# The Shellglow products Windows Installer has for this account ("user") and for everyone ("machine").
function Get-Products([string] $Scope) {
    $sid = if ($Scope -eq 'user') { [Security.Principal.WindowsIdentity]::GetCurrent().User.Value } else { 'S-1-5-18' }
    @(Get-ChildItem "HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Installer\UserData\$sid\Products" -ErrorAction SilentlyContinue | ForEach-Object {
        $p = Get-ItemProperty -Path (Join-Path $_.PSPath 'InstallProperties') -ErrorAction SilentlyContinue
        if ($p.DisplayName -eq 'Shellglow') { [pscustomobject]@{ Version = $p.DisplayVersion; ProductCode = ($p.UninstallString -replace '^.*(\{.*\}).*$', '$1').ToUpperInvariant() } }
    })
}
# Exactly one Shellglow, the one this MSI installs, in `Scope`; or none at all.
function Assert-Only([string] $Scope, $Facts) {
    foreach ($s in 'user', 'machine') {
        $products = Get-Products $s
        $wanted = if ($s -eq $Scope) { @($Facts.ProductCode) } else { @() }
        if (($products.ProductCode -join ' ') -ne ($wanted -join ' ')) { throw "$s copies: '$($products.ProductCode -join ' ')', not '$($wanted -join ' ')'" }
        if ((Test-Path -LiteralPath (Join-Path $folders[$s] 'shellglow.exe')) -ne [bool]$wanted) { throw "$s folder: $($folders[$s]) is wrong" }
        if ($wanted -and $products[0].Version -ne $Facts.Version) { throw "$s copy: version $($products[0].Version), not $($Facts.Version)" }
    }
    Write-Host "  now installed: $Scope $(if ($Facts) { "$($Facts.Version) $($Facts.ProductCode)" })"
}
function Invoke-Winget([string[]] $Arguments, [string] $Expect = '0x00000000') {
    Write-Host "> winget $($Arguments -join ' ')"
    # A progress bar is one line for each step of it.
    & winget @Arguments | Where-Object { $_ -match '\w' -and $_ -notmatch '[\u2588\u2592]|\d (KB|MB) /' } | ForEach-Object { Write-Host "  $_" }
    $code = '0x{0:X8}' -f $LASTEXITCODE
    if ($code -notmatch "^($Expect)$") { throw "winget $($Arguments[0]) ended with $code, not $Expect" }
}
function Invoke-Msiexec([string[]] $Arguments) {
    $p = Start-Process msiexec.exe -ArgumentList ($Arguments + @('/qn', '/norestart')) -Wait -PassThru
    if ($p.ExitCode -ne 0) { throw "msiexec $($Arguments -join ' ') ended with $($p.ExitCode)" }
}
# A certificate for this machine's own address, for as long as the machine lives.
$pem = Join-Path $env:RUNNER_TEMP 'winget-check.pem'
$made = New-SelfSignedCertificate -DnsName localhost -CertStoreLocation Cert:\LocalMachine\My -KeyExportPolicy Exportable -NotAfter (Get-Date).AddDays(1)
$key = [Security.Cryptography.X509Certificates.RSACertificateExtensions]::GetRSAPrivateKey($made)
Set-Content -LiteralPath $pem -Value $made.ExportCertificatePem(), $key.ExportPkcs8PrivateKeyPem()
$root = [Security.Cryptography.X509Certificates.X509Store]::new('Root', 'LocalMachine')
$root.Open('ReadWrite')
$root.Add([Security.Cryptography.X509Certificates.X509Certificate2]::new($made.RawData))
$root.Close()

$catalog = 'shellglow-check'
$package = '--id', 'Shellglow.Shellglow', '--exact', '--source', $catalog
$quiet = '--silent', '--disable-interactivity', '--accept-source-agreements'
$agree = '--accept-package-agreements'
$failed = '0x8A150049' # the installer said no: 1603
$wrongHash = '0x8A150011'
$nothingNewer = '0x8A15002B'
$noDependency = '0x8A150104' # what it depends on can't be installed as asked

Invoke-Winget @('--version')
Invoke-Winget @('settings', '--enable', 'LocalManifestFiles')
Invoke-Winget @('validate', '--manifest', $Manifests)
Assert-Only 'none'
$asked = Join-Path $env:RUNNER_TEMP 'winget-check-catalog.log'
$serve = @((Join-Path $scripts 'winget_source.py'), '--manifests', $Manifests, '--certificate', $pem)
if ($Files) { $serve += '--files', (Resolve-Path -LiteralPath $Files).Path }
$server = Start-Process python -ArgumentList ($serve | ForEach-Object { "`"$_`"" }) -PassThru -WindowStyle Hidden -RedirectStandardOutput $asked -RedirectStandardError "$asked.err"
$end = (Get-Date).AddSeconds(60)
while (-not (Select-String -LiteralPath $asked -SimpleMatch 'listening' -Quiet -ErrorAction SilentlyContinue)) {
    if ($server.HasExited -or (Get-Date) -gt $end) { throw "the catalog didn't start: $(Get-Content -Raw "$asked.err")" }
    Start-Sleep -Milliseconds 200
}
Invoke-Winget @('source', 'add', '--name', $catalog, '--arg', 'https://localhost:8765/api', '--type', 'Microsoft.Rest', '--accept-source-agreements', '--disable-interactivity')
# What an install, update or removal must leave alone (made up).
$keep = Join-Path $env:APPDATA 'Shellglow\winget-check.txt'
New-Item -ItemType Directory -Force (Split-Path -Parent $keep) | Out-Null
Set-Content -LiteralPath $keep -Value 'made up by check.ps1'

Write-Host '== A file that is not the one named is refused'
$bad = Join-Path $env:RUNNER_TEMP ('winget-bad-' + [guid]::NewGuid())
Copy-Item -Recurse -LiteralPath $Manifests -Destination $bad
$file = Join-Path $bad 'Shellglow.Shellglow.installer.yaml'
(Get-Content -Raw -LiteralPath $file) -replace 'InstallerSha256: [0-9A-F]{64}', "InstallerSha256: $('0' * 64)" | Set-Content -NoNewline -LiteralPath $file
# Manifests given as files are from no catalog, so winget would look for what they need in every one it has.
Invoke-Winget (@('install', '--manifest', $bad, '--dependency-source', $catalog) + $quiet + $agree) -Expect $wrongHash
Assert-Only 'none'

Write-Host '== Installed and removed: with no scope, for one person, for everyone'
foreach ($case in @(@('user'), @('user', '--scope', 'user'), @('machine', '--scope', 'machine'))) {
    $scope, $option = $case
    Invoke-Winget (@('install') + $package + @($option | Where-Object { $_ }) + $quiet + $agree)
    Assert-Only $scope $new
    # Installed already: winget looks for an update, finds none and changes nothing.
    Invoke-Winget (@('upgrade') + $package + $quiet + $agree) -Expect $nothingNewer
    Assert-Only $scope $new
    Invoke-Winget @('list', '--name', 'Shellglow', '--accept-source-agreements')
    # By its name in the catalog, and by the product Windows lists.
    if ($option) { Invoke-Winget (@('uninstall') + $package + $quiet) } else { Invoke-Winget (@('uninstall', '--product-code', $new.ProductCode) + $quiet) }
    Assert-Only 'none'
}

foreach ($folder in $From) {
    $old = @(Get-ChildItem -LiteralPath $folder -Filter "Shellglow-*-$($new.Architecture)*.msi" | ForEach-Object { Get-MsiFacts $_.FullName })
    # One for either scope has each scope's properties; 0.3.1's two take none.
    $both = $old | Where-Object BothScopes | Select-Object -First 1
    $starts = if ($both) {
        @{ Scope = 'user'; Facts = $both; Switches = @('ALLUSERS=2', 'MSIINSTALLPERUSER=1') }, @{ Scope = 'machine'; Facts = $both; Switches = @('ALLUSERS=1') }
    } else {
        @{ Scope = 'user'; Facts = $old | Where-Object UpgradeCode -eq $new.UpgradeCode; Switches = @() }, @{ Scope = 'machine'; Facts = $old | Where-Object UpgradeCode -ne $new.UpgradeCode; Switches = @() }
    }
    foreach ($start in $starts) {
        $scope = $start.Scope
        Write-Host "== Updated from $($start.Facts.Version), installed for $scope"
        Invoke-Msiexec (@('/i', "`"$($start.Facts.Path)`"") + $start.Switches)
        Assert-Only $scope $start.Facts
        if ($scope -eq 'machine') {
            # winget can't tell the scope of a copy an MSI installed (make.ps1): without --scope the installer says
            # no, rather than make a second copy, and what is installed stays.
            # 1603 could be anything: the installer's own log has to give this reason.
            $log = Join-Path $env:RUNNER_TEMP "refused-$([guid]::NewGuid()).log"
            Invoke-Winget (@('upgrade') + $package + @('--log', $log) + $quiet + $agree) -Expect $failed
            if (-not (Select-String -LiteralPath $log -SimpleMatch 'Shellglow is already installed for everyone on this computer.' -Quiet)) { throw "the installer failed for another reason: $log" }
            Assert-Only $scope $start.Facts
            Invoke-Winget (@('upgrade') + $package + @('--scope', 'machine') + $quiet + $agree)
        } else {
            Invoke-Winget (@('upgrade') + $package + $quiet + $agree)
        }
        Assert-Only $scope $new
        Invoke-Winget (@('uninstall') + $package + $quiet)
        Assert-Only 'none'
    }
}

if ($NoRuntimeYet) {
    Write-Host "::notice::Nothing was tried without Microsoft's runtime: these manifests don't name it"
} else {
    $library = Join-Path $env:SystemRoot 'System32\vcruntime140.dll'
    $mark = "HKLM:\SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\$arch"
    function Get-Runtime {
        $marked = (Get-ItemProperty $mark -ErrorAction SilentlyContinue).Installed -eq 1
        $there = Test-Path -LiteralPath $library
        if ($marked -ne $there) { throw "half of Microsoft's runtime is there: marked $marked, file $there" }
        if (-not $there) { return $null }
        # A file that waits for a restart to be put in its place isn't the one programs get.
        $waiting = (Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager' -ErrorAction SilentlyContinue).PendingFileRenameOperations
        if ($waiting | Where-Object { $_ -match '\\System32\\vcruntime140\.dll$' }) { throw "Microsoft's runtime waits for a restart" }
        (Get-Item -LiteralPath $library).VersionInfo.FileVersionRaw
    }
    function Assert-NoRuntime {
        if ($found = Get-Runtime) { throw "Microsoft's runtime $found is there" }
        Write-Host "  Microsoft's runtime: none"
    }
    # As new as the manifests ask for.
    function Assert-Runtime {
        $found = Get-Runtime
        if (-not $found -or $found -lt $least) { throw "Microsoft's runtime is '$found', not $least or later" }
        Write-Host "  Microsoft's runtime: $found"
    }
    # 3010: done, once Windows restarts. 1605: went with the one before it.
    function Invoke-Removal([string] $File, [string[]] $Arguments, [string] $Name) {
        $p = Start-Process -FilePath $File -ArgumentList $Arguments -PassThru -Wait
        if ($p.ExitCode -notin 0, 3010, 1605) { throw "removing $Name ended with $($p.ExitCode)" }
        Write-Host "  removed ${Name}: $($p.ExitCode)"
    }
    # Microsoft's own setup first, then the packages Visual Studio keeps, by their UpgradeCodes, then what is left.
    # Programs that run already have their copy of the file loaded, and it can be moved then too.
    function Remove-Runtime {
        Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*', 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*' -ErrorAction SilentlyContinue |
            Where-Object { $_.DisplayName -match "^Microsoft Visual C\+\+ (v14|2015|2017|2019|2022)\b.* Redistributable \($arch\)" -and $_.BundleCachePath } |
            ForEach-Object { Invoke-Removal $_.BundleCachePath @('/uninstall', '/quiet', '/norestart') $_.DisplayName }
        $installer = New-Object -ComObject WindowsInstaller.Installer
        foreach ($code in '{36F68A90-239C-34DF-B58C-64B30153CE35}', '{DC9BAE42-810B-423A-9E25-E4073F1C7B00}') {
            foreach ($product in @($installer.RelatedProducts($code))) {
                Invoke-Removal 'msiexec.exe' @('/x', $product, 'IGNOREDEPENDENCIES=ALL', '/qn', '/norestart') "Microsoft's $product"
            }
        }
        if (Test-Path -LiteralPath $library) {
            Move-Item -LiteralPath $library -Destination "$library.$([guid]::NewGuid()).away"
            Write-Host '  moved away: vcruntime140.dll'
        }
        if (Test-Path $mark) { Remove-Item $mark -Recurse; Write-Host "  removed $mark" }
        Assert-NoRuntime
    }
    # From the address and with the SHA-256 winget-pkgs has: 14.29.30139.0 for x64, and 14.42.34438.0 for ARM64, where
    # the setup of 14.29 ended with 4103 on GitHub's machine. It has to be older than what the manifests ask for, or
    # this shows nothing.
    $old = @{
        x64 = @{ Folder = 'b929b7fe-5c89-4553-9abe-6324631dcc3a'; Sha256 = '296F96CD102250636BCD23AB6E6CF70935337B1BBB3507FE8521D8D9CFAA932F' }
        arm64 = @{ Folder = '285b28c7-3cf9-47fb-9be8-01cf5323a8df'; Sha256 = '8A81A52B7FF6B194CB88E1BB48D597B6588D2B840552909359F286FB1699235C' }
    }[$arch]
    $older = Join-Path $env:RUNNER_TEMP 'older-runtime.exe'
    Invoke-WebRequest "https://download.visualstudio.microsoft.com/download/pr/$($old.Folder)/$($old.Sha256)/VC_redist.$arch.exe" -OutFile $older
    if ((Get-FileHash -Algorithm SHA256 -LiteralPath $older).Hash -ne $old.Sha256) { throw "the older runtime isn't the one expected" }
    function Install-OlderRuntime {
        Remove-Runtime
        $log = Join-Path $env:RUNNER_TEMP "older-runtime-$([guid]::NewGuid())"
        $p = Start-Process -FilePath $older -ArgumentList '/install', '/quiet', '/norestart', '/log', "`"$log.log`"" -PassThru -Wait
        if ($p.ExitCode -notin 0, 3010) {
            # Its own log, and those of the packages in it.
            Get-ChildItem "$log*" | ForEach-Object { Write-Host "== $($_.Name)"; Get-Content -LiteralPath $_.FullName -Tail 60 | Write-Host }
            throw "the older runtime ended with $($p.ExitCode)"
        }
        $found = Get-Runtime
        if (-not $found -or $found -ge $least) { throw "the older runtime is '$found', which isn't older than ${least}: name an older one here" }
        Write-Host "  Microsoft's runtime: $found, older than $least"
    }
    # A copy for one person to update: the last folder's. It goes in while there is a good runtime.
    function Install-Earlier {
        $start = $starts | Where-Object { $_.Scope -eq 'user' }
        Invoke-Msiexec (@('/i', "`"$($start.Facts.Path)`"") + $start.Switches)
        Assert-Only 'user' $start.Facts
    }

    Write-Host "== Without Microsoft's runtime: winget installs it first"
    Remove-Runtime
    # winget asks the runtime for the same scope, and there is only one for everyone. Nothing is installed then.
    Invoke-Winget (@('install') + $package + @('--scope', 'user') + $quiet + $agree) -Expect $noDependency
    Assert-Only 'none'
    Assert-NoRuntime
    foreach ($case in @(@('user'), @('machine', '--scope', 'machine'))) {
        $scope, $option = $case
        Remove-Runtime
        Invoke-Winget (@('install') + $package + @($option | Where-Object { $_ }) + $quiet + $agree)
        Assert-Only $scope $new
        Assert-Runtime
        Invoke-Winget (@('uninstall') + $package + $quiet)
        Assert-Only 'none'
        # Others may need it: it stays.
        Assert-Runtime
    }
    Write-Host "== With an older runtime: winget updates it first"
    Install-OlderRuntime
    Invoke-Winget (@('install') + $package + $quiet + $agree)
    Assert-Only 'user' $new
    Assert-Runtime
    Invoke-Winget (@('uninstall') + $package + $quiet)
    Assert-Only 'none'
    if (-not $From) { throw 'there is no earlier version to update from: give -From' }
    foreach ($runtime in 'none', 'an older one') {
        Write-Host "== An update of Shellglow, with this runtime: $runtime"
        Install-Earlier
        if ($runtime -eq 'none') { Remove-Runtime } else { Install-OlderRuntime }
        Invoke-Winget (@('upgrade') + $package + $quiet + $agree)
        Assert-Only 'user' $new
        Assert-Runtime
        Invoke-Winget (@('uninstall') + $package + $quiet)
        Assert-Only 'none'
    }
}
if ((Get-Content -Raw -LiteralPath $keep).Trim() -ne 'made up by check.ps1') { throw "$keep changed" }
Remove-Item -LiteralPath $keep
# So it can run again on the same machine, with other manifests.
Invoke-Winget @('source', 'remove', '--name', $catalog)
Stop-Process $server
Write-Host "winget installs, updates and removes Shellglow $($new.Version) ($($new.Architecture)) in both scopes"
