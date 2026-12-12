// SPDX-License-Identifier: GPL-3.0-only
//! Turns encoded rectangles into RGBA pixels. Nothing a server sends is trusted to fit.

use crate::{Error, Result};
use flate2::{Decompress, FlushDecompress, Status};
use tokio::io::{AsyncRead, AsyncReadExt};

pub(super) const RAW: i32 = 0;
pub(super) const COPY_RECT: i32 = 1;
pub(super) const RRE: i32 = 2;
pub(super) const HEXTILE: i32 = 5;
pub(super) const ZLIB: i32 = 6;
pub(super) const TRLE: i32 = 15;
pub(super) const ZRLE: i32 = 16;
pub(super) const DESKTOP_SIZE: i32 = -223;
/// The size of the screen, with the screens it is made of; a server that sends it can be asked for a new size.
pub(super) const EXTENDED_DESKTOP_SIZE: i32 = -308;
pub(super) const LAST_RECT: i32 = -224;
pub(super) const CURSOR: i32 = -239;

pub(super) type Pixel = [u8; 4];

/// How many colours the server is asked to send. Fewer bits per pixel is less to send over a slow line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Depth {
    /// 24 bits of colour in 32-bit pixels: every colour.
    #[default]
    True,
    /// 16 bits: 65,536 colours.
    High,
    /// 8 bits: 256 colours.
    Low,
}

impl Depth {
    /// As settings name it; anything unknown is every colour.
    pub fn from_setting(text: &str) -> Self {
        match text {
            "high" | "16" => Self::High,
            "low" | "8" => Self::Low,
            _ => Self::True,
        }
    }
    /// The bytes of one pixel.
    pub(super) fn bytes(self) -> usize {
        match self {
            Self::True => 4,
            Self::High => 2,
            Self::Low => 1,
        }
    }
    /// The bytes of one pixel where the protocol leaves out the unused one.
    fn compact(self) -> usize {
        match self {
            Self::True => 3,
            Self::High => 2,
            Self::Low => 1,
        }
    }
    /// The pixel format to ask the server for: little-endian true colour, red lowest where there is room.
    pub(super) fn format(self) -> [u8; 16] {
        match self {
            Self::True => [32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 0, 8, 16, 0, 0, 0],
            Self::High => [16, 16, 0, 1, 0, 31, 0, 63, 0, 31, 11, 5, 0, 0, 0, 0],
            Self::Low => [8, 8, 0, 1, 0, 7, 0, 7, 0, 3, 0, 3, 6, 0, 0, 0],
        }
    }
    /// One pixel as the server sends it (`bytes` or `compact` long) made red, green, blue, opaque.
    fn pixel(self, p: &[u8]) -> Pixel {
        match (self, p) {
            (Self::True, [red, green, blue, ..]) => [*red, *green, *blue, 255],
            (Self::High, [low, high, ..]) => {
                let v = u16::from_le_bytes([*low, *high]);
                let wide =
                    |v: u16, max: u16| ((u32::from(v) * 255 + u32::from(max) / 2) / u32::from(max)) as u8;
                [wide(v >> 11, 31), wide((v >> 5) & 63, 63), wide(v & 31, 31), 255]
            }
            (Self::Low, [v, ..]) => {
                let wide =
                    |v: u8, max: u8| ((u16::from(v) * 255 + u16::from(max) / 2) / u16::from(max)) as u8;
                [wide(v & 7, 7), wide((v >> 3) & 7, 7), wide(v >> 6, 3), 255]
            }
            _ => [0, 0, 0, 255],
        }
    }
    /// Whole pixels as the server sends them, made RGBA into `out`.
    fn expand(self, from: &[u8], out: &mut [u8]) {
        for (source, target) in from.chunks_exact(self.bytes()).zip(out.as_chunks_mut::<4>().0) {
            *target = self.pixel(source);
        }
    }
}

fn bad(what: &str) -> Error {
    Error::Protocol(format!("the server sent a broken picture ({what})"))
}

/// Where a rectangle is drawn. Places are within the rectangle and already checked to fit.
pub(super) trait Paint {
    /// One colour over part of the rectangle.
    fn fill(&mut self, x: usize, y: usize, width: usize, height: usize, colour: Pixel);
    /// The whole rectangle, row by row.
    fn pixels(&mut self, data: &[u8]);
}

/// The pixels of one rectangle.
struct Canvas {
    width: usize,
    height: usize,
    data: Vec<u8>,
}

