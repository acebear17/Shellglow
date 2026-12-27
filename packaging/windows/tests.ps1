# SPDX-License-Identifier: GPL-3.0-only
# What the installer's build and its script do when something is wrong (ADR 0034), without installing or starting
# anything:
#   - programs with a header or a library that must not pass (imports.ps1), made here byte by byte;
#   - runtime.js, run by Windows Installer from the MSI itself: what it answers, and that it answers nothing when it stops
#     anywhere before its last line.
# Needs a computer with Microsoft's runtime. Takes a few seconds.
param(
    [Parameter(Mandatory)] [string] $Msi,
    [Parameter(Mandatory)] [ValidateSet('x64', 'arm64')] [string] $Arch
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'imports.ps1')
. (Join-Path $PSScriptRoot 'msi.ps1')
$Msi = (Resolve-Path -LiteralPath $Msi).ProviderPath
$work = Join-Path ([IO.Path]::GetTempPath()) "shellglow-tests-$([guid]::NewGuid())"
$null = New-Item -ItemType Directory $work

# `Do` fails, and says `Words`.
function Assert-Fails([string] $What, [string] $Words, [scriptblock] $Do) {
    $said = try { $null = & $Do; 'nothing' } catch { "$_" }
    if ($said -notlike "*$Words*") { throw "${What}: said '$said', not '$Words'" }
    Write-Output "refused: $What"
}

# A Windows program with nothing in it but what imports.ps1 reads: a header, and one section with the names of libraries.
function New-Program([string] $Name, [int] $Machine = 0x8664, [int[]] $Linker = @(14, 52), [string[]] $Libraries = @('KERNEL32.dll'), [string[]] $Later = @(), [int] $Magic = 0x20B) {
    $b = New-Object byte[] 4096
    $put = { param($at, $value, $size) [Array]::Copy([BitConverter]::GetBytes([uint32] $value), 0, $b, $at, $size) }
    & $put 0 0x5A4D 2; & $put 0x3C 0x80 4; & $put 0x80 0x4550 4; & $put 0x84 $Machine 2
    & $put 0x86 1 2                                                    # one section
    & $put 0x94 240 2; & $put 0x98 $Magic 2                            # the size of the header after this one, and its kind
    $b[0x9A] = $Linker[0]; $b[0x9B] = $Linker[1]
    & $put 0x104 16 4                                                  # sixteen directories
    # The section is at 0x1000 in the loaded program and at 0x400 in the file.
    & $put 0x190 0xC00 4; & $put 0x194 0x1000 4; & $put 0x198 0xC00 4; & $put 0x19C 0x400 4
    $text = 0x800
    foreach ($kind in @{ Names = $Libraries; Directory = 1; At = 0x400; Size = 20; Name = 12 }, @{ Names = $Later; Directory = 13; At = 0x600; Size = 32; Name = 4 }) {
        if (-not $kind.Names) { continue }
        & $put (0x108 + 8 * $kind.Directory) ($kind.At + 0xC00) 4
        $entry = $kind.At
        foreach ($library in $kind.Names) {
            $bytes = [Text.Encoding]::ASCII.GetBytes($library)
            [Array]::Copy($bytes, 0, $b, $text, $bytes.Length)
            & $put ($entry + $kind.Name) ($text + 0xC00) 4
            $entry += $kind.Size; $text += $bytes.Length + 1
        }
    }
    $file = Join-Path $work $Name
    [IO.File]::WriteAllBytes($file, $b)
    $file
}

# The libraries. The same program with a name nobody knows must not pass, wherever it is named.
$crt = 'api-ms-win-crt-heap-l1-1-0.dll'; $fake = 'api-ms-win-crt-fake-l1-1-0.dll'
$good = New-Program 'good.exe' -Libraries 'KERNEL32.dll', 'VCRUNTIME140.dll', $crt -Later 'user32.dll'
Assert-Libraries $good x64
if ((Get-Imports $good).Libraries -join ' ' -ne "$crt kernel32.dll user32.dll vcruntime140.dll") { throw "the libraries were read wrongly: $((Get-Imports $good).Libraries)" }
Assert-Fails 'an unknown C runtime library' $fake { Assert-Libraries (New-Program 'fake.exe' -Libraries 'KERNEL32.dll', $fake) x64 }
Assert-Fails 'the same, loaded when first used' $fake { Assert-Libraries (New-Program 'later.exe' -Later $fake) x64 }
Assert-Fails 'another file of the runtime' 'msvcp140.dll' { Assert-Libraries (New-Program 'more.exe' -Libraries 'KERNEL32.dll', 'MSVCP140.dll') x64 }

