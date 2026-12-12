// SPDX-License-Identifier: GPL-3.0-only
//! The RDP clipboard, text only, each way only when allowed (ADR 0040 §12). Files and pictures are never
//! offered and never asked for.

use super::session::Ask;
use crate::desktop::{Clipboard, MAX_CLIPBOARD, RemoteEvent};
use ironrdp_cliprdr::backend::{ClipboardMessage, CliprdrBackend};
use ironrdp_cliprdr::pdu::{
    ClipboardFormat, ClipboardFormatId, ClipboardGeneralCapabilityFlags, FileContentsRequest,
    FileContentsResponse, FormatDataRequest, FormatDataResponse, LockDataId,
};
use ironrdp_pdu::IntoOwned as _;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use tokio::sync::mpsc;
use zeroize::Zeroizing;

/// What the session and its clipboard both see.
#[derive(Default)]
pub(super) struct Shared {
    /// Text copied here and offered to the remote computer, until it is replaced.
    pub local: Mutex<Option<Zeroizing<String>>>,
    /// Which way text may go now: bit 0 to the remote computer, bit 1 from it. Nothing, until told.
    mode: AtomicU8,
}

impl Shared {
    pub fn allow(&self, mode: Clipboard) {
        self.mode.store(u8::from(mode.sends()) | u8::from(mode.receives()) << 1, Ordering::Relaxed);
    }
    fn sends(&self) -> bool {
        self.mode.load(Ordering::Relaxed) & 1 != 0
    }
    fn receives(&self) -> bool {
        self.mode.load(Ordering::Relaxed) & 2 != 0
    }
    pub fn offer(&self, text: Zeroizing<String>) {
        *self.local.lock().unwrap_or_else(PoisonError::into_inner) = Some(text);
    }
    fn offered(&self) -> Option<Zeroizing<String>> {
        self.local.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

/// The formats offered when there is text: Unicode text and nothing else.
pub(super) fn text_formats() -> [ClipboardFormat; 1] {
    [ClipboardFormat::new(ClipboardFormatId::CF_UNICODETEXT)]
}

pub(super) struct Backend {
    /// The most that is ever allowed; the session's choice of the moment is in `shared`.
    mode: Clipboard,
    shared: Arc<Shared>,
    ask: mpsc::Sender<Ask>,
    tell: mpsc::Sender<RemoteEvent>,
}

impl Backend {
    pub fn new(
        mode: Clipboard,
        shared: Arc<Shared>,
        ask: mpsc::Sender<Ask>,
        tell: mpsc::Sender<RemoteEvent>,
    ) -> Self {
        Self { mode, shared, ask, tell }
    }
    fn sends(&self) -> bool {
        self.mode.sends() && self.shared.sends()
    }
    fn receives(&self) -> bool {
        self.mode.receives() && self.shared.receives()
    }
    fn say(&self, message: ClipboardMessage) {
        // A session that is this far behind loses the message; the clipboard is offered again on the next copy.
        let _ = self.ask.try_send(Ask::Clip(message));
    }
}

// What is on the clipboard is never printed.
impl std::fmt::Debug for Backend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Backend").field("mode", &self.mode).finish_non_exhaustive()
    }
}

ironrdp_core::impl_as_any!(Backend);

impl CliprdrBackend for Backend {
    fn temporary_directory(&self) -> &str {
        ""
    }
    fn client_capabilities(&self) -> ClipboardGeneralCapabilityFlags {
        ClipboardGeneralCapabilityFlags::empty()
    }
    fn on_ready(&mut self) {}
    fn on_request_format_list(&mut self) {
        let has_text = self.sends() && self.shared.offered().is_some();
        let formats = if has_text { text_formats().to_vec() } else { Vec::new() };
        self.say(ClipboardMessage::SendInitiateCopy(formats));
    }
    fn on_process_negotiated_capabilities(&mut self, _: ClipboardGeneralCapabilityFlags) {}
    fn on_remote_copy(&mut self, available_formats: &[ClipboardFormat]) {
        let text = available_formats.iter().any(|f| f.id() == ClipboardFormatId::CF_UNICODETEXT);
        if self.receives() && text {
            self.say(ClipboardMessage::SendInitiatePaste(ClipboardFormatId::CF_UNICODETEXT));
        }
    }
    fn on_format_data_request(&mut self, request: FormatDataRequest) {
        let text = (self.sends() && request.format == ClipboardFormatId::CF_UNICODETEXT)
            .then(|| self.shared.offered())
            .flatten();
        let response = match text {
            Some(text) => FormatDataResponse::new_unicode_string(&text.replace('\n', "\r\n")),
            None => FormatDataResponse::new_error(),
        };
        self.say(ClipboardMessage::SendFormatData(response.into_owned()));
    }
    fn on_format_data_response(&mut self, response: FormatDataResponse<'_>) {
        if !self.receives() || response.is_error() || response.data().len() > MAX_CLIPBOARD * 2 {
            return;
        }
        if let Ok(text) = response.to_unicode_string() {
            let text = text.trim_end_matches('\0').replace("\r\n", "\n");
            let _ = self.tell.try_send(RemoteEvent::Clipboard(text));
        }
    }
    // Files are never offered, so nothing of them is ever asked for; and none are ever asked of the server.
    fn on_file_contents_request(&mut self, _: FileContentsRequest) {}
    fn on_file_contents_response(&mut self, _: FileContentsResponse<'_>) {}
    fn on_lock(&mut self, _: LockDataId) {}
    fn on_unlock(&mut self, _: LockDataId) {}
}
