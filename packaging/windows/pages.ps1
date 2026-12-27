# SPDX-License-Identifier: GPL-3.0-only
# Goes through the installer's pages (ADR 0034) as a person would, pressing its buttons. Every page has to
# show up, with its words.
#   -Scope user|machine    what to choose on the scope page ("Install just for me" or "Install for everyone"); the
#                          pages after it have to say the same.
#   -Locked user|machine   the scope page must already show this scope, unchangeable: a copy of that scope is
#                          installed. Nothing else can be chosen.
#   -Wander                Back and Next across the scope page, changing the choice, before choosing -Scope: the
#                          choice has to be kept each time.
#   -Until Ready           cancels at the last page before anything is installed, so it changes nothing;
#   -Until Done            installs, and leaves "Start Shellglow now" ticked;
#   -Until Runtime         cancels at the page about Microsoft's runtime, which has to come, show `Address`, and stay at
#                          "Check Again".
#   -Until RuntimeLate     the same page has to come when "Install" is pressed on the last page, instead of a message, and
#                          stay at "Check Again", also after each script of -Runtime.
#   -Until Refused         properties are given as if the pages had run: Windows Installer shows none, and the installer has
#                          to say why it refuses;
#   -Blocked               the installer's script doesn't work. The page about the runtime has to say so, from the start,
#                          instead of that it looked.
#   -Runtime {...}, {...}  the page about Microsoft's runtime (runtime.wxs) has to come, and to stay at "Check Again".
#                          Each script runs while it is open. After the last one "Check Again" has to go on; after an
#                          earlier one the page has to say that the runtime is too old.
#   -AtWelcome {...}       runs while the first page is open.
#   -AtReady {...}         runs while the last page before anything is installed is open, and takes the runtime away: then
#                          "Install" has to be refused, because none is found (or, with -Until RuntimeLate, lead to the page).
#   -Refusal "..."         "Install" has to be refused with a message that says this.
#   -Typed                 properties given on the command line.
#   -Maintenance Repair|Remove  opens the MSI of the version installed, which offers to repair or remove it.
param(
    [Parameter(Mandatory)] [string] $Msi,
    [ValidateSet('Ready', 'Done', 'Runtime', 'RuntimeLate', 'Refused')] [string] $Until = 'Ready',
    [string] $Address,
    [switch] $Blocked,
    [scriptblock[]] $Runtime = @(),
    [scriptblock] $AtWelcome,
    [scriptblock] $AtReady,
    [string] $Refusal = $(if ($AtReady -and $Until -ne 'RuntimeLate') { 'Found: none.' }),
    [string[]] $Typed = @(),
    [ValidateSet('user', 'machine')] [string] $Scope = 'user',
    [ValidateSet('', 'user', 'machine')] [string] $Locked = '',
    [switch] $Wander,
    [ValidateSet('', 'Repair', 'Remove')] [string] $Maintenance = '',
    [string] $Log
)
$ErrorActionPreference = 'Stop'
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class Pages {
    delegate bool Each(IntPtr window, IntPtr data);
    [DllImport("user32.dll")] static extern bool EnumWindows(Each each, IntPtr data);
    [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr parent, Each each, IntPtr data);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] static extern bool IsWindowEnabled(IntPtr window);
    [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr window, uint flags);
    [DllImport("user32.dll")] static extern IntPtr GetDesktopWindow();
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr window, StringBuilder text, int size);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr window, StringBuilder text, int size);
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr window, uint message, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] static extern IntPtr SendMessage(IntPtr window, uint message, IntPtr w, IntPtr l);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr SendMessage(IntPtr window, uint message, IntPtr w, StringBuilder text);
    static string Words(IntPtr window) { var s = new StringBuilder(2048); GetWindowText(window, s, s.Capacity); return s.ToString().Replace("&", ""); }
    // Enabled, and so are the windows it sits in: a radio button of a disabled group can't be pressed. Only the
    // windows it sits in, up to its page: the page that opened a message is disabled while the message is open.
    static bool Enabled(IntPtr window) {
        IntPtr desktop = GetDesktopWindow();
        for (IntPtr w = window; w != IntPtr.Zero && w != desktop; w = GetAncestor(w, 1 /* GA_PARENT */)) if (!IsWindowEnabled(w)) return false;
        return true;
    }
    // What the installer's open pages show: a line for each piece of text or button that can be seen.
    public static List<string> Shown(uint process) { var all = new List<string>(); Walk(process, (w, words) => all.Add(words)); return all; }
    // What is in the fields of the installer's open pages: Windows gives a field's text only when the field is asked.
    public static List<string> Fields(uint process) {
        var all = new List<string>();
        Walk(process, (w, words) => {
            var name = new StringBuilder(64); GetClassName(w, name, name.Capacity);
            if (name.ToString().IndexOf("edit", StringComparison.OrdinalIgnoreCase) < 0) return;
            var text = new StringBuilder(2048); SendMessage(w, 0x000D /* WM_GETTEXT */, (IntPtr)text.Capacity, text); all.Add(text.ToString());
        });
        return all;
    }
    // The control with exactly these words on the page that also shows `on`; zero when there is none yet.
    static IntPtr Find(uint process, string on, string words) {
        IntPtr result = IntPtr.Zero;
        EnumWindows((top, d) => {
            if (!Ours(top, process)) return true;
            bool right = false; IntPtr found = IntPtr.Zero;
            EnumChildWindows(top, (w, e) => {
                if (!IsWindowVisible(w)) return true;
                string text = Words(w);
                if (text.Contains(on)) right = true;
                if (text == words) found = w;
                return true;
            }, IntPtr.Zero);
            if (right && found != IntPtr.Zero) result = found;
            return result == IntPtr.Zero;
        }, IntPtr.Zero);
        return result;
    }
    // Presses the button with these words on the page that also shows `on`. False when there is none yet, or it is
    // disabled.
    public static bool Press(uint process, string on, string button) {
        IntPtr w = Find(process, on, button);
        return w != IntPtr.Zero && Enabled(w) && PostMessage(w, 0x00F5 /* BM_CLICK */, IntPtr.Zero, IntPtr.Zero);
    }
    // -1: no such control on that page yet; else 1 when ticked or chosen, 0 when not, plus 2 when it can be pressed.
    public static int State(uint process, string on, string button) {
        IntPtr w = Find(process, on, button);
        if (w == IntPtr.Zero) return -1;
        int ticked = SendMessage(w, 0x00F0 /* BM_GETCHECK */, IntPtr.Zero, IntPtr.Zero).ToInt32() == 1 ? 1 : 0;
        return ticked + (Enabled(w) ? 2 : 0);
    }
    static bool Ours(IntPtr top, uint process) {
        uint owner; GetWindowThreadProcessId(top, out owner);
        var name = new StringBuilder(64); GetClassName(top, name, name.Capacity);
        return owner == process && IsWindowVisible(top) && name.ToString().StartsWith("MsiDialog");
    }
    static void Walk(uint process, Action<IntPtr, string> each) {
        EnumWindows((top, d) => {
            if (Ours(top, process)) EnumChildWindows(top, (w, e) => { if (IsWindowVisible(w)) each(w, Words(w)); return true; }, IntPtr.Zero);
            return true;
        }, IntPtr.Zero);
    }
}
'@

