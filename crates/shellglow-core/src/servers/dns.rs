// SPDX-License-Identifier: GPL-3.0-only
//! A DNS server that only knows the names it was given. It never asks anyone else.

use super::Ctx;
use crate::{Error, Result};
use std::collections::HashMap;
use std::net::IpAddr;
use tokio::net::UdpSocket;

const A: u16 = 1;
const PTR: u16 = 12;
const AAAA: u16 = 28;
const ANY: u16 = 255;
const TTL: u32 = 60;
const MAX_REPLY: usize = 512;

/// The names to answer for, lower case and without a final dot.
pub(super) struct Zone {
    addresses: HashMap<String, Vec<IpAddr>>,
    names: HashMap<String, Vec<String>>,
}

impl Zone {
    pub fn new(hosts: &[(String, IpAddr)]) -> Result<Self> {
        let mut zone = Self { addresses: HashMap::new(), names: HashMap::new() };
        for (name, ip) in hosts {
            let name = name.trim_end_matches('.').to_ascii_lowercase();
            if encode_name(&name).is_none() {
                return Err(Error::Invalid(format!("{name:?} is not a host name")));
            }
            zone.names.entry(reverse_name(*ip)).or_default().push(name.clone());
            zone.addresses.entry(name).or_default().push(*ip);
        }
        Ok(zone)
    }
}

/// Questions one address may ask each second, and at once. Anyone can ask in someone else's name, so
/// the answers must never become a flood aimed at them.
const PER_SECOND: u64 = 20;
const AT_ONCE: u64 = 40;

pub(super) async fn serve(socket: UdpSocket, zone: Zone, ctx: Ctx) {
    let mut buffer = vec![0u8; 2048];
    let rate = super::Rate::new(PER_SECOND, AT_ONCE);
    loop {
        // A client that went away shows up as an error here; the others go on.
        let Ok((n, peer)) = socket.recv_from(&mut buffer).await else { continue };
        if !rate.allow(peer.ip(), std::time::Instant::now()) {
            continue;
        }
        let Some((reply, what)) = buffer.get(..n).and_then(|packet| answer(packet, &zone)) else { continue };
        let sent = socket.send_to(&reply, peer).await.is_ok();
        let state = if sent { super::PeerState::Answered } else { super::PeerState::Unanswered };
        // Counted once, and told once.
        ctx.asked(peer, &what, state);
        ctx.tell(peer, &what);
    }
}

fn number(packet: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*packet.get(at)?, *packet.get(at + 1)?]))
}

