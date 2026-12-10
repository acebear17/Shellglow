// SPDX-License-Identifier: GPL-3.0-only
//! Pictures an organisation's policy points at (ADR 0005 B2): company logos for the window, the start-up and
//! About. One set of rules for all of them:
//!
//! - From `https://`, a local path or a UNC path; `http://` is refused.
//! - The policy's SHA-256 for the file must match (a file from the web always needs one).
//! - PNG or SVG only, told by the content; at most 1 MB and 2048 × 2048 pixels.
//! - An SVG with scripts, `foreignObject`, event attributes or any reference outside itself is refused.
//! - Fetched in the background and kept in the profile; start-up only ever reads the kept copy.
//! - No cookies and no credentials are sent; nothing is followed elsewhere (no redirects).
//!
//! What went wrong is kept for About → Policies; nothing here is ever fatal.

use crate::update::Web;
use crate::{Error, Result};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// The largest file taken.
pub const MAX_BYTES: usize = 1024 * 1024;
/// The largest width and height.
pub const MAX_SIDE: u32 = 2048;
/// The folder in the profile.
pub const FOLDER: &str = "assets";

/// What kind of picture a file is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Png,
    Svg,
}

impl Kind {
    fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Svg => "svg",
        }
    }
}

/// Where a policy says a file is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// A host and the path (with its query) on it.
    Web { host: String, target: String },
    /// A file on this computer or a share.
    File(PathBuf),
}

/// Reads where a file policy points at is. Only `https://`, an absolute local path or a UNC path.
pub fn place(source: &str) -> Result<Place> {
    let source = source.trim();
    let lower = source.to_ascii_lowercase();
    if lower.starts_with("http://") {
        return Err(Error::Denied(
            "files from policy are never fetched over plain http://; use https://".into(),
        ));
    }
    if let Some(rest) = source.get("https://".len()..).filter(|_| lower.starts_with("https://")) {
        let (host, path) =
            rest.split_once('/').map_or((rest, "/".to_string()), |(h, p)| (h, format!("/{p}")));
        let host_ok = !host.is_empty()
            && host.bytes().all(|b| b.is_ascii_alphanumeric() || b"-.".contains(&b))
            && !host.starts_with('.');
        // No user name, password or port in the address: nothing to send but the request itself.
        if !host_ok || path.chars().any(|c| c.is_control() || c == ' ' || c == '#') {
            return Err(Error::Invalid("that address can't be used".into()));
        }
        return Ok(Place::Web { host: host.to_ascii_lowercase(), target: path });
    }
    if lower.contains("://") {
        return Err(Error::Denied(
            "files from policy come from https://, a local path or a shared folder".into(),
        ));
    }
    let path = PathBuf::from(source);
    if source.is_empty() || !(path.is_absolute() || crate::import::is_elsewhere(source)) {
        return Err(Error::Invalid("a file's path from policy must be a full path".into()));
    }
    Ok(Place::File(path))
}

/// The SHA-256 of some bytes, as lowercase hex.
#[must_use]
pub fn sha256(bytes: &[u8]) -> String {
    crate::tools::hex(&Sha256::digest(bytes))
}

/// Checks a picture against every rule. `expected` is the policy's SHA-256 (empty when it gives none).
pub fn vet(bytes: &[u8], expected: &str) -> Result<Kind> {
    if bytes.len() > MAX_BYTES {
        return Err(Error::Invalid("the picture is bigger than 1 MB".into()));
    }
    let expected = expected.trim().to_ascii_lowercase();
    if !expected.is_empty() && sha256(bytes) != expected {
        return Err(Error::Invalid("the picture's SHA-256 doesn't match the policy".into()));
    }
    if let Some((w, h)) = png_size(bytes) {
        return fits(w, h).map(|()| Kind::Png);
    }
    let text =
        std::str::from_utf8(bytes).map_err(|_| Error::Invalid("the file is neither PNG nor SVG".into()))?;
    svg(text)?;
    Ok(Kind::Svg)
}

fn fits(w: u32, h: u32) -> Result<()> {
    if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE {
        return Err(Error::Invalid(format!(
            "the picture is {w} × {h} pixels; at most {MAX_SIDE} × {MAX_SIDE}"
        )));
    }
    Ok(())
}

