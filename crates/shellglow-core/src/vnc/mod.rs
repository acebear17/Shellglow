// SPDX-License-Identifier: GPL-3.0-only
//! A VNC client (the RFB protocol, versions 3.3 to 3.8) over any stream, SSH tunnels included.

mod decode;
mod handshake;
#[cfg(test)]
mod tests;

pub use crate::desktop::{Cursor, Frame, Rect};
use crate::desktop::{MAX_PIXELS, Screen};
use crate::secret::Secret;
use crate::transfer::net::{BoxStream, Tls, in_time};
use crate::{Error, Result};
use decode::Decoder;
pub use decode::Depth;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader, ReadHalf};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

const MAX_CURSOR: u16 = 512;
/// More clipboard text than this is read and thrown away.
const MAX_CLIPBOARD: usize = 1024 * 1024;
const MAX_SKIPPED: usize = 64 * 1024 * 1024;

/// The picture encoding asked for first. The others stay on offer, so a server without it still works.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Encoding {
    /// The best compression first: for most networks.
    #[default]
    Auto,
    Zrle,
    Trle,
    Hextile,
    Zlib,
    /// No compression: least work for both computers, for a fast local network.
    Raw,
}

impl Encoding {
    /// As settings name it; anything unknown is `Auto`.
    pub fn from_setting(text: &str) -> Self {
        match text {
            "zrle" => Self::Zrle,
            "trle" => Self::Trle,
            "hextile" => Self::Hextile,
            "zlib" => Self::Zlib,
            "raw" => Self::Raw,
            _ => Self::Auto,
        }
    }
    /// The encodings to offer, most wanted first.
    fn order(self) -> Vec<i32> {
        let usual = [decode::ZRLE, decode::TRLE, decode::HEXTILE, decode::ZLIB, decode::RRE, decode::RAW];
        let first = match self {
            Self::Auto => None,
            Self::Zrle => Some(decode::ZRLE),
            Self::Trle => Some(decode::TRLE),
            Self::Hextile => Some(decode::HEXTILE),
            Self::Zlib => Some(decode::ZLIB),
            Self::Raw => Some(decode::RAW),
        };
        // Copying a part of the screen costs nothing whatever else is chosen.
        let mut order = vec![decode::COPY_RECT];
        order.extend(first);
        order.extend(usual.into_iter().filter(|e| Some(*e) != first));
        order
    }
}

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
    /// How many colours to ask for.
    pub depth: Depth,
    /// The picture encoding to ask for first.
    pub encoding: Encoding,
    /// The screen to draw on, when one is there already (a session made again); otherwise a new one.
    pub screen: Option<Arc<Screen>>,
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
            max_pixels: MAX_PIXELS,
            timeout: Duration::from_secs(20),
            depth: Depth::True,
            encoding: Encoding::Auto,
            screen: None,
        }
    }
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

/// The screen the server said it has, as it must be named when asking for another size.
#[derive(Clone, Copy, Debug, Default)]
struct Layout {
    id: u32,
    flags: u32,
}

/// What the server lets this session change about its screen.
#[derive(Default)]
struct Resizing {
    /// The server sends the size with its screens, so it can be asked for another.
    offered: AtomicBool,
    layout: Mutex<Layout>,
}

/// A running session. Dropping it closes the connection.
pub struct VncSession {
    screen: Arc<Screen>,
    name: String,
    exposure: Exposure,
    /// Only looking: set when connecting, and changed while it runs.
    view_only: AtomicBool,
    resizing: Arc<Resizing>,
    out: mpsc::Sender<Vec<u8>>,
    tasks: [JoinHandle<()>; 2],
}

fn update_request(incremental: bool, (width, height): (u16, u16)) -> Vec<u8> {
    let mut m = vec![3, u8::from(incremental), 0, 0, 0, 0];
    m.extend_from_slice(&width.to_be_bytes());
    m.extend_from_slice(&height.to_be_bytes());
    m
}

/// Asks for pixels of the wanted depth (at full depth: red, green, blue, unused in memory), and for the known
/// encodings, the preferred one first.
fn setup(depth: Depth, encoding: Encoding) -> Vec<u8> {
    let mut m = vec![0, 0, 0, 0];
    m.extend_from_slice(&depth.format());
    let mut encodings = encoding.order();
    encodings.extend([
        decode::CURSOR,
        decode::DESKTOP_SIZE,
        decode::EXTENDED_DESKTOP_SIZE,
        decode::LAST_RECT,
    ]);
    m.extend_from_slice(&[2, 0]);
    m.extend_from_slice(&u16::try_from(encodings.len()).unwrap_or(0).to_be_bytes());
    for e in encodings {
        m.extend_from_slice(&e.to_be_bytes());
    }
    m
}

