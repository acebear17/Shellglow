// SPDX-License-Identifier: GPL-3.0-only
//! A running RDP session: one task that reads what the server draws, sends what the person does, and keeps
//! the shared [`Screen`] and its damage up to date.

use super::Shareable;
use super::clip::{Shared, text_formats};
use crate::desktop::keys::{self, Stroke};
use crate::desktop::{Cursor, Input, Pointer, Rect, RemoteEvent, Screen, fit_size};
use ironrdp_cliprdr::CliprdrClient;
use ironrdp_cliprdr::backend::ClipboardMessage;
use ironrdp_connector::ConnectionResult;
use ironrdp_connector::connection_activation::{ConnectionActivationSequence, ConnectionActivationState};
use ironrdp_core::WriteBuf;
use ironrdp_graphics::image_processing::PixelFormat;
use ironrdp_pdu::geometry::InclusiveRectangle;
use ironrdp_pdu::input::fast_path::{FastPathInputEvent, KeyboardFlags};
use ironrdp_pdu::input::mouse::PointerFlags;
use ironrdp_pdu::input::{MousePdu, mouse::PointerFlags as Flags};
use ironrdp_pdu::rdp::headers::ShareDataPdu;
use ironrdp_pdu::rdp::refresh_rectangle::RefreshRectanglePdu;
use ironrdp_session::fast_path::ProcessorBuilder;
use ironrdp_session::image::DecodedImage;
use ironrdp_session::{ActiveStage, ActiveStageOutput, GracefulDisconnectReason};
use ironrdp_tokio::{FramedWrite as _, TokioFramed, single_sequence_step_read};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{ReadHalf, WriteHalf};
use tokio::sync::mpsc;

/// The most things waiting to be sent. More means the session is not keeping up, and input is refused.
pub(super) const QUEUE: usize = 1024;
/// How long the server has to say it can change its screen's size before the session is made again instead.
const RESIZE_WAIT: Duration = Duration::from_secs(5);
/// How long the server has to answer a goodbye.
const GOODBYE: Duration = Duration::from_secs(2);
/// How long a change of the screen's size by the server may take.
const REACTIVATION: Duration = Duration::from_secs(20);
/// One notch of the wheel, as Windows counts it.
const NOTCH: i16 = 120;
const MAX_NOTCHES: u16 = 8;

/// What the session is asked to do.
pub(super) enum Ask {
    Input(Input),
    Clip(ClipboardMessage),
    Close,
}

pub(super) struct Run {
    reader: TokioFramed<ReadHalf<Shareable>>,
    writer: TokioFramed<WriteHalf<Shareable>>,
    stage: ActiveStage,
    image: DecodedImage,
    screen: Arc<Screen>,
    shared: Arc<Shared>,
    incoming: mpsc::Receiver<Ask>,
    tell: mpsc::Sender<RemoteEvent>,
    max_pixels: usize,
    /// The buttons last sent as held.
    buttons: u8,
    /// A size asked for that the server couldn't be told yet.
    pending: Option<(u16, u16, u32)>,
    started: Instant,
    /// When the goodbye was sent.
    leaving: Option<Instant>,
    /// Something was drawn that the one above hasn't been told about.
    drawn: bool,
}

type Outputs = Vec<ActiveStageOutput>;

fn said(e: impl std::error::Error) -> String {
    let mut all = e.to_string();
    let mut source = e.source();
    while let Some(s) = source {
        all.push_str(": ");
        all.push_str(&s.to_string());
        source = s.source();
    }
    all
}

fn lost(e: std::io::Error) -> String {
    if e.kind() == std::io::ErrorKind::UnexpectedEof {
        crate::session::ended::SERVER_CLOSED.into()
    } else {
        format!("{}: {e}", crate::session::ended::LOST)
    }
}