# The version the installer asks for: the highest, and only when every program is sound.
$older = New-Program 'older.exe' -Linker 14, 44
if ("$(Get-RuntimeNeeded @($older, $good, $older) x64)" -ne '14.52') { throw 'the highest version should count' }
$bytes = [IO.File]::ReadAllBytes($good)
$cut = { param($length) $f = Join-Path $work "cut-$length.exe"; [IO.File]::WriteAllBytes($f, [byte[]] @($bytes | Select-Object -First $length)); $f }
$wrong = [ordered]@{
    'a linker before 14' = (New-Program 'linker13.exe' -Linker 13, 7), 'version 13.7'
    'a linker after 14' = (New-Program 'linker15.exe' -Linker 15, 0), 'version 15.0'
    'the first 14' = (New-Program 'linker140.exe' -Linker 14, 0), 'version 14.0'
    'another processor' = (New-Program 'arm64.exe' -Machine 0xAA64), 'is for arm64'
    'a 32-bit program' = (New-Program 'x86.exe' -Magic 0x10B), 'not a 64-bit program'
    'an empty file' = (& $cut 0), 'not a Windows program'
    'half a header' = (& $cut 0x90), "can't be read"
    'a program cut short' = (& $cut 0x900), 'cut short'
}
foreach ($what in $wrong.Keys) {
    $file, $words = $wrong[$what]
    # Between two good ones: the highest version alone would hide it.
    Assert-Fails "$what beside good programs" $words { Get-RuntimeNeeded @($good, $file, $good) x64 }
}
Assert-Fails 'a program that is not there' "can't be read" { Get-RuntimeNeeded @($good, (Join-Path $work 'nowhere.exe')) x64 }

# The script, as it is in the MSI.
$script = [IO.File]::ReadAllText((Join-Path $PSScriptRoot 'runtime.js'))
$needed = Get-MsiProperty $Msi 'SHELLGLOW_RUNTIME_NEEDED'
$empty = (New-Item -ItemType Directory (Join-Path $work 'empty')).FullName + '\'
# A folder of that name is there but has no version that can be read.
$odd = (New-Item -ItemType Directory (Join-Path $work 'odd')).FullName + '\'
$null = New-Item -ItemType Directory (Join-Path $odd 'vcruntime140.dll')
function Assert-Look([string] $What, [string] $Expected, [hashtable] $Properties = @{}, [string] $Package = $Msi) {
    # A package that was just opened has no answer yet, as when the pages have emptied it.
    $found = Invoke-MsiScript $Package $Properties 'SHELLGLOW_RUNTIME_LOOK', 'RuntimeFound', 'RuntimeLanguage'
    if ($found.SHELLGLOW_RUNTIME_LOOK -cne $Expected) { throw "${What}: the script says '$($found.SHELLGLOW_RUNTIME_LOOK)', not '$Expected'" }
    Write-Output "the script, ${What}: '$Expected', found $($found.RuntimeFound), language $($found.RuntimeLanguage)"
}
Assert-Look 'with the runtime this computer has' 'ready'
Assert-Look 'when a later version is needed' 'old' @{ SHELLGLOW_RUNTIME_NEEDED = "14.$([int]($needed -split '\.')[1] + 200)" }
Assert-Look 'when the next major version is needed' 'old' @{ SHELLGLOW_RUNTIME_NEEDED = '15.0' }
Assert-Look 'without the file' 'missing' @{ System64Folder = $empty }
Assert-Look 'without its registration' 'missing' @{ SHELLGLOW_RUNTIME_ARCH = 'none' }
Assert-Look 'with a file it cannot read' 'unread' @{ System64Folder = $odd }
Assert-Look 'with a folder it cannot see' 'unread' @{ System64Folder = 'C:\nowhere at all\' }

# It stops before each of its statements in turn: with the runtime there, and still no answer.
$copy = Join-Path $work 'broken.msi'
Copy-Item -LiteralPath $Msi $copy
Set-ItemProperty -LiteralPath $copy IsReadOnly $false
$lines = $script -split "`r?`n"
$starts = @(0..($lines.Count - 1) | Where-Object { $lines[$_] -cmatch '^(var|if|Session)\b' })
if ($starts.Count -lt 12 -or $lines[$starts[-1]] -notmatch '^Session\.Property\("SHELLGLOW_RUNTIME_LOOK"\) = ') { throw 'the script no longer ends with its answer' }
foreach ($at in $starts) {
    $before = if ($at) { $lines[0..($at - 1)] } else { @() }
    Set-MsiScript $copy ((@($before) + 'throw new Error("stopped");' + $lines[$at..($lines.Count - 1)]) -join "`n")
    Assert-Look "stopped before line $($at + 1)" '' @{} $copy
}
Set-MsiScript $copy 'this is no script {{{'
Assert-Look 'that is no script' '' @{} $copy
# The same way with the whole script gives an answer again: the copies above failed for the reason meant.
Set-MsiScript $copy $script
Assert-Look 'put back' 'ready' @{} $copy
Remove-Item -LiteralPath $work -Recurse -Force
Write-Output 'what must not pass does not'
