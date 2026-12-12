// SPDX-License-Identifier: GPL-3.0-only
//! A read-only hex view of bytes that may be far larger than memory.
//!
//! Bytes are read a page at a time from a [`ByteSource`] and kept in a small least-recently-used cache, so
//! looking at the end of a huge file reads only the pages shown. Nothing here edits; contents are untrusted
//! and never logged.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

/// Bytes that can be read at any offset.
pub trait ByteSource: Send + Sync {
    fn len(&self) -> io::Result<u64>;
    fn is_empty(&self) -> io::Result<bool> {
        Ok(self.len()? == 0)
    }
    /// Reads up to `buf.len()` bytes at `offset`; fewer only at the end. Zero at or past the end.
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<usize>;
}

/// Bytes already in memory.
#[derive(Clone, Debug)]
pub struct MemoryBytes(pub Arc<[u8]>);

impl ByteSource for MemoryBytes {
    fn len(&self) -> io::Result<u64> {
        Ok(self.0.len() as u64)
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
        let Ok(start) = usize::try_from(offset) else { return Ok(0) };
        let src = self.0.get(start..).unwrap_or(&[]);
        let n = src.len().min(buf.len());
        if let (Some(dst), Some(src)) = (buf.get_mut(..n), src.get(..n)) {
            dst.copy_from_slice(src);
        }
        Ok(n)
    }
}

/// A file, opened once and read by seeking; never read whole.
#[derive(Debug)]
pub struct FileBytes {
    file: Mutex<File>,
}

impl FileBytes {
    pub fn open(path: impl AsRef<Path>) -> io::Result<Self> {
        Ok(Self::new(File::open(path)?))
    }

    pub fn new(file: File) -> Self {
        Self { file: Mutex::new(file) }
    }
}

impl ByteSource for FileBytes {
    fn len(&self) -> io::Result<u64> {
        let file = self.file.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(file.metadata()?.len())
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
        let mut file = self.file.lock().unwrap_or_else(PoisonError::into_inner);
        file.seek(SeekFrom::Start(offset))?;
        let mut done = 0usize;
        while let Some(rest) = buf.get_mut(done..) {
            if rest.is_empty() {
                break;
            }
            match file.read(rest) {
                Ok(0) => break,
                Ok(n) => done += n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        Ok(done)
    }
}

/// Reads as much of `buf` as the source has at `offset`.
fn read_full(source: &dyn ByteSource, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
    let mut done = 0usize;
    while let Some(rest) = buf.get_mut(done..) {
        if rest.is_empty() {
            break;
        }
        match source.read_at(offset + done as u64, rest) {
            Ok(0) => break,
            Ok(n) => done += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(done)
}

/// One row of the view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HexRow {
    pub offset: u64,
    pub bytes: Vec<u8>,
}

impl HexRow {
    /// The row as text: offset, hex bytes and ASCII, separated by two spaces.
    pub fn line(&self, total_len: u64, bytes_per_row: usize) -> String {
        format!(
            "{}  {}  {}",
            format_offset(self.offset, total_len),
            format_hex(&self.bytes, bytes_per_row),
            format_ascii(&self.bytes)
        )
    }
}

struct Page {
    index: u64,
    bytes: Vec<u8>,
    used: u64,
}

/// A paged, read-only hex view.
pub struct HexView {
    source: Arc<dyn ByteSource>,
    bytes_per_row: usize,
    page_size: usize,
    max_pages: usize,
    pages: Vec<Page>,
    tick: u64,
}

impl std::fmt::Debug for HexView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HexView")
            .field("bytes_per_row", &self.bytes_per_row)
            .field("page_size", &self.page_size)
            .field("max_pages", &self.max_pages)
            .field("cached_pages", &self.pages.len())
            .finish_non_exhaustive()
    }
}

impl HexView {
    pub const DEFAULT_BYTES_PER_ROW: usize = 16;
    pub const DEFAULT_PAGE_SIZE: usize = 64 * 1024;
    pub const DEFAULT_MAX_PAGES: usize = 32;

