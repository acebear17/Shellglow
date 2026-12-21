// SPDX-License-Identifier: GPL-3.0-only
//! An icon in the system tray, with a menu of what is done most (ADR 0014). Windows has one always, and so
//! has macOS, in the menu bar. On Linux the desktop shows it through StatusNotifierItem: some desktops have
//! none, and it can come and go while Shellglow runs, so a window is only ever left in a tray that is there
//! ([`Tray::is_there`]).

use crate::ui::Ui;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
use crate::ui::with_ui;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

/// The words of the menu, and what each does.
#[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
pub const ITEMS: [(&str, &str); 6] = [
    ("tray-show", "show"),
    ("tray-new", "new"),
    ("tray-palette", "palette"),
    ("tray-lock", "lock"),
    ("tray-stop-ai", "stop-ai"),
    ("tray-quit", "quit"),
];

/// The words that speak of the tray, each with the Mac's, whose tray is the menu bar.
pub const MAC_WORDS: [(&str, &str); 4] = [
    ("tray-title", "tray-title-mac"),
    ("tray-note", "tray-note-mac"),
    ("tray-keep", "tray-keep-mac"),
    ("ai-set-up", "ai-set-up-mac"),
];
/// The same for the settings' words, which come from the schema as they are written there.
pub const MAC_SETTING_WORDS: [(&str, &str); 2] = [
    ("Keep running in the tray", "tray-setting-mac"),
    (
        "Shellglow can keep running in the system tray, so connections, forwarding and servers stay on.",
        "tray-setting-note-mac",
    ),
];

/// The word to say for `id` on this system.
pub fn word(id: &str) -> &str {
    word_on(crate::keys::MAC, id)
}
fn word_on(mac: bool, id: &str) -> &str {
    MAC_WORDS.iter().find(|(plain, _)| mac && *plain == id).map_or(id, |(_, on_mac)| on_mac)
}
/// The word a setting's text is said with instead on this system, if it has one.
pub fn setting_word(text: &str) -> Option<&'static str> {
    setting_word_on(crate::keys::MAC, text)
}
fn setting_word_on(mac: bool, text: &str) -> Option<&'static str> {
    MAC_SETTING_WORDS.iter().find(|(plain, _)| mac && *plain == text).map(|(_, on_mac)| *on_mac)
}

/// Whether a line of the menu starts a new group.
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
fn starts_group(id: &str) -> bool {
    matches!(id, "lock" | "quit")
}

/// Whether the desktop shows the icon.
#[derive(Default)]
struct Shown(AtomicU8);
impl Shown {
    const ASKED: u8 = 0;
    const YES: u8 = 1;
    const NO: u8 = 2;
    fn is(&self) -> bool {
        self.0.load(Ordering::SeqCst) == Self::YES
    }
    #[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "elsewhere the tray doesn't come and go"))]
    fn set(&self, there: bool) {
        self.0.store(if there { Self::YES } else { Self::NO }, Ordering::SeqCst);
    }
    /// The desktop took the icon. What it said since (that its tray is gone) counts more.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "elsewhere the tray doesn't come and go"))]
    fn taken(&self) {
        let _ = self.0.compare_exchange(Self::ASKED, Self::YES, Ordering::SeqCst, Ordering::SeqCst);
    }
}

/// Kept while the program runs; dropping it takes the icon away.
pub struct Tray {
    shown: Arc<Shown>,
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    icon: Option<system::Icon>,
}

impl Tray {
    /// Whether the icon is there to bring a hidden window back.
    pub fn is_there(&self) -> bool {
        self.shown.is()
    }
    /// Say the menu again in the language now chosen.
    pub fn reword(&self, say: impl Fn(&str) -> String) {
        #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
        if let Some(icon) = &self.icon {
            icon.reword(say);
        }
        #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
        let _ = say;
    }
    /// A tray without an icon, which a test makes come and go.
    #[cfg(test)]
    pub fn pretend(there: bool) -> Self {
        let shown = Arc::new(Shown::default());
        shown.set(there);
        Self {
            shown,
            #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
            icon: None,
        }
    }
    #[cfg(test)]
    pub fn pretend_there(&self, there: bool) {
        self.shown.set(there);
    }
}

