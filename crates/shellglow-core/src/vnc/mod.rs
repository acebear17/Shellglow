// SPDX-License-Identifier: GPL-3.0-only
//! A VNC client (the RFB protocol, versions 3.3 to 3.8) over any stream, SSH tunnels included.

mod decode;
mod handshake;
#[cfg(test)]
mod tests;

use crate::secret::Secret;
use crate::transfer::net::{BoxStream, Tls, in_time};
use crate::{Error, Result};
use decode::Decoder;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader, ReadHalf};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

const MAX_CURSOR: u16 = 512;
/// More clipboard text than this is read and thrown away.
const MAX_CLIPBOARD: usize = 1024 * 1024;
const MAX_SKIPPED: usize = 64 * 1024 * 1024;

/// How to sign in and what to ask for.
#[derive(Clone)]
pub struct VncOptions {
    /// The server's name, which its certificate must match.
    pub host: String,
    pub username: Option<String>,
    pub password: Option<Secret>,
    /// Leave other viewers connected.
    pub shared: bool,
    /// Look without touching: keys, pointer and clipboard are not sent.
    pub view_only: bool,
    /// Encryption is used whenever this is set and the server offers it with a certificate.
    pub tls: Option<Tls>,
    /// Refuse servers that do not encrypt.
    pub require_encryption: bool,
    /// The largest screen that is accepted.
    pub max_pixels: usize,
    pub timeout: Duration,
}

impl VncOptions {
    pub fn new(host: &str) -> Self {
        Self {
            host: host.into(),
            username: None,
            password: None,
            shared: true,
            view_only: false,
            tls: None,
            require_encryption: false,
            max_pixels: 7680 * 4320,
            timeout: Duration::from_secs(20),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
}

/// A picture of the remote screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub width: u16,
    pub height: u16,
    /// Red, green, blue, alpha for each pixel, row by row.
    pub rgba: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cursor {
    pub hot_x: u16,
    pub hot_y: u16,
    pub width: u16,
    pub height: u16,
    pub rgba: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VncEvent {
    /// The screen has a new size; its contents follow.
    Resized {
        width: u16,
        height: u16,
    },
    /// These parts of the frame changed.
    Damage(Vec<Rect>),
    Cursor(Cursor),
    Clipboard(String),
    Bell,
    /// The session is over, with the reason when it was not asked for.
    Closed(Option<String>),
}

/// What someone between this computer and the server could see of a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exposure {
    /// Encrypted, with the server's certificate checked.
    Encrypted,
    /// Everything in the open: the screen, keys typed and the clipboard.
    Plain,
    /// In the open, and the password's challenge and answer too, from which it can be worked out.
    PlainWithPassword,
}

impl Exposure {
    /// A warning to show before the session is used, unless it is encrypted. An SSH tunnel around it
    /// covers the way to the tunnel's end; the warning is for sessions without one.
    pub fn warning(self) -> Option<&'static str> {
        match self {
            Self::Encrypted => None,
            Self::Plain => Some(
                "This session isn't encrypted: anyone on the network between here and the server can see \
                 the screen and what you type.",
            ),
            Self::PlainWithPassword => Some(
                "This session isn't encrypted: anyone on the network between here and the server can see \
                 the screen and what you type, and can work out the VNC password from the sign-in. Use an \
                 SSH tunnel or a server that offers encryption, and don't reuse that password elsewhere.",
            ),
        }
    }
}

struct Screen {
    frame: Mutex<Frame>,
}

impl Screen {
    fn lock(&self) -> MutexGuard<'_, Frame> {
        self.frame.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn size(&self) -> (u16, u16) {
        let f = self.lock();
        (f.width, f.height)
    }
}

/// A running session. Dropping it closes the connection.
pub struct VncSession {
    screen: Arc<Screen>,
    name: String,
    exposure: Exposure,
    view_only: bool,
    out: mpsc::Sender<Vec<u8>>,
    tasks: [JoinHandle<()>; 2],
}

fn blank(width: u16, height: u16, max_pixels: usize) -> Result<Frame> {
    let pixels = usize::from(width) * usize::from(height);
    if pixels > max_pixels {
        return Err(Error::Protocol(format!("the screen is too large ({width} x {height})")));
    }
    let mut rgba = vec![0; pixels * 4];
    for p in rgba.as_chunks_mut::<4>().0 {
        p[3] = 255;
    }
    Ok(Frame { width, height, rgba })
}

/// Make `frame` a black screen of the new size, keeping its memory when the size hasn't changed: a server may
/// say the size again and again, and each time a new screen would be up to `max_pixels` large.
fn resize(frame: &mut Frame, width: u16, height: u16, max_pixels: usize) -> Result<()> {
    if (frame.width, frame.height) != (width, height) {
        *frame = blank(width, height, max_pixels)?;
        return Ok(());
    }
    for p in frame.rgba.as_chunks_mut::<4>().0 {
        *p = [0, 0, 0, 255];
    }
    Ok(())
}

fn update_request(incremental: bool, (width, height): (u16, u16)) -> Vec<u8> {
    let mut m = vec![3, u8::from(incremental), 0, 0, 0, 0];
    m.extend_from_slice(&width.to_be_bytes());
    m.extend_from_slice(&height.to_be_bytes());
    m
}

/// Asks for 32-bit pixels that are red, green, blue, unused in memory, and for the known encodings.
fn setup() -> Vec<u8> {
    let mut m = vec![0, 0, 0, 0, 32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 0, 8, 16, 0, 0, 0];
    let encodings = [
        decode::COPY_RECT,
        decode::ZRLE,
        decode::TRLE,
        decode::HEXTILE,
        decode::ZLIB,
        decode::RRE,
        decode::RAW,
        decode::CURSOR,
        decode::DESKTOP_SIZE,
        decode::LAST_RECT,
    ];
    m.extend_from_slice(&[2, 0, 0, 10]);
    for e in encodings {
        m.extend_from_slice(&e.to_be_bytes());
    }
    m
}

impl VncSession {
    /// Signs in over a stream that is already connected, and starts receiving the screen.
    pub async fn connect(stream: BoxStream, options: VncOptions) -> Result<(Self, mpsc::Receiver<VncEvent>)> {
        let start = in_time(options.timeout, "signing in", handshake::start(stream, &options)).await?;
        let frame = blank(start.width, start.height, options.max_pixels)?;
        let screen = Arc::new(Screen { frame: Mutex::new(frame) });
        let (out, mut outgoing) = mpsc::channel::<Vec<u8>>(1024);
        let (tell, events) = mpsc::channel(256);
        let (read, mut write) = tokio::io::split(start.stream);
        let mut first = setup();
        first.extend(update_request(false, (start.width, start.height)));
        let writer = tokio::spawn(async move {
            let mut next = Some(first);
            while let Some(message) = next {
                if write.write_all(&message).await.is_err() || write.flush().await.is_err() {
                    return;
                }
                next = outgoing.recv().await;
            }
            let _ = write.shutdown().await;
        });
        let mut receiver = Receiver {
            stream: BufReader::with_capacity(64 * 1024, read),
            decoder: Decoder::new(),
            screen: screen.clone(),
            max_pixels: options.max_pixels,
            out: out.clone(),
            tell,
        };
        let reader = tokio::spawn(async move {
            let why = match receiver.run().await {
                Ok(()) => None,
                Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                    Some("the server closed the connection".to_string())
                }
                Err(e) => Some(e.to_string()),
            };
            let _ = receiver.tell.send(VncEvent::Closed(why)).await;
        });
        let session = Self {
            screen,
            name: start.name,
            exposure: start.exposure,
            view_only: options.view_only,
            out,
            tasks: [writer, reader],
        };
        Ok((session, events))
    }