impl Run {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        result: ConnectionResult,
        stream: Shareable,
        leftover: ironrdp_tokio::bytes::BytesMut,
        screen: Arc<Screen>,
        shared: Arc<Shared>,
        incoming: mpsc::Receiver<Ask>,
        tell: mpsc::Sender<RemoteEvent>,
        max_pixels: usize,
    ) -> Self {
        let (read, write) = tokio::io::split(stream);
        let size = result.desktop_size;
        Self {
            reader: TokioFramed::new_with_leftover(read, leftover),
            writer: TokioFramed::new(write),
            image: DecodedImage::new(PixelFormat::RgbA32, size.width, size.height),
            stage: ActiveStage::new(result),
            screen,
            shared,
            incoming,
            tell,
            max_pixels,
            buttons: 0,
            pending: None,
            started: Instant::now(),
            leaving: None,
            drawn: false,
        }
    }

    /// Runs until the session is over, and says why.
    pub async fn serve(mut self) {
        let why = match self.run().await {
            Ok(why) => why,
            // Asked to leave: however it ended, it ended as asked.
            Err(_) if self.leaving.is_some() => None,
            // The server ended it and that was already said.
            Err(why) if why.is_empty() => return,
            Err(why) => Some(why),
        };
        let _ = self.tell.send(RemoteEvent::Closed(why)).await;
    }

    async fn run(&mut self) -> Result<Option<String>, String> {
        let mut tick = tokio::time::interval(Duration::from_millis(500));
        loop {
            let outputs = tokio::select! {
                frame = self.reader.read_pdu() => {
                    let (action, payload) = frame.map_err(lost)?;
                    self.stage.process(&mut self.image, action, &payload).map_err(said)?
                }
                ask = self.incoming.recv() => match ask {
                    None | Some(Ask::Close) => self.leave()?,
                    Some(Ask::Input(input)) => self.input(input)?,
                    Some(Ask::Clip(message)) => self.clip(message)?,
                },
                _ = tick.tick() => self.tick()?,
            };
            if self.leaving.is_some_and(|since| since.elapsed() > GOODBYE) {
                return Ok(None);
            }
            for output in outputs {
                if let Some(over) = self.output(output).await? {
                    return Ok(over);
                }
            }
            if std::mem::take(&mut self.drawn) {
                // A full queue already holds this news.
                let _ = self.tell.try_send(RemoteEvent::Changed);
            }
        }
    }

    fn leave(&mut self) -> Result<Outputs, String> {
        if self.leaving.is_some() {
            return Ok(Vec::new());
        }
        self.leaving = Some(Instant::now());
        self.stage.graceful_shutdown().map_err(said)
    }

    fn tick(&mut self) -> Result<Outputs, String> {
        self.resize()
    }

    /// Tells the server the size that is wanted, once it can be told.
    fn resize(&mut self) -> Result<Outputs, String> {
        let Some((width, height, scale)) = self.pending else { return Ok(Vec::new()) };
        let (width, height) = fit_size(width, height);
        if (width, height) == (self.image.width(), self.image.height()) {
            self.pending = None;
            return Ok(Vec::new());
        }
        match self.stage.encode_resize(width.into(), height.into(), Some(scale), None) {
            Some(frame) => {
                self.pending = None;
                Ok(vec![ActiveStageOutput::ResponseFrame(frame.map_err(said)?)])
            }
            // The server hasn't said yet whether it can.
            None if self.started.elapsed() < RESIZE_WAIT => Ok(Vec::new()),
            None => {
                self.pending = None;
                let _ = self.tell.try_send(RemoteEvent::Remake { width, height });
                Ok(Vec::new())
            }
        }
    }

    fn input(&mut self, input: Input) -> Result<Outputs, String> {
        let mut events = Vec::new();
        match input {
            Input::Strokes(strokes) => {
                for s in strokes {
                    stroke(s, &mut events);
                }
            }
            Input::Pointer { x, y, buttons } => {
                events.push(mouse(Flags::MOVE, 0, x, y));
                for (bit, flag) in
                    [(1, Flags::LEFT_BUTTON), (2, Flags::MIDDLE_BUTTON_OR_WHEEL), (4, Flags::RIGHT_BUTTON)]
                {
                    let (was, is) = (self.buttons & bit != 0, buttons & bit != 0);
                    if was != is {
                        events.push(mouse(if is { flag | Flags::DOWN } else { flag }, 0, x, y));
                    }
                }
                self.buttons = buttons & 0b111;
            }
            Input::Wheel { x, y, vertical, horizontal } => {
                for (notches, flag) in
                    [(vertical, Flags::VERTICAL_WHEEL), (horizontal, Flags::HORIZONTAL_WHEEL)]
                {
                    let units = if notches > 0 { NOTCH } else { -NOTCH };
                    for _ in 0..notches.unsigned_abs().min(MAX_NOTCHES) {
                        events.push(mouse(flag, units, x, y));
                    }
                }
            }
            Input::Clipboard(text) => {
                self.shared.offer(text);
                let Some(clip) = self.stage.get_svc_processor_mut::<CliprdrClient>() else {
                    return Ok(Vec::new());
                };
                let messages = clip.initiate_copy(&text_formats()).map_err(said)?;
                let frame = self.stage.process_svc_processor_messages(messages).map_err(said)?;
                return Ok(vec![ActiveStageOutput::ResponseFrame(frame)]);
            }
            Input::Resize { width, height, scale } => {
                self.pending = Some((width, height, scale));
                return self.resize();
            }
            Input::Refresh => {
                let all = InclusiveRectangle {
                    left: 0,
                    top: 0,
                    right: self.image.width().saturating_sub(1),
                    bottom: self.image.height().saturating_sub(1),
                };
                let mut frame = WriteBuf::new();
                let pdu = ShareDataPdu::RefreshRectangle(RefreshRectanglePdu { areas_to_refresh: vec![all] });
                self.stage.encode_static(&mut frame, pdu).map_err(said)?;
                return Ok(vec![ActiveStageOutput::ResponseFrame(frame.into_inner())]);
            }
        }
        if events.is_empty() {
            return Ok(Vec::new());
        }
        self.stage.process_fastpath_input(&mut self.image, &events).map_err(said)
    }

    fn clip(&mut self, message: ClipboardMessage) -> Result<Outputs, String> {
        let Some(clip) = self.stage.get_svc_processor_mut::<CliprdrClient>() else { return Ok(Vec::new()) };
        let messages = match message {
            ClipboardMessage::SendInitiateCopy(formats) => clip.initiate_copy(&formats),
            ClipboardMessage::SendFormatData(response) => clip.submit_format_data(response),
            ClipboardMessage::SendInitiatePaste(format) => clip.initiate_paste(format),
            // Files are never copied either way (ADR 0038 §5).
            _ => return Ok(Vec::new()),
        }
        .map_err(said)?;
        let frame = self.stage.process_svc_processor_messages(messages).map_err(said)?;
        Ok(vec![ActiveStageOutput::ResponseFrame(frame)])
    }

    /// Acts on one thing the protocol produced. Some(why) ends the session.
    async fn output(&mut self, output: ActiveStageOutput) -> Result<Option<Option<String>>, String> {
        match output {
            ActiveStageOutput::ResponseFrame(frame) => {
                if !frame.is_empty() {
                    self.writer.write_all(&frame).await.map_err(lost)?;
                }
            }
            ActiveStageOutput::GraphicsUpdate(region) => self.draw(&region),
            ActiveStageOutput::PointerDefault => self.pointer(Pointer::Default),
            ActiveStageOutput::PointerHidden => self.pointer(Pointer::Hidden),
            ActiveStageOutput::PointerBitmap(p) => self.pointer(Pointer::Shape(Cursor {
                hot_x: p.hotspot_x,
                hot_y: p.hotspot_y,
                width: p.width,
                height: p.height,
                rgba: p.bitmap_data.clone(),
            })),
            ActiveStageOutput::DeactivateAll(sequence) => {
                tokio::time::timeout(REACTIVATION, self.reactivate(*sequence))
                    .await
                    .map_err(|_| "the server took too long to change its screen".to_string())??;
            }
            ActiveStageOutput::Terminate(reason) => {
                return Ok(Some(match reason {
                    GracefulDisconnectReason::UserInitiated => None,
                    _ if self.leaving.is_some() => None,
                    other => {
                        let said = crate::session::shown(&other.description(), false);
                        let _ = self.tell.send(RemoteEvent::Ended(said)).await;
                        return Err(String::new());
                    }
                }));
            }
            ActiveStageOutput::PointerPosition { .. } => {}
        }
        Ok(None)
    }

    fn pointer(&mut self, p: Pointer) {
        self.screen.set_pointer(p);
        self.drawn = true;
    }

    /// Copies what changed from the protocol's picture to the shared one.
    fn draw(&mut self, region: &InclusiveRectangle) {
        let (width, height) = (self.image.width(), self.image.height());
        let (x0, y0) = (region.left.min(width), region.top.min(height));
        let x1 = region.right.saturating_add(1).min(width);
        let y1 = region.bottom.saturating_add(1).min(height);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let (stride, data) = (self.image.stride(), self.image.data());
        let across = x1 - x0;
        let mut frame = self.screen.lock();
        if (frame.width, frame.height) != (width, height) {
            return;
        }
        for y in usize::from(y0)..usize::from(y1) {
            let start = y * stride + usize::from(x0) * 4;
            let (Some(from), Some(to)) =
                (data.get(start..start + usize::from(across) * 4), frame.row_mut(x0, y, across))
            else {
                break;
            };
            to.copy_from_slice(from);
            // The protocol leaves the fourth byte as it likes; the window needs it opaque.
            for p in to.as_chunks_mut::<4>().0 {
                p[3] = 255;
            }
        }
        drop(frame);
        self.screen.damage(Rect { x: x0, y: y0, width: across, height: y1 - y0 });
        self.drawn = true;
    }

    /// The server took the session's screen away to give it another (a new size): the capabilities are
    /// exchanged again, and the picture starts black at the new size.
    async fn reactivate(&mut self, mut sequence: ConnectionActivationSequence) -> Result<(), String> {
        let mut buf = WriteBuf::new();
        loop {
            let written =
                single_sequence_step_read(&mut self.reader, &mut sequence, &mut buf).await.map_err(said)?;
            if written.size().is_some() {
                self.writer.write_all(buf.filled()).await.map_err(lost)?;
            }
            let ConnectionActivationState::Finalized {
                io_channel_id,
                user_channel_id,
                desktop_size,
                enable_server_pointer,
                pointer_software_rendering,
            } = sequence.state
            else {
                continue;
            };
            let (width, height) = (desktop_size.width, desktop_size.height);
            if usize::from(width) * usize::from(height) > self.max_pixels || width == 0 || height == 0 {
                return Err(format!("the screen is too large ({width} x {height})"));
            }
            self.image = DecodedImage::new(PixelFormat::RgbA32, width, height);
            self.screen.resize(width, height).map_err(|e| e.to_string())?;
            self.drawn = true;
            self.stage.set_fastpath_processor(
                ProcessorBuilder {
                    io_channel_id,
                    user_channel_id,
                    enable_server_pointer,
                    pointer_software_rendering,
                }
                .build(),
            );
            self.stage.set_enable_server_pointer(enable_server_pointer);
            return Ok(());
        }
    }
}