impl Canvas {
    /// Reuses the memory of the canvas before. Every encoding draws each of its pixels, so what is
    /// left from before is never seen and needn't be cleared.
    fn reuse(mut data: Vec<u8>, width: usize, height: usize) -> Self {
        data.resize(width * height * 4, 0);
        Self { width, height, data }
    }
    /// One row of a part of the canvas.
    fn row(&mut self, x: usize, y: usize, width: usize) -> Result<&mut [u8]> {
        if x + width > self.width || y >= self.height {
            return Err(bad("outside its rectangle"));
        }
        let start = (y * self.width + x) * 4;
        self.data.get_mut(start..start + width * 4).ok_or_else(|| bad("outside its rectangle"))
    }
    fn fill(&mut self, x: usize, y: usize, width: usize, height: usize, pixel: Pixel) -> Result<()> {
        for line in y..y + height {
            for p in self.row(x, line, width)?.as_chunks_mut::<4>().0 {
                *p = pixel;
            }
        }
        Ok(())
    }
    /// Puts pixels into a part of the canvas, row by row.
    fn put(&mut self, x: usize, y: usize, width: usize, pixels: &[Pixel]) -> Result<()> {
        for (line, row) in pixels.chunks(width.max(1)).enumerate() {
            self.row(x, y + line, row.len())?.copy_from_slice(row.as_flattened());
        }
        Ok(())
    }
}

async fn pixel(r: &mut (impl AsyncRead + Unpin), depth: Depth) -> Result<Pixel> {
    let mut p = [0; 4];
    let p = p.get_mut(..depth.bytes()).unwrap_or_default();
    r.read_exact(p).await?;
    Ok(depth.pixel(p))
}

/// A pixel without its unused byte.
async fn short_pixel(r: &mut (impl AsyncRead + Unpin), depth: Depth) -> Result<Pixel> {
    let mut p = [0; 3];
    let p = p.get_mut(..depth.compact()).unwrap_or_default();
    r.read_exact(p).await?;
    Ok(depth.pixel(p))
}

/// `count` pixels without their unused byte, read at once.
async fn short_pixels(
    r: &mut (impl AsyncRead + Unpin),
    depth: Depth,
    bytes: &mut Vec<u8>,
    count: usize,
    into: &mut Vec<Pixel>,
) -> Result<()> {
    bytes.resize(count * depth.compact(), 0);
    r.read_exact(bytes).await?;
    into.extend(bytes.chunks_exact(depth.compact()).map(|p| depth.pixel(p)));
    Ok(())
}

fn make_opaque(data: &mut [u8]) {
    for p in data.as_chunks_mut::<4>().0 {
        p[3] = 255;
    }
}

/// Decodes rectangles. The compressed encodings continue one stream over the whole session.
pub(super) struct Decoder {
    zlib: Decompress,
    zrle: Decompress,
    /// The memory of the last canvas, for the next.
    spare: Vec<u8>,
    /// The pixels the server was asked for.
    depth: Depth,
    /// Pixels as they came, before they are made RGBA: only for depths below every colour.
    scratch: Vec<u8>,
}

impl Decoder {
    pub fn new(depth: Depth) -> Self {
        Self {
            zlib: Decompress::new(true),
            zrle: Decompress::new(true),
            spare: Vec::new(),
            depth,
            scratch: Vec::new(),
        }
    }

    /// Reads one rectangle and draws it; the caller has checked that its size is sensible.
    pub async fn rectangle(
        &mut self,
        r: &mut (impl AsyncRead + Unpin),
        encoding: i32,
        width: usize,
        height: usize,
        paint: &mut impl Paint,
    ) -> Result<()> {
        if encoding == RRE {
            // Painted part by part: one colour over most of it needs no picture of its own.
            return rre(r, self.depth, width, height, paint).await;
        }
        if !matches!(encoding, RAW | HEXTILE | ZLIB | TRLE | ZRLE) {
            return Err(Error::Unsupported(format!("picture encoding {encoding}")));
        }
        let mut canvas = Canvas::reuse(std::mem::take(&mut self.spare), width, height);
        let drawn = self.draw(r, encoding, &mut canvas).await;
        if drawn.is_ok() {
            paint.pixels(&canvas.data);
        }
        self.spare = canvas.data;
        drawn
    }

