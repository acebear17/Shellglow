// SPDX-License-Identifier: GPL-3.0-only
//! What may be done with a file when someone opens it: show it, edit it, or neither.

use crate::{Error, Result};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// With the system's own program for it.
    Show,
    /// In a plain editor: opened any other way it would run.
    Edit,
}

/// Plain text that runs when it is opened.
const SCRIPTS: &[&str] = &[
    "bat",
    "cmd",
    "ps1",
    "psm1",
    "psd1",
    "ps1xml",
    "vbs",
    "vbe",
    "js",
    "jse",
    "mjs",
    "ws",
    "wsf",
    "wsh",
    "reg",
    "inf",
    "sct",
    "wsc",
    "py",
    "pyw",
    "pl",
    "rb",
    "sh",
    "csh",
    "ksh",
    "zsh",
    "bash",
    "fish",
    "php",
    "hta",
    "desktop",
    "command",
    "lua",
    "tcl",
    "r",
    "ahk",
    "au3",
    "rdp",
    "theme",
    // macOS: Terminal runs .tool like .command, and a .terminal file can hold a command to run; the location
    // files open what they point to, and a configuration profile offers to install itself.
    "tool",
    "terminal",
    "webloc",
    "inetloc",
    "fileloc",
    "vncloc",
    "ftploc",
    "afploc",
    "mailloc",
    "mobileconfig",
    "applescript",
    // Web pages run their scripts in a browser, outside its protections for sites.
    "html",
    "htm",
    "xhtml",
    "xht",
    "shtml",
    "svg",
    "mht",
    "mhtml",
];
/// Things that do something other than show themselves.
const PROGRAMS: &[&str] = &[
    "exe",
    "com",
    "scr",
    "pif",
    "cpl",
    "msi",
    "msp",
    "mst",
    "msc",
    "msu",
    "msix",
    "msixbundle",
    "appx",
    "appxbundle",
    "appinstaller",
    "application",
    "appref-ms",
    "gadget",
    "jar",
    "jnlp",
    "class",
    "pyz",
    "pyzw",
    "pyc",
    "pyo",
    "lnk",
    "url",
    "scf",
    "library-ms",
    "search-ms",
    "searchconnector-ms",
    "settingcontent-ms",
    "diagcab",
    "cab",
    "chm",
    "hlp",
    "iso",
    "img",
    "vhd",
    "vhdx",
    "wsb",
    "xll",
    "xlam",
    "xla",
    "wll",
    "dll",
    "ocx",
    "sys",
    "drv",
    "appimage",
    "run",
    "flatpakref",
    "flatpak",
    "snap",
    "deb",
    "rpm",
    "workflow",
    "app",
    "pkg",
    "dmg",
    "osx",
    "action",
    // Office files that carry macros, and Access, OneNote and query files that run or fetch on opening.
    "docm",
    "dotm",
    "xlsm",
    "xltm",
    "xlsb",
    "xlm",
    "pptm",
    "potm",
    "ppsm",
    "sldm",
    "ppam",
    "accde",
    "accdb",
    "accdr",
    "accdt",
    "mdb",
    "mde",
    "mda",
    "ade",
    "adp",
    "one",
    "onepkg",
    "iqy",
    "rqy",
    "dqy",
    "oqy",
    "slk",
    "website",
    "xbap",
    "vsto",
];

/// Files only a Mac runs or installs by opening them: installers and disk images, compiled AppleScript, Shortcuts
/// and Automator files, and web archives, which show a page with its scripts. Elsewhere these names are ordinary
/// files.
const MAC_PROGRAMS: &[&str] = &["mpkg", "sparseimage", "scpt", "shortcut", "wflow", "webarchive"];
/// Folders a Mac takes for bundles it runs or installs: installers, system extensions and the like. As files they
/// are ordinary, on a Mac too (a systemd unit ends in .service).
const MAC_BUNDLES: &[&str] = &[
    "sparsebundle",
    "prefpane",
    "kext",
    "saver",
    "bundle",
    "plugin",
    "scptd",
    "service",
    "appex",
    "xpc",
    "component",
    "qlgenerator",
    "colorpicker",
    "osax",
    "mdimporter",
];