$arguments = @('/i', "`"$((Resolve-Path $Msi).Path)`"")
$arguments += $Typed
if ($Log) { $arguments += @('/l*v', "`"$Log`"") }
$msiexec = Start-Process msiexec.exe -ArgumentList $arguments -PassThru
$null = $msiexec.Handle # Without it the exit code can be lost.
function Get-Shown { [Pages]::Shown($msiexec.Id) -join ' | ' }
function Step-Page([string] $On, [string] $Button, [int] $Seconds = 60) {
    $end = (Get-Date).AddSeconds($Seconds)
    while (-not [Pages]::Press($msiexec.Id, $On, $Button)) {
        if ($msiexec.HasExited -or (Get-Date) -gt $end) {
            throw "no page with '$On' and a '$Button' button that can be pressed; shown: $(Get-Shown)"
        }
        Start-Sleep -Milliseconds 200
    }
    Write-Output "page: $On, $Button"
}
# Waits for the page with `On`, then checks that it shows each of `Words`. A page with `Never` must not come before it.
function Assert-Page([string] $On, [string[]] $Words = @(), [int] $Seconds = 60, [string] $Never = '') {
    $end = (Get-Date).AddSeconds($Seconds)
    while (-not ((Get-Shown) -match [regex]::Escape($On))) {
        if ($msiexec.HasExited -or (Get-Date) -gt $end -or ($Never -and (Get-Shown) -match [regex]::Escape($Never))) { throw "no page with '$On'; shown: $(Get-Shown)" }
        Start-Sleep -Milliseconds 200
    }
    # A page's text can follow its title by a moment.
    Start-Sleep -Milliseconds 300
    $shown = Get-Shown
    foreach ($w in $Words) { if ($shown -notmatch [regex]::Escape($w)) { throw "'$On' doesn't show '$w'; shown: $shown" } }
}
function Assert-NotShown([string[]] $Words) {
    $shown = Get-Shown
    foreach ($w in $Words) { if ($shown -match [regex]::Escape($w)) { throw "the page shows '$w' too early; shown: $shown" } }
}
$refused = 'Shellglow needs the Microsoft Visual C++ v14 Redistributable'
$runtimePage = "Shellglow needs Microsoft's Visual C++ runtime"
$cannotLook = "didn't let the installer look again"
$looked = 'Checked again'
$scopePage = 'Who should use Shellglow'
$me = 'Install just for me'
$everyone = 'Install for everyone'
# The scope page shows `Chosen` as chosen; `Open`: either can still be chosen.
function Assert-Scope([string] $Chosen, [bool] $Open) {
    Assert-Page $scopePage @($me, $everyone, 'Administrator privileges are required')
    $end = (Get-Date).AddSeconds(10)
    while ($true) {
        $states = @{ user = [Pages]::State($msiexec.Id, $scopePage, $me); machine = [Pages]::State($msiexec.Id, $scopePage, $everyone) }
        # Names unlike the parameters': PowerShell's names ignore case, so $chosen would be $Chosen.
        $other = if ($Chosen -eq 'user') { 'machine' } else { 'user' }
        $isChosen = ($states[$Chosen] -band 1) -eq 1 -and ($states[$other] -band 1) -eq 0
        $bothOpen = ($states.user -band 2) -eq 2 -and ($states.machine -band 2) -eq 2
        $bothClosed = ($states.user -band 2) -eq 0 -and ($states.machine -band 2) -eq 0
        if ($isChosen -and (($Open -and $bothOpen) -or (-not $Open -and $bothClosed))) { break }
        if ((Get-Date) -gt $end) { throw "the scope page should show '$Chosen' chosen and $(if ($Open) { 'open' } else { 'locked' }); states $($states | ConvertTo-Json -Compress); shown: $(Get-Shown)" }
        Start-Sleep -Milliseconds 200
    }
    Write-Output "scope page: $Chosen, $(if ($Open) { 'open' } else { 'locked' })"
}
# The page about the runtime is there, with its address and buttons, stays at "Check Again", and ends with Cancel.
# "Check Again" is pressed twice, and once more after each script of `Meanwhile`.
function Step-RuntimePage([string] $Never = '', [scriptblock[]] $Meanwhile = @()) {
    $buttons = 'Download from Microsoft', 'Check Again', 'Cancel'
    Assert-Page $runtimePage (@("doesn't have the Microsoft Visual C++ v14 Redistributable") + $buttons) -Never $Never
    foreach ($button in $buttons) { if ([Pages]::State($msiexec.Id, $runtimePage, $button) -lt 2) { throw "'$button' can't be pressed" } }
    $field = [Pages]::Fields($msiexec.Id) -join ' | '
    if ($Address -and $field -cne $Address) { throw "the page sends people to '$field', not to $Address" }
    # Nothing was checked again yet, but a script that doesn't work is known already.
    Assert-NotShown (@($looked) + @(if (-not $Blocked) { $cannotLook }))
    foreach ($do in @({}, {}) + $Meanwhile) {
        & $do
        if ($Blocked) { Assert-Page $runtimePage @($cannotLook) }
        Step-Page $runtimePage 'Check Again'
        if ($Blocked) { Start-Sleep -Seconds 1; Assert-NotShown $looked } else { Assert-Page $looked @($runtimePage); Assert-NotShown $cannotLook }
    }
    Assert-Page $runtimePage
    Step-Page $runtimePage 'Cancel'
    Step-Page 'interrupted' 'Finish'
}

try {
    if ($Maintenance) {
        # The MSI of the version installed: repair or remove, then the same last page.
        Step-Page 'Welcome to the Shellglow' 'Next'
        $button = if ($Maintenance -eq 'Repair') { 'Repair' } else { 'Remove' }
        Step-Page 'Change, repair, or remove installation' $button
        Step-Page "Ready to $($Maintenance.ToLowerInvariant()) Shellglow" $button 60
        $last = if ($Maintenance -eq 'Repair') { 'Shellglow is ready' } else { 'Shellglow was removed' }
        Step-Page $last 'Finish' 300
    } elseif ($Until -eq 'Refused') {
        Assert-Page $refused @('Found: none.', 'Nothing was changed.') -Never 'Welcome to the Shellglow'
        Step-Page $refused 'OK'
    } elseif ($Until -eq 'Runtime') {
        if ($AtWelcome) { Assert-Page 'Welcome to the Shellglow'; & $AtWelcome }
        Step-Page 'Welcome to the Shellglow' 'Next'
        Step-RuntimePage
    } else {
        if ($AtWelcome) { Assert-Page 'Welcome to the Shellglow'; & $AtWelcome }
        Step-Page 'Welcome to the Shellglow' 'Next'
        if ($Until -ne 'RuntimeLate') {
            if ($Runtime) {
                Step-Page $runtimePage 'Check Again'
                Assert-Page $looked @($runtimePage, "doesn't have the Microsoft Visual C++ v14 Redistributable")
            }
            for ($i = 0; $i -lt $Runtime.Count; $i++) {
                & $Runtime[$i]
                Step-Page $runtimePage 'Check Again'
                if ($i -lt $Runtime.Count - 1) { Assert-Page 'has an older Microsoft Visual C++ v14 Redistributable' @($runtimePage) }
            }
        }
        if ($Locked) {
            Assert-Scope $Locked $false
            $kept = if ($Locked -eq 'user') { 'already installed just for you' } else { 'already installed for everyone' }
            Assert-Page $scopePage @($kept)
            $Scope = $Locked
        } else {
            Assert-Scope 'user' $true
            if ($Wander) {
                # Back and forth, changing the choice: each time the page comes back with it kept.
                Step-Page $scopePage 'Back'
                Step-Page 'Welcome to the Shellglow' 'Next'
                Assert-Scope 'user' $true
                Step-Page $scopePage $everyone
                Assert-Scope 'machine' $true
                Step-Page $scopePage 'Next'
                Step-Page 'Licence' 'Back'
                Assert-Scope 'machine' $true
                Step-Page $scopePage $me
                Assert-Scope 'user' $true
                Step-Page $scopePage 'Next'
                Step-Page 'Licence' 'Back'
                Assert-Scope 'user' $true
            }
            if ($Scope -eq 'machine') { Step-Page $scopePage $everyone }
            Assert-Scope $Scope $true
        }
        Step-Page $scopePage 'Next'
        Step-Page 'Licence' 'Next'
        $updates = if ($Scope -eq 'user') { 'once a day, Shellglow asks GitHub' } else { "doesn't look for updates" }
        Assert-Page 'What leaves your computer' @($updates)
        Step-Page 'What leaves your computer' 'Next'
        $ready = if ($Scope -eq 'user') { 'will be installed just for you' } else { 'will be installed for everyone' }
        Assert-Page 'Ready to install Shellglow' @($ready)
        if ($Refusal) {
            if ($AtReady) { & $AtReady }
            Step-Page 'Ready to install Shellglow' 'Install'
            Assert-Page $Refusal @(if ($AtReady) { $refused; 'Nothing was changed.' } else { 'so nothing was changed' }) 120 -Never 'Shellglow is ready'
            Step-Page $Refusal 'OK'
            Step-Page 'ended prematurely' 'Finish'
        } elseif ($Until -eq 'RuntimeLate') {
            if ($AtReady) { & $AtReady }
            Step-Page 'Ready to install Shellglow' 'Install'
            Step-RuntimePage -Never $refused -Meanwhile $Runtime
        } elseif ($Until -eq 'Ready') {
            Step-Page 'Ready to install Shellglow' 'Cancel'
            Step-Page 'Are you sure you want to cancel' 'Yes'
            Step-Page 'interrupted' 'Finish'
        } else {
            Step-Page 'Ready to install Shellglow' 'Install'
            Step-Page 'Shellglow is ready' 'Finish' 300
        }
    }
    if (-not $msiexec.WaitForExit(60000)) { throw 'the installer stayed open' }
    $expected = if ($Refusal -or $Until -eq 'Refused') { 1603 } elseif ($Until -ne 'Done' -and -not $Maintenance) { 1602 } else { 0 }
    if ($msiexec.ExitCode -ne $expected) { throw "the installer ended with $($msiexec.ExitCode), not $expected" }
} finally {
    if (-not $msiexec.HasExited) { $msiexec.Kill() }
}