    async fn draw(
        &mut self,
        r: &mut (impl AsyncRead + Unpin),
        encoding: i32,
        canvas: &mut Canvas,
    ) -> Result<()> {
        let (width, height) = (canvas.width, canvas.height);
        let depth = self.depth;
        match encoding {
            RAW if depth == Depth::True => {
                r.read_exact(&mut canvas.data).await?;
                make_opaque(&mut canvas.data);
            }
            RAW => {
                self.scratch.resize(width * height * depth.bytes(), 0);
                r.read_exact(&mut self.scratch).await?;
                depth.expand(&self.scratch, &mut canvas.data);
            }
            HEXTILE => hextile(r, depth, canvas).await?,
            ZLIB => {
                let size = width * height * depth.bytes();
                let packed = packed(r, size).await?;
                let data = inflate(&mut self.zlib, &packed, size)?;
                if data.len() != size {
                    return Err(bad("wrong size"));
                }
                if depth == Depth::True {
                    canvas.data = data;
                    make_opaque(&mut canvas.data);
                } else {
                    depth.expand(&data, &mut canvas.data);
                }
            }
            TRLE => tiles(r, depth, canvas, 16, true).await?,
            ZRLE => {
                // The most a tile can take: every pixel a run of its own, plus a full palette.
                let count = width.div_ceil(64) * height.div_ceil(64);
                let most = width * height * 4 + count * 400;
                let packed = packed(r, most).await?;
                let data = inflate(&mut self.zrle, &packed, most)?;
                tiles(&mut data.as_slice(), depth, canvas, 64, false).await?;
            }
            other => return Err(Error::Unsupported(format!("picture encoding {other}"))),
        }
        Ok(())
    }
}

/// Compressed data with its length in front. `most` is the size it may unpack to.
async fn packed(r: &mut (impl AsyncRead + Unpin), most: usize) -> Result<Vec<u8>> {
    let len = r.read_u32().await? as usize;
    // Compression that makes things bigger only does so by very little.
    if len > most + most / 100 + 1024 {
        return Err(bad("too much data"));
    }
    let mut data = vec![0; len];
    r.read_exact(&mut data).await?;
    Ok(data)
}

fn inflate(stream: &mut Decompress, input: &[u8], most: usize) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut used = 0;
    loop {
        if out.len() == out.capacity() {
            out.reserve((out.len().max(32 * 1024)).min(most.saturating_sub(out.len()) + 1));
        }
        let before = (used, out.len());
        let start = stream.total_in();
        let rest = input.get(used..).unwrap_or_default();
        let status = stream
            .decompress_vec(rest, &mut out, FlushDecompress::Sync)
            .map_err(|_| bad("not compressed correctly"))?;
        used += usize::try_from(stream.total_in() - start).unwrap_or(usize::MAX);
        if out.len() > most {
            return Err(bad("unpacks to too much"));
        }
        let room = out.len() < out.capacity();
        if (used >= input.len() && room) || status == Status::StreamEnd || before == (used, out.len()) {
            return if used >= input.len() { Ok(out) } else { Err(bad("not compressed correctly")) };
        }
    }
}

async fn rre(
    r: &mut (impl AsyncRead + Unpin),
    depth: Depth,
    across: usize,
    down: usize,
    paint: &mut impl Paint,
) -> Result<()> {
    let count = r.read_u32().await? as usize;
    if count > across * down {
        return Err(bad("too many parts"));
    }
    let background = pixel(r, depth).await?;
    paint.fill(0, 0, across, down, background);
    // Parts may cover each other, but not without end.
    let mut left = across * down * 8;
    for _ in 0..count {
        let colour = pixel(r, depth).await?;
        let mut place = [0; 8];
        r.read_exact(&mut place).await?;
        let [x, y, width, height] = place.as_chunks::<2>().0 else { return Err(bad("a part")) };
        let [x, y, width, height] = [x, y, width, height].map(|v| usize::from(u16::from_be_bytes(*v)));
        if x + width > across || y + height > down {
            return Err(bad("outside its rectangle"));
        }
        left = left.checked_sub(width * height).ok_or_else(|| bad("too many parts"))?;
        paint.fill(x, y, width, height, colour);
    }
    Ok(())
}