#[cfg(any(windows, target_os = "linux"))]
pub fn start(ui: &Rc<Ui>) -> Option<Tray> {
    let shown = Arc::new(Shown::default());
    let icon = system::Icon::new(ui, &shown)?;
    Some(Tray { shown, icon: Some(icon) })
}
/// AppKit takes the item only once the event loop runs (tray-icon's rule: made before, it misbehaves beside
/// apps in full screen), so it is made from there. Until then, or if it can't be made, there is no tray to
/// leave a window in.
#[cfg(target_os = "macos")]
pub fn start(_: &Rc<Ui>) -> Option<Tray> {
    let shown = Arc::new(Shown::default());
    let made = shown.clone();
    let _ = slint::invoke_from_event_loop(move || {
        with_ui(|ui| {
            let icon = system::Icon::new(ui, &made);
            if let Some(tray) = ui.tray.borrow_mut().as_mut() {
                tray.icon = icon;
            }
            ui.tray_changed();
        });
    });
    Some(Tray { shown, icon: None })
}
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub fn start(_: &Rc<Ui>) -> Option<Tray> {
    None
}

/// The logo as pixels: red, green, blue, alpha.
#[cfg(any(windows, target_os = "linux"))]
fn logo() -> Option<slint::SharedPixelBuffer<slint::Rgba8Pixel>> {
    slint::Image::load_from_svg_data(include_bytes!("../ui/icons/logo.svg")).ok()?.to_rgba8()
}
/// The logo drawn in one colour, as the menu bar wants it: only how opaque each pixel is counts.
#[cfg(target_os = "macos")]
fn logo() -> Option<slint::SharedPixelBuffer<slint::Rgba8Pixel>> {
    slint::Image::load_from_svg_data(include_bytes!("../ui/icons/logo-menu-bar.svg")).ok()?.to_rgba8()
}

#[cfg(any(windows, target_os = "macos"))]
mod system {
    use super::*;
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    #[cfg(windows)]
    use tray_icon::{MouseButton, MouseButtonState};
    use tray_icon::{TrayIconBuilder, TrayIconEvent};

    pub struct Icon {
        _icon: tray_icon::TrayIcon,
        /// Each line of the menu with its word, so it can follow a change of language.
        lines: Vec<(MenuItem, &'static str)>,
    }

    impl Icon {
        pub fn new(ui: &Rc<Ui>, shown: &Arc<Shown>) -> Option<Self> {
            let menu = Menu::new();
            let mut lines = Vec::new();
            for (word, id) in ITEMS {
                if starts_group(id) {
                    menu.append(&PredefinedMenuItem::separator()).ok()?;
                }
                let line = MenuItem::with_id(id, ui.say(word, "", ""), true, None);
                menu.append(&line).ok()?;
                lines.push((line, word));
            }
            let picture = logo()?;
            let (rgba, width, height) = (picture.as_bytes().to_vec(), picture.width(), picture.height());
            // Drawn at twice the pixels, so the menu bar shows it 18 points tall and sharp on a Retina screen.
            #[cfg(target_os = "macos")]
            let icon = tray_icon::Icon::from_rgba_with_scale(rgba, width, height, 2.0).ok()?;
            #[cfg(windows)]
            let icon = tray_icon::Icon::from_rgba(rgba, width, height).ok()?;
            let builder = TrayIconBuilder::new().with_menu(Box::new(menu)).with_tooltip("Shellglow");
            // The menu bar draws its items in its own colour, light or dark, and opens the menu on any click.
            #[cfg(target_os = "macos")]
            let builder = builder.with_icon_templated(icon).with_menu_on_left_click(true);
            #[cfg(windows)]
            let builder = builder.with_icon(icon).with_menu_on_left_click(false);
            let tray = builder.build().ok()?;
            MenuEvent::set_event_handler(Some(Arc::new(|e: MenuEvent| {
                let id = e.id.0.clone();
                let _ = slint::invoke_from_event_loop(move || with_ui(|ui| ui.tray_do(&id)));
            })));
            #[cfg(windows)]
            TrayIconEvent::set_event_handler(Some(|e: TrayIconEvent| {
                // A left click brings the window back; the right one opens the menu.
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = e
                {
                    let _ = slint::invoke_from_event_loop(|| with_ui(|ui| ui.tray_do("show")));
                }
            }));
            // The menu does it all. Without a handler, each move of the pointer over the item would be kept
            // for good in a queue nobody reads.
            #[cfg(target_os = "macos")]
            TrayIconEvent::set_event_handler(Some(|_: TrayIconEvent| {}));
            shown.taken();
            Some(Self { _icon: tray, lines })
        }
        pub fn reword(&self, say: impl Fn(&str) -> String) {
            for (line, word) in &self.lines {
                line.set_text(say(word));
            }
        }
    }
}

#[cfg(target_os = "linux")]
mod system {
    use super::*;
    use ksni::TrayMethods as _;
    use std::sync::OnceLock;

