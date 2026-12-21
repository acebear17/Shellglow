// SPDX-License-Identifier: GPL-3.0-only
//! Making the door for assistants on the web reachable from the internet with the person's own cloudflared
//! (ADR 0016). Its quick tunnels need no account and give an address that lasts as long as the tunnel does.
//! Shellglow runs no server of its own: without cloudflared, the person brings any tunnel they like.

use crate::{Error, Result};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};

/// How long cloudflared may take to say where it can be reached.
const START_TIME: Duration = Duration::from_secs(40);

/// cloudflared, when this computer has it.
pub fn cloudflared() -> Option<PathBuf> {
    // In a Flatpak, the computer's (ADR 0017, item 7).
    if shellglow_osbind::host::sandboxed() {
        return shellglow_osbind::host::find(&["cloudflared"], &[]).into_iter().next().flatten();
    }
    let name = if cfg!(windows) { "cloudflared.exe" } else { "cloudflared" };
    let path = std::env::var_os("PATH")?;
    let on_path = std::env::split_paths(&path).filter(|d| d.is_absolute()).map(|d| d.join(name));
    // Where its Windows installer puts it.
    let usual = std::env::var_os("ProgramFiles(x86)")
        .into_iter()
        .chain(std::env::var_os("ProgramFiles"))
        .map(|d| PathBuf::from(d).join("cloudflared").join(name));
    on_path.chain(usual).find(|f| f.is_file())
}

/// A running tunnel. Dropping it ends cloudflared.
pub struct Tunnel {
    _child: tokio::process::Child,
    /// Where the internet reaches it: `https://….trycloudflare.com`.
    pub origin: String,
}

/// The address cloudflared prints once its quick tunnel is up.
fn origin_in(line: &str) -> Option<String> {
    let start = line.find("https://")?;
    let rest = line.get(start..)?;
    let end = rest.find(|c: char| c.is_whitespace() || c == '|').unwrap_or(rest.len());
    let url = rest.get(..end)?;
    let host = url.strip_prefix("https://")?;
    let fine = host.ends_with(".trycloudflare.com")
        && host.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'.');
    fine.then(|| url.to_string())
}

/// Start a quick tunnel to `port` on this computer.
pub async fn open(program: &Path, port: u16) -> Result<Tunnel> {
    let mut plain = std::process::Command::new(program);
    plain.args(["tunnel", "--no-autoupdate", "--url", &format!("http://127.0.0.1:{port}")]);
    // In a Flatpak, started on the computer, which shares the sandbox's network (ADR 0017, item 7).
    let plain = shellglow_osbind::host::outside_of(&plain)?.unwrap_or(plain);
    let mut c = tokio::process::Command::from(plain);
    c.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    c.creation_flags(0x0800_0000);
    let mut child = c.spawn()?;
    let err = child.stderr.take().ok_or_else(|| Error::Connect("cloudflared said nothing".into()))?;
    let mut lines = BufReader::new(err).lines();
    let found = tokio::time::timeout(START_TIME, async {
        while let Ok(Some(line)) = lines.next_line().await {
            if let Some(o) = origin_in(&line) {
                return Some(o);
            }
        }
        None
    })
    .await;
    let Ok(Some(origin)) = found else {
        return Err(Error::Connect("cloudflared didn't open a tunnel".into()));
    };
    // What it says from now on is read and let go, so it never waits for us.
    tokio::spawn(async move { while let Ok(Some(_)) = lines.next_line().await {} });
    Ok(Tunnel { _child: child, origin })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_quick_tunnel_address_is_taken() {
        let line =
            "2026-12-05T10:00:00Z INF |  https://calm-river-1234.trycloudflare.com                    |";
        assert_eq!(origin_in(line).as_deref(), Some("https://calm-river-1234.trycloudflare.com"));
        assert_eq!(origin_in("see https://www.cloudflare.com/website-terms/"), None);
        assert_eq!(origin_in("https://evil.example/x.trycloudflare.com"), None);
        assert_eq!(origin_in("nothing here"), None);
    }
}
