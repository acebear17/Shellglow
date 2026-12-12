// SPDX-License-Identifier: GPL-3.0-only
//! The vault's cryptography (ADR 0020 D3), each primitive behind one small function so the known answers
//! test exactly what the vault calls: XChaCha20-Poly1305, HMAC-SHA-512, HKDF-SHA-512 and Argon2id.
//! Every key and every derived value lives in memory that is wiped when it goes.

use crate::{Error, Result};
use zeroize::Zeroizing;

/// Bytes of a key, of a nonce and of a tag.
pub(crate) const KEY: usize = 32;
pub(crate) const NONCE: usize = 24;
pub(crate) const TAG: usize = 16;
/// Bytes of an HMAC-SHA-512 tag.
pub(crate) const MAC: usize = 64;

pub(crate) type Key = Zeroizing<[u8; KEY]>;

/// A key from bytes that are one, copied straight into memory that is wiped: no copy is left on the way.
pub(crate) fn key(bytes: &[u8]) -> Result<Key> {
    let mut out = Zeroizing::new([0u8; KEY]);
    if bytes.len() != KEY {
        return Err(changed());
    }
    out.copy_from_slice(bytes);
    Ok(out)
}

/// Fresh random bytes from the operating system.
pub(crate) fn random<const N: usize>() -> Result<Zeroizing<[u8; N]>> {
    let mut out = Zeroizing::new([0u8; N]);
    getrandom::fill(out.as_mut()).map_err(|_| Error::Store("no random numbers available".into()))?;
    Ok(out)
}

/// XChaCha20-Poly1305: `plain` sealed under `key`, with `aad` authenticated too. Ciphertext and tag together.
pub(crate) fn seal(key: &[u8; KEY], nonce: &[u8; NONCE], aad: &[u8], plain: &[u8]) -> Result<Vec<u8>> {
    let mut out = vec![0u8; plain.len() + TAG];
    libcrux_chacha20poly1305::xchacha20_poly1305::encrypt(key, plain, &mut out, aad, nonce)
        .map_err(|_| Error::Store("the vault couldn't be encrypted".into()))?;
    Ok(out)
}

/// Opens what [`seal`] gave, into wiped memory. Any change to it, to `aad` or to the key is refused.
pub(crate) fn open(
    key: &[u8; KEY],
    nonce: &[u8; NONCE],
    aad: &[u8],
    sealed: &[u8],
) -> Result<Zeroizing<Vec<u8>>> {
    let len = sealed.len().checked_sub(TAG).ok_or_else(changed)?;
    let mut out = Zeroizing::new(vec![0u8; len]);
    libcrux_chacha20poly1305::xchacha20_poly1305::decrypt(key, &mut out, sealed, aad, nonce)
        .map_err(|_| changed())?;
    Ok(out)
}

/// What a check that failed says: never which part, so it can't be used to guess.
pub(crate) fn changed() -> Error {
    Error::Store("the vault file was changed or is damaged".into())
}

/// HMAC-SHA-512 over the pieces, one after the other.
pub(crate) fn mac(key: &[u8], pieces: &[&[u8]]) -> Result<[u8; MAC]> {
    let mut tag = [0u8; MAC];
    libcrux_hmac::hmac_sha2_512_slices(&mut tag, key, pieces)
        .map_err(|_| Error::Store("the vault's check couldn't be made".into()))?;
    Ok(tag)
}

/// Takes the same time wherever the difference is.
pub(crate) fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

/// HKDF-SHA-512: a 256-bit key from `ikm`, for one purpose (`info`).
pub(crate) fn derive(ikm: &[u8], salt: &[u8], info: &str) -> Result<Key> {
    let mut out = Zeroizing::new([0u8; KEY]);
    libcrux_hkdf::hkdf(libcrux_hkdf::Algorithm::Sha512, out.as_mut(), salt, ikm, info.as_bytes())
        .map_err(|_| Error::Store("the vault's key couldn't be derived".into()))?;
    Ok(out)
}

