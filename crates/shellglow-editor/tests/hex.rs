// SPDX-License-Identifier: GPL-3.0-only
//! The hex view: rows, formatting, paging over a large file, and search.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use std::fs::File;
use std::io::{Seek, SeekFrom, Write};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use shellglow_editor::hex::{
    ByteSource, FileBytes, HexRow, HexView, MemoryBytes, format_ascii, format_hex, format_offset,
};

fn memory(bytes: &[u8]) -> Arc<dyn ByteSource> {
    Arc::new(MemoryBytes(Arc::from(bytes)))
}

fn temp_path(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("shellglow-hex-{}-{name}", std::process::id()))
}

#[test]
fn short_last_row() {
    let data: Vec<u8> = (0u8..20).collect();
    let mut view = HexView::new(memory(&data));
    assert_eq!(view.len().unwrap(), 20);
    assert_eq!(view.total_rows().unwrap(), 2);
    let rows = view.rows(0, 10).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0], HexRow { offset: 0, bytes: (0u8..16).collect() });
    assert_eq!(rows[1], HexRow { offset: 16, bytes: vec![16, 17, 18, 19] });
    assert_eq!(rows[1].line(20, 16), format!("00000010  10 11 12 13{}  ....", " ".repeat(37)));
    assert_eq!(
        rows[0].line(20, 16),
        "00000000  00 01 02 03 04 05 06 07  08 09 0A 0B 0C 0D 0E 0F  ................"
    );
    assert!(view.rows(2, 5).unwrap().is_empty());
    assert!(view.rows(u64::MAX, 5).unwrap().is_empty());
}

#[test]
fn formatting() {
    assert_eq!(format_offset(0x10, 100), "00000010");
    assert_eq!(format_offset(0x1_0000_0000, 0x1_0000_0001), "100000000");
    assert_eq!(format_offset(5, 0x10_0000_0000), "000000005");
    assert_eq!(format_hex(&[0xAB, 0x01], 8), "AB 01                  ");
    assert_eq!(format_hex(&[0xAB, 0x01], 8).len(), format_hex(&[0; 8], 8).len());
    assert_eq!(format_hex(&[0; 16], 16).len(), format_hex(&[], 16).len());
    assert_eq!(format_ascii(b"Hi \x00\x7F~\xFF"), "Hi ..~.");
}

#[test]
fn bytes_per_row_choices() {
    let data = vec![7u8; 100];
    let mut view = HexView::with_layout(memory(&data), 32, 4096, 4);
    assert_eq!(view.bytes_per_row(), 32);
    assert_eq!(view.total_rows().unwrap(), 4);
    assert_eq!(view.rows(3, 1).unwrap()[0].bytes.len(), 4);
    assert!(!view.set_bytes_per_row(12));
    assert!(view.set_bytes_per_row(8));
    assert_eq!(view.total_rows().unwrap(), 13);
    assert_eq!(HexView::with_layout(memory(&data), 7, 4096, 4).bytes_per_row(), 16);
}

