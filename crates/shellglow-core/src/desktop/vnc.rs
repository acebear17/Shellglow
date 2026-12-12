// SPDX-License-Identifier: GPL-3.0-only
//! VNC as a remote desktop: [`crate::vnc::VncSession`] behind [`Remote`].

use super::keys::{self, Stroke};
use super::{Exposure, Input, Kind, Pointer, Remote, RemoteEvent, Security, fit_size};
use crate::Result;
use crate::transfer::net::BoxStream;
use crate::vnc::{self, VncEvent, VncOptions, VncSession};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

/// The wheel as RFB sends it: buttons pressed and let go at once.
const WHEEL_UP: u8 = 1 << 3;
const WHEEL_DOWN: u8 = 1 << 4;
const WHEEL_LEFT: u8 = 1 << 5;
const WHEEL_RIGHT: u8 = 1 << 6;
/// The most notches sent for one turn of the wheel.
const MAX_NOTCHES: u16 = 8;

struct VncRemote {
    session: VncSession,
    /// The stream goes through an SSH jump host.
    tunnelled: bool,
    /// The buttons last said to be held, which the wheel's own must not change.
    buttons: AtomicU8,
    pump: JoinHandle<()>,
}

/// Signs in over a stream that is already connected. `tunnelled` says the stream goes through SSH, which is
/// what the session's protection is then called when VNC itself has none.
pub(crate) async fn connect(
    stream: BoxStream,
    options: VncOptions,
    tunnelled: bool,
) -> Result<(Arc<dyn Remote>, mpsc::Receiver<RemoteEvent>)> {
    let (session, mut events) = VncSession::connect(stream, options).await?;
    let (tell, told) = mpsc::channel(64);
    let screen = session.screen().clone();
    let pump = tokio::spawn(async move {
        while let Some(event) = events.recv().await {
            let event = match event {
                VncEvent::Resized { .. } | VncEvent::Damage(_) => RemoteEvent::Changed,
                VncEvent::Cursor(c) => {
                    screen.set_pointer(if c.width == 0 || c.height == 0 {
                        Pointer::Hidden
                    } else {
                        Pointer::Shape(c)
                    });
                    RemoteEvent::Changed
                }
                VncEvent::Clipboard(text) => RemoteEvent::Clipboard(text),
                VncEvent::Bell => RemoteEvent::Bell,
                VncEvent::Closed(why) => RemoteEvent::Closed(why),
            };
            let last = matches!(event, RemoteEvent::Closed(_) | RemoteEvent::Ended(_));
            if tell.send(event).await.is_err() || last {
                return;
            }
        }
        let _ = tell.send(RemoteEvent::Closed(None)).await;
    });
    Ok((Arc::new(VncRemote { session, tunnelled, buttons: AtomicU8::new(0), pump }), told))
}

impl VncRemote {
    fn key(&self, sym: Option<u32>, down: bool) -> Result<()> {
        match sym {
            Some(sym) => self.session.send_key(sym, down),
            // A character VNC has no key for is not typed.
            None => Ok(()),
        }
    }
    fn strokes(&self, strokes: &[Stroke]) -> Result<()> {
        for s in strokes {
            match *s {
                Stroke::Key(k, down) => self.key(Some(keys::keysym(k)), down)?,
                Stroke::Place(c, down) => self.key(keys::char_keysym(c), down)?,
                Stroke::Text(c) => {
                    self.key(keys::char_keysym(c), true)?;
                    self.key(keys::char_keysym(c), false)?;
                }
            }
        }
        Ok(())
    }
    fn wheel(&self, x: u16, y: u16, notches: i16, forward: u8, back: u8) -> Result<()> {
        let held = self.buttons.load(Ordering::Relaxed);
        let button = if notches > 0 { forward } else { back };
        for _ in 0..notches.unsigned_abs().min(MAX_NOTCHES) {
            self.session.send_pointer(x, y, held | button)?;
            self.session.send_pointer(x, y, held)?;
        }
        Ok(())
    }
}

impl Remote for VncRemote {
    fn send(&self, input: Input) -> Result<()> {
        match input {
            Input::Strokes(strokes) => self.strokes(&strokes),
            Input::Pointer { x, y, buttons } => {
                let buttons = buttons & 0b111;
                self.buttons.store(buttons, Ordering::Relaxed);
                self.session.send_pointer(x, y, buttons)
            }
            Input::Wheel { x, y, vertical, horizontal } => {
                self.wheel(x, y, vertical, WHEEL_UP, WHEEL_DOWN)?;
                self.wheel(x, y, horizontal, WHEEL_RIGHT, WHEEL_LEFT)
            }
            Input::Clipboard(text) => self.session.send_clipboard(&text),
            Input::Resize { width, height, .. } => {
                let (width, height) = fit_size(width, height);
                if (width, height) == self.session.screen().size() {
                    return Ok(());
                }
                self.session.set_size(width, height)
            }
            Input::Refresh => self.session.refresh(),
        }
    }
    fn security(&self) -> Security {
        let exposure = match self.session.exposure() {
            vnc::Exposure::Encrypted => Exposure::Encrypted,
            _ if self.tunnelled => Exposure::Tunnelled,
            vnc::Exposure::Plain => Exposure::Plain,
            vnc::Exposure::PlainWithPassword => Exposure::PlainWithPassword,
        };
        let protection = match exposure {
            Exposure::Encrypted => "VeNCrypt (TLS)",
            Exposure::Tunnelled => "SSH",
            Exposure::Plain | Exposure::PlainWithPassword => "",
        };
        Security {
            kind: Kind::Vnc,
            exposure,
            protection: protection.into(),
            nla: None,
            fingerprint: None,
            pinned: false,
        }
    }
    fn name(&self) -> String {
        self.session.name().to_string()
    }
    fn resizes(&self) -> bool {
        self.session.resizes() && !self.session.is_view_only()
    }
    fn view_only(&self, on: bool) {
        self.session.set_view_only(on);
    }
    fn close(&self) {
        self.session.close();
        self.pump.abort();
    }
}

impl Drop for VncRemote {
    fn drop(&mut self) {
        self.close();
    }
}