impl VncSession {
    /// Signs in over a stream that is already connected, and starts receiving the screen.
    pub async fn connect(stream: BoxStream, options: VncOptions) -> Result<(Self, mpsc::Receiver<VncEvent>)> {
        let start = in_time(options.timeout, "signing in", handshake::start(stream, &options)).await?;
        let screen = match options.screen.clone() {
            // A screen that is already shown: black, at the size the server has now.
            Some(screen) => {
                let pixels = usize::from(start.width) * usize::from(start.height);
                if pixels > options.max_pixels {
                    return Err(Error::Protocol(format!(
                        "the screen is too large ({} x {})",
                        start.width, start.height
                    )));
                }
                screen.resize(start.width, start.height)?;
                screen
            }
            None => Arc::new(Screen::new(start.width, start.height, options.max_pixels)?),
        };
        let resizing = Arc::new(Resizing::default());
        let (out, mut outgoing) = mpsc::channel::<Vec<u8>>(1024);
        let (tell, events) = mpsc::channel(256);
        let (read, mut write) = tokio::io::split(start.stream);
        let mut first = setup(options.depth, options.encoding);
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
            decoder: Decoder::new(options.depth),
            screen: screen.clone(),
            resizing: resizing.clone(),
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
            view_only: AtomicBool::new(options.view_only),
            resizing,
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
    /// The screen this session draws on, with what changed on it.
    pub fn screen(&self) -> &Arc<Screen> {
        &self.screen
    }
    /// Whether the server can be asked for another screen size.
    pub fn resizes(&self) -> bool {
        self.resizing.offered.load(Ordering::Relaxed)
    }
    /// Only look, or touch too, from now on.
    pub fn set_view_only(&self, on: bool) {
        self.view_only.store(on, Ordering::Relaxed);
    }
    pub fn is_view_only(&self) -> bool {
        self.view_only.load(Ordering::Relaxed)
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
        if self.is_view_only() {
            return Err(Error::Denied("this session is for viewing only".into()));
        }
        self.send(message)
    }

    /// Asks the server to make its screen this size. Only where the server offers it, and never when only
    /// looking: it changes the screen for everyone connected.
    pub fn set_size(&self, width: u16, height: u16) -> Result<()> {
        if !self.resizes() {
            return Err(Error::Unsupported("this server can't change its screen's size".into()));
        }
        if usize::from(width) * usize::from(height) > self.screen.max_pixels() || width == 0 || height == 0 {
            return Err(Error::Invalid("that screen size".into()));
        }
        let layout = *self.resizing.layout.lock().unwrap_or_else(PoisonError::into_inner);
        let mut m = vec![251, 0];
        m.extend_from_slice(&width.to_be_bytes());
        m.extend_from_slice(&height.to_be_bytes());
        // One screen, as large as all of it.
        m.extend_from_slice(&[1, 0]);
        m.extend_from_slice(&layout.id.to_be_bytes());
        m.extend_from_slice(&[0, 0, 0, 0]);
        m.extend_from_slice(&width.to_be_bytes());
        m.extend_from_slice(&height.to_be_bytes());
        m.extend_from_slice(&layout.flags.to_be_bytes());
        self.touch(m)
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
    resizing: Arc<Resizing>,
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
                    self.new_size(rect.width, rect.height)?;
                    damage.clear();
                    resized = true;
                    self.event(VncEvent::Resized { width: rect.width, height: rect.height }).await;
                }
                decode::EXTENDED_DESKTOP_SIZE => {
                    let screens = usize::from(self.stream.read_u8().await?);
                    let mut pad = [0; 3];
                    self.stream.read_exact(&mut pad).await?;
                    let mut first = None;
                    for _ in 0..screens {
                        let mut one = [0; 16];
                        self.stream.read_exact(&mut one).await?;
                        let [a, b, c, d, .., e, f, g, h] = one;
                        first.get_or_insert(Layout {
                            id: u32::from_be_bytes([a, b, c, d]),
                            flags: u32::from_be_bytes([e, f, g, h]),
                        });
                    }
                    // `x` says who asked (1: this session) and `y` whether it was done (0: yes). A refusal of
                    // what this session asked for changes nothing.
                    if rect.x == 1 && rect.y != 0 {
                        continue;
                    }
                    *self.resizing.layout.lock().unwrap_or_else(PoisonError::into_inner) =
                        first.unwrap_or_default();
                    self.resizing.offered.store(true, Ordering::Relaxed);
                    if (rect.width, rect.height) == self.screen.size() {
                        continue;
                    }
                    if resizes >= MAX_RESIZES {
                        return Err(Error::Protocol("the screen changes size too often".into()));
                    }
                    resizes += 1;
                    self.new_size(rect.width, rect.height)?;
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
            for r in &damage {
                self.screen.damage(*r);
            }
            self.event(VncEvent::Damage(damage)).await;
        }
        // The next update is only asked for now, so a slow viewer is never flooded.
        let request = update_request(!resized, self.screen.size());
        self.out.send(request).await.map_err(|_| Error::Connect("the connection was lost".into()))
    }

    /// The server's screen has another size: a black one of that size, unless it is too large.
    fn new_size(&self, width: u16, height: u16) -> Result<()> {
        if usize::from(width) * usize::from(height) > self.max_pixels {
            return Err(Error::Protocol(format!("the screen is too large ({width} x {height})")));
        }
        self.screen.resize(width, height)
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