/// How a file may be opened. A program isn't opened at all. A link opens what it points to, so that is judged too:
/// `notes.txt` pointing at an installer is an installer.
pub fn how(path: &Path) -> Result<How> {
    let own = named(path)?;
    if !path.is_symlink() {
        return Ok(own);
    }
    let Ok(target) = std::fs::canonicalize(path) else { return Ok(own) };
    let theirs = named(&target)?;
    Ok(if own == How::Edit || theirs == How::Edit { How::Edit } else { How::Show })
}

/// How a file may be opened, by its own name and what it holds.
fn named(path: &Path) -> Result<How> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    // Windows ignores dots and spaces at the end.
    let plain = name.trim_end_matches(['.', ' ']).to_lowercase();
    let ending = plain.rsplit_once('.').map_or("", |(_, e)| e);
    let mac_program = cfg!(target_os = "macos")
        && (MAC_PROGRAMS.contains(&ending) || (MAC_BUNDLES.contains(&ending) && path.is_dir()));
    if PROGRAMS.contains(&ending) || mac_program || plain.contains(':') || is_runnable(&plain) {
        return Err(Error::Unsupported(name));
    }
    if SCRIPTS.contains(&ending) {
        return Ok(How::Edit);
    }
    // A name says little on Linux: what is inside, and whether it may run, says more.
    match inside(path) {
        Inside::Program => Err(Error::Unsupported(name)),
        Inside::Script => Ok(How::Edit),
        Inside::Other => Ok(How::Show),
    }
}

enum Inside {
    Program,
    Script,
    Other,
}

/// What the start of a file and its permissions say it is. A file that can't be read is left to its name.
fn inside(path: &Path) -> Inside {
    use std::io::Read;
    let mut head = Vec::with_capacity(8);
    let _ = std::fs::File::open(path).and_then(|f| f.take(8).read_to_end(&mut head));
    // Linux and Windows programs, then the Mac's: 32- and 64-bit either way round.
    const MACH_O: [&[u8]; 4] =
        [b"\xfe\xed\xfa\xce", b"\xfe\xed\xfa\xcf", b"\xce\xfa\xed\xfe", b"\xcf\xfa\xed\xfe"];
    // A universal Mac program starts as a Java class does (or one byte on, with 64-bit offsets); then comes how many
    // programs it holds, a handful, where a class has its version, 45 or more.
    let universal = (head.starts_with(b"\xca\xfe\xba\xbe") || head.starts_with(b"\xca\xfe\xba\xbf"))
        && head
            .get(4..8)
            .and_then(|n| <[u8; 4]>::try_from(n).ok())
            .is_some_and(|n| u32::from_be_bytes(n) < 45);
    if head.starts_with(b"\x7fELF")
        || head.starts_with(b"MZ")
        || MACH_O.iter().any(|m| head.starts_with(m))
        || universal
    {
        return Inside::Program;
    }
    // A Finder alias opens what it points to, which only the Mac can tell.
    if cfg!(target_os = "macos") && head.starts_with(b"book\0\0\0\0") {
        return Inside::Program;
    }
    if head.starts_with(b"#!") || may_run(path) {
        return Inside::Script;
    }
    Inside::Other
}

/// Whether the system would run it as a program (Unix's permission to run).
#[cfg(unix)]
fn may_run(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}
#[cfg(not(unix))]
fn may_run(_: &Path) -> bool {
    false
}