    /// A view with 16 bytes a row, 64 KiB pages and at most 32 of them cached (2 MiB).
    pub fn new(source: Arc<dyn ByteSource>) -> Self {
        Self::with_layout(
            source,
            Self::DEFAULT_BYTES_PER_ROW,
            Self::DEFAULT_PAGE_SIZE,
            Self::DEFAULT_MAX_PAGES,
        )
    }

    /// A view with its own layout. `bytes_per_row` other than 8, 16 or 32 gives 16; a page holds at least one
    /// row and at least one page is cached.
    pub fn with_layout(
        source: Arc<dyn ByteSource>,
        bytes_per_row: usize,
        page_size: usize,
        max_pages: usize,
    ) -> Self {
        let bytes_per_row = if matches!(bytes_per_row, 8 | 16 | 32) { bytes_per_row } else { 16 };
        Self {
            source,
            bytes_per_row,
            page_size: page_size.max(bytes_per_row),
            max_pages: max_pages.max(1),
            pages: Vec::new(),
            tick: 0,
        }
    }

    pub fn bytes_per_row(&self) -> usize {
        self.bytes_per_row
    }

    /// Sets 8, 16 or 32 bytes a row; any other value is refused and `false` returned.
    pub fn set_bytes_per_row(&mut self, n: usize) -> bool {
        if !matches!(n, 8 | 16 | 32) {
            return false;
        }
        self.bytes_per_row = n;
        if self.page_size < n {
            self.page_size = n;
            self.pages.clear();
        }
        true
    }

    pub fn page_size(&self) -> usize {
        self.page_size
    }

    pub fn max_pages(&self) -> usize {
        self.max_pages
    }

    /// Bytes held in the page cache now; never more than `max_pages × page_size`.
    pub fn cached_bytes(&self) -> usize {
        self.pages.iter().map(|p| p.bytes.len()).sum()
    }

    /// Drops the cache, for when the source changed.
    pub fn clear_cache(&mut self) {
        self.pages.clear();
    }

    pub fn len(&self) -> io::Result<u64> {
        self.source.len()
    }

    pub fn is_empty(&self) -> io::Result<bool> {
        Ok(self.len()? == 0)
    }

    pub fn total_rows(&self) -> io::Result<u64> {
        Ok(self.len()?.div_ceil(self.bytes_per_row as u64))
    }

    /// Up to `count` rows from `first_row`, fewer at the end of the data. `count` is capped to what the page
    /// cache holds, so one call never reads more than `max_pages × page_size` bytes.
    pub fn rows(&mut self, first_row: u64, count: usize) -> io::Result<Vec<HexRow>> {
        let len = self.len()?;
        let bpr = self.bytes_per_row as u64;
        // A run of rows can straddle one more page than it fills.
        let cap = (self.max_pages.saturating_sub(1).max(1).saturating_mul(self.page_size)
            / self.bytes_per_row)
            .max(1);
        let total = len.div_ceil(bpr);
        let available = total.saturating_sub(first_row);
        let count = (count.min(cap) as u64).min(available);
        let mut out = Vec::with_capacity(usize::try_from(count).unwrap_or(0));
        for r in first_row..first_row + count {
            let offset = r * bpr;
            let n = bpr.min(len - offset);
            let bytes = self.read_cached(offset, usize::try_from(n).unwrap_or(0))?;
            out.push(HexRow { offset, bytes });
        }
        Ok(out)
    }

    fn read_cached(&mut self, offset: u64, n: usize) -> io::Result<Vec<u8>> {
        let mut out = Vec::with_capacity(n);
        let ps = self.page_size as u64;
        let mut at = offset;
        while out.len() < n {
            let page = self.page(at / ps)?;
            let within = usize::try_from(at % ps).unwrap_or(usize::MAX);
            let avail = page.get(within..).unwrap_or(&[]);
            if avail.is_empty() {
                break;
            }
            let take = avail.len().min(n - out.len());
            out.extend_from_slice(avail.get(..take).unwrap_or(&[]));
            at += take as u64;
        }
        Ok(out)
    }

