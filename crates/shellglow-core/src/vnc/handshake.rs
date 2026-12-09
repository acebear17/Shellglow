// SPDX-License-Identifier: GPL-3.0-only
//! The start of a session: version, security and the first description of the screen.

use super::VncOptions;
use crate::transfer::net::BoxStream;
use crate::{Error, Result};
use des::Des;
use des::cipher::generic_array::GenericArray;
use des::cipher::{BlockEncrypt, KeyInit};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use zeroize::Zeroizing;

const MAX_TEXT: usize = 64 * 1024;

const NONE: u8 = 1;
const PASSWORD: u8 = 2;
const VENCRYPT: u8 = 19;

const X509_NONE: u32 = 260;
const X509_PASSWORD: u32 = 261;
const X509_PLAIN: u32 = 262;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Version {
    V3,
    V7,
    V8,
}

pub(super) struct Start {
    pub stream: BoxStream,
    pub width: u16,
    pub height: u16,
    pub name: String,
    pub exposure: super::Exposure,
}

/// How much of a server's own words (why it refused, the desktop's name) is kept.
const MAX_SHOWN: usize = 300;

/// Text with its length in front, made safe to show: it ends up in messages and window titles, so nothing
/// that moves the cursor, hides or turns text around, and not too much of it.
async fn text(stream: &mut BoxStream) -> Result<String> {
    let len = stream.read_u32().await? as usize;
    if len > MAX_TEXT {
        return Err(Error::Protocol("the server sent a text that is too long".into()));
    }
    let mut bytes = vec![0; len];
    stream.read_exact(&mut bytes).await?;
    let shown = crate::session::shown(&String::from_utf8_lossy(&bytes), false);
    Ok(shown.chars().take(MAX_SHOWN).collect())
}

async fn version(stream: &mut BoxStream) -> Result<Version> {
    let mut line = [0; 12];
    stream.read_exact(&mut line).await?;
    let line = String::from_utf8_lossy(&line).into_owned();
    let numbers = line.strip_prefix("RFB ").and_then(|l| l.trim_end().split_once('.'));
    let (major, minor) = numbers
        .and_then(|(a, b)| Some((a.parse::<u32>().ok()?, b.parse::<u32>().ok()?)))
        .ok_or_else(|| Error::Protocol("that server does not speak VNC".into()))?;
    // Servers with unusual newer numbers all understand 3.8; those in between mean 3.3.
    let version = match (major, minor) {
        (0..=2, _) => return Err(Error::Unsupported(format!("VNC version {major}.{minor}"))),
        (3, 7) => Version::V7,
        (3, 0..=6) => Version::V3,
        _ => Version::V8,
    };
    let answer: &[u8] = match version {
        Version::V3 => b"RFB 003.003\n",
        Version::V7 => b"RFB 003.007\n",
        Version::V8 => b"RFB 003.008\n",
    };
    stream.write_all(answer).await?;
    stream.flush().await?;
    Ok(version)
}

/// The DES answer to a password challenge. VNC reads the key's bits backwards.
fn answer_challenge(password: &str, challenge: [u8; 16]) -> [u8; 16] {
    let mut key = Zeroizing::new([0u8; 8]);
    for (k, b) in key.iter_mut().zip(password.bytes()) {
        *k = b.reverse_bits();
    }
    let cipher = Des::new(GenericArray::from_slice(key.as_slice()));
    let mut out = challenge;
    for block in out.as_chunks_mut::<8>().0 {
        cipher.encrypt_block(GenericArray::from_mut_slice(block));
    }
    out
}

async fn sign_in_with_password(stream: &mut BoxStream, options: &VncOptions) -> Result<()> {
    let password =
        options.password.as_ref().ok_or_else(|| Error::Auth("the server asks for a password".into()))?;
    let mut challenge = [0; 16];
    stream.read_exact(&mut challenge).await?;
    stream.write_all(&answer_challenge(password.expose(), challenge)).await?;
    Ok(stream.flush().await?)
}

async fn sign_in_with_name(stream: &mut BoxStream, options: &VncOptions) -> Result<()> {
    let (Some(user), Some(password)) = (&options.username, &options.password) else {
        return Err(Error::Auth("the server asks for a user name and a password".into()));
    };
    let mut out = Zeroizing::new(Vec::new());
    let length = |s: &str| {
        u32::try_from(s.len())
            .map(u32::to_be_bytes)
            .map_err(|_| Error::Invalid("the name is too long".into()))
    };
    out.extend_from_slice(&length(user)?);
    out.extend_from_slice(&length(password.expose())?);
    out.extend_from_slice(user.as_bytes());
    out.extend_from_slice(password.expose().as_bytes());
    stream.write_all(&out).await?;
    Ok(stream.flush().await?)
}

