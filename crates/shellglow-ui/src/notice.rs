// SPDX-License-Identifier: GPL-3.0-only
//! A notification of the system when an AI program is waiting and Shellglow isn't in front (ADR 0016). It only
//! points at the question: pressing it brings Shellglow forward, and the question is answered there, never from
//! the notification. Windows shows them at the lower right; on Linux, the desktop decides; macOS shows them in
//! its Notification Centre.

use crate::with_ui;
use notify_rust::{Notification, NotificationResponse};

/// The name Windows shows notifications under, registered for this person only.
#[cfg(windows)]
const APP_ID: &str = "Shellglow";

/// Tell Windows who sends the notifications, with the logo. Done once, for this person only.
#[cfg(windows)]
pub fn register(profile: &std::path::Path) {
    let icon = profile.join("notice-logo.png");
    if !icon.is_file() {
        let _ = write_logo(&icon);
    }
    let path = format!(r"Software\Classes\AppUserModelId\{APP_ID}");
    if let Ok((key, _)) = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).create_subkey(path) {
        let _ = key.set_value("DisplayName", &"Shellglow");
        let _ = key.set_value("IconUri", &icon.to_string_lossy().into_owned());
    }
}
/// Notifications are sent in the app's name, with its icon: its bundle's identifier, as in
/// `packaging/macos/Info.plist`. Started outside the app (`cargo run`), macOS knows no app by it and they stay
/// as they were.
#[cfg(target_os = "macos")]
pub fn register(_profile: &std::path::Path) {
    let _ = notify_rust::set_application("io.github.acebear17.Shellglow");
}
#[cfg(not(any(windows, target_os = "macos")))]
pub fn register(_profile: &std::path::Path) {}

#[cfg(windows)]
fn write_logo(to: &std::path::Path) -> Option<()> {
    let picture =
        slint::Image::load_from_svg_data(include_bytes!("../ui/icons/logo.svg")).ok()?.to_rgba8()?;
    let file = std::fs::File::create(to).ok()?;
    let mut png = png::Encoder::new(std::io::BufWriter::new(file), picture.width(), picture.height());
    png.set_color(png::ColorType::Rgba);
    png.set_depth(png::BitDepth::Eight);
    png.write_header().ok()?.write_image_data(picture.as_bytes()).ok()
}

/// Cut to a length a notification shows whole.
fn short(text: &str, most: usize) -> String {
    let one_line: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if one_line.chars().count() <= most {
        return one_line;
    }
    format!("{}…", one_line.chars().take(most).collect::<String>())
}

/// Text as markup's plain text: many Linux notification servers read a body's `<b>`, `<a href>` and `&…;`, and
/// a host's or a program's name must show as typed, never as markup.
fn plain_markup(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// The body for a Linux notification server with these capabilities: escaped when it reads markup
/// (`body-markup`), or when that isn't known; as given when it shows plain text, which would show `&amp;`.
// Only Linux asks its notification server; the tests use it everywhere.
#[cfg_attr(not(all(unix, not(target_os = "macos"))), allow(dead_code))]
fn body_for<E>(body: &str, capabilities: Result<Vec<String>, E>) -> String {
    match capabilities {
        Ok(caps) if !caps.iter().any(|c| c == "body-markup") => body.to_string(),
        _ => plain_markup(body),
    }
}

/// Show one. `title` and `body` are already in the person's language.
pub fn question(title: &str, body: &str, open: &str) {
    let (title, body, open) = (short(title, 80), short(body, 160), open.to_string());
    // It waits for the person to act on it, off the window's thread.
    let _ = std::thread::Builder::new().name("notice".into()).spawn(move || {
        // On Linux the body is read as markup when the server says it reads it (asked over D-Bus, here off the
        // window's thread); the title is plain text by the notification standard, so it is shown as given.
        #[cfg(all(unix, not(target_os = "macos")))]
        let body = body_for(&body, notify_rust::get_capabilities());
        let mut n = Notification::new();
        n.summary(&title).body(&body).appname("Shellglow").action("open", &open);
        #[cfg(windows)]
        n.app_id(APP_ID);
        // On Linux the desktop finds the name and icon through the launcher's file.
        #[cfg(all(unix, not(target_os = "macos")))]
        n.icon(&desktop_name())
            .hint(notify_rust::Hint::DesktopEntry(desktop_name()))
            .action("default", &open);
        let Ok(shown) = n.show() else { return };
        let _ = shown.wait_for_response(|r: &NotificationResponse| {
            if matches!(r, NotificationResponse::Default | NotificationResponse::Action(_)) {
                let _ = slint::invoke_from_event_loop(|| with_ui(|ui| ui.open_question()));
            }
        });
    });
}

/// The name of the launcher's file and icon: the app id in a Flatpak (ADR 0017, item 12), `shellglow` elsewhere.
#[cfg(all(unix, not(target_os = "macos")))]
fn desktop_name() -> String {
    shellglow_osbind::host::app_id().unwrap_or_else(|| "shellglow".into())
}

/// Show what must be known as Shellglow ends. Waited for a moment only: the program ends right after.
pub fn last(body: &str) {
    let body = body.to_string();
    let (done, shown) = std::sync::mpsc::channel();
    let _ = std::thread::Builder::new().name("notice".into()).spawn(move || {
        #[cfg(all(unix, not(target_os = "macos")))]
        let body = body_for(&body, notify_rust::get_capabilities());
        let mut n = Notification::new();
        n.summary("Shellglow").body(&body).appname("Shellglow");
        #[cfg(windows)]
        n.app_id(APP_ID);
        #[cfg(all(unix, not(target_os = "macos")))]
        n.icon(&desktop_name()).hint(notify_rust::Hint::DesktopEntry(desktop_name()));
        let _ = n.show();
        let _ = done.send(());
    });
    let _ = shown.recv_timeout(std::time::Duration::from_secs(2));
}

#[cfg(test)]
mod tests {
    use super::{body_for, plain_markup, short};

    #[test]
    fn long_text_is_cut_and_kept_on_one_line() {
        assert_eq!(short("uptime\n  -p", 20), "uptime -p");
        assert_eq!(short("abcdef", 3), "abc…");
    }

    #[test]
    fn names_never_become_markup() {
        assert_eq!(
            plain_markup("<a href=\"x\">R&D</a> on <b>web</b> &amp;"),
            "&lt;a href=\"x\"&gt;R&amp;D&lt;/a&gt; on &lt;b&gt;web&lt;/b&gt; &amp;amp;"
        );
        assert_eq!(plain_markup("web 1"), "web 1");
    }

    #[test]
    fn a_body_is_escaped_only_for_a_server_that_reads_markup() {
        let text = "R&D <b>web</b>";
        let caps =
            |list: &[&str]| -> Result<Vec<String>, ()> { Ok(list.iter().map(|c| c.to_string()).collect()) };
        assert_eq!(body_for(text, caps(&["actions", "body", "body-markup"])), plain_markup(text));
        // A server that shows the body as plain text would show `&amp;` as typed.
        assert_eq!(body_for(text, caps(&["actions", "body"])), text);
        // Not known: escaped, the safe way.
        assert_eq!(body_for(text, Err(())), plain_markup(text));
    }
}