    /// Page `index`, read if not cached, evicting the least recently used page when full.
    fn page(&mut self, index: u64) -> io::Result<&[u8]> {
        self.tick += 1;
        let tick = self.tick;
        let pos = match self.pages.iter().position(|p| p.index == index) {
            Some(pos) => pos,
            None => {
                let mut bytes = vec![0u8; self.page_size];
                let n = read_full(self.source.as_ref(), index * self.page_size as u64, &mut bytes)?;
                bytes.truncate(n);
                if self.pages.len() >= self.max_pages
                    && let Some(lru) =
                        self.pages.iter().enumerate().min_by_key(|(_, p)| p.used).map(|(i, _)| i)
                {
                    self.pages.swap_remove(lru);
                }
                self.pages.push(Page { index, bytes, used: tick });
                self.pages.len() - 1
            }
        };
        match self.pages.get_mut(pos) {
            Some(p) => {
                p.used = tick;
                Ok(&p.bytes)
            }
            None => Ok(&[]),
        }
    }

    /// The offset of the first occurrence of `needle` at or after `from`. Reads page by page, straight from the
    /// source (the cache is left as it is), keeping the tail of each page so a match across a page boundary is
    /// found. An empty needle matches at `from`. Setting `cancel` stops the search with
    /// [`io::ErrorKind::Interrupted`].
    pub fn find_bytes(&mut self, needle: &[u8], from: u64, cancel: &AtomicBool) -> io::Result<Option<u64>> {
        let len = self.len()?;
        if from > len {
            return Ok(None);
        }
        if needle.is_empty() {
            return Ok(Some(from));
        }
        let keep_max = needle.len() - 1;
        let mut window: Vec<u8> = Vec::with_capacity(self.page_size + keep_max);
        let mut chunk = vec![0u8; self.page_size];
        let mut window_start = from;
        let mut next = from;
        while next < len {
            if cancel.load(Ordering::Relaxed) {
                return Err(io::Error::new(io::ErrorKind::Interrupted, "search cancelled"));
            }
            let want = usize::try_from((len - next).min(self.page_size as u64)).unwrap_or(self.page_size);
            let got = match chunk.get_mut(..want) {
                Some(buf) => read_full(self.source.as_ref(), next, buf)?,
                None => 0,
            };
            if got == 0 {
                break;
            }
            window.extend_from_slice(chunk.get(..got).unwrap_or(&[]));
            if let Some(pos) = window.windows(needle.len()).position(|w| w == needle) {
                return Ok(Some(window_start + pos as u64));
            }
            next += got as u64;
            let keep = keep_max.min(window.len());
            window.drain(..window.len() - keep);
            window_start = next - keep as u64;
        }
        Ok(None)
    }
}

/// An offset in hex, zero-padded to the width of the largest offset of `total_len` bytes, at least 8 digits.
pub fn format_offset(offset: u64, total_len: u64) -> String {
    let max = total_len.saturating_sub(1).max(offset);
    let digits = (64 - max.leading_zeros()).div_ceil(4).max(8) as usize;
    format!("{offset:0digits$X}")
}

/// Bytes as hex pairs separated by spaces, with an extra space after every 8, padded with spaces to the width
/// of a full row of `bytes_per_row`.
pub fn format_hex(bytes: &[u8], bytes_per_row: usize) -> String {
    use std::fmt::Write as _;
    let n = bytes_per_row.max(bytes.len());
    let mut out = String::with_capacity(n * 3 + n / 8);
    for i in 0..n {
        if i > 0 {
            out.push(' ');
            if i.is_multiple_of(8) {
                out.push(' ');
            }
        }
        match bytes.get(i) {
            Some(b) => {
                let _ = write!(out, "{b:02X}");
            }
            None => out.push_str("  "),
        }
    }
    out
}

/// Printable ASCII (0x20 to 0x7E) as itself, every other byte as `.`.
pub fn format_ascii(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| if (0x20..=0x7E).contains(&b) { char::from(b) } else { '.' }).collect()
}
