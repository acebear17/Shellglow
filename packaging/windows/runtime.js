// SPDX-License-Identifier: GPL-3.0-only
// Looks for Microsoft's runtime (runtime.wxs): when the installer is opened by hand, before the page about it comes, at
// "Check Again", and once more when the pages are done, right before anything is changed. Windows Installer searches once
// in a session and repeats that answer afterwards, so this reads the same two places with Windows Installer's own
// functions. It also finds the language Windows shows its windows in. It only reads: no network, no other program, nothing
// written.
// Its answer is SHELLGLOW_RUNTIME_LOOK, which is emptied before each run and written by the last line, once everything
// that can fail is done. Nothing else it sets lets anybody go on. Where scripts are blocked, or this one fails anywhere,
// there is no answer.
//   ready    it is there and new enough
//   old      it is there and too old
//   missing  it isn't there, or not registered for this processor
//   unread   it couldn't be read, which says nothing about whether it is there
// Windows Installer runs the file from top to bottom and calls nothing in it by name: since Windows 11 24H2 what a script
// defines may be gone once it has ended.
var installer = Session.Installer;
// "" when there is no such value, which Windows Installer answers with an error of its own; null after any other error.
function read(root, key, name) {
    try { return String(installer.RegistryValue(root, key, name)); } catch (error) { return error.number === -2146828279 /* 0x800A0009 */ ? "" : null; }
}
var folder = Session.Property("System64Folder"), version = "";
if (installer.FileAttributes(folder + "vcruntime140.dll") !== -1) {
    try { version = String(installer.FileVersion(folder + "vcruntime140.dll") || "0.0"); } catch (error) { version = null; }
} else if (installer.FileAttributes(folder) === -1) {
    version = null;
}
var key = "SOFTWARE\\Microsoft\\VisualStudio\\14.0\\VC\\Runtimes\\" + Session.Property("SHELLGLOW_RUNTIME_ARCH");
var mark = read(2 /* HKLM */, key, "Installed"), registered = read(2, key, "Version");
var has = String(version).split("."), needs = Session.Property("SHELLGLOW_RUNTIME_NEEDED").split(".");
var major = Number(has[0]) - Number(needs[0]);
var enough = major > 0 || (major === 0 && Number(has[1]) >= Number(needs[1]));
var look = "missing";
if (version === null || mark === null || registered === null) { look = "unread"; }
else if (enough && mark === "1") { look = "ready"; }
else if (version && !enough && registered) { look = "old"; }
// The page is in English where the language can't be read: that is no reason to stop.
var languages = read(1 /* HKCU */, "Control Panel\\Desktop", "PreferredUILanguages") ||
    read(1, "Control Panel\\Desktop\\MuiCached", "MachinePreferredUILanguages") || "";
var first = /^\W*(de|es|fr|pt)(?![a-z])/i.exec(languages);
Session.Property("RuntimeLanguage") = first ? first[1].toLowerCase() : "en";
// For the log.
Session.Property("RuntimeFound") = look === "missing" ? "none" : registered || "none";
Session.Property("SHELLGLOW_RUNTIME_LOOK") = look;
