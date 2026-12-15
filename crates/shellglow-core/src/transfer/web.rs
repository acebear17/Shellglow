// SPDX-License-Identifier: GPL-3.0-only
//! What the places reached over HTTP share: paths as requests write them, XML answers and HMAC.

use crate::{Error, Result};
use hmac::{Hmac, Mac};
use sha2::Sha256;
use std::fmt::Write as _;

pub(crate) fn hmac(key: &[u8], data: &[u8]) -> Vec<u8> {
    // HMAC accepts keys of any length, so this never fails.
    Hmac::<Sha256>::new_from_slice(key).map_or_else(
        |_| Vec::new(),
        |mut mac| {
            mac.update(data);
            mac.finalize().into_bytes().to_vec()
        },
    )
}

pub(crate) fn encode(text: &str, keep_slash: bool) -> String {
    text.bytes().fold(String::with_capacity(text.len()), |mut s, b| {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => s.push(char::from(b)),
            b'/' if keep_slash => s.push('/'),
            _ => {
                let _ = write!(s, "%{b:02X}");
            }
        }
        s
    })
}

pub(crate) fn decode(text: &str) -> String {
    let mut out = Vec::with_capacity(text.len());
    let mut bytes = text.bytes();
    while let Some(b) = bytes.next() {
        match b {
            b'+' => out.push(b' '),
            b'%' => {
                let pair = [bytes.next().unwrap_or(b'0'), bytes.next().unwrap_or(b'0')];
                let code = std::str::from_utf8(&pair).ok().and_then(|p| u8::from_str_radix(p, 16).ok());
                out.push(code.unwrap_or(b'?'));
            }
            _ => out.push(b),
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub(crate) fn encode_query(query: &[(String, String)]) -> String {
    let mut pairs: Vec<(String, String)> =
        query.iter().map(|(n, v)| (encode(n, false), encode(v, false))).collect();
    pairs.sort();
    pairs.iter().map(|(n, v)| format!("{n}={v}")).collect::<Vec<_>>().join("&")
}

#[derive(Default, Debug)]
pub(crate) struct Xml {
    pub(crate) name: String,
    pub(crate) text: String,
    pub(crate) children: Vec<Xml>,
}

impl Xml {
    pub(crate) fn parse(bytes: &[u8]) -> Result<Xml> {
        use quick_xml::events::Event;
        let bad = || Error::Protocol("the server sent an answer that could not be read".into());
        let text = std::str::from_utf8(bytes).map_err(|_| bad())?;
        let mut reader = quick_xml::Reader::from_str(text);
        let mut open = vec![Xml::default()];
        loop {
            match reader.read_event().map_err(|_| bad())? {
                Event::Start(e) => {
                    if open.len() > 32 {
                        return Err(bad());
                    }
                    let name = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                    open.push(Xml { name, ..Xml::default() });
                }
                Event::Empty(e) => {
                    let name = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                    open.last_mut().ok_or_else(bad)?.children.push(Xml { name, ..Xml::default() });
                }
                Event::End(_) => {
                    let done = open.pop().ok_or_else(bad)?;
                    open.last_mut().ok_or_else(bad)?.children.push(done);
                }
                Event::Text(t) => {
                    let t = t.decode().map_err(|_| bad())?;
                    open.last_mut().ok_or_else(bad)?.text.push_str(&t);
                }
                Event::CData(t) => {
                    let t = t.decode().map_err(|_| bad())?;
                    open.last_mut().ok_or_else(bad)?.text.push_str(&t);
                }
                Event::GeneralRef(r) => {
                    let into = &mut open.last_mut().ok_or_else(bad)?.text;
                    if let Some(c) = r.resolve_char_ref().map_err(|_| bad())? {
                        into.push(c);
                    } else {
                        let name = r.decode().map_err(|_| bad())?;
                        let known = quick_xml::escape::resolve_predefined_entity(&name).ok_or_else(bad)?;
                        into.push_str(known);
                    }
                }
                Event::Eof => break,
                _ => {}
            }
        }
        open.pop().and_then(|mut root| root.children.pop()).ok_or_else(bad)
    }
    pub(crate) fn find(&self, name: &str) -> Option<&Xml> {
        self.children.iter().find(|c| c.name == name)
    }
    pub(crate) fn value(&self, name: &str) -> &str {
        self.find(name).map_or("", |c| c.text.trim())
    }
    pub(crate) fn each<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Xml> {
        self.children.iter().filter(move |c| c.name == name)
    }
}

pub(crate) fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}
