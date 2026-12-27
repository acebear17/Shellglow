# SPDX-License-Identifier: GPL-3.0-only
# What a Windows program says about itself, read from its file: the libraries it names and the linker that made it.
# The libraries have to be Windows' own, or the one of Microsoft's Visual C++ runtime the installer looks for
# (runtime.wxs). A program that names another one starts on the machines that build it, which have it, and on somebody's
# Windows it doesn't. The linker's version is the least the runtime may have. Nothing is started, installed or written.
# build.ps1 and check.ps1 use it, and tests.ps1 tries it on programs that aren't as they should be; by hand:
#   . packaging\windows\imports.ps1; Assert-Libraries .\shellglow.exe x64

# Part of every Windows 10 and 11, on x64 and ARM64. A new name here needs a look at a Windows that has nothing added:
# a machine with developer tools has more than Windows brings.
$script:windowsLibraries = @(
    'advapi32.dll', 'bcrypt.dll', 'bcryptprimitives.dll', 'cfgmgr32.dll', 'combase.dll', 'comctl32.dll', 'crypt32.dll'
    'dnsapi.dll', 'dwmapi.dll', 'dwrite.dll', 'gdi32.dll', 'imm32.dll', 'kernel32.dll', 'msimg32.dll', 'ncrypt.dll'
    'ntdll.dll', 'ole32.dll', 'oleaut32.dll', 'secur32.dll', 'setupapi.dll', 'shell32.dll', 'shlwapi.dll'
    'uiautomationcore.dll', 'user32.dll', 'userenv.dll', 'uxtheme.dll', 'ws2_32.dll'
    'api-ms-win-core-synch-l1-2-0.dll', 'api-ms-win-core-winrt-error-l1-1-0.dll', 'api-ms-win-core-winrt-l1-1-0.dll'
    # The Universal C Runtime, in Windows since 10, under every name it has for programs.
    'api-ms-win-crt-conio-l1-1-0.dll', 'api-ms-win-crt-convert-l1-1-0.dll', 'api-ms-win-crt-environment-l1-1-0.dll'
    'api-ms-win-crt-filesystem-l1-1-0.dll', 'api-ms-win-crt-heap-l1-1-0.dll', 'api-ms-win-crt-locale-l1-1-0.dll'
    'api-ms-win-crt-math-l1-1-0.dll', 'api-ms-win-crt-multibyte-l1-1-0.dll', 'api-ms-win-crt-private-l1-1-0.dll'
    'api-ms-win-crt-process-l1-1-0.dll', 'api-ms-win-crt-runtime-l1-1-0.dll', 'api-ms-win-crt-stdio-l1-1-0.dll'
    'api-ms-win-crt-string-l1-1-0.dll', 'api-ms-win-crt-time-l1-1-0.dll', 'api-ms-win-crt-utility-l1-1-0.dll'
)
# What the installer makes sure is there. Another file of the runtime (msvcp140.dll, vcruntime140_1.dll) comes in the
# same package from Microsoft, but runtime.wxs has to look for it too before it can be named here.
$script:runtimeLibraries = @('vcruntime140.dll')