    /// What the desktop is told of the icon. It asks off the window's thread.
    struct Item {
        /// Each line of the menu as it is said now, and what it does.
        lines: Vec<(String, &'static str)>,
        picture: Vec<ksni::Icon>,
        shown: Arc<Shown>,
    }

    fn act(id: &'static str) {
        let _ = slint::invoke_from_event_loop(move || with_ui(|ui| ui.tray_do(id)));
    }

    impl Item {
        fn now(&self, there: bool) {
            self.shown.set(there);
            let _ = slint::invoke_from_event_loop(|| with_ui(Ui::tray_changed));
        }
    }

    impl ksni::Tray for Item {
        fn id(&self) -> String {
            "shellglow".into()
        }
        fn title(&self) -> String {
            "Shellglow".into()
        }
        // By its pixels, not its name: a copy that wasn't installed has no icon in the desktop's theme.
        fn icon_pixmap(&self) -> Vec<ksni::Icon> {
            self.picture.clone()
        }
        fn tool_tip(&self) -> ksni::ToolTip {
            ksni::ToolTip { title: "Shellglow".into(), ..Default::default() }
        }
        fn activate(&mut self, _x: i32, _y: i32) {
            act("show");
        }
        fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
            let mut menu = Vec::new();
            for (label, id) in &self.lines {
                let id = *id;
                if starts_group(id) {
                    menu.push(ksni::MenuItem::Separator);
                }
                // An underscore would be taken for a shortcut's mark.
                let label = label.replace('_', "__");
                let line = ksni::menu::StandardItem {
                    label,
                    activate: Box::new(move |_: &mut Self| act(id)),
                    ..Default::default()
                };
                menu.push(line.into());
            }
            menu
        }
        fn watcher_online(&self) {
            self.now(true);
        }
        /// The desktop has no tray, or lost it (its panel ended). It is waited for, and used once it is there.
        fn watcher_offline(&self, _reason: ksni::OfflineReason) -> bool {
            self.now(false);
            true
        }
    }

    fn lines(say: impl Fn(&str) -> String) -> Vec<(String, &'static str)> {
        ITEMS.iter().map(|(word, id)| (say(word), *id)).collect()
    }

    pub struct Icon {
        /// Empty until the desktop answered: starting never waits for it.
        handle: Arc<OnceLock<ksni::Handle<Item>>>,
        runtime: tokio::runtime::Handle,
    }

    impl Icon {
        pub fn new(ui: &Rc<Ui>, shown: &Arc<Shown>) -> Option<Self> {
            let picture = logo()?;
            // The desktop takes alpha first.
            let data = picture.as_slice().iter().flat_map(|p| [p.a, p.r, p.g, p.b]).collect();
            let (width, height) = (picture.width().try_into().ok()?, picture.height().try_into().ok()?);
            let item = Item {
                lines: lines(|word| ui.say(word, "", "")),
                picture: vec![ksni::Icon { width, height, data }],
                shown: shown.clone(),
            };
            let handle = Arc::new(OnceLock::new());
            let runtime = ui.core.runtime.clone();
            let (shown, keep) = (shown.clone(), handle.clone());
            runtime.spawn(async move {
                // Started with the session, Shellglow can be there before the desktop's tray is.
                // A Flatpak may only own names under its app id, not the item's usual one, so it goes without.
                let sandboxed = shellglow_osbind::host::sandboxed();
                let Ok(made) = item.assume_sni_available(true).disable_dbus_name(sandboxed).spawn().await
                else {
                    return;
                };
                let _ = keep.set(made);
                shown.taken();
                // Said once more: the language may have been changed meanwhile.
                let _ = slint::invoke_from_event_loop(|| with_ui(Ui::tray_changed));
            });
            Some(Self { handle, runtime })
        }
        pub fn reword(&self, say: impl Fn(&str) -> String) {
            let (handle, lines) = (self.handle.clone(), lines(say));
            self.runtime.spawn(async move {
                if let Some(handle) = handle.get() {
                    handle.update(|item| item.lines = lines).await;
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_mac_speaks_of_the_menu_bar() {
        assert_eq!(word_on(true, "tray-title"), "tray-title-mac");
        assert_eq!(word_on(false, "tray-title"), "tray-title");
        assert_eq!(word_on(true, "tray-quit"), "tray-quit", "Quit Shellglow says no tray");
        assert_eq!(setting_word_on(true, "Keep running in the tray"), Some("tray-setting-mac"));
        assert_eq!(setting_word_on(false, "Keep running in the tray"), None);
        assert_eq!(setting_word_on(true, "Quit"), None);
    }
}