    /// The remote computer's name for its screen.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Whether the session itself is encrypted (an SSH tunnel around it does not count).
    pub fn is_encrypted(&self) -> bool {
        self.exposure == Exposure::Encrypted
    }
    /// What someone on the way could see of this session; `Exposure::warning` says it in words.
    pub fn exposure(&self) -> Exposure {
        self.exposure
    }
    /// A copy of the whole screen.
    pub fn frame(&self) -> Frame {
        self.screen.lock().clone()
    }
    /// Looks at the screen without copying it. Keep this short: drawing waits meanwhile.
    pub fn with_frame<T>(&self, look: impl FnOnce(&Frame) -> T) -> T {
        look(&self.screen.lock())
    }

    fn send(&self, message: Vec<u8>) -> Result<()> {
        self.out.try_send(message).map_err(|_| Error::Connect("the remote screen is not answering".into()))
    }
    fn touch(&self, message: Vec<u8>) -> Result<()> {
        if self.view_only {
            return Err(Error::Denied("this session is for viewing only".into()));
        }
        self.send(message)
    }

    /// Presses or releases a key, by its X11 keysym.
    pub fn send_key(&self, keysym: u32, down: bool) -> Result<()> {
        let mut m = vec![4, u8::from(down), 0, 0];
        m.extend_from_slice(&keysym.to_be_bytes());
        self.touch(m)
    }
    /// Moves the pointer. Bit 0 of `buttons` is the left one, then middle, right, wheel up and down.
    pub fn send_pointer(&self, x: u16, y: u16, buttons: u8) -> Result<()> {
        let (width, height) = self.screen.size();
        let (x, y) = (x.min(width.saturating_sub(1)), y.min(height.saturating_sub(1)));
        let mut m = vec![5, buttons];
        m.extend_from_slice(&x.to_be_bytes());
        m.extend_from_slice(&y.to_be_bytes());
        self.touch(m)
    }
    /// Puts text on the remote clipboard. The protocol only has Latin-1; other characters become `?`.
    pub fn send_clipboard(&self, text: &str) -> Result<()> {
        let bytes: Vec<u8> = text
            .replace("\r\n", "\n")
            .chars()
            .map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?'))
            .take(MAX_CLIPBOARD)
            .collect();
        let mut m = vec![6, 0, 0, 0];
        m.extend_from_slice(&u32::try_from(bytes.len()).unwrap_or(0).to_be_bytes());
        m.extend(bytes);
        self.touch(m)
    }
    /// Asks for the whole screen again.
    pub fn refresh(&self) -> Result<()> {
        self.send(update_request(false, self.screen.size()))
    }
    /// Ends the session.
    pub fn close(&self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

impl Drop for VncSession {
    fn drop(&mut self) {
        self.close();
    }
}

struct Receiver {
    stream: BufReader<ReadHalf<BoxStream>>,
    decoder: Decoder,
    screen: Arc<Screen>,
    max_pixels: usize,
    out: mpsc::Sender<Vec<u8>>,
    tell: mpsc::Sender<VncEvent>,
}

impl Receiver {
    async fn run(&mut self) -> Result<()> {
        loop {
            let kind = self.stream.read_u8().await?;
            match kind {
                0 => self.update().await?,
                1 => {
                    // Colour tables are for formats that were not asked for.
                    let mut head = [0; 5];
                    self.stream.read_exact(&mut head).await?;
                    let [.., high, low] = head;
                    self.skip(usize::from(u16::from_be_bytes([high, low])) * 6).await?;
                }
                2 => self.event(VncEvent::Bell).await,
                3 => self.clipboard().await?,
                other => {
                    return Err(Error::Protocol(format!("the server sent an unknown message ({other})")));
                }
            }
        }
    }

    /// Waits when the viewer is behind, which also slows the server down.
    async fn event(&mut self, event: VncEvent) {
        let _ = self.tell.send(event).await;
    }

    async fn skip(&mut self, len: usize) -> Result<()> {
        let mut part = (&mut self.stream).take(len as u64);
        let got = tokio::io::copy(&mut part, &mut tokio::io::sink()).await?;
        if got < len as u64 {
            return Err(std::io::Error::from(std::io::ErrorKind::UnexpectedEof).into());
        }
        Ok(())
    }

    async fn clipboard(&mut self) -> Result<()> {
        let mut head = [0; 7];
        self.stream.read_exact(&mut head).await?;
        let [_, _, _, length @ ..] = head;
        let len = u32::from_be_bytes(length) as usize;
        if len > MAX_SKIPPED {
            return Err(Error::Protocol("the server's clipboard is too large".into()));
        }
        if len > MAX_CLIPBOARD {
            return self.skip(len).await;
        }
        let mut bytes = vec![0; len];
        self.stream.read_exact(&mut bytes).await?;
        let text = bytes.into_iter().map(char::from).collect();
        self.event(VncEvent::Clipboard(text)).await;
        Ok(())
    }

    /// The server sent what changed.
    async fn update(&mut self) -> Result<()> {
        /// The most changes of size in one go.
        const MAX_RESIZES: u32 = 4;
        self.stream.read_u8().await?;
        let count = self.stream.read_u16().await?;
        let mut damage: Vec<Rect> = Vec::new();
        let mut resized = false;
        let mut resizes = 0;
        for _ in 0..count {
            let rect = Rect {
                x: self.stream.read_u16().await?,
                y: self.stream.read_u16().await?,
                width: self.stream.read_u16().await?,
                height: self.stream.read_u16().await?,
            };
            match self.stream.read_i32().await? {
                decode::LAST_RECT => break,
                decode::DESKTOP_SIZE if resizes >= MAX_RESIZES => {
                    return Err(Error::Protocol("the screen changes size too often".into()));
                }
                decode::DESKTOP_SIZE => {
                    resizes += 1;
                    resize(&mut self.screen.lock(), rect.width, rect.height, self.max_pixels)?;
                    damage.clear();
                    resized = true;
                    self.event(VncEvent::Resized { width: rect.width, height: rect.height }).await;
                }
                decode::CURSOR => {
                    let cursor = read_cursor(&mut self.stream, rect).await?;
                    self.event(VncEvent::Cursor(cursor)).await;
                }
                encoding => {
                    self.check(rect)?;
                    if encoding == decode::COPY_RECT {
                        let (x, y) = (self.stream.read_u16().await?, self.stream.read_u16().await?);
                        self.check(Rect { x, y, ..rect })?;
                        copy_rect(&mut self.screen.lock(), (x, y), rect);
                    } else {
                        let (width, height) = (rect.width.into(), rect.height.into());
                        let mut onto = Onto { screen: &self.screen, rect };
                        self.decoder.rectangle(&mut self.stream, encoding, width, height, &mut onto).await?;
                    }
                    if rect.width > 0 && rect.height > 0 {
                        damage.push(rect);
                    }
                }
            }
        }
        if !damage.is_empty() {
            self.event(VncEvent::Damage(damage)).await;
        }
        // The next update is only asked for now, so a slow viewer is never flooded.
        let request = update_request(!resized, self.screen.size());
        self.out.send(request).await.map_err(|_| Error::Connect("the connection was lost".into()))
    }

    fn check(&self, r: Rect) -> Result<()> {
        let (width, height) = self.screen.size();
        let fits = u32::from(r.x) + u32::from(r.width) <= u32::from(width)
            && u32::from(r.y) + u32::from(r.height) <= u32::from(height);
        if fits { Ok(()) } else { Err(Error::Protocol("the server drew outside the screen".into())) }
    }
}

/// The bytes of one row of a rectangle that fits in the frame.
fn row(frame: &Frame, x: u16, y: usize, width: u16) -> std::ops::Range<usize> {
    let start = (y * usize::from(frame.width) + usize::from(x)) * 4;
    start..start + usize::from(width) * 4
}

/// Draws a rectangle straight into the frame, holding it only while each piece is drawn.
struct Onto<'a> {
    screen: &'a Screen,
    rect: Rect,
}

impl decode::Paint for Onto<'_> {
    fn fill(&mut self, x: usize, y: usize, width: usize, height: usize, colour: [u8; 4]) {
        let mut frame = self.screen.lock();
        let stride = usize::from(frame.width) * 4;
        let left = (usize::from(self.rect.x) + x) * 4;
        for line in 0..height {
            let start = (usize::from(self.rect.y) + y + line) * stride + left;
            if let Some(target) = frame.rgba.get_mut(start..start + width * 4) {
                target.as_chunks_mut::<4>().0.fill(colour);
            }
        }
    }
    fn pixels(&mut self, data: &[u8]) {
        blit(&mut self.screen.lock(), self.rect, data);
    }
}