#[test]
fn huge_sparse_file_is_paged_not_read_whole() {
    let path = temp_path("sparse");
    let len: u64 = 64 * 1024 * 1024;
    {
        let mut f = File::create(&path).unwrap();
        f.set_len(len).unwrap();
        f.seek(SeekFrom::Start(len - 4)).unwrap();
        f.write_all(b"END!").unwrap();
    }
    let source: Arc<dyn ByteSource> = Arc::new(FileBytes::open(&path).unwrap());
    let mut view = HexView::new(source);
    let limit = view.max_pages() * view.page_size();
    assert_eq!(view.len().unwrap(), len);
    let total = view.total_rows().unwrap();
    assert_eq!(total, len / 16);
    let rows = view.rows(total - 2, 10).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1].offset, len - 16);
    assert_eq!(&rows[1].bytes[12..], b"END!");
    assert!(view.cached_bytes() <= view.page_size());

    // Jump around many pages: the cache stays bounded.
    for i in 0..200u64 {
        let row = (i * 7919 * 4096) % total;
        let rows = view.rows(row, 64).unwrap();
        assert!(!rows.is_empty());
        assert!(view.cached_bytes() <= limit);
    }
    // A request for far more rows than the cache holds is capped.
    let rows = view.rows(0, usize::MAX).unwrap();
    assert!(rows.len() * 16 <= limit);
    assert!(view.cached_bytes() <= limit);

    let cancel = AtomicBool::new(false);
    assert_eq!(view.find_bytes(b"END!", len - 300_000, &cancel).unwrap(), Some(len - 4));
    drop(view);
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn find_across_page_boundary() {
    let mut data = vec![0u8; 10_000];
    // Page size 1024: the needle spans the boundary at 2048.
    data[2046..2050].copy_from_slice(b"WXYZ");
    data[9000..9004].copy_from_slice(b"WXYZ");
    let mut view = HexView::with_layout(memory(&data), 16, 1024, 2);
    let cancel = AtomicBool::new(false);
    assert_eq!(view.find_bytes(b"WXYZ", 0, &cancel).unwrap(), Some(2046));
    assert_eq!(view.find_bytes(b"WXYZ", 2047, &cancel).unwrap(), Some(9000));
    assert_eq!(view.find_bytes(b"WXYZ", 9001, &cancel).unwrap(), None);
    assert_eq!(view.find_bytes(b"", 5, &cancel).unwrap(), Some(5));
    assert_eq!(view.find_bytes(b"A", 20_000, &cancel).unwrap(), None);
    // A needle longer than a page.
    let long: Vec<u8> = (0..3000).map(|i| (i % 251) as u8 + 1).collect();
    data[5000..8000].copy_from_slice(&long);
    let mut view = HexView::with_layout(memory(&data), 16, 1024, 2);
    assert_eq!(view.find_bytes(&long, 0, &cancel).unwrap(), Some(5000));

    let cancelled = AtomicBool::new(true);
    let err = view.find_bytes(b"WXYZ", 0, &cancelled).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::Interrupted);
}

#[test]
fn memory_and_file_give_the_same_rows() {
    let data: Vec<u8> = (0..70_001u32).map(|i| (i.wrapping_mul(31) % 256) as u8).collect();
    let path = temp_path("same");
    std::fs::write(&path, &data).unwrap();
    let mut mem = HexView::with_layout(memory(&data), 16, 4096, 3);
    let mut file = HexView::with_layout(Arc::new(FileBytes::open(&path).unwrap()), 16, 4096, 3);
    let total = mem.total_rows().unwrap();
    assert_eq!(total, file.total_rows().unwrap());
    for first in [0, 1, 255, 256, 1000, total - 3, total - 1] {
        assert_eq!(mem.rows(first, 300).unwrap(), file.rows(first, 300).unwrap(), "rows from {first}");
    }
    drop(file);
    std::fs::remove_file(&path).unwrap();
}

/// Counts the bytes read.
struct Counted(MemoryBytes, std::sync::atomic::AtomicU64);

impl ByteSource for Counted {
    fn len(&self) -> std::io::Result<u64> {
        self.0.len()
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.0.read_at(offset, buf)?;
        self.1.fetch_add(n as u64, std::sync::atomic::Ordering::Relaxed);
        Ok(n)
    }
}

#[test]
fn rows_never_read_more_than_the_cache_holds() {
    for (bpr, page, pages, first) in [(8, 9, 1, 1), (32, 32, 2, 3), (16, 100, 3, 5)] {
        let source = Arc::new(Counted(MemoryBytes(Arc::from(vec![7u8; 10_000])), 0.into()));
        let mut view = HexView::with_layout(source.clone(), bpr, page, pages);
        let rows = view.rows(first, 1_000).unwrap();
        assert!(!rows.is_empty());
        let read = source.1.load(std::sync::atomic::Ordering::Relaxed);
        assert!(read <= (view.page_size() * view.max_pages()) as u64, "{read}");
    }
}

#[test]
fn a_long_pattern_that_nearly_matches_is_found_in_one_pass() {
    let mut data = vec![b'A'; 4 << 20];
    data.push(b'B');
    let mut needle = vec![b'A'; 2 << 20];
    needle.push(b'B');
    let mut view = HexView::new(memory(&data));
    let t = std::time::Instant::now();
    let found = view.find_bytes(&needle, 0, &AtomicBool::new(false)).unwrap();
    assert_eq!(found, Some(2 << 20));
    assert!(t.elapsed() < std::time::Duration::from_secs(20));
}
