// SPDX-License-Identifier: GPL-3.0-only
//! Small converters: base64, hex, URL text, checksums, unique ids, dates.

use super::hex;
use crate::{Error, Result};
use base64::Engine;
use base64::alphabet;
use base64::engine::general_purpose::{GeneralPurpose, GeneralPurposeConfig, STANDARD, URL_SAFE_NO_PAD};
use base64::engine::{DecodePaddingMode, general_purpose};
use sha2::{Digest, Sha256, Sha384, Sha512};
use time::OffsetDateTime;
use time::format_description::well_known::{Rfc2822, Rfc3339};

/// Encode as base64. The URL form uses `-` and `_` and has no padding.
pub fn base64_encode(data: &[u8], for_url: bool) -> String {
    if for_url { URL_SAFE_NO_PAD.encode(data) } else { STANDARD.encode(data) }
}

/// Decode either form of base64; padding is optional and spaces and line breaks are ignored.
pub fn base64_decode(text: &str) -> Result<Vec<u8>> {
    const LENIENT: GeneralPurposeConfig =
        general_purpose::GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent);
    const ENGINE: GeneralPurpose = GeneralPurpose::new(&alphabet::STANDARD, LENIENT);
    let clean: String = text
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| match c {
            '-' => '+',
            '_' => '/',
            c => c,
        })
        .collect();
    ENGINE.decode(clean).map_err(|_| Error::Invalid("that is not base64".into()))
}

pub fn hex_encode(data: &[u8]) -> String {
    hex(data)
}

/// Decode hexadecimal; spaces, `:` and a leading `0x` are ignored.
pub fn hex_decode(text: &str) -> Result<Vec<u8>> {
    let bad = || Error::Invalid("that is not hexadecimal".into());
    let text = text.trim();
    let text = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")).unwrap_or(text);
    let digits: Vec<u32> = text
        .chars()
        .filter(|c| !c.is_whitespace() && *c != ':')
        .map(|c| c.to_digit(16))
        .collect::<Option<_>>()
        .ok_or_else(bad)?;
    let (pairs, rest) = digits.as_chunks::<2>();
    if !rest.is_empty() {
        return Err(bad());
    }
    Ok(pairs.iter().map(|[a, b]| (a * 16 + b) as u8).collect())
}

/// Make text safe inside a web address.
pub fn url_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