fn mouse(flags: PointerFlags, wheel: i16, x: u16, y: u16) -> FastPathInputEvent {
    FastPathInputEvent::MouseEvent(MousePdu {
        flags,
        number_of_wheel_rotation_units: wheel,
        x_position: x,
        y_position: y,
    })
}

/// One stroke as RDP sends it: keys by their place on a US keyboard, text as Unicode.
fn stroke(s: Stroke, events: &mut Vec<FastPathInputEvent>) {
    let key = |code: u8, extended: bool, down: bool| {
        let mut flags = if down { KeyboardFlags::empty() } else { KeyboardFlags::RELEASE };
        if extended {
            flags |= KeyboardFlags::EXTENDED;
        }
        FastPathInputEvent::KeyboardEvent(flags, code)
    };
    match s {
        Stroke::Key(k, down) => {
            events.extend(keys::scancode(k).map(|(code, extended)| key(code, extended, down)))
        }
        Stroke::Place(c, down) => events.extend(keys::place_scancode(c).map(|code| key(code, false, down))),
        Stroke::Text(c) => {
            let mut units = [0; 2];
            for unit in c.encode_utf16(&mut units) {
                events.push(FastPathInputEvent::UnicodeKeyboardEvent(KeyboardFlags::empty(), *unit));
                events.push(FastPathInputEvent::UnicodeKeyboardEvent(KeyboardFlags::RELEASE, *unit));
            }
        }
    }
}
