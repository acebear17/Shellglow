# SPDX-License-Identifier: GPL-3.0-only
# Tries the winget manifests in <Manifests> with winget itself, on this machine's processor: installs, updates and
# removes Shellglow silently in both scopes, and looks at what Windows Installer then lists. What the installer does
# with every property and page is packaging/windows/check.ps1's to check; this is what winget makes of it.
# winget gets the manifests from a catalog, as it will from its own, only this one is on this machine and has nothing
# else in it but what they depend on (scripts/release/winget_source.py; GH_TOKEN is only for that).
# When they name Microsoft's C++ runtime, it is taken away too, to see winget bring it.
# Runs on a throwaway CI machine: it installs and removes Shellglow, trusts a certificate it makes, and adds a catalog.
param(
    [Parameter(Mandatory)] [string] $Manifests,
    # The installer the manifests name for this processor: Shellglow-<version>-<arch>.msi.
    [Parameter(Mandatory)] [string] $Msi,
    # Folders with the installers of earlier versions to update from: one MSI for either scope, or 0.3.1's two.
    [string[]] $From = @(),
    # The folder of the installers when they aren't published: manifests made with -Base https://localhost:8765/files.
    [string] $Files
)
$ErrorActionPreference = 'Stop'
if (-not $env:GITHUB_ACTIONS) { throw 'this installs and removes Shellglow: it only runs on a throwaway CI machine' }
. (Join-Path $PSScriptRoot 'msi.ps1')
$Manifests = (Resolve-Path -LiteralPath $Manifests).Path
$new = Get-MsiFacts $Msi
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
$serve = @((Join-Path $PSScriptRoot '..\..\scripts\release\winget_source.py'), '--manifests', $Manifests, '--certificate', $pem)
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
            Invoke-Winget (@('upgrade') + $package + $quiet + $agree) -Expect $failed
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

$arch = $new.Architecture
$runtime = "Microsoft.VCRedist.2015+.$arch"
if (Select-String -Path (Join-Path $Manifests '*.installer.yaml') -SimpleMatch "PackageIdentifier: $runtime" -Quiet) {
    $library = Join-Path $env:SystemRoot 'System32\vcruntime140.dll'
    $mark = "HKLM:\SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\$arch"
    function Assert-Runtime([bool] $There) {
        $marked = (Get-ItemProperty $mark -ErrorAction SilentlyContinue).Installed -eq 1
        if ($marked -ne $There -or (Test-Path -LiteralPath $library) -ne $There) { throw "Microsoft's runtime: marked $marked, file $(Test-Path -LiteralPath $library); expected $There" }
        Write-Host "  Microsoft's runtime: $(if ($There) { (Get-Item -LiteralPath $library).VersionInfo.FileVersionRaw } else { 'none' })"
    }
    # Microsoft's own setup first, then the packages Visual Studio keeps, by their UpgradeCodes, then what is left.
    # Programs that run already have their copy of the file loaded, and it can be moved then too.
    function Remove-Runtime {
        Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*', 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*' -ErrorAction SilentlyContinue |
            Where-Object { $_.DisplayName -match "^Microsoft Visual C\+\+ .*Redistributable \($arch\)" -and $_.BundleCachePath } | ForEach-Object {
                $p = Start-Process -FilePath $_.BundleCachePath -ArgumentList '/uninstall', '/quiet', '/norestart' -PassThru -Wait
                Write-Host "  removed $($_.DisplayName): $($p.ExitCode)"
            }
        $installer = New-Object -ComObject WindowsInstaller.Installer
        foreach ($code in '{36F68A90-239C-34DF-B58C-64B30153CE35}', '{DC9BAE42-810B-423A-9E25-E4073F1C7B00}') {
            foreach ($product in @($installer.RelatedProducts($code))) {
                $p = Start-Process msiexec.exe -ArgumentList '/x', $product, 'IGNOREDEPENDENCIES=ALL', '/qn', '/norestart' -PassThru -Wait
                Write-Host "  removed Microsoft's ${product}: $($p.ExitCode)"
            }
        }
        if (Test-Path -LiteralPath $library) { Move-Item -LiteralPath $library -Destination "$library.$([guid]::NewGuid()).away" }
        if (Test-Path $mark) { Remove-Item $mark -Recurse }
        Assert-Runtime $false
    }

    Write-Host "== Without Microsoft's runtime: winget installs it first"
    Remove-Runtime
    # winget asks the runtime for the same scope, and there is only one for everyone. Nothing is installed then.
    Invoke-Winget (@('install') + $package + @('--scope', 'user') + $quiet + $agree) -Expect $noDependency
    Assert-Only 'none'
    Assert-Runtime $false
    Invoke-Winget (@('install') + $package + $quiet + $agree)
    Assert-Only 'user' $new
    Assert-Runtime $true
    Invoke-Winget (@('uninstall') + $package + $quiet)
    Assert-Only 'none'
    # Others may need it: it stays.
    Assert-Runtime $true
    Remove-Runtime
    Invoke-Winget (@('install') + $package + @('--scope', 'machine') + $quiet + $agree)
    Assert-Only 'machine' $new
    Assert-Runtime $true
    Invoke-Winget (@('uninstall') + $package + $quiet)
    Assert-Only 'none'

    Write-Host "== With an older runtime: winget updates it first"
    $said = Get-Content -Raw -Path (Join-Path $Manifests '*.installer.yaml')
    $least = [version][regex]::Match($said, "PackageIdentifier: $([regex]::Escape($runtime))\s+MinimumVersion: ([\d.]+)").Groups[1].Value
    # The last one of Visual Studio 2022, which Microsoft keeps at an address of its own.
    $older = Join-Path $env:RUNNER_TEMP 'older-runtime.exe'
    Invoke-WebRequest "https://aka.ms/vs/17/release/vc_redist.$arch.exe" -OutFile $older
    $signature = Get-AuthenticodeSignature -LiteralPath $older
    if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch '(^|, )O=Microsoft Corporation(,|$)') { throw "the older runtime isn't signed by Microsoft: $($signature.Status)" }
    Remove-Runtime
    $p = Start-Process -FilePath $older -ArgumentList '/install', '/quiet', '/norestart' -PassThru -Wait
    if ($p.ExitCode -notin 0, 3010) { throw "the older runtime ended with $($p.ExitCode)" }
    Assert-Runtime $true
    if ((Get-Item -LiteralPath $library).VersionInfo.FileVersionRaw -ge $least) {
        Write-Host "  not tried: the manifests ask for $least, and Microsoft's older one will do"
    } else {
        Invoke-Winget (@('install') + $package + $quiet + $agree)
        Assert-Only 'user' $new
        Assert-Runtime $true
        $now = (Get-Item -LiteralPath $library).VersionInfo.FileVersionRaw
        if ($now -lt $least) { throw "Microsoft's runtime is still $now, not $least" }
        Invoke-Winget (@('uninstall') + $package + $quiet)
        Assert-Only 'none'
    }
    if ($From) {
        Write-Host "== Without Microsoft's runtime: an update brings it too"
        # The copy $starts ended with: the last folder's, for one person. The old one goes in while the runtime is there.
        $start = $starts | Where-Object { $_.Scope -eq 'user' }
        Invoke-Msiexec (@('/i', "`"$($start.Facts.Path)`"") + $start.Switches)
        Assert-Only 'user' $start.Facts
        Remove-Runtime
        Invoke-Winget (@('upgrade') + $package + $quiet + $agree)
        Assert-Only 'user' $new
        Assert-Runtime $true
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