/// What this Windows itself runs by its ending, beyond the usual.
fn is_runnable(name: &str) -> bool {
    let Some(list) = std::env::var_os("PATHEXT").filter(|_| cfg!(windows)) else { return false };
    let list = list.to_string_lossy().to_lowercase();
    list.split(';')
        .filter(|e| e.len() > 1 && name.ends_with(*e))
        .any(|e| !SCRIPTS.contains(&e.trim_start_matches('.')))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_runs_by_being_opened() {
        for p in [
            "a.exe",
            "a.EXE",
            "a.exe. ",
            "x.pyz",
            "y.lnk",
            "a.txt:evil.exe",
            "b.appinstaller",
            "c.app",
            "d.pkg",
        ] {
            assert!(how(Path::new(p)).is_err(), "{p}");
        }
        // What only a Mac runs by opening it is refused there; elsewhere it is an ordinary file.
        let mac = cfg!(target_os = "macos");
        for p in ["d.mpkg", "e.sparseimage", "g.scpt", "h.shortcut", "i.webarchive"] {
            assert_eq!(how(Path::new(p)).is_err(), mac, "{p}");
        }
        // A bundle's ending on a file is only a name, on a Mac too.
        for p in ["nginx.service", "c.prefpane", "d.plugin"] {
            assert!(how(Path::new(p)).is_ok(), "{p}");
        }
        for p in [
            "a.js",
            "run.BAT",
            "x.desktop",
            "a.ps1",
            "a.terminal",
            "b.tool",
            "c.webloc",
            "d.inetloc",
            "e.vncloc",
            "f.mobileconfig",
            "g.applescript",
        ] {
            assert_eq!(how(Path::new(p)).unwrap(), How::Edit, "{p}");
        }
        for p in ["notes.txt", "picture.png", "nginx.conf", "Makefile", ".bashrc", "report.docx", "data.xlsx"]
        {
            assert_eq!(how(Path::new(p)).unwrap(), How::Show, "{p}");
        }
    }

    #[test]
    fn documents_with_macros_and_shortcuts_are_not_opened() {
        for p in [
            "a.docm",
            "a.xlsm",
            "a.pptm",
            "a.dotm",
            "a.xltm",
            "a.ppam",
            "a.accde",
            "a.mdb",
            "a.one",
            "a.iqy",
            "a.slk",
            "a.website",
            "a.XLSM",
            "a.potm",
            "a.ppsm",
            "a.sldm",
            "a.xlsb",
            "a.accdb",
            "a.rqy",
        ] {
            assert!(how(Path::new(p)).is_err(), "{p}");
        }
    }

    #[test]
    fn web_pages_open_as_text() {
        for p in ["index.html", "a.HTM", "logo.svg", "saved.mht", "saved.mhtml", "a.xhtml"] {
            assert_eq!(how(Path::new(p)).unwrap(), How::Edit, "{p}");
        }
    }

    #[test]
    fn what_is_inside_counts_more_than_the_name() {
        let dir = std::env::temp_dir().join(format!("shellglow-launch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |name: &str, body: &[u8]| {
            let p = dir.join(name);
            std::fs::write(&p, body).unwrap();
            p
        };
        assert!(how(&file("tool", b"\x7fELF\x02\x01")).is_err());
        assert!(how(&file("setup.txt", b"MZ\x90\x00")).is_err());
        assert!(how(&file("mac-tool", b"\xcf\xfa\xed\xfe\x07\x00")).is_err());
        assert!(how(&file("universal", b"\xca\xfe\xba\xbe\x00\x00\x00\x02")).is_err());
        assert!(how(&file("universal64", b"\xca\xfe\xba\xbf\x00\x00\x00\x02")).is_err());
        // A folder with a bundle's ending is one only on a Mac.
        let bundle = dir.join("Thing.appex");
        std::fs::create_dir_all(&bundle).unwrap();
        assert_eq!(how(&bundle).is_err(), cfg!(target_os = "macos"));
        // A Java class starts the same way, with its version after: without its name, it is only shown.
        assert_eq!(how(&file("Main", b"\xca\xfe\xba\xbe\x00\x00\x00\x41")).unwrap(), How::Show);
        assert_eq!(how(&file("deploy", b"#!/bin/sh\necho")).unwrap(), How::Edit);
        assert_eq!(how(&file("notes", b"hello")).unwrap(), How::Show);
        assert_eq!(how(&file("empty", b"")).unwrap(), How::Show);
        // A Finder alias opens what it points to.
        assert_eq!(how(&file("alias", b"book\0\0\0\0mark\0\0\0\0")).is_err(), cfg!(target_os = "macos"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let p = file("runs", b"echo hi");
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
            assert_eq!(how(&p).unwrap(), How::Edit);
            // A link is what it points to: a document's name on an installer or a launcher is no disguise.
            let pkg = file("setup.pkg", b"xar!");
            let launcher = file("x.desktop", b"[Desktop Entry]");
            let (to_pkg, to_launcher) = (dir.join("notes.txt"), dir.join("readme.md"));
            std::os::unix::fs::symlink(&pkg, &to_pkg).unwrap();
            std::os::unix::fs::symlink(&launcher, &to_launcher).unwrap();
            assert!(how(&to_pkg).is_err());
            assert_eq!(how(&to_launcher).unwrap(), How::Edit);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
