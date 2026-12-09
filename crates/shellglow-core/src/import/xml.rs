// SPDX-License-Identifier: GPL-3.0-only
//! A small XML tree. Every value is wiped when dropped, since exports may hold passwords.

use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, escape};
use zeroize::Zeroizing;

const MAX_DEPTH: usize = 200;

#[derive(Default)]
pub(super) struct Node {
    /// Without any namespace prefix.
    pub name: String,
    attributes: Vec<(String, Zeroizing<String>)>,
    pub text: Zeroizing<String>,
    pub children: Vec<Node>,
}

impl Node {
    /// An attribute's value, or an empty string.
    pub fn attr(&self, name: &str) -> &str {
        self.attributes.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str()).unwrap_or_default()
    }

    fn from_tag(tag: &BytesStart<'_>) -> Result<Self, String> {
        let name = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
        let mut node = Node { name: name(tag.local_name().as_ref()), ..Node::default() };
        for a in tag.attributes() {
            let a = a.map_err(|e| e.to_string())?;
            let value = a
                .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                .map_err(|_| "a value holds an unknown escape".to_string())?;
            node.attributes.push((name(a.key.as_ref()), Zeroizing::new(value.into_owned())));
        }
        Ok(node)
    }
}

/// Parse a document and return its root.
pub(super) fn parse(text: &str) -> Result<Node, String> {
    let mut reader = Reader::from_str(text);
    let mut open: Vec<Node> = vec![Node::default()];
    loop {
        match reader.read_event().map_err(|e| e.to_string())? {
            Event::Start(tag) => {
                if open.len() > MAX_DEPTH {
                    return Err("it is nested too deeply".to_string());
                }
                open.push(Node::from_tag(&tag)?);
            }
            Event::Empty(tag) => {
                let node = Node::from_tag(&tag)?;
                if let Some(parent) = open.last_mut() {
                    parent.children.push(node);
                }
            }
            Event::End(_) => {
                let node = open.pop().ok_or("a tag is closed twice")?;
                open.last_mut().ok_or("a tag is closed twice")?.children.push(node);
            }
            Event::Text(t) => add_text(&mut open, &t.decode().map_err(|e| e.to_string())?),
            Event::CData(t) => add_text(&mut open, &t.decode().map_err(|e| e.to_string())?),
            Event::GeneralRef(r) => match r.resolve_char_ref() {
                Ok(Some(c)) => add_text(&mut open, c.encode_utf8(&mut [0; 4])),
                _ => {
                    let word = r.decode().map_err(|e| e.to_string())?;
                    add_text(&mut open, escape::resolve_predefined_entity(&word).unwrap_or_default());
                }
            },
            Event::Eof => break,
            _ => {}
        }
    }
    if open.len() != 1 {
        return Err("it ends too early".to_string());
    }
    open.pop().and_then(|top| top.children.into_iter().next()).ok_or_else(|| "it is empty".to_string())
}

fn add_text(open: &mut [Node], text: &str) {
    if let Some(node) = open.last_mut() {
        // Grow into a fresh buffer, so the old one is wiped; twice as big each time, so long text stays quick.
        if node.text.capacity() - node.text.len() < text.len() {
            let room = (node.text.len() + text.len()).saturating_mul(2);
            let mut grown = Zeroizing::new(String::with_capacity(room));
            grown.push_str(&node.text);
            node.text = grown;
        }
        node.text.push_str(text);
    }
}
