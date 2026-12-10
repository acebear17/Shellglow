// SPDX-License-Identifier: GPL-3.0-only
//! An icon in the system tray, with a menu of what is done most (ADR 0014). Windows only for now.

#[cfg(windows)]
use crate::ui::{Ui, with_ui};
#[cfg(windows)]
use std::rc::Rc;

/// The words of the menu, and what each does.
#[cfg(any(windows, test))]
pub const ITEMS: [(&str, &str); 6] = [
    ("tray-show", "show"),
    ("tray-new", "new"),
    ("tray-palette", "palette"),
    ("tray-lock", "lock"),
    ("tray-stop-ai", "stop-ai"),
    ("tray-quit", "quit"),
];

/// Kept while the program runs; dropping it takes the icon away.
#[cfg(windows)]
pub struct Tray {
    _icon: tray_icon::TrayIcon,
    /// Each line of the menu with its word, so it can follow a change of language.
    lines: Vec<(tray_icon::menu::MenuItem, &'static str)>,
}
#[cfg(not(windows))]
pub struct Tray;

impl Tray {
    /// Say the menu again in the language now chosen.
    #[cfg(windows)]
    pub fn reword(&self, say: impl Fn(&str) -> String) {
        for (line, word) in &self.lines {
            line.set_text(say(word));
        }
    }
    #[cfg(not(windows))]
    pub fn reword(&self, _say: impl Fn(&str) -> String) {}
}

#[cfg(windows)]
pub fn start(ui: &Rc<Ui>) -> Option<Tray> {
    use std::sync::Arc;
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
    let menu = Menu::new();
    let mut lines = Vec::new();
    for (word, id) in ITEMS {
        if matches!(id, "lock" | "quit") {
            menu.append(&PredefinedMenuItem::separator()).ok()?;
        }
        let line = MenuItem::with_id(id, ui.say(word, "", ""), true, None);
        menu.append(&line).ok()?;
        lines.push((line, word));
    }
    let picture =
        slint::Image::load_from_svg_data(include_bytes!("../ui/icons/logo.svg")).ok()?.to_rgba8()?;
    let icon = Icon::from_rgba(picture.as_bytes().to_vec(), picture.width(), picture.height()).ok()?;
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_icon(icon)
        .with_tooltip("Shellglow")
        .with_menu_on_left_click(false)
        .build()
        .ok()?;
    MenuEvent::set_event_handler(Some(Arc::new(|e: MenuEvent| {
        let id = e.id.0.clone();
        let _ = slint::invoke_from_event_loop(move || with_ui(|ui| ui.tray_do(&id)));
    })));
    TrayIconEvent::set_event_handler(Some(|e: TrayIconEvent| {
        // A left click brings the window back; the right one opens the menu.
        if let TrayIconEvent::Click {
            button: MouseButton::Left, button_state: MouseButtonState::Up, ..
        } = e
        {
            let _ = slint::invoke_from_event_loop(|| with_ui(|ui| ui.tray_do("show")));
        }
    }));
    Some(Tray { _icon: tray, lines })
}

#[cfg(not(windows))]
pub fn start(_: &std::rc::Rc<crate::ui::Ui>) -> Option<Tray> {
    None
}
