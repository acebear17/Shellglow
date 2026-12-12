// SPDX-License-Identifier: GPL-3.0-only
//! Where copied text goes. The application gives the session a clipboard, so its own rules (what may be copied,
//! when a copy is cleared) hold in the editor too.

pub trait Clipboard {
    fn get(&mut self) -> Option<String>;
    fn set(&mut self, text: &str);
}

/// The system's clipboard.
#[derive(Default)]
pub struct SystemClipboard(Option<arboard::Clipboard>);

impl SystemClipboard {
    // Opened at first use, and kept: on X11 the copy lives in the program that made it.
    fn open(&mut self) -> Option<&mut arboard::Clipboard> {
        if self.0.is_none() {
            self.0 = arboard::Clipboard::new().ok();
        }
        self.0.as_mut()
    }
}

impl Clipboard for SystemClipboard {
    fn get(&mut self) -> Option<String> {
        self.open()?.get_text().ok()
    }
    fn set(&mut self, text: &str) {
        if let Some(c) = self.open() {
            let _ = c.set_text(text);
        }
    }
}

/// A clipboard of its own, for tests.
#[derive(Clone, Default)]
pub struct MemoryClipboard(pub std::rc::Rc<std::cell::RefCell<String>>);

impl Clipboard for MemoryClipboard {
    fn get(&mut self) -> Option<String> {
        Some(self.0.borrow().clone())
    }
    fn set(&mut self, text: &str) {
        *self.0.borrow_mut() = text.into();
    }
}