/// A PNG's width and height from its header, when it is one.
fn png_size(b: &[u8]) -> Option<(u32, u32)> {
    let header = b.get(..24)?;
    if header.get(..8)? != b"\x89PNG\r\n\x1a\n" || header.get(12..16)? != b"IHDR" {
        return None;
    }
    let word = |at: usize| Some(u32::from_be_bytes(header.get(at..at + 4)?.try_into().ok()?));
    Some((word(16)?, word(20)?))
}

/// An SVG only draws: nothing in it runs, and nothing reaches outside the file.
fn svg(text: &str) -> Result<()> {
    let lower = text.to_ascii_lowercase();
    let refuse = |why: &str| Err(Error::Invalid(format!("the SVG was refused: {why}")));
    let body = lower.trim_start_matches('\u{feff}').trim_start();
    if !(body.starts_with("<svg") || body.starts_with("<?xml") || body.starts_with("<!--"))
        || !lower.contains("<svg")
    {
        return Err(Error::Invalid("the file is neither PNG nor SVG".into()));
    }
    for (needle, why) in [
        ("<script", "it holds a script"),
        ("foreignobject", "it holds foreign content"),
        ("<!doctype", "it declares its own document type"),
        ("<!entity", "it declares entities"),
        ("@import", "it imports a style sheet"),
        ("javascript:", "it holds a script"),
        ("<iframe", "it holds foreign content"),
    ] {
        if lower.contains(needle) {
            return refuse(why);
        }
    }
    // Attribute checks belong to XML tags; ordinary description text is not executable.
    let mut reader = quick_xml::Reader::from_str(text);
    loop {
        use quick_xml::events::Event;
        match reader.read_event() {
            Ok(Event::Start(tag) | Event::Empty(tag)) => {
                if tag.name().as_ref().iter().any(|b| matches!(b, b'/' | b'=' | b'"' | b'\'')) {
                    return refuse("it has an invalid element name");
                }
                for attr in tag.attributes() {
                    let Ok(attr) = attr else { return refuse("it has invalid attributes") };
                    let name = String::from_utf8_lossy(attr.key.local_name().as_ref()).to_ascii_lowercase();
                    if name.starts_with("on") {
                        return refuse("it has an event attribute");
                    }
                    if matches!(name.as_str(), "href" | "src") {
                        let Ok(value) = attr.normalized_value(quick_xml::XmlVersion::Implicit1_0) else {
                            return refuse("it has an invalid reference");
                        };
                        if !value.trim_start().starts_with('#') {
                            return refuse("it refers to something outside the file");
                        }
                    }
                }
            }
            // `<?xml-stylesheet ...?>` and the like bring in files of their own.
            Ok(Event::PI(_)) => return refuse("it has a processing instruction"),
            Ok(Event::Eof) => break,
            Err(_) => return refuse("it is not valid XML"),
            _ => {}
        }
    }
    for (at, _) in lower.match_indices("url(") {
        let value = lower.get(at + 4..).unwrap_or("").trim_start().trim_start_matches(['"', '\'']);
        if !value.starts_with('#') {
            return refuse("it refers to something outside the file");
        }
    }
    let size = |name: &str| -> Option<f64> {
        let at = lower.find(&format!(" {name}="))?;
        let value = lower.get(at + name.len() + 2..)?.trim_start_matches(['"', '\'']);
        let number: String = value.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
        number.parse().ok()
    };
    if let (Some(w), Some(h)) = (size("width"), size("height"))
        && (w > f64::from(MAX_SIDE) || h > f64::from(MAX_SIDE))
    {
        return refuse(&format!("it is drawn larger than {MAX_SIDE} × {MAX_SIDE}"));
    }
    Ok(())
}

/// Where the kept copy of a picture is, for this source and SHA-256.
fn kept_name(profile: &Path, source: &str, expected: &str, kind: Kind) -> PathBuf {
    let key = sha256(format!("{}\n{}", source.trim(), expected.trim().to_ascii_lowercase()).as_bytes());
    profile.join(FOLDER).join(format!("{}.{}", key.get(..32).unwrap_or(&key), kind.extension()))
}

/// The kept copy, when there is one. Instant: start-up never waits for a network or a share.
#[must_use]
pub fn kept(profile: &Path, source: &str, expected: &str) -> Option<PathBuf> {
    if source.trim().is_empty() {
        return None;
    }
    [Kind::Png, Kind::Svg].into_iter().map(|k| kept_name(profile, source, expected, k)).find(|p| p.is_file())
}

