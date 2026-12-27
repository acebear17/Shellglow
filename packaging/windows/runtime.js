// SPDX-License-Identifier: GPL-3.0-only
// Looks for Microsoft's runtime anew, for the page about it (runtime.wxs): before the page opens and at "Check Again".
// Windows Installer searches once in a session and repeats that answer afterwards, so this reads the same two places
// with Windows Installer's own functions and sets the same properties. It also finds the language Windows shows its
// windows in. It only reads: no network, no other program, nothing written. RUNTIMECHECKED says that it has looked. Where
// scripts are blocked it isn't set: the page stays, in English, and says to open the installer again.
// Windows Installer runs the file from top to bottom and calls nothing in it by name: since Windows 11 24H2 what a script
// defines may be gone once it has ended.
function read(root, key, name) {
    try { return String(Session.Installer.RegistryValue(root, key, name)); } catch (missing) { return ""; }
}
var file = Session.Property("System64Folder") + "vcruntime140.dll", version = "";
var key = "SOFTWARE\\Microsoft\\VisualStudio\\14.0\\VC\\Runtimes\\" + Session.Property("SHELLGLOW_RUNTIME_ARCH");
try { version = Session.Installer.FileVersion(file); } catch (missing) { version = ""; }
var has = version.split("."), needs = Session.Property("SHELLGLOW_RUNTIME_NEEDED").split(".");
var major = Number(has[0]) - Number(needs[0]);
var enough = major > 0 || (major === 0 && Number(has[1]) >= Number(needs[1]));
var mark = read(2 /* HKLM */, key, "Installed");
Session.Property("SHELLGLOW_RUNTIME_ANY") = version ? file : "";
Session.Property("SHELLGLOW_RUNTIME_FILE") = version && enough ? file : "";
Session.Property("SHELLGLOW_RUNTIME_MARK") = mark ? "#" + mark : "";
Session.Property("SHELLGLOW_RUNTIME_VERSION") = read(2 /* HKLM */, key, "Version");
Session.Property("RUNTIMECHECKED") = "1";
var languages = read(1 /* HKCU */, "Control Panel\\Desktop", "PreferredUILanguages") ||
    read(1, "Control Panel\\Desktop\\MuiCached", "MachinePreferredUILanguages");
var first = /[a-z]{2,3}(?=-|\s|$)/i.exec(languages);
Session.Property("RUNTIMELANGUAGE") = first ? first[0].toLowerCase() : "";