async fn hextile(r: &mut (impl AsyncRead + Unpin), depth: Depth, canvas: &mut Canvas) -> Result<()> {
    let mut background = [0, 0, 0, 255];
    let mut foreground = [0, 0, 0, 255];
    // One row of a tile as it comes, for depths below every colour.
    let mut raw = [0u8; 16 * 2];
    for y in (0..canvas.height).step_by(16) {
        for x in (0..canvas.width).step_by(16) {
            let (width, height) = ((canvas.width - x).min(16), (canvas.height - y).min(16));
            let flags = r.read_u8().await?;
            if flags & 1 != 0 {
                for line in y..y + height {
                    let row = canvas.row(x, line, width)?;
                    if depth == Depth::True {
                        r.read_exact(row).await?;
                        make_opaque(row);
                    } else {
                        let raw = raw.get_mut(..width * depth.bytes()).ok_or_else(|| bad("a tile"))?;
                        r.read_exact(raw).await?;
                        depth.expand(raw, row);
                    }
                }
                continue;
            }
            if flags & 2 != 0 {
                background = pixel(r, depth).await?;
            }
            if flags & 4 != 0 {
                foreground = pixel(r, depth).await?;
            }
            canvas.fill(x, y, width, height, background)?;
            let parts = if flags & 8 != 0 { r.read_u8().await? } else { 0 };
            for _ in 0..parts {
                let colour = if flags & 16 != 0 { pixel(r, depth).await? } else { foreground };
                let place = r.read_u8().await?;
                let size = r.read_u8().await?;
                let (px, py) = (usize::from(place >> 4), usize::from(place & 15));
                let (pw, ph) = (usize::from(size >> 4) + 1, usize::from(size & 15) + 1);
                if px + pw > width || py + ph > height {
                    return Err(bad("outside its tile"));
                }
                canvas.fill(x + px, y + py, pw, ph, colour)?;
            }
        }
    }
    Ok(())
}

/// TRLE and ZRLE tiles. Only TRLE may use the palette of the tile before.
async fn tiles(
    r: &mut (impl AsyncRead + Unpin),
    depth: Depth,
    canvas: &mut Canvas,
    side: usize,
    reuse: bool,
) -> Result<()> {
    let mut palette: Vec<Pixel> = Vec::new();
    let mut pixels: Vec<Pixel> = Vec::new();
    let mut bytes: Vec<u8> = Vec::new();
    for y in (0..canvas.height).step_by(side) {
        for x in (0..canvas.width).step_by(side) {
            let (width, height) = ((canvas.width - x).min(side), (canvas.height - y).min(side));
            let size = width * height;
            let kind = r.read_u8().await?;
            pixels.clear();
            let new = match kind {
                1 => 1,
                2..=16 => kind,
                130..=255 => kind - 128,
                _ => 0,
            };
            if new > 0 {
                palette.clear();
                short_pixels(r, depth, &mut bytes, new.into(), &mut palette).await?;
            }
            match kind {
                0 => short_pixels(r, depth, &mut bytes, size, &mut pixels).await?,
                1 => {
                    canvas.fill(x, y, width, height, *palette.first().ok_or_else(|| bad("no colour"))?)?;
                    continue;
                }
                2..=16 => packed_palette(r, &palette, &mut bytes, &mut pixels, width, height).await?,
                127 if reuse => packed_palette(r, &palette, &mut bytes, &mut pixels, width, height).await?,
                128 => {
                    while pixels.len() < size {
                        let colour = short_pixel(r, depth).await?;
                        run(r, &mut pixels, colour, size).await?;
                    }
                }
                130..=255 => palette_runs(r, &palette, &mut pixels, size).await?,
                129 if reuse => palette_runs(r, &palette, &mut pixels, size).await?,
                _ => return Err(bad("unknown tile")),
            }
            canvas.put(x, y, width, &pixels)?;
        }
    }
    Ok(())
}

async fn packed_palette(
    r: &mut (impl AsyncRead + Unpin),
    palette: &[Pixel],
    bytes: &mut Vec<u8>,
    pixels: &mut Vec<Pixel>,
    width: usize,
    height: usize,
) -> Result<()> {
    let bits = match palette.len() {
        2 => 1,
        3 | 4 => 2,
        5..=16 => 4,
        _ => return Err(bad("wrong palette")),
    };
    // Each row starts on a byte of its own.
    let stride = (width * bits).div_ceil(8);
    bytes.resize(stride * height, 0);
    r.read_exact(bytes).await?;
    for line in bytes.chunks_exact(stride.max(1)).take(height) {
        for i in 0..width {
            let at = i * bits;
            let byte = line.get(at / 8).copied().unwrap_or(0);
            let index = usize::from(byte >> (8 - bits - at % 8)) & ((1 << bits) - 1);
            pixels.push(*palette.get(index).ok_or_else(|| bad("wrong palette"))?);
        }
    }
    Ok(())
}