/// Reads a file policy points at: at most `most` bytes (one more tells it was bigger), with no cookies,
/// credentials or redirects. Shared by the pictures here and the host directory (ADR 0004 M4).
pub async fn read(web: Option<&dyn Web>, place: Place, accept: &str, most: usize) -> Result<Vec<u8>> {
    let too_big = move || Error::Invalid(format!("the file is bigger than {} KB", most / 1024));
    match place {
        Place::Web { host, target } => {
            let web = web.ok_or_else(|| Error::Unsupported("this copy can't reach the web".into()))?;
            let mut got = web.get(&host, &target, accept).await?;
            if got.status != 200 {
                return Err(Error::Connect(format!("{host} answered {}", got.status)));
            }
            if got.length.is_some_and(|l| l > most as u64) {
                return Err(too_big());
            }
            let mut all = Vec::new();
            loop {
                let chunk = got.body.next().await?;
                if chunk.is_empty() {
                    break;
                }
                all.extend_from_slice(&chunk);
                if all.len() > most {
                    return Err(too_big());
                }
            }
            Ok(all)
        }
        Place::File(path) => tokio::task::spawn_blocking(move || -> Result<Vec<u8>> {
            use std::io::Read as _;
            let mut all = Vec::new();
            std::fs::File::open(&path)?.take(most as u64 + 1).read_to_end(&mut all)?;
            if all.len() > most {
                return Err(too_big());
            }
            Ok(all)
        })
        .await
        .map_err(|e| Error::Unsupported(e.to_string()))?,
    }
}

