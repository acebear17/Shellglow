// SPDX-License-Identifier: GPL-3.0-only
//! Where copied text goes. The application gives the session a clipboard, so its own rules (what may be copied,
//! when a copy is cleared) hold in the editor too.

/// Why a text couldn't be copied, in the system's own words.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClipboardError(pub String);

pub trait Clipboard {
    fn get(&mut self) -> Option<String>;
    /// Copies a text. Cutting takes it out of the document only once this went well.
    fn set(&mut self, text: &str) -> Result<(), ClipboardError>;
}

/// The system's clipboard.
#[derive(Default)]
pub struct SystemClipboard(Option<arboard::Clipboard>);

impl SystemClipboard {
    // Opened at first use, and kept: on X11 the copy lives in the program that made it.
    fn open(&mut self) -> Result<&mut arboard::Clipboard, ClipboardError> {
        let opened = match self.0.take() {
            Some(c) => c,
            None => arboard::Clipboard::new().map_err(|e| ClipboardError(e.to_string()))?,
        };
        Ok(self.0.insert(opened))
    }
}

impl Clipboard for SystemClipboard {
    fn get(&mut self) -> Option<String> {
        self.open().ok()?.get_text().ok()
    }
    fn set(&mut self, text: &str) -> Result<(), ClipboardError> {
        self.open()?.set_text(text).map_err(|e| ClipboardError(e.to_string()))
    }
}

/// A clipboard of its own, for tests.
#[derive(Clone, Default)]
pub struct MemoryClipboard(pub std::rc::Rc<std::cell::RefCell<String>>);

impl Clipboard for MemoryClipboard {
    fn get(&mut self) -> Option<String> {
        Some(self.0.borrow().clone())
    }
    fn set(&mut self, text: &str) -> Result<(), ClipboardError> {
        *self.0.borrow_mut() = text.into();
        Ok(())
    }
}
