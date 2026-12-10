// SPDX-License-Identifier: GPL-3.0-only
//! An NTP server that tells this computer's time, for devices that have no other clock to ask.

use super::{Ctx, PeerState};
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::net::UdpSocket;

/// Seconds from 1900, where NTP counts from, to 1970.
const FROM_1900: u64 = 2_208_988_800;
/// How often one device's question is noted.
const NOTE_EVERY: Duration = Duration::from_secs(60);

pub(super) async fn serve(socket: UdpSocket, ctx: Ctx) {
    let mut buffer = [0u8; 512];
    let mut noted: HashMap<IpAddr, Instant> = HashMap::new();
    // Anyone can ask in someone else's name: answers must never become a flood aimed at them.
    let rate = super::Rate::new(8, 16);
    // Checked before the server started (1 to 15).
    let stratum = ctx.config.stratum;
    loop {
        let Ok((n, peer)) = socket.recv_from(&mut buffer).await else { continue };
        if !rate.allow(peer.ip(), Instant::now()) {
            continue;
        }
        let got = now();
        let Some(reply) = buffer.get(..n).and_then(|q| answer(q, got, now, stratum)) else {
            ctx.asked(peer, "sent something that isn't a question", PeerState::Unanswered);
            continue;
        };
        let sent = socket.send_to(&reply, peer).await.is_ok();
        let state = if sent { PeerState::Answered } else { PeerState::Unanswered };
        ctx.asked(peer, "asked for the time", state);
        note(&ctx, &mut noted, peer);
    }
}

/// Say who asked, now and then: a device asks often.
fn note(ctx: &Ctx, noted: &mut HashMap<IpAddr, Instant>, peer: SocketAddr) {
    let fresh = noted.get(&peer.ip()).is_none_or(|at| at.elapsed() >= NOTE_EVERY);
    if fresh {
        if noted.len() > 4096 {
            noted.clear();
        }
        noted.insert(peer.ip(), Instant::now());
        ctx.emit(super::ServerEvent::Client { peer: peer.to_string(), what: "asked for the time".into() });
    }
}

/// The time as NTP writes it: seconds since 1900, then fractions of a second.
fn now() -> [u8; 8] {
    let t = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    stamp(t)
}

fn stamp(t: Duration) -> [u8; 8] {
    let seconds = (t.as_secs() + FROM_1900) as u32;
    let fraction = ((u64::from(t.subsec_nanos()) << 32) / 1_000_000_000) as u32;
    let mut out = [0u8; 8];
    out[..4].copy_from_slice(&seconds.to_be_bytes());
    out[4..].copy_from_slice(&fraction.to_be_bytes());
    out
}

/// The answer to a client's question, at `stratum`; nothing for anything else, so it can't be made to talk to
/// others.
fn answer(question: &[u8], received: [u8; 8], now: impl Fn() -> [u8; 8], stratum: u8) -> Option<[u8; 48]> {
    let first = *question.first()?;
    let (version, mode) = ((first >> 3) & 7, first & 7);
    if question.len() < 48 || mode != 3 || !(1..=4).contains(&version) {
        return None;
    }
    let mut r = [0u8; 48];
    r[0] = (version << 3) | 4;
    r[1] = stratum;
    r[2] = *question.get(2)?;
    // About a microsecond.
    r[3] = (-20i8) as u8;
    // Root dispersion: a little uncertain, as a clock nothing sets is.
    r[8..12].copy_from_slice(&0x0000_0100u32.to_be_bytes());
    r[12..16].copy_from_slice(b"LOCL");
    let sent = now();
    r[16..24].copy_from_slice(&sent);
    r[24..32].copy_from_slice(question.get(40..48)?);
    r[32..40].copy_from_slice(&received);
    r[40..48].copy_from_slice(&sent);
    Some(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_gets_the_time_and_anything_else_nothing() {
        let mut q = [0u8; 48];
        q[0] = (4 << 3) | 3;
        q[40..48].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
        let at = stamp(Duration::from_secs(1_800_000_000));
        let r = answer(&q, at, || at, 7).unwrap();
        assert_eq!((r[0] & 7, r[0] >> 3, r[1]), (4, 4, 7));
        assert_eq!(&r[24..32], &[1, 2, 3, 4, 5, 6, 7, 8]);
        let seconds = u32::from_be_bytes([r[40], r[41], r[42], r[43]]);
        assert_eq!(u64::from(seconds), 1_800_000_000 + FROM_1900);
        // A server's answer, a short packet or a control message: no reply.
        let mut other = q;
        other[0] = (4 << 3) | 4;
        assert!(answer(&other, at, || at, 7).is_none());
        assert!(answer(&q[..20], at, || at, 7).is_none());
        other[0] = (2 << 3) | 6;
        assert!(answer(&other, at, || at, 7).is_none());
    }
}