fn blit(frame: &mut Frame, r: Rect, pixels: &[u8]) {
    for (line, source) in pixels.chunks_exact((usize::from(r.width) * 4).max(1)).enumerate() {
        let range = row(frame, r.x, usize::from(r.y) + line, r.width);
        if let Some(target) = frame.rgba.get_mut(range) {
            target.copy_from_slice(source);
        }
    }
}

fn copy_rect(frame: &mut Frame, (x, y): (u16, u16), to: Rect) {
    let copy = |line: usize, frame: &mut Frame| {
        let source = row(frame, x, usize::from(y) + line, to.width);
        let target = row(frame, to.x, usize::from(to.y) + line, to.width);
        if source.end <= frame.rgba.len() && target.end <= frame.rgba.len() {
            frame.rgba.copy_within(source, target.start);
        }
    };
    // Overlapping areas: never overwrite a row before it was copied.
    let lines = 0..usize::from(to.height);
    if to.y > y {
        lines.rev().for_each(|line| copy(line, frame));
    } else {
        lines.for_each(|line| copy(line, frame));
    }
}

async fn read_cursor(r: &mut (impl AsyncRead + Unpin), rect: Rect) -> Result<Cursor> {
    if rect.width > MAX_CURSOR || rect.height > MAX_CURSOR {
        return Err(Error::Protocol("the server's pointer is too large".into()));
    }
    let (width, height) = (usize::from(rect.width), usize::from(rect.height));
    let mut rgba = vec![0; width * height * 4];
    r.read_exact(&mut rgba).await?;
    let stride = width.div_ceil(8);
    let mut mask = vec![0; stride * height];
    r.read_exact(&mut mask).await?;
    for (i, p) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (i % width.max(1), i / width.max(1));
        let bits = mask.get(y * stride + x / 8).copied().unwrap_or(0);
        p[3] = if bits & (128 >> (x % 8)) != 0 { 255 } else { 0 };
    }
    Ok(Cursor { hot_x: rect.x, hot_y: rect.y, width: rect.width, height: rect.height, rgba })
}
