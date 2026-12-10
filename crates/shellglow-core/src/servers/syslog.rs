// SPDX-License-Identifier: GPL-3.0-only
//! A syslog server: devices send their log lines here, and they are shown and kept in a file in the folder.

use super::Ctx;
use std::net::SocketAddr;
use tokio::io::AsyncWriteExt;
use tokio::net::UdpSocket;

/// The file the lines go to, in the chosen folder.
const FILE: &str = "syslog.log";
/// It stops growing at this size.
const MOST: u64 = 64 << 20;
/// Lines one source (address or IPv6 network) may send each second, and at once.
const PER_SECOND: u64 = 50;
const AT_ONCE: u64 = 200;
const LEVELS: [&str; 8] = ["emergency", "alert", "critical", "error", "warning", "notice", "info", "debug"];

pub(super) async fn serve(socket: UdpSocket, ctx: Ctx) {
    let mut file = match ctx.root.target(FILE).await {
        Ok(path) => tokio::fs::OpenOptions::new().create(true).append(true).open(path).await.ok(),
        Err(_) => None,
    };
    if file.is_none() {
        ctx.warn(format!("{FILE} can't be written in the folder, so lines are only shown"));
    }
    let mut written = match &file {
        Some(f) => f.metadata().await.map(|m| m.len()).unwrap_or(0),
        None => 0,
    };
    let mut buffer = vec![0u8; 8192];
    // Anyone can send in someone else's name: one source must not fill the window and the file alone.
    let rate = super::Rate::new(PER_SECOND, AT_ONCE);
    loop {
        let Ok((n, peer)) = socket.recv_from(&mut buffer).await else { continue };
        if !rate.allow(peer.ip(), std::time::Instant::now()) {
            continue;
        }
        let Some(line) = buffer.get(..n).map(|m| read(m, peer)) else { continue };
        ctx.asked(peer, &line.shown, super::PeerState::Heard);
        ctx.tell(peer.ip(), &line.shown);
        let Some(f) = file.as_mut() else { continue };
        if written >= MOST {
            ctx.warn(format!("{FILE} is full; lines are only shown now"));
            file = None;
            continue;
        }
        let text = format!("{}\n", line.kept);
        written += text.len() as u64;
        if f.write_all(text.as_bytes()).await.is_err() {
            ctx.warn(format!("{FILE} can't be written any more"));
            file = None;
        }
    }
}

struct Line {
    /// For the window: how serious, and what it says.
    shown: String,
    /// For the file: who sent it too.
    kept: String,
}

/// `<PRI>message`: how serious it is comes first. Anything a device sends is plain text afterwards.
fn read(message: &[u8], peer: SocketAddr) -> Line {
    let text = String::from_utf8_lossy(message);
    let text = text.trim_end_matches(['\n', '\r', '\0']);
    let (level, rest) = match text.strip_prefix('<').and_then(|t| t.split_once('>')) {
        Some((pri, rest)) if pri.len() <= 3 => match pri.parse::<u8>() {
            Ok(p) => (LEVELS.get(usize::from(p & 7)).copied(), rest),
            Err(_) => (None, text),
        },
        _ => (None, text),
    };
    // Nothing that moves the cursor, hides text or turns it around, in the window or in the file.
    let plain: String = rest
        .chars()
        .filter(|c| !crate::session::is_deceptive(*c))
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(2000)
        .collect();
    let shown = match level {
        Some(level) => format!("{level}: {}", plain.trim()),
        None => plain.trim().to_string(),
    };
    Line { kept: format!("{} {shown}", peer.ip()), shown }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_read_whatever_comes() {
        let peer: SocketAddr = "10.0.0.7:514".parse().unwrap();
        let l = read(b"<11>Dec  4 10:00:00 router sshd: failed\n", peer);
        assert_eq!(l.shown, "error: Dec  4 10:00:00 router sshd: failed");
        assert_eq!(l.kept, "10.0.0.7 error: Dec  4 10:00:00 router sshd: failed");
        assert_eq!(read(b"no priority \x1b[31mred", peer).shown, "no priority  [31mred");
        assert_eq!(read(b"<999>x", peer).shown, "<999>x");
        let tricky = read("<14>login ok \u{202e}gnp.exe\u{200b}\u{feff}".as_bytes(), peer);
        assert_eq!(tricky.shown, "info: login ok gnp.exe");
        assert_eq!(tricky.kept, "10.0.0.7 info: login ok gnp.exe");
    }
}