# What one program is and names: its processor, the version of its linker, and its libraries, those loaded at the start
# and those loaded when first used. A file that isn't a whole 64-bit program is refused.
function Get-Imports([string] $Program) {
    $b = [IO.File]::ReadAllBytes((Resolve-Path -LiteralPath $Program).ProviderPath)
    $u16 = { param($o) [BitConverter]::ToUInt16($b, $o) }
    $u32 = { param($o) [BitConverter]::ToUInt32($b, $o) }
    if ($b.Length -lt 0x40 -or (& $u16 0) -ne 0x5A4D) { throw "not a Windows program" }
    $pe = [int](& $u32 0x3C)
    if ((& $u32 $pe) -ne 0x4550) { throw "not a Windows program" }
    $optional = $pe + 24
    if ((& $u16 $optional) -ne 0x20B) { throw "not a 64-bit program" }
    $sections = $optional + (& $u16 ($pe + 20))
    # Up to the count of the directories below, the first 112 bytes are the same in every 64-bit program.
    if ($sections -lt $optional + 112) { throw "its header is too short" }
    for ($i = 0; $i -lt (& $u16 ($pe + 6)); $i++) {
        $s = $sections + 40 * $i
        if ([long](& $u32 ($s + 20)) + (& $u32 ($s + 16)) -gt $b.Length) { throw "the file is cut short" }
    }
    # Where in the file an address of the loaded program is.
    $at = {
        param([uint32] $address)
        for ($i = 0; $i -lt (& $u16 ($pe + 6)); $i++) {
            $s = $sections + 40 * $i
            $start = & $u32 ($s + 12)
            if ($address -ge $start -and $address -lt $start + (& $u32 ($s + 16))) { return [int]($address - $start + (& $u32 ($s + 20))) }
        }
        throw "address $address is in no section"
    }
    # Directory 1 holds what is loaded at the start, 13 what is loaded when first used: entries of a fixed size, with
    # the address of the name inside, ended by an empty one.
    $count = & $u32 ($optional + 108)
    $libraries = foreach ($kind in @{ Directory = 1; Size = 20; Name = 12 }, @{ Directory = 13; Size = 32; Name = 4 }) {
        if ($count -le $kind.Directory) { continue }
        $table = & $u32 ($optional + 112 + 8 * $kind.Directory)
        if ($table -eq 0) { continue }
        for ($o = & $at $table; ($name = & $u32 ($o + $kind.Name)) -ne 0; $o += $kind.Size) {
            $from = & $at $name
            [Text.Encoding]::ASCII.GetString($b, $from, [Array]::IndexOf($b, [byte]0, $from) - $from).ToLowerInvariant()
        }
    }
    $arch = switch (& $u16 ($pe + 4)) { 0x8664 { 'x64' } 0xAA64 { 'arm64' } default { 'another processor' } }
    [pscustomobject]@{ Arch = $arch; Linker = [version] "$($b[$optional + 2]).$($b[$optional + 3])"; Libraries = @($libraries | Sort-Object -Unique) }
}

# The version of Microsoft's runtime these programs need, as "14.52": at least that of the compiler, says Microsoft, and
# a program's header has two numbers of its linker's. Each program has to be sound, not only the one with the highest.
function Get-RuntimeNeeded([string[]] $Programs, [string] $Arch) {
    $versions = foreach ($program in $Programs) {
        try { $found = Get-Imports $program } catch { throw "${program}: its header can't be read: $($_.Exception.Message)" }
        if ($found.Arch -ne $Arch) { throw "$program is for $($found.Arch), not $Arch" }
        # The registry key, the file's name and Microsoft's addresses in runtime.wxs are those of version 14.
        if ($found.Linker.Major -ne 14 -or $found.Linker.Minor -lt 1) { throw "$program was linked by version $($found.Linker): look at runtime.wxs before going on" }
        $found.Linker
    }
    @($versions | Sort-Object -Descending)[0]
}

# The libraries the program names that are neither Windows' own nor one of `Runtime`. It has to be for `Arch`.
function Get-OtherLibraries([string] $Program, [string] $Arch, [string[]] $Runtime = $script:runtimeLibraries) {
    try { $found = Get-Imports $Program } catch { throw "${Program}: its libraries can't be read: $($_.Exception.Message)" }
    if ($found.Arch -ne $Arch) { throw "$Program is for $($found.Arch), not $Arch" }
    # Every program names at least kernel32.dll: none at all means they weren't read.
    if ('kernel32.dll' -notin $found.Libraries) { throw "${Program}: its libraries can't be read: no kernel32.dll among them" }
    $found.Libraries | Where-Object { $_ -notin $script:windowsLibraries -and $_ -notin $Runtime }
}
function Assert-Libraries([string] $Program, [string] $Arch) {
    $others = @(Get-OtherLibraries $Program $Arch)
    if ($others) { throw "$Program needs $($others -join ', '): Windows doesn't bring it, and the installer doesn't look for it" }
    Write-Output "only libraries Windows brings or the installer looks for: $Program"
}
