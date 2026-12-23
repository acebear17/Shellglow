// SPDX-License-Identifier: GPL-3.0-only
//! The system around the window: clipboard, language, file pickers and other programs.

use shellglow_core::launch::{self, How};
use shellglow_core::model::{Host, Protocol};
use shellglow_core::{Error, Result};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

/// Kept open: on some systems what was copied is gone when it closes.
static CLIPBOARD: Mutex<Option<arboard::Clipboard>> = Mutex::new(None);

fn with_clipboard<T>(
    f: impl FnOnce(&mut arboard::Clipboard) -> std::result::Result<T, arboard::Error>,
) -> Option<T> {
    let mut kept = CLIPBOARD.lock().unwrap_or_else(PoisonError::into_inner);
    if kept.is_none() {
        *kept = arboard::Clipboard::new().ok();
    }
    f(kept.as_mut()?).ok()
}
#[cfg(not(test))]
pub fn set_clipboard(text: &str) -> bool {
    with_clipboard(|c| c.set_text(text)).is_some()
}
#[cfg(test)]
thread_local! {
    /// What a test copied last: the clipboard belongs to whoever runs it.
    pub static COPIED: std::cell::RefCell<String> = std::cell::RefCell::default();
}
#[cfg(test)]
pub fn set_clipboard(text: &str) -> bool {
    COPIED.set(text.into());
    true
}
/// Copy something that opens a door (an address with a key in it): kept out of the system's clipboard history
/// and its cloud sync, and taken off the clipboard after a while if it is still there.
pub fn set_secret_clipboard(text: &str, for_how_long: std::time::Duration) -> bool {
    let copied = with_clipboard(|c| {
        #[cfg(windows)]
        {
            use arboard::SetExtWindows;
            c.set().exclude_from_history().exclude_from_cloud().exclude_from_monitoring().text(text)
        }
        // The mark KDE's and others' clipboard histories leave out.
        #[cfg(target_os = "linux")]
        {
            use arboard::SetExtLinux;
            c.set().exclude_from_history().text(text)
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        c.set_text(text)
    })
    .is_some();
    if copied {
        let kept = shellglow_core::secret::Secret::new(text);
        let _ = std::thread::Builder::new().name("clipboard".into()).spawn(move || {
            std::thread::sleep(for_how_long);
            if clipboard().is_some_and(|now| now == kept.expose()) {
                let _ = with_clipboard(arboard::Clipboard::clear);
            }
        });
    }
    copied
}
pub fn clipboard() -> Option<String> {
    with_clipboard(arboard::Clipboard::get_text).filter(|t| !t.is_empty())
}

/// A file picker that is open. While it is, another isn't opened (on Linux it isn't held to the window, so a
/// second press would open a second one): that one is answered as if nothing was picked.
pub(crate) struct Picking;
static PICKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
impl Picking {
    pub(crate) fn begin() -> Option<Self> {
        (!PICKING.swap(true, std::sync::atomic::Ordering::SeqCst)).then_some(Picking)
    }
}
impl Drop for Picking {
    fn drop(&mut self) {
        PICKING.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}

pub async fn pick_file() -> Option<PathBuf> {
    let _one = Picking::begin()?;
    rfd::AsyncFileDialog::new().pick_file().await.map(|f| f.path().to_path_buf())
}
/// Pick a file of some kinds; any file can still be chosen.
pub async fn pick_kind(name: &str, kinds: &[&str]) -> Option<PathBuf> {
    let _one = Picking::begin()?;
    let mut d = rfd::AsyncFileDialog::new();
    if !kinds.is_empty() && any_file_can_be_shown().await {
        d = d.add_filter(name, kinds).add_filter("*", &["*"]);
    }
    d.pick_file().await.map(|f| f.path().to_path_buf())
}
/// Whether a picker here has a filter that really shows any file. Outside Windows and the Linux desktop portal it
/// becomes `*.*`, which hides files without a dot in their name (a key file often has none): there, every file is
/// shown instead.
async fn any_file_can_be_shown() -> bool {
    #[cfg(target_os = "linux")]
    return tokio::task::spawn_blocking(shellglow_osbind::portal_picks_files).await.unwrap_or(false);
    #[cfg(not(target_os = "linux"))]
    return cfg!(windows);
}
pub async fn pick_folder() -> Option<PathBuf> {
    let _one = Picking::begin()?;
    rfd::AsyncFileDialog::new().pick_folder().await.map(|f| f.path().to_path_buf())
}
pub async fn pick_save(name: &str) -> Option<PathBuf> {
    let _one = Picking::begin()?;
    rfd::AsyncFileDialog::new().set_file_name(name).save_file().await.map(|f| f.path().to_path_buf())
}

// What went wrong here, kept readable in a log and said in the person's language by `Ui::explain` (through
// `words`).
const LINK_KIND: &str = "that kind of link isn't opened";
const NOT_AN_ADDRESS: &str = "that isn't an address";
const NOT_INSTALLED: &str = " isn't installed";
const NO_EDITOR: &str = "a text editor";
use shellglow_core::macros::{UNSAFE_HOST, UNSAFE_USER};

/// Whether opening failed for want of an editor, not because the file is a program.
pub fn no_editor(unsupported: &str) -> bool {
    unsupported == NO_EDITOR
}

/// The `Words.say` key, and what goes in it, for an error made here; `None` for any other.
pub fn words(e: &Error) -> Option<(&'static str, &str)> {
    match e {
        Error::Denied(m) if m == LINK_KIND => Some(("link-kind", "")),
        Error::Invalid(m) if m == NOT_AN_ADDRESS => Some(("not_an_address", "")),
        Error::Unsupported(m) if m == NO_EDITOR => Some(("no-editor", "")),
        Error::Invalid(m) if m == UNSAFE_HOST => Some(("unsafe-host", "${HOST}")),
        Error::Invalid(m) if m == UNSAFE_USER => Some(("unsafe-user", "${USER}")),
        // A program's own name, which has no spaces in it.
        Error::Unsupported(m) => m
            .strip_suffix(NOT_INSTALLED)
            .filter(|p| !p.is_empty() && !p.contains(' '))
            .map(|p| ("not-installed", p)),
        _ => None,
    }
}

/// Open a link or a file with the system's own program. Only plain kinds of link are opened.
pub fn open_link(target: &str) -> Result<()> {
    let ok = ["https://", "http://", "mailto:", "ftp://"].iter().any(|s| target.starts_with(s));
    if !ok {
        return Err(Error::Denied(LINK_KIND.into()));
    }
    webbrowser::open(target).map_err(|e| Error::Connect(e.to_string()))
}

/// Show a folder in the system's file manager.
pub fn open_folder(path: &Path) -> Result<()> {
    if !path.is_dir() {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        return Err(Error::NotFound(name));
    }
    let mut command = std::process::Command::new(OPENER);
    #[cfg(windows)]
    {
        // Explorer reads the rest of its line by itself; a path never has quotes in it.
        use std::os::windows::process::CommandExt;
        command.raw_arg(format!("\"{}\"", path.to_string_lossy().replace('/', "\\")));
    }
    #[cfg(not(windows))]
    {
        // macOS opens a folder that is a bundle (an app, a plug-in, an installer) as what it is: such a folder,
        // and any whose name has an ending, is only shown in its own folder, never opened.
        if cfg!(target_os = "macos") && is_package(path) {
            command.arg("-R");
        }
        command.arg(not_an_option(path));
    }
    detach(&mut command).map_err(|e| Error::Connect(e.to_string()))
}

/// Whether macOS could take a folder for a bundle and run it: its ending is one that runs (`.app`, `.pkg`, `.bundle`...),
/// or it holds what a bundle holds. A folder named `report.2024` is only a folder.
#[cfg(not(windows))]
fn is_package(path: &Path) -> bool {
    launch::how(path).is_err() || path.join("Contents").join("Info.plist").is_file()
}

/// What shows a folder, or a file that only shows something, with the program the person chose for it.
const OPENER: &str = if cfg!(windows) {
    "explorer.exe"
} else if cfg!(target_os = "macos") {
    "/usr/bin/open"
} else {
    "xdg-open"
};

/// A path given to a program that reads options: one that starts with "-" is written "./-…".
fn not_an_option(path: &Path) -> PathBuf {
    if path.is_absolute() { path.to_path_buf() } else { Path::new(".").join(path) }
}

/// Open a file with the system's own program, as far as it may be.
pub fn open_file(path: &Path) -> Result<()> {
    let how = launch::how(path)?;
    if !path.exists() {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        return Err(Error::NotFound(name));
    }
    // A folder is shown as folders are, so a Mac bundle without a telling name is still never opened.
    if path.is_dir() {
        return open_folder(path);
    }
    let program = match (cfg!(windows), how) {
        (true, How::Edit) => "notepad.exe",
        (true, How::Show) => "explorer.exe",
        // There is no editor every Linux has, and what opens these may run them.
        (false, How::Edit) => return open_in_editor(path),
        (false, How::Show) => OPENER,
    };
    let mut command = std::process::Command::new(program);
    #[cfg(windows)]
    {
        // These read the rest of their line by themselves; a path never has quotes in it.
        use std::os::windows::process::CommandExt;
        command.raw_arg(format!("\"{}\"", path.to_string_lossy().replace('/', "\\")));
    }
    #[cfg(not(windows))]
    command.arg(not_an_option(path));
    detach(&mut command).map_err(|e| Error::Connect(e.to_string()))
}

/// Start a program that lives on by itself. Its end is waited for out of sight, so nothing is left behind
/// when it closes. In a Flatpak the computer's programs (an editor, a remote-desktop viewer) start outside it;
/// xdg-open stays inside, where it asks the desktop through its portal (ADR 0017, item 7).
fn detach(command: &mut std::process::Command) -> std::io::Result<()> {
    let mut outside =
        if command.get_program() == OPENER { None } else { shellglow_osbind::host::lasting(command)? };
    let mut child = outside.as_mut().unwrap_or(command).spawn()?;
    let _ = std::thread::Builder::new().name("child".into()).spawn(move || child.wait());
    Ok(())
}

/// The first plain editor there is: the person's own choice of a windowed one, then the usual ones. Never what
/// the desktop opens the file with: that may run a script.
fn open_in_editor(path: &Path) -> Result<()> {
    // macOS: its default text editor, which only ever shows the file as text.
    if cfg!(target_os = "macos") {
        let mut command = std::process::Command::new("/usr/bin/open");
        command.arg("-t").arg(not_an_option(path));
        return detach(&mut command).map_err(|e| Error::Connect(e.to_string()));
    }
    // Editors that need a terminal would wait for one out of sight.
    let terminal =
        ["vi", "vim", "nvim", "nano", "emacs", "micro", "hx", "helix", "ne", "joe", "ed", "kak", "mcedit"];
    let own = std::env::var("VISUAL").ok().filter(|v| {
        let name = v.rsplit('/').next().unwrap_or_default();
        !v.is_empty() && !v.contains(' ') && !terminal.contains(&name)
    });
    let editors = ["gnome-text-editor", "gedit", "kate", "kwrite", "mousepad", "xed", "pluma", "featherpad"];
    let found = own
        .into_iter()
        .chain(editors.into_iter().map(String::from))
        .find(|e| shellglow_core::session::local::on_path(e));
    let editor = found.ok_or_else(|| Error::Unsupported(NO_EDITOR.into()))?;
    detach(std::process::Command::new(editor).arg(path)).map_err(|e| Error::Connect(e.to_string()))
}

/// Start the program that shows a remote desktop, web page or file.
pub fn open(h: &Host) -> Result<()> {
    let safe = |s: &str| {
        !s.is_empty()
            && !s.starts_with(['-', '/'])
            && s.chars().all(|c| c.is_alphanumeric() || ".-_:[]%".contains(c))
    };
    let run = |program: &str, args: &[String]| {
        // In a Flatpak `flatpak-spawn` starts whatever happens on the computer, so a program missing there is
        // looked for first, to be said as such.
        if shellglow_osbind::host::sandboxed() && !shellglow_core::session::local::on_path(program) {
            return Err(Error::Unsupported(format!("{program}{NOT_INSTALLED}")));
        }
        detach(std::process::Command::new(program).args(args))
            .map_err(|_| Error::Unsupported(format!("{program}{NOT_INSTALLED}")))
    };
    match h.protocol {
        Protocol::Browser => {
            let a = &h.address;
            let url = if a.contains("://") { a.clone() } else { format!("https://{a}") };
            open_link(&url)
        }
        Protocol::File => {
            let a = h.address.trim();
            if a.contains("://") {
                return open_link(a);
            }
            open_file(Path::new(a))
        }
        Protocol::Rdp => {
            if !safe(&h.address) {
                return Err(Error::Invalid(NOT_AN_ADDRESS.into()));
            }
            let port = h.options.port.unwrap_or(3389);
            // Every monitor of this computer, when the host asks for them: only the system's program can.
            let all =
                h.extra.get(shellglow_core::engine::host_keys::ALL_MONITORS).is_some_and(|v| v == "true");
            if cfg!(windows) {
                let mut args = vec![format!("/v:{}:{port}", h.address)];
                if all {
                    args.push("/multimon".into());
                }
                run("mstsc", &args)
            } else {
                let mut args = vec![
                    format!("/v:{}:{port}", h.address),
                    "/dynamic-resolution".into(),
                    "+clipboard".into(),
                ];
                if all {
                    args.push("/multimon".into());
                }
                if let Some(u) = &h.options.username {
                    args.push(format!("/u:{u}"));
                }
                // Newer systems name it after its version.
                let names = ["xfreerdp3", "xfreerdp", "sdl-freerdp3", "wlfreerdp"];
                let found = names.into_iter().find(|n| shellglow_core::session::local::on_path(n));
                run(found.unwrap_or("xfreerdp"), &args)
            }
        }
        Protocol::Vnc => {
            if !safe(&h.address) {
                return Err(Error::Invalid(NOT_AN_ADDRESS.into()));
            }
            // Only where it is: the program asks for the password itself, so none is ever on its command
            // line. Two colons mean a port and not a display number.
            let port = h.options.port.unwrap_or(5900);
            let names = ["vncviewer", "xtigervncviewer", "tvnviewer"];
            let found = names.into_iter().find(|n| shellglow_core::session::local::on_path(n));
            run(found.unwrap_or("vncviewer"), &[format!("{}::{port}", h.address)])
        }
        Protocol::Xdmcp => {
            if !safe(&h.address) {
                return Err(Error::Invalid(NOT_AN_ADDRESS.into()));
            }
            run(
                if cfg!(windows) { "vcxsrv" } else { "Xephyr" },
                &["-query".into(), h.address.clone(), ":1".into()],
            )
        }
        p => Err(Error::Unsupported(p.id().into())),
    }
}

#[cfg(test)]
mod error_tests {
    use super::*;
    #[test]
    fn missing_filenames_are_not_interpreted_as_missing_programs() {
        assert_eq!(words(&Error::Invalid(UNSAFE_USER.into())), Some(("unsafe-user", "${USER}")));
        for name in [NO_EDITOR, "mstsc isn't installed"] {
            assert!(words(&Error::NotFound(name.into())).is_none());
        }
        assert_eq!(words(&Error::Unsupported(NO_EDITOR.into())), Some(("no-editor", "")));
        assert_eq!(
            words(&Error::Unsupported("mstsc isn't installed".into())),
            Some(("not-installed", "mstsc"))
        );
    }
}

#[cfg(all(test, not(windows)))]
mod package_tests {
    use super::is_package;

    #[test]
    fn a_folder_macos_could_run_is_only_shown() {
        let base = std::env::temp_dir().join(format!("shellglow-package-{}", std::process::id()));
        let plain = base.join("Downloads");
        let app = base.join("Evil.app");
        let hidden = base.join("NoEnding");
        let dotted = base.join("report.2024");
        std::fs::create_dir_all(&plain).unwrap();
        std::fs::create_dir_all(&app).unwrap();
        std::fs::create_dir_all(&dotted).unwrap();
        std::fs::create_dir_all(hidden.join("Contents")).unwrap();
        std::fs::write(hidden.join("Contents").join("Info.plist"), b"<plist/>").unwrap();
        assert!(!is_package(&plain), "a plain folder opens");
        assert!(is_package(&app), "a folder whose ending runs is only shown");
        assert!(!is_package(&dotted), "a folder with a dot in its name opens");
        assert!(is_package(&hidden), "a folder holding an app bundle is only shown");
        std::fs::remove_dir_all(&base).unwrap();
    }
}