async fn palette_runs(
    r: &mut (impl AsyncRead + Unpin),
    palette: &[Pixel],
    pixels: &mut Vec<Pixel>,
    size: usize,
) -> Result<()> {
    while pixels.len() < size {
        let index = r.read_u8().await?;
        let colour = *palette.get(usize::from(index & 127)).ok_or_else(|| bad("wrong palette"))?;
        if index & 128 == 0 {
            pixels.push(colour);
        } else {
            run(r, pixels, colour, size).await?;
        }
    }
    Ok(())
}

async fn run(
    r: &mut (impl AsyncRead + Unpin),
    pixels: &mut Vec<Pixel>,
    colour: Pixel,
    size: usize,
) -> Result<()> {
    let mut length = 1;
    loop {
        let more = r.read_u8().await?;
        length += usize::from(more);
        if pixels.len() + length > size {
            return Err(bad("outside its tile"));
        }
        if more != 255 {
            break;
        }
    }
    pixels.resize(pixels.len() + length, colour);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::pin::Pin;
    use std::task::{Context, Poll};

    /// Counts how often it is read from.
    struct Counting<'a>(&'a [u8], usize);
    impl AsyncRead for Counting<'_> {
        fn poll_read(
            mut self: Pin<&mut Self>,
            cx: &mut Context<'_>,
            buf: &mut tokio::io::ReadBuf<'_>,
        ) -> Poll<std::io::Result<()>> {
            self.1 += 1;
            let mut rest = self.0;
            let done = Pin::new(&mut rest).poll_read(cx, buf);
            self.0 = rest;
            done
        }
    }

    /// Keeps what was drawn.
    #[derive(Default)]
    struct Drawn {
        fills: Vec<(usize, usize, usize, usize, Pixel)>,
        pixels: Vec<u8>,
    }
    impl Paint for Drawn {
        fn fill(&mut self, x: usize, y: usize, width: usize, height: usize, colour: Pixel) {
            self.fills.push((x, y, width, height, colour));
        }
        fn pixels(&mut self, data: &[u8]) {
            self.pixels = data.to_vec();
        }
    }

    #[tokio::test]
    async fn pictures_are_read_in_pieces_not_pixel_by_pixel() {
        // One TRLE tile of 16 x 16 pixels, each sent in full.
        let mut data = vec![0];
        data.extend((0..256u32).flat_map(|i| [i as u8, 1, 2]));
        let mut r = Counting(&data, 0);
        let mut drawn = Drawn::default();
        Decoder::new(Depth::True).rectangle(&mut r, TRLE, 16, 16, &mut drawn).await.unwrap();
        assert!(r.1 < 10, "it was read {} times", r.1);
        assert_eq!(drawn.pixels.len(), 16 * 16 * 4);
        assert_eq!(drawn.pixels.get(4..8), Some(&[1, 1, 2, 255][..]));
        assert!(r.0.is_empty());
    }

    #[tokio::test]
    async fn plain_areas_are_painted_without_a_picture_of_their_own() {
        let mut data = 1u32.to_be_bytes().to_vec();
        data.extend([9, 9, 9, 0]);
        data.extend([1, 2, 3, 0, 0, 10, 0, 20, 0, 5, 0, 6]);
        let mut drawn = Drawn::default();
        Decoder::new(Depth::True).rectangle(&mut data.as_slice(), RRE, 4000, 4000, &mut drawn).await.unwrap();
        assert!(drawn.pixels.is_empty());
        assert_eq!(drawn.fills, [(0, 0, 4000, 4000, [9, 9, 9, 255]), (10, 20, 5, 6, [1, 2, 3, 255])]);
        let mut outside = 1u32.to_be_bytes().to_vec();
        outside.extend([9, 9, 9, 0, 1, 2, 3, 0, 0, 0, 0, 0, 0, 3, 0, 1]);
        let mut drawn = Drawn::default();
        assert!(
            Decoder::new(Depth::True)
                .rectangle(&mut outside.as_slice(), RRE, 2, 2, &mut drawn)
                .await
                .is_err()
        );
    }
}