/// Gets a picture, checks it and keeps it in the profile. Returns where it was kept.
pub async fn fetch(profile: &Path, web: Option<&dyn Web>, source: &str, expected: &str) -> Result<PathBuf> {
    let place = place(source)?;
    if matches!(place, Place::Web { .. }) && expected.trim().is_empty() {
        return Err(Error::Denied("a picture from the web needs its SHA-256 in the policy".into()));
    }
    let bytes = read(web, place, "image/png, image/svg+xml", MAX_BYTES).await?;
    let kind = vet(&bytes, expected)?;
    let path = kept_name(profile, source, expected, kind);
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    crate::store::write_private(&path, &bytes)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::update::{Chunks, Fetched};

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut b = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        b.extend_from_slice(&w.to_be_bytes());
        b.extend_from_slice(&h.to_be_bytes());
        b.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
        b
    }

    const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><defs><linearGradient id="g"/></defs><rect fill="url(#g)" width="64" height="64"/><use href="#g"/></svg>"##;

    #[test]
    fn only_https_and_full_paths_are_places() {
        assert_eq!(
            place("https://intranet.example.com/logo.png?v=2").unwrap(),
            Place::Web { host: "intranet.example.com".into(), target: "/logo.png?v=2".into() }
        );
        for bad in [
            "http://intranet/logo.png",
            "ftp://x/y.png",
            "file:///etc/logo.png",
            "logo.png",
            "",
            "https://user:pw@x/y.png",
            "https://x:8443/y.png",
        ] {
            assert!(place(bad).is_err(), "{bad}");
        }
        assert!(matches!(place(r"\\share\branding\logo.png").unwrap(), Place::File(_)));
        let here = std::env::temp_dir().join("logo.png");
        assert_eq!(place(&here.to_string_lossy()).unwrap(), Place::File(here));
    }

    #[test]
    fn pictures_are_checked_by_hash_kind_size_and_content() {
        let good = png(256, 128);
        assert_eq!(vet(&good, "").unwrap(), Kind::Png);
        assert_eq!(vet(&good, &sha256(&good).to_uppercase()).unwrap(), Kind::Png);
        assert!(vet(&good, &sha256(b"other")).is_err(), "wrong hash");
        assert!(vet(&png(4096, 10), "").is_err(), "too wide");
        let mut big = png(10, 10);
        big.resize(MAX_BYTES + 1, 0);
        assert!(vet(&big, "").is_err(), "too large");
        assert!(vet(b"GIF89a....", "").is_err(), "wrong type");
        assert!(vet(b"\xff\xd8\xff\xe0 jpeg", "").is_err(), "wrong type");
        assert_eq!(vet(SVG.as_bytes(), "").unwrap(), Kind::Svg);
        for bad in [
            r#"<svg><script>alert(1)</script></svg>"#,
            r#"<svg><foreignObject><div/></foreignObject></svg>"#,
            r#"<svg onload="x()"></svg>"#,
            r#"<svg><rect onclick = "x()"/></svg>"#,
            r#"<svg/onload="x()"></svg>"#,
            r#"<svg><rect id="a"onclick="x()"/></svg>"#,
            r#"<svg><rect id='a'onmouseover='x()'/></svg>"#,
            r#"<svg><image href="https://elsewhere/x.png"/></svg>"#,
            r#"<svg><image xlink:href='file:///etc/passwd'/></svg>"#,
            r#"<svg><rect style="fill:url(https://elsewhere/x)"/></svg>"#,
            r#"<svg><style>@import url(#a);</style></svg>"#,
            r#"<?xml version="1.0"?><!DOCTYPE svg [<!ENTITY x SYSTEM "file:///etc/passwd">]><svg>&x;</svg>"#,
            r#"<svg width="9000" height="10"></svg>"#,
            r#"<html><svg></svg></html>"#,
        ] {
            assert!(vet(bad.as_bytes(), "").is_err(), "{bad}");
        }
        // Words that merely contain "on" are fine.
        assert!(vet(br#"<svg><g id="icon" class="button"/></svg>"#, "").is_ok());
        assert!(vet(br#"<svg><desc>a/one=1 and href=example</desc></svg>"#, "").is_ok());
        assert!(vet(br#"<?xml version="1.0"?><svg/>"#, "").is_ok());
        assert!(vet(br#"<?xml-stylesheet href="https://example.com/a.css"?><svg/>"#, "").is_err());
    }

    /// A web server with one picture, or none.
    struct Server(Option<Vec<u8>>);
    struct Body(Option<Vec<u8>>);
    impl Chunks for Body {
        fn next(&mut self) -> crate::fs::BoxFuture<'_, Result<Vec<u8>>> {
            let next = self.0.take().unwrap_or_default();
            Box::pin(async move { Ok(next) })
        }
    }
    impl Web for Server {
        fn get<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
            _: &'a str,
        ) -> crate::fs::BoxFuture<'a, Result<Fetched>> {
            let body = self.0.clone();
            Box::pin(async move {
                match body {
                    Some(b) => Ok(Fetched {
                        status: 200,
                        location: None,
                        length: None,
                        body: Box::new(Body(Some(b))),
                    }),
                    None => Err(Error::Connect("unreachable".into())),
                }
            })
        }
    }

    #[tokio::test]
    async fn a_fetched_picture_is_kept_and_used_when_the_server_is_gone() {
        let profile = std::env::temp_dir().join(format!("shellglow-assets-{}", crate::model::new_id()));
        let good = png(64, 64);
        let hash = sha256(&good);
        let url = "https://intranet.example.com/logo.png";
        assert!(kept(&profile, url, &hash).is_none());
        let path = fetch(&profile, Some(&Server(Some(good.clone()))), url, &hash).await.unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), good);
        // Later the server can't be reached: the kept copy is still there for start-up.
        assert!(fetch(&profile, Some(&Server(None)), url, &hash).await.is_err());
        assert_eq!(kept(&profile, url, &hash), Some(path));
        // From the web, a hash is required, and a wrong one is refused.
        assert!(fetch(&profile, Some(&Server(Some(good.clone()))), url, "").await.is_err());
        assert!(fetch(&profile, Some(&Server(Some(good.clone()))), url, &sha256(b"x")).await.is_err());
        assert!(fetch(&profile, Some(&Server(Some(good))), "http://intranet/logo.png", &hash).await.is_err());
        // A file on this computer, checked the same way.
        let local = profile.join("given.svg");
        std::fs::write(&local, SVG).unwrap();
        let source = local.to_string_lossy().into_owned();
        assert!(fetch(&profile, None, &source, "").await.unwrap().extension().is_some_and(|e| e == "svg"));
        std::fs::write(&local, r#"<svg><script/></svg>"#).unwrap();
        let other = format!("{source} ");
        assert!(fetch(&profile, None, other.trim(), &sha256(b"nothing")).await.is_err());
        let _ = std::fs::remove_dir_all(profile);
    }
}
