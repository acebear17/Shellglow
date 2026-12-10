// SPDX-License-Identifier: GPL-3.0-only
//! Remote monitoring: reads a Linux server's load with one small command and turns it into numbers.

/// How often to look: 1200 ms.
pub const INTERVAL_MS: u64 = 1200;

/// Run once per sample. It only reads, and prints the parts between marks.
pub const COMMAND: &str = "export LC_ALL=C; head -1 /proc/stat; echo ==; grep -E '^(MemTotal|MemAvailable|SwapTotal|SwapFree):' /proc/meminfo; echo ==; cat /proc/net/dev; echo ==; df -kP 2>/dev/null; echo ==; cat /proc/uptime /proc/loadavg; echo ==; who 2>/dev/null | awk '{print $1}' | sort | uniq -c; echo ==; hostname; echo ==; cat /etc/os-release 2>/dev/null";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sample {
    cpu_busy: u64,
    cpu_total: u64,
    net_rx: u64,
    net_tx: u64,
    pub mem_total_kb: u64,
    pub mem_used_kb: u64,
    pub swap_total_kb: u64,
    pub swap_used_kb: u64,
    /// Mount point and percent used.
    pub disks: Vec<(String, u8)>,
    pub uptime_secs: u64,
    pub load1: f32,
    pub users: u32,
    /// Who is signed in, and how many times each.
    pub signed_in: Vec<(String, u32)>,
    pub host: String,
    /// The system's short name, such as "debian".
    pub os: String,
}

/// How serious a number is, so the bar can colour it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Fine,
    High,
    Critical,
}

pub fn level(percent: f32) -> Level {
    if percent >= 90.0 {
        Level::Critical
    } else if percent >= 75.0 {
        Level::High
    } else {
        Level::Fine
    }
}

/// The most disks shown; a server can mount any number.
const MOST_DISKS: usize = 32;
/// The longest host name or mount point shown, in characters.
const LONGEST_NAME: usize = 64;

/// A name the server printed, made safe to show and kept short.
fn safe(name: &str) -> String {
    crate::session::shown(name, false).chars().take(LONGEST_NAME).collect()
}

/// Read what the command printed. `None` when the server isn't Linux enough.
pub fn parse(text: &str) -> Option<Sample> {
    let parts: Vec<&str> = text.split("==\n").collect();
    let [stat, mem, net, df, up, who, host, rest @ ..] = parts.as_slice() else { return None };
    let cpu: Vec<u64> =
        stat.strip_prefix("cpu ")?.split_whitespace().filter_map(|x| x.parse().ok()).collect();
    // The numbers are the server's: whatever they are, adding them is safe.
    let total = cpu.iter().take(8).fold(0u64, |a, b| a.saturating_add(*b));
    let idle = cpu.get(3)?.saturating_add(cpu.get(4).copied().unwrap_or(0));
    let kb = |name: &str| -> u64 {
        mem.lines()
            .find_map(|l| l.strip_prefix(name)?.strip_prefix(':')?.split_whitespace().next()?.parse().ok())
            .unwrap_or(0)
    };
    let (mut rx, mut tx) = (0u64, 0u64);
    for l in net.lines() {
        let Some((name, rest)) = l.split_once(':') else { continue };
        let name = name.trim();
        if name == "lo" || name.starts_with("veth") || name.starts_with("docker") || name.starts_with("br-") {
            continue;
        }
        let n: Vec<u64> = rest.split_whitespace().filter_map(|x| x.parse().ok()).collect();
        rx = rx.saturating_add(n.first().copied().unwrap_or(0));
        tx = tx.saturating_add(n.get(8).copied().unwrap_or(0));
    }
    // "  3 ana": how many sessions each name has.
    let signed_in: Vec<(String, u32)> = who
        .lines()
        .filter_map(|l| {
            let (n, name) = l.trim().split_once(char::is_whitespace)?;
            let name: String = name.trim().chars().filter(|c| !c.is_control()).take(32).collect();
            Some((name, n.parse().ok()?)).filter(|(name, _)| !name.is_empty())
        })
        .take(8)
        .collect();
    let disks = df
        .lines()
        .skip(1)
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            let dev = f.first()?;
            if !(dev.starts_with("/dev/") || dev.contains(":/")) || dev.starts_with("/dev/loop") {
                return None;
            }
            Some((safe(&f.get(5..)?.join(" ")), f.get(4)?.trim_end_matches('%').parse().ok()?))
        })
        .take(MOST_DISKS)
        .collect();
    let mut up = up.split_whitespace();
    let uptime = up.next()?.parse::<f64>().ok()? as u64;
    let load1 = up.nth(1).and_then(|x| x.parse().ok()).unwrap_or(0.0);
    let (mt, ma) = (kb("MemTotal"), kb("MemAvailable"));
    let (st, sf) = (kb("SwapTotal"), kb("SwapFree"));
    Some(Sample {
        cpu_busy: total.saturating_sub(idle),
        cpu_total: total,
        net_rx: rx,
        net_tx: tx,
        mem_total_kb: mt,
        mem_used_kb: mt.saturating_sub(ma),
        swap_total_kb: st,
        swap_used_kb: st.saturating_sub(sf),
        disks,
        uptime_secs: uptime,
        load1,
        users: signed_in.iter().map(|(_, n)| n).fold(0u32, |a, n| a.saturating_add(*n)),
        signed_in,
        host: safe(host.trim()),
        os: rest.first().map(|t| crate::hosts::detect_os(t)).unwrap_or_default(),
    })
}