/// Encryption with a verified certificate, then whichever sign-in the server wants.
async fn vencrypt(mut stream: BoxStream, options: &VncOptions) -> Result<BoxStream> {
    let tls = options.tls.as_ref().ok_or_else(|| Error::Unsupported("encrypted VNC is not set up".into()))?;
    let mut version = [0; 2];
    stream.read_exact(&mut version).await?;
    if version[0] == 0 && version[1] < 2 {
        return Err(Error::Unsupported("this old kind of VNC encryption".into()));
    }
    stream.write_all(&[0, 2]).await?;
    stream.flush().await?;
    if stream.read_u8().await? != 0 {
        return Err(Error::Protocol("the server refused the encryption version".into()));
    }
    let count = stream.read_u8().await?;
    let mut offered = Vec::new();
    for _ in 0..count {
        offered.push(stream.read_u32().await?);
    }
    let has_password = options.password.is_some();
    let wanted = [
        (X509_PLAIN, has_password && options.username.is_some()),
        (X509_PASSWORD, has_password),
        (X509_NONE, true),
    ];
    let chosen = wanted
        .iter()
        .find(|(kind, usable)| *usable && offered.contains(kind))
        .map(|(kind, _)| *kind)
        .ok_or_else(|| {
            Error::Unsupported(
                "the server offers no encryption with a certificate and a usable sign-in".into(),
            )
        })?;
    stream.write_u32(chosen).await?;
    stream.flush().await?;
    if stream.read_u8().await? != 1 {
        return Err(Error::Protocol("the server refused the encryption".into()));
    }
    let mut stream = tls.connect(&options.host, stream).await?;
    match chosen {
        X509_PASSWORD => sign_in_with_password(&mut stream, options).await?,
        X509_PLAIN => sign_in_with_name(&mut stream, options).await?,
        _ => {}
    }
    Ok(stream)
}

async fn choose(stream: &mut BoxStream, version: Version, options: &VncOptions) -> Result<u8> {
    if version == Version::V3 {
        let kind = stream.read_u32().await?;
        if kind == 0 {
            return Err(Error::Connect(text(stream).await?));
        }
        let kind = u8::try_from(kind).unwrap_or(0);
        let allowed = matches!(kind, NONE | PASSWORD) && !options.require_encryption;
        return if allowed { Ok(kind) } else { Err(no_way(options)) };
    }
    let count = stream.read_u8().await?;
    if count == 0 {
        return Err(Error::Connect(text(stream).await?));
    }
    let mut offered = vec![0; count.into()];
    stream.read_exact(&mut offered).await?;
    let open = !options.require_encryption;
    let wanted = [
        (VENCRYPT, options.tls.is_some()),
        (PASSWORD, open && options.password.is_some()),
        (NONE, open),
        // Chosen only to say that a password is needed.
        (PASSWORD, open),
    ];
    let kind = wanted
        .iter()
        .find(|(kind, usable)| *usable && offered.contains(kind))
        .map(|(kind, _)| *kind)
        .ok_or_else(|| no_way(options))?;
    if kind == PASSWORD && options.password.is_none() {
        return Err(Error::Auth("the server asks for a password".into()));
    }
    stream.write_u8(kind).await?;
    stream.flush().await?;
    Ok(kind)
}

fn no_way(options: &VncOptions) -> Error {
    Error::Unsupported(if options.require_encryption {
        "the server offers no encryption, and it is required".into()
    } else {
        "the server offers no kind of sign-in that works here".into()
    })
}

/// Everything up to the first description of the screen.
pub(super) async fn start(mut stream: BoxStream, options: &VncOptions) -> Result<Start> {
    let version = version(&mut stream).await?;
    let kind = choose(&mut stream, version, options).await?;
    match kind {
        VENCRYPT => stream = vencrypt(stream, options).await?,
        PASSWORD => sign_in_with_password(&mut stream, options).await?,
        _ => {}
    }
    // Before 3.8, a server without a password did not say whether all was well.
    if (kind != NONE || version == Version::V8) && stream.read_u32().await? != 0 {
        let why =
            if version == Version::V8 { text(&mut stream).await.unwrap_or_default() } else { String::new() };
        return Err(Error::Auth(if why.is_empty() { "the password is wrong".into() } else { why }));
    }
    stream.write_u8(u8::from(options.shared)).await?;
    stream.flush().await?;
    let (width, height) = (stream.read_u16().await?, stream.read_u16().await?);
    // The server's own pixel format does not matter: another one is asked for.
    let mut format = [0; 16];
    stream.read_exact(&mut format).await?;
    let name = text(&mut stream).await?;
    let exposure = match kind {
        VENCRYPT => super::Exposure::Encrypted,
        PASSWORD => super::Exposure::PlainWithPassword,
        _ => super::Exposure::Plain,
    };
    Ok(Start { stream, width, height, name, exposure })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn text_from_a_server_is_shown_safely_and_short() {
        let (a, mut b) = tokio::io::duplex(8192);
        let mut said = "bad \u{1b}[2J\u{202e}password\u{200b}".to_string();
        said.push_str(&"x".repeat(2000));
        b.write_all(&u32::try_from(said.len()).unwrap().to_be_bytes()).await.unwrap();
        b.write_all(said.as_bytes()).await.unwrap();
        let mut stream: BoxStream = Box::new(a);
        let shown = text(&mut stream).await.unwrap();
        assert!(shown.starts_with("bad [2Jpasswordxxx"), "{shown}");
        assert!(shown.chars().count() <= 300, "{} characters", shown.chars().count());
    }
}
