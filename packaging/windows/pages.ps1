# SPDX-License-Identifier: GPL-3.0-only
# Goes through the installer's pages (ADR 0034) as a person would, pressing its buttons. Every page has to show up,
# with its words. -Until Ready cancels at the last page before anything is installed, so it changes nothing;
# -Until Done installs, and leaves "Start Shellglow now" ticked.
param(
    [Parameter(Mandatory)] [string] $Msi,
    [ValidateSet('Ready', 'Done')] [string] $Until = 'Ready'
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
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr window, StringBuilder text, int size);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr window, StringBuilder text, int size);
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr window, uint message, IntPtr w, IntPtr l);
    static string Words(IntPtr window) { var s = new StringBuilder(2048); GetWindowText(window, s, s.Capacity); return s.ToString().Replace("&", ""); }
    // What the installer's open pages show: a line for each piece of text or button that can be seen.
    public static List<string> Shown(uint process) { var all = new List<string>(); Walk(process, (w, words) => all.Add(words)); return all; }
    // Presses the button with these words on the page that also shows `on`. False when there is none yet.
    public static bool Press(uint process, string on, string button) {
        bool done = false;
        EnumWindows((top, d) => {
            if (!Ours(top, process)) return true;
            bool right = false; IntPtr found = IntPtr.Zero;
            EnumChildWindows(top, (w, e) => {
                if (!IsWindowVisible(w)) return true;
                string words = Words(w);
                if (words.Contains(on)) right = true;
                if (words == button && IsWindowEnabled(w)) found = w;
                return true;
            }, IntPtr.Zero);
            if (right && found != IntPtr.Zero) done = PostMessage(found, 0x00F5 /* BM_CLICK */, IntPtr.Zero, IntPtr.Zero);
            return !done;
        }, IntPtr.Zero);
        return done;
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

$msiexec = Start-Process msiexec.exe -ArgumentList @('/i', "`"$((Resolve-Path $Msi).Path)`"") -PassThru
function Step-Page([string] $On, [string] $Button, [int] $Seconds = 60) {
    $end = (Get-Date).AddSeconds($Seconds)
    while (-not [Pages]::Press($msiexec.Id, $On, $Button)) {
        if ($msiexec.HasExited -or (Get-Date) -gt $end) {
            throw "no page with '$On' and a '$Button' button; shown: $([Pages]::Shown($msiexec.Id) -join ' | ')"
        }
        Start-Sleep -Milliseconds 200
    }
    Write-Output "page: $On"
}
try {
    Step-Page 'Welcome to the Shellglow' 'Next'
    Step-Page 'Licence' 'Next'
    Step-Page 'What leaves your computer' 'Next'
    if ($Until -eq 'Ready') {
        Step-Page 'Ready to install Shellglow' 'Cancel'
        Step-Page 'Are you sure you want to cancel' 'Yes'
        Step-Page 'interrupted' 'Finish'
    } else {
        Step-Page 'Ready to install Shellglow' 'Install'
        Step-Page 'Shellglow is ready' 'Finish' 300
    }
    if (-not $msiexec.WaitForExit(60000)) { throw 'the installer stayed open' }
    $expected = if ($Until -eq 'Ready') { 1602 } else { 0 }
    if ($msiexec.ExitCode -ne $expected) { throw "the installer ended with $($msiexec.ExitCode), not $expected" }
} finally {
    if (-not $msiexec.HasExited) { $msiexec.Kill() }
}