/// How hard a password is to guess from the vault file (RFC 9106).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Kdf {
    /// Memory, in KiB.
    pub m: u32,
    /// Passes.
    pub t: u32,
    /// Lanes.
    pub p: u32,
}

impl Kdf {
    /// RFC 9106's first recommended option: 2 GiB, one pass, four lanes.
    pub const FIRST: Kdf = Kdf { m: 2 * 1024 * 1024, t: 1, p: 4 };
    /// RFC 9106's second recommended option, for computers with less than 8 GiB: 64 MiB, three passes.
    pub const SECOND: Kdf = Kdf { m: 64 * 1024, t: 3, p: 4 };
    /// The most a vault file may ask for: more would let a changed file stall the computer.
    const MOST: Kdf = Kdf { m: 4 * 1024 * 1024, t: 16, p: 16 };

    /// Whether a file asking for these is believable: no less memory and no less work than `floor`, no
    /// harder than the most.
    pub(crate) fn within(self, floor: Kdf) -> bool {
        self.m >= floor.m
            && u64::from(self.m) * u64::from(self.t) >= u64::from(floor.m) * u64::from(floor.t)
            && self.p >= 1
            && self.m <= Self::MOST.m
            && self.t <= Self::MOST.t
            && self.p <= Self::MOST.p
            && self.m >= 8 * self.p
    }
}

/// Argon2id of `password`, 256 bits.
pub(crate) fn stretch(password: &[u8], salt: &[u8], kdf: Kdf) -> Result<Key> {
    stretch_with(password, salt, &[], &[], kdf)
}

fn stretch_with(password: &[u8], salt: &[u8], secret: &[u8], data: &[u8], kdf: Kdf) -> Result<Key> {
    use argon2::{Algorithm, Argon2, AssociatedData, Block, ParamsBuilder, Version};
    let failed = || Error::Store("the password couldn't be checked".into());
    let mut params = ParamsBuilder::new();
    params.m_cost(kdf.m).t_cost(kdf.t).p_cost(kdf.p).output_len(KEY);
    if !data.is_empty() {
        params.data(AssociatedData::new(data).map_err(|_| failed())?);
    }
    let params = params.build().map_err(|_| failed())?;
    let blocks = params.block_count();
    let argon = if secret.is_empty() {
        Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
    } else {
        Argon2::new_with_secret(secret, Algorithm::Argon2id, Version::V0x13, params).map_err(|_| failed())?
    };
    // Its working memory is wiped too: it is all derived from the password.
    let mut memory = Zeroizing::new(Vec::new());
    memory
        .try_reserve_exact(blocks)
        .map_err(|_| Error::Store("not enough memory to check the password".into()))?;
    memory.resize(blocks, Block::default());
    let mut out = Zeroizing::new([0u8; KEY]);
    argon
        .hash_password_into_with_memory(password, salt, out.as_mut(), &mut memory[..])
        .map_err(|_| failed())?;
    Ok(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)] // Tests: a failure is the finding.
mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        let s: String = s.split_whitespace().collect();
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }

    #[test]
    fn xchacha20_poly1305_matches_the_draft_s_example() {
        // draft-irtf-cfrg-xchacha-03, appendix A.3.1.
        let plain = b"Ladies and Gentlemen of the class of '99: If I could offer you only one tip for the future, sunscreen would be it.";
        let aad = hex("50515253c0c1c2c3c4c5c6c7");
        let key: [u8; 32] =
            hex("808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9f").try_into().unwrap();
        let nonce: [u8; 24] = hex("404142434445464748494a4b4c4d4e4f5051525354555657").try_into().unwrap();
        let expected = hex(
            "bd6d179d3e83d43b9576579493c0e939572a1700252bfaccbed2902c21396cbb731c7f1b0b4aa6440bf3a82f4eda7e39
             ae64c6708c54c216cb96b72e1213b4522f8c9ba40db5d945b11b69b982c1bb9e3f3fac2bc369488f76b2383565d3fff9
             21f9664c97637da9768812f615c68b13b52e c0875924c1c7987947deafd8780acf49",
        );
        let sealed = seal(&key, &nonce, &aad, plain).unwrap();
        assert_eq!(sealed, expected);
        assert_eq!(open(&key, &nonce, &aad, &sealed).unwrap().as_slice(), plain);
        // Any change is refused: the text, the extra data, the key.
        let mut bad = sealed.clone();
        bad[3] ^= 1;
        assert!(open(&key, &nonce, &aad, &bad).is_err());
        assert!(open(&key, &nonce, b"other", &sealed).is_err());
        let mut other = key;
        other[0] ^= 1;
        assert!(open(&other, &nonce, &aad, &sealed).is_err());
        assert!(open(&key, &nonce, &aad, &sealed[..10]).is_err());
    }

    #[test]
    fn hmac_sha512_matches_rfc_4231() {
        // Test case 2.
        let tag = mac(b"Jefe", &[b"what do ya want ", b"for nothing?"]).unwrap();
        assert_eq!(
            tag.to_vec(),
            hex(
                "164b7a7bfcf819e2e395fbe73b56e0a387bd64222e831fd610270cd7ea2505549758bf75c05a994a6d034f65f8f0e6fdcaeab1a34d4a6b4b636e070a38bce737"
            )
        );
        assert!(same(&tag, &tag) && !same(&tag, &[0u8; 64]) && !same(&tag, &tag[..63]));
    }

    #[test]
    fn hkdf_sha512_is_extract_then_expand_as_rfc_5869_defines() {
        // RFC 5869 has no SHA-512 example: its definition, built from the HMAC checked above, is the answer.
        let (ikm, salt, info) = (b"input key material".as_slice(), b"salt".as_slice(), "shellglow/test");
        let prk = mac(salt, &[ikm]).unwrap();
        let t1 = mac(&prk, &[info.as_bytes(), &[1]]).unwrap();
        assert_eq!(derive(ikm, salt, info).unwrap().as_slice(), &t1[..32]);
        assert_ne!(derive(ikm, salt, "other").unwrap(), derive(ikm, salt, info).unwrap());
    }

    #[test]
    fn argon2id_matches_rfc_9106() {
        // RFC 9106, section 5.3.
        let tag = stretch_with(&[1; 32], &[2; 16], &[3; 8], &[4; 12], Kdf { m: 32, t: 3, p: 4 }).unwrap();
        assert_eq!(tag.to_vec(), hex("0d640df58d78766c08c037a34a8b53c9d01ef0452d75b65eb52520e96b01e659"));
        let plain = stretch(b"password", &[2; 16], Kdf { m: 32, t: 3, p: 4 }).unwrap();
        assert_ne!(plain, tag);
    }

    #[test]
    fn a_file_can_t_ask_for_weaker_or_endless_work() {
        assert!(Kdf::FIRST.within(Kdf::SECOND) && Kdf::SECOND.within(Kdf::SECOND));
        assert!(!Kdf { m: 1024, t: 3, p: 4 }.within(Kdf::SECOND));
        assert!(!Kdf { m: 64 * 1024, t: 1, p: 4 }.within(Kdf::SECOND));
        assert!(!Kdf { m: u32::MAX, t: 3, p: 4 }.within(Kdf::SECOND));
        assert!(!Kdf { m: 64 * 1024, t: 3, p: 0 }.within(Kdf::SECOND));
    }

    /// How long each profile takes here (ADR 0020 D3). Run by hand, in a release build:
    /// cargo test --release -p shellglow-core --lib -- --ignored --nocapture how_long_hardening_takes
    #[test]
    #[ignore = "takes seconds and 2 GiB of memory"]
    fn how_long_hardening_takes() {
        for (name, kdf) in [("first", Kdf::FIRST), ("second", Kdf::SECOND)] {
            let started = std::time::Instant::now();
            stretch(b"correct horse battery", &[7; 32], kdf).unwrap();
            println!("{name}: {} ms", started.elapsed().as_millis());
        }
    }
}