/// Who is signed in, as "ana (x2), root".
pub fn signed_in(s: &Sample) -> String {
    let one = |(name, n): &(String, u32)| if *n > 1 { format!("{name} (x{n})") } else { name.clone() };
    s.signed_in.iter().map(one).collect::<Vec<_>>().join(", ")
}

/// What changed between two samples: processor percent, and bytes per second in and out.
pub fn rates(before: &Sample, now: &Sample, secs: f32) -> (f32, f32, f32) {
    let total = now.cpu_total.saturating_sub(before.cpu_total);
    let busy = now.cpu_busy.saturating_sub(before.cpu_busy);
    let cpu = if total == 0 { 0.0 } else { (busy as f32 / total as f32 * 100.0).clamp(0.0, 100.0) };
    let s = secs.max(0.1);
    let rx = now.net_rx.saturating_sub(before.net_rx) as f32 / s;
    let tx = now.net_tx.saturating_sub(before.net_tx) as f32 / s;
    (cpu, rx, tx)
}

/// 1536 → "1.5 KB".
pub fn human(bytes: f64) -> String {
    let mut v = bytes;
    for unit in ["B", "KB", "MB", "GB", "TB"] {
        if v < 1024.0 || unit == "TB" {
            return if unit == "B" || v >= 100.0 {
                format!("{v:.0} {unit}")
            } else {
                format!("{v:.1} {unit}")
            };
        }
        v /= 1024.0;
    }
    String::new()
}

/// 93784 → "1 d 2 h".
pub fn duration(secs: u64) -> String {
    let (d, h, m) = (secs / 86_400, secs % 86_400 / 3600, secs % 3600 / 60);
    if d > 0 {
        format!("{d} d {h} h")
    } else if h > 0 {
        format!("{h} h {m} min")
    } else {
        format!("{m} min")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: &str = "cpu  100 0 100 800 0 0 0 0 0 0\n==\nMemTotal: 1000 kB\nMemAvailable: 250 kB\nSwapTotal: 0 kB\nSwapFree: 0 kB\n==\nInter-| x\n face |b\n  lo: 5 0 0 0 0 0 0 0 5 0\n  eth0: 1000 1 0 0 0 0 0 0 2000 1\n==\nFilesystem 1024-blocks Used Available Capacity Mounted on\n/dev/sda1 10 2 8 20% /\ntmpfs 1 0 1 0% /run\nnas:/x 10 9 1 90% /mnt/my disk\n==\n90061.5 1.0\n0.42 0.1 0.1 1/2 3\n==\n      2 ana\n      1 root\n==\nweb\n";
    #[test]
    fn reads_a_linux_server() {
        let s = parse(A).unwrap();
        assert_eq!((s.mem_total_kb, s.mem_used_kb, s.users, s.host.as_str()), (1000, 750, 3, "web"));
        assert_eq!(s.signed_in, [("ana".to_string(), 2), ("root".to_string(), 1)]);
        assert_eq!(s.disks, [("/".to_string(), 20), ("/mnt/my disk".to_string(), 90)]);
        assert_eq!((s.uptime_secs, s.load1), (90061, 0.42));
    }
    #[test]
    fn rates_come_from_two_samples() {
        let a = parse(A).unwrap();
        let b =
            parse(&A.replace("cpu  100 0 100 800", "cpu  150 0 150 900").replace("eth0: 1000", "eth0: 3000"))
                .unwrap();
        assert_eq!(rates(&a, &b, 2.0), (50.0, 1000.0, 0.0));
        assert_eq!(rates(&a, &a, 2.0).0, 0.0);
    }
    #[test]
    fn names_from_the_server_are_made_safe_and_short() {
        let mounts: String = (0..50).map(|n| format!("/dev/sd{n} 10 2 8 20% /m{n}\n")).collect();
        let text = A
            .replace("/dev/sda1 10 2 8 20% /\n", &format!("/dev/x 1 1 0 50% /a\u{1b}]0;pwn\u{7}b\n{mounts}"))
            .replace("==\nweb\n", &format!("==\nweb\u{1b}[31m\u{202e}{}\n", "x".repeat(500)));
        let s = parse(&text).unwrap();
        assert!(!s.host.chars().any(|c| c.is_control() || c == '\u{202e}'), "{:?}", s.host);
        assert_eq!(s.host.chars().count(), LONGEST_NAME);
        assert!(s.host.starts_with("web[31m"));
        assert_eq!(s.disks.first().map(|d| d.0.as_str()), Some("/a]0;pwnb"));
        assert_eq!(s.disks.len(), MOST_DISKS);
    }
    #[test]
    fn other_systems_give_nothing() {
        assert!(parse("sh: head: not found").is_none());
    }
    #[test]
    fn numbers_read_well() {
        assert_eq!(human(1536.0), "1.5 KB");
        assert_eq!(duration(93_784), "1 d 2 h");
        assert_eq!([level(10.0), level(80.0), level(95.0)], [Level::Fine, Level::High, Level::Critical]);
    }
}