pub fn url_decode(text: &str) -> Result<String> {
    let bad = || Error::Invalid("that is not URL-encoded text".into());
    let mut bytes = text.bytes();
    let mut out = Vec::with_capacity(text.len());
    while let Some(byte) = bytes.next() {
        match byte {
            b'%' => {
                let mut digit = || char::from(bytes.next()?).to_digit(16);
                let (a, b) = (digit().ok_or_else(bad)?, digit().ok_or_else(bad)?);
                out.push((a * 16 + b) as u8);
            }
            b'+' => out.push(b' '),
            b => out.push(b),
        }
    }
    String::from_utf8(out).map_err(|_| bad())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Checksum {
    Crc32,
    /// Only for checking old files; not safe against tampering.
    Md5,
    /// Only for checking old files; not safe against tampering.
    Sha1,
    Sha256,
    Sha384,
    Sha512,
}

impl Checksum {
    pub const ALL: [Self; 6] = [Self::Crc32, Self::Md5, Self::Sha1, Self::Sha256, Self::Sha384, Self::Sha512];
}

/// The checksum in lower-case hexadecimal.
pub fn checksum(kind: Checksum, data: &[u8]) -> String {
    match kind {
        Checksum::Crc32 => {
            let mut crc = flate2::Crc::new();
            crc.update(data);
            format!("{:08x}", crc.sum())
        }
        Checksum::Md5 => hex(&md5(data)),
        Checksum::Sha1 => hex(&sha1(data)),
        Checksum::Sha256 => hex(&Sha256::digest(data)),
        Checksum::Sha384 => hex(&Sha384::digest(data)),
        Checksum::Sha512 => hex(&Sha512::digest(data)),
    }
}

/// The data, a `1` bit, zeros, then the length in bits: what MD5 and SHA-1 work on.
fn padded(data: &[u8], length: [u8; 8]) -> Vec<u8> {
    let mut all = data.to_vec();
    all.push(0x80);
    while all.len() % 64 != 56 {
        all.push(0);
    }
    all.extend_from_slice(&length);
    all
}

fn bits(data: &[u8]) -> u64 {
    (data.len() as u64).wrapping_mul(8)
}

/// MD5's constants: the first 32 bits of the fractional parts of |sin(1)| to |sin(64)| (RFC 1321).
const MD5_SINES: [u32; 64] = [
    0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613, 0xfd469501,
    0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193, 0xa679438e, 0x49b40821,
    0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d, 0x02441453, 0xd8a1e681, 0xe7d3fbc8,
    0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed, 0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a,
    0xfffa3942, 0x8771f681, 0x6d9d6122, 0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70,
    0x289b7ec6, 0xeaa127fa, 0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665,
    0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
    0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb, 0xeb86d391,
];

fn md5(data: &[u8]) -> [u8; 16] {
    const SHIFTS: [[u32; 4]; 4] = [[7, 12, 17, 22], [5, 9, 14, 20], [4, 11, 16, 23], [6, 10, 15, 21]];
    let all = padded(data, bits(data).to_le_bytes());
    let mut state = [0x67452301u32, 0xefcdab89, 0x98badcfe, 0x10325476];
    for block in all.as_chunks::<64>().0 {
        let words: Vec<u32> = block.as_chunks::<4>().0.iter().map(|w| u32::from_le_bytes(*w)).collect();
        let [mut a, mut b, mut c, mut d] = state;
        for (round, shifts) in SHIFTS.iter().enumerate() {
            for (step, shift) in shifts.iter().cycle().take(16).enumerate() {
                let i = round * 16 + step;
                let (mixed, at) = match round {
                    0 => ((b & c) | (!b & d), i),
                    1 => ((d & b) | (!d & c), 5 * i + 1),
                    2 => (b ^ c ^ d, 3 * i + 5),
                    _ => (c ^ (b | !d), 7 * i),
                };
                let constant = MD5_SINES.get(i).copied().unwrap_or_default();
                let word = words.get(at % 16).copied().unwrap_or_default();
                let sum = a.wrapping_add(mixed).wrapping_add(constant).wrapping_add(word);
                (a, d, c, b) = (d, c, b, b.wrapping_add(sum.rotate_left(*shift)));
            }
        }
        for (s, n) in state.iter_mut().zip([a, b, c, d]) {
            *s = s.wrapping_add(n);
        }
    }
    let mut out = [0; 16];
    for (to, from) in out.as_chunks_mut::<4>().0.iter_mut().zip(state) {
        *to = from.to_le_bytes();
    }
    out
}

fn sha1(data: &[u8]) -> [u8; 20] {
    let all = padded(data, bits(data).to_be_bytes());
    let mut state = [0x67452301u32, 0xefcdab89, 0x98badcfe, 0x10325476, 0xc3d2e1f0];
    for block in all.as_chunks::<64>().0 {
        let mut words: Vec<u32> = block.as_chunks::<4>().0.iter().map(|w| u32::from_be_bytes(*w)).collect();
        for i in 16..80 {
            let back = |n: usize| words.get(i - n).copied().unwrap_or_default();
            words.push((back(3) ^ back(8) ^ back(14) ^ back(16)).rotate_left(1));
        }
        let [mut a, mut b, mut c, mut d, mut e] = state;
        for (i, word) in words.into_iter().enumerate() {
            let (mixed, constant) = match i {
                0..20 => ((b & c) | (!b & d), 0x5a827999),
                20..40 => (b ^ c ^ d, 0x6ed9eba1),
                40..60 => ((b & c) | (b & d) | (c & d), 0x8f1bbcdc),
                _ => (b ^ c ^ d, 0xca62c1d6),
            };
            let sum = a.rotate_left(5).wrapping_add(mixed).wrapping_add(e);
            let sum = sum.wrapping_add(constant).wrapping_add(word);
            (a, b, c, d, e) = (sum, a, b.rotate_left(30), c, d);
        }
        for (s, n) in state.iter_mut().zip([a, b, c, d, e]) {
            *s = s.wrapping_add(n);
        }
    }
    let mut out = [0; 20];
    for (to, from) in out.as_chunks_mut::<4>().0.iter_mut().zip(state) {
        *to = from.to_be_bytes();
    }
    out
}

/// A random unique id (version 4).
pub fn uuid_random() -> Result<String> {
    let mut bytes = [0; 16];
    fill(&mut bytes)?;
    Ok(uuid(bytes, 4))
}

/// A unique id that sorts by time (version 7), for this moment in milliseconds since 1970.
pub fn uuid_by_time(milliseconds: u64) -> Result<String> {
    let mut bytes = [0; 16];
    fill(&mut bytes)?;
    let [_, _, time @ ..] = milliseconds.to_be_bytes();
    for (to, from) in bytes.iter_mut().zip(time) {
        *to = from;
    }
    Ok(uuid(bytes, 7))
}

fn fill(bytes: &mut [u8]) -> Result<()> {
    getrandom::fill(bytes).map_err(|e| Error::Io(std::io::Error::other(e.to_string())))
}

fn uuid(bytes: [u8; 16], version: u128) -> String {
    let n = u128::from_be_bytes(bytes);
    let n = n & !(0xf << 76) & !(0x3 << 62) | version << 76 | 0x2 << 62;
    let part = |shift: u32, mask: u128| n >> shift & mask;
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        part(96, 0xffff_ffff),
        part(80, 0xffff),
        part(64, 0xffff),
        part(48, 0xffff),
        part(0, 0xffff_ffff_ffff)
    )
}