/// The reply, and a line about the question. `None` for anything that isn't a question at all.
fn answer(packet: &[u8], zone: &Zone) -> Option<(Vec<u8>, String)> {
    let (id, flags) = (number(packet, 0)?, number(packet, 2)?);
    let is_reply = flags & 0x8000 != 0;
    if is_reply || packet.len() < 12 {
        return None;
    }
    let refuse = |code: u16, why: &str| Some((header(id, flags, code, 0, 0), format!("refused: {why}")));
    if flags & 0x7800 != 0 {
        return refuse(4, "not a plain question");
    }
    if number(packet, 4)? != 1 {
        return refuse(1, "not exactly one question");
    }
    let Some((name, end)) = decode_name(packet, 12) else { return refuse(1, "broken name") };
    let (Some(kind), Some(class)) = (number(packet, end), number(packet, end + 2)) else {
        return refuse(1, "broken question");
    };
    if class != 1 && class != 255 {
        return refuse(5, "not an internet question");
    }

    let mut records: Vec<(u16, Vec<u8>)> = Vec::new();
    let addresses = zone.addresses.get(&name);
    let names = zone.names.get(&name);
    for ip in addresses.into_iter().flatten() {
        match ip {
            IpAddr::V4(ip) if kind == A || kind == ANY => records.push((A, ip.octets().to_vec())),
            IpAddr::V6(ip) if kind == AAAA || kind == ANY => records.push((AAAA, ip.octets().to_vec())),
            _ => {}
        }
    }
    if kind == PTR || kind == ANY {
        let targets = names.into_iter().flatten();
        records.extend(targets.filter_map(|target| Some((PTR, encode_name(target)?))));
    }
    // "Everything" gets one record (RFC 8482): a small question must not buy a big answer.
    if kind == ANY {
        records.truncate(1);
    }
    let code = if addresses.is_none() && names.is_none() { 3 } else { 0 };
    let question = packet.get(12..end + 4)?;
    let mut body = question.to_vec();
    let mut count: u16 = 0;
    let mut truncated = 0;
    for (kind, data) in records {
        if 12 + body.len() + 12 + data.len() > MAX_REPLY {
            truncated = 0x0200;
            break;
        }
        // The name is the one in the question, at byte 12.
        body.extend([0xC0, 12]);
        body.extend(kind.to_be_bytes());
        body.extend(1u16.to_be_bytes());
        body.extend(TTL.to_be_bytes());
        body.extend(u16::try_from(data.len()).ok()?.to_be_bytes());
        body.extend(data);
        count += 1;
    }
    let mut reply = header(id, flags, code | truncated, 1, count);
    reply.extend(body);
    let outcome = if code == 3 { "unknown".to_string() } else { format!("{count} answers") };
    Some((reply, format!("{name}: {outcome}")))
}

fn header(id: u16, flags: u16, code: u16, questions: u16, answers: u16) -> Vec<u8> {
    // A reply, from the authority, keeping the question's opcode and "recursion desired".
    let flags = 0x8400 | (flags & 0x7900) | code;
    [id, flags, questions, answers, 0, 0].into_iter().flat_map(u16::to_be_bytes).collect()
}

/// The name in lower case and where it ends.
fn decode_name(packet: &[u8], start: usize) -> Option<(String, usize)> {
    let mut at = start;
    let mut labels = Vec::new();
    loop {
        let length = usize::from(*packet.get(at)?);
        at += 1;
        if length == 0 {
            break;
        }
        // Compressed names make no sense in a first question.
        if length > 63 || at - start > 255 {
            return None;
        }
        let label = std::str::from_utf8(packet.get(at..at + length)?).ok()?;
        labels.push(label.to_ascii_lowercase());
        at += length;
    }
    Some((labels.join("."), at))
}

fn encode_name(name: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    for label in name.split('.') {
        let length = u8::try_from(label.len()).ok().filter(|n| (1..=63).contains(n))?;
        out.push(length);
        out.extend(label.as_bytes());
    }
    out.push(0);
    (out.len() <= 255 && name.bytes().all(|b| b.is_ascii_graphic())).then_some(out)
}

fn reverse_name(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, c, d] = ip.octets();
            format!("{d}.{c}.{b}.{a}.in-addr.arpa")
        }
        IpAddr::V6(ip) => {
            let digits: Vec<String> =
                ip.octets().iter().rev().map(|byte| format!("{:x}.{:x}", byte & 15, byte >> 4)).collect();
            format!("{}.ip6.arpa", digits.join("."))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_for_everything_gets_one_answer() {
        let hosts: Vec<(String, IpAddr)> =
            (1..=20).map(|n| ("big.lan".to_string(), IpAddr::from([10, 0, 0, n]))).collect();
        let zone = Zone::new(&hosts).unwrap();
        let mut q = vec![0, 7, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        q.extend(encode_name("big.lan").unwrap());
        let ask = |kind: u16| {
            let mut q = q.clone();
            q.extend(kind.to_be_bytes());
            q.extend([0, 1]);
            answer(&q, &zone).unwrap()
        };
        assert_eq!(number(&ask(A).0, 6), Some(20));
        let (reply, what) = ask(ANY);
        assert_eq!(number(&reply, 6), Some(1), "{what}");
    }
}