/// One moment, written every usual way (in UTC).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Moment {
    pub seconds: i64,
    pub milliseconds: i64,
    /// `2026-01-31T12:00:00Z`
    pub rfc3339: String,
    /// `Sat, 31 Jan 2026 12:00:00 +0000`
    pub rfc2822: String,
}

/// Read a moment: seconds, milliseconds, microseconds or nanoseconds since 1970 (told apart by size), or a
/// date as RFC 3339 or RFC 2822.
pub fn moment(text: &str) -> Result<Moment> {
    let bad = || Error::Invalid(format!("\"{text}\" is not a date or a timestamp"));
    let text = text.trim();
    let when = if let Ok(number) = text.parse::<i64>() {
        let per_unit: i128 = match number.unsigned_abs() {
            0..100_000_000_000 => 1_000_000_000,
            100_000_000_000..100_000_000_000_000 => 1_000_000,
            100_000_000_000_000..100_000_000_000_000_000 => 1_000,
            _ => 1,
        };
        OffsetDateTime::from_unix_timestamp_nanos(i128::from(number) * per_unit).map_err(|_| bad())?
    } else {
        let full = text.replacen(' ', "T", 1);
        let with_zone = format!("{full}Z");
        let midnight = format!("{text}T00:00:00Z");
        [full.as_str(), &with_zone, &midnight]
            .iter()
            .find_map(|t| OffsetDateTime::parse(t, &Rfc3339).ok())
            .or_else(|| OffsetDateTime::parse(text, &Rfc2822).ok())
            .ok_or_else(bad)?
            .to_offset(time::UtcOffset::UTC)
    };
    Ok(Moment {
        seconds: when.unix_timestamp(),
        milliseconds: i64::try_from(when.unix_timestamp_nanos().div_euclid(1_000_000)).map_err(|_| bad())?,
        rfc3339: when.format(&Rfc3339).map_err(|_| bad())?,
        rfc2822: when.format(&Rfc2822).map_err(|_| bad())?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_both_ways() {
        assert_eq!(base64_encode(&[0xfb, 0xff, 0xfe, 0], false), "+//+AA==");
        assert_eq!(base64_encode(&[0xfb, 0xff, 0xfe, 0], true), "-__-AA");
        for text in ["+//+AA==", "-__-AA", " +//+\n AA= ="] {
            assert_eq!(base64_decode(text).unwrap(), [0xfb, 0xff, 0xfe, 0], "{text}");
        }
        assert!(base64_decode("a").is_err() && base64_decode("####").is_err());
    }

    #[test]
    fn hex_and_url_both_ways() {
        assert_eq!(hex_decode("0xDE:ad be EF").unwrap(), [0xde, 0xad, 0xbe, 0xef]);
        assert_eq!(hex_encode(&[0xde, 0x0a]), "de0a");
        assert!(hex_decode("abc").is_err() && hex_decode("zz").is_err());
        assert_eq!(url_encode("a b/é~"), "a%20b%2F%C3%A9~");
        assert_eq!(url_decode("a+b%2F%C3%A9").unwrap(), "a b/é");
        assert!(url_decode("%f").is_err() && url_decode("%ff").is_err() && url_decode("%é").is_err());
    }

    #[test]
    fn md5_constants_are_the_sine_table() {
        for (i, k) in MD5_SINES.iter().enumerate() {
            assert_eq!(*k, (((i + 1) as f64).sin().abs() * 4_294_967_296.0) as u32, "{i}");
        }
    }

    #[test]
    fn checksums_match_published_values() {
        let sum = |kind, text: &str| checksum(kind, text.as_bytes());
        assert_eq!(sum(Checksum::Crc32, "123456789"), "cbf43926");
        assert_eq!(sum(Checksum::Md5, ""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(
            sum(
                Checksum::Md5,
                "12345678901234567890123456789012345678901234567890123456789012345678901234567890"
            ),
            "57edf4a22be3c955ac49da2e2107b67a"
        );
        assert_eq!(sum(Checksum::Sha1, "abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(
            sum(Checksum::Sha1, "abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "84983e441c3bd26ebaae4aa1f95129e5e54670f1"
        );
        assert_eq!(
            sum(Checksum::Sha256, "abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert!(sum(Checksum::Sha512, "abc").starts_with("ddaf35a193617aba"));
        assert!(sum(Checksum::Sha384, "abc").starts_with("cb00753f45a35e8b"));
    }

    #[test]
    fn unique_ids_have_the_right_shape() {
        let a = uuid_random().unwrap();
        assert_eq!((a.len(), a.as_bytes()[14]), (36, b'4'));
        assert!(matches!(a.as_bytes()[19], b'8' | b'9' | b'a' | b'b'));
        assert_ne!(a, uuid_random().unwrap());
        let b = uuid_by_time(0x0123_4567_89ab).unwrap();
        assert!(b.starts_with("01234567-89ab-7"), "{b}");
    }

    #[test]
    fn moments_read_every_usual_form() {
        let want = "2026-01-31T12:30:00Z";
        for text in [
            "1769862600",
            "1769862600000",
            "1769862600000000",
            "1769862600000000000",
            want,
            "2026-01-31 12:30:00",
            "2026-01-31T13:30:00+01:00",
            "Sat, 31 Jan 2026 12:30:00 +0000",
        ] {
            assert_eq!(moment(text).unwrap().rfc3339, want, "{text}");
        }
        let m = moment("2026-01-31").unwrap();
        assert_eq!((m.seconds, m.milliseconds), (1769817600, 1769817600000));
        assert_eq!(m.rfc2822, "Sat, 31 Jan 2026 00:00:00 +0000");
        assert_eq!(moment("-1").unwrap().rfc3339, "1969-12-31T23:59:59Z");
        assert!(moment("soon").is_err() && moment("2026-13-01").is_err());
    }
}
