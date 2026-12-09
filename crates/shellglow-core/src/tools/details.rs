// SPDX-License-Identifier: GPL-3.0-only
//! More about this computer: processor, graphics, disks and network adapters.

use super::{CommandRunner, Platform};
use crate::monitor::human;
use std::fmt::Write;
use std::net::IpAddr;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Adapter {
    pub name: String,
    pub model: String,
    pub mac: String,
    pub speed: String,
    pub gateway: String,
    /// Each address with its network size, and how it was given.
    pub addresses: Vec<(String, String)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Details {
    pub cpu: Vec<String>,
    pub gpu: Vec<String>,
    pub disks: Vec<String>,
    pub adapters: Vec<Adapter>,
    pub uptime_secs: Option<u64>,
}

const SCRIPT: &str = "$ErrorActionPreference='SilentlyContinue'; [Console]::OutputEncoding=[Text.Encoding]::UTF8; \
Get-CimInstance Win32_Processor | ForEach-Object { \"CPU|$($_.Name)|$($_.NumberOfCores)|$($_.NumberOfLogicalProcessors)\" }; \
Get-CimInstance Win32_VideoController | ForEach-Object { \"GPU|$($_.Name)|$($_.DriverVersion)\" }; \
Get-CimInstance Win32_DiskDrive | ForEach-Object { \"DISK|$($_.Model)|$($_.Size)\" }; \
$up = (Get-Date) - (Get-CimInstance Win32_OperatingSystem).LastBootUpTime; \"UP|$([int64]$up.TotalSeconds)\"; \
Get-NetAdapter | Where-Object Status -eq 'Up' | ForEach-Object { $a = $_; \
$g = (Get-NetRoute -InterfaceIndex $a.ifIndex -DestinationPrefix '0.0.0.0/0' | Select-Object -First 1).NextHop; \
Get-NetIPAddress -InterfaceIndex $a.ifIndex | Sort-Object AddressFamily | ForEach-Object { \
\"NET|$($a.Name)|$($a.InterfaceDescription)|$($a.MacAddress)|$($a.LinkSpeed)|$g|$($_.IPAddress)/$($_.PrefixLength)|$($_.PrefixOrigin)\" } }";

/// How an address came to be: from a DHCP server, typed in, or made up because no server answered.
fn how(address: &str, origin: &str) -> &'static str {
    let ip = address.split(['/', '%']).next().and_then(|a| a.parse::<IpAddr>().ok());
    match ip {
        Some(IpAddr::V4(a)) if a.is_link_local() => "APIPA (no DHCP server answered)",
        Some(IpAddr::V6(a)) if a.segments().first().is_some_and(|s| s & 0xffc0 == 0xfe80) => "Link-local",
        _ => match origin.to_lowercase().as_str() {
            "dhcp" => "Automatic (DHCP)",
            "manual" => "Static",
            "routeradvertisement" => "Automatic (IPv6)",
            _ => "Other",
        },
    }
}

/// Read what the Windows script prints.
pub fn parse_windows(text: &str) -> Details {
    let mut d = Details::default();
    for l in text.lines() {
        let f: Vec<&str> = l.trim().split('|').map(str::trim).collect();
        let at = |i: usize| f.get(i).copied().unwrap_or_default();
        match at(0) {
            "CPU" => d.cpu.push(format!("{} ({} cores, {} threads)", at(1), at(2), at(3))),
            "GPU" => d.gpu.push(format!("{} (driver {})", at(1), at(2))),
            "DISK" => {
                let size = at(2).parse::<f64>().map(human).unwrap_or_default();
                d.disks.push(format!("{} ({size})", at(1)));
            }
            "UP" => d.uptime_secs = at(1).parse().ok(),
            "NET" if !at(1).is_empty() => {
                let mac = at(3).replace('-', ":");
                let address = (at(6).to_string(), how(at(6), at(7)).to_string());
                match d.adapters.iter_mut().find(|a| a.name == at(1)) {
                    Some(a) => a.addresses.push(address),
                    None => d.adapters.push(Adapter {
                        name: at(1).into(),
                        model: at(2).into(),
                        mac,
                        speed: at(4).into(),
                        gateway: at(5).into(),
                        addresses: vec![address],
                    }),
                }
            }
            _ => {}
        }
    }
    d
}

/// Read `ip -j addr`.
pub fn parse_ip(text: &str) -> Vec<Adapter> {
    let Ok(all) = serde_json::from_str::<Vec<serde_json::Value>>(text) else { return Vec::new() };
    all.iter()
        .filter(|a| a["ifname"] != "lo" && a["addr_info"].as_array().is_some_and(|l| !l.is_empty()))
        .map(|a| Adapter {
            name: a["ifname"].as_str().unwrap_or_default().into(),
            mac: a["address"].as_str().unwrap_or_default().into(),
            addresses: a["addr_info"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|x| {
                    let ip = format!("{}/{}", x["local"].as_str().unwrap_or_default(), x["prefixlen"]);
                    let v6 = x["family"] == "inet6";
                    let origin = match x["dynamic"].as_bool() {
                        Some(true) if v6 => "routeradvertisement",
                        Some(true) => "dhcp",
                        _ => "manual",
                    };
                    let way = how(&ip, origin).to_string();
                    (ip, way)
                })
                .collect(),
            ..Adapter::default()
        })
        .collect()
}

/// Ask the system. What can't be read is left out.
pub async fn details(runner: &dyn CommandRunner, platform: Platform) -> Details {
    if platform == Platform::Windows {
        let args = ["-NoProfile", "-NonInteractive", "-Command", SCRIPT];
        return parse_windows(&runner.run("powershell.exe", &args).await.unwrap_or_default());
    }
    let adapters = parse_ip(&runner.run("ip", &["-j", "addr"]).await.unwrap_or_default());
    let pci = runner.run("lspci", &[]).await.unwrap_or_default();
    let gpu = pci
        .lines()
        .filter(|l| ["VGA compatible", "3D controller", "Display controller"].iter().any(|k| l.contains(k)))
        .filter_map(|l| l.split_once(": ").map(|(_, n)| n.to_string()))
        .collect();
    Details { gpu, adapters, ..Details::default() }
}

impl Details {
    /// The parts a person reads, under headings.
    pub fn text(&self) -> String {
        let mut out = String::new();
        let mut list = |head: &str, items: &[String]| {
            if !items.is_empty() {
                let _ = writeln!(out, "\n{head}");
                for i in items {
                    let _ = writeln!(out, "  {i}");
                }
            }
        };
        list("Graphics", &self.gpu);
        list("Disks", &self.disks);
        if !self.adapters.is_empty() {
            let _ = writeln!(out, "\nNetwork");
        }
        for a in &self.adapters {
            let more = [a.model.as_str(), a.speed.as_str()];
            let more: Vec<&str> = more.into_iter().filter(|m| !m.is_empty()).collect();
            let _ = writeln!(out, "  {}", a.name);
            if !more.is_empty() {
                let _ = writeln!(out, "    Adapter   {}", more.join(", "));
            }
            if !a.mac.is_empty() {
                let _ = writeln!(out, "    MAC       {}", a.mac);
            }
            for (ip, way) in &a.addresses {
                let _ = writeln!(out, "    Address   {ip:<44} {way}");
            }
            if !a.gateway.is_empty() {
                let _ = writeln!(out, "    Gateway   {}", a.gateway);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_adapters_say_how_they_got_their_address() {
        let d = parse_windows(
            "CPU|Ryzen 9|16|32\r\nGPU|Some GPU|31.0\r\nDISK|NVMe|1000204886016\r\nUP|3600\r\n\
             NET|Ethernet|Intel|AA-BB-CC-00-11-22|1 Gbps|192.168.1.1|192.168.1.5/24|Dhcp\r\n\
             NET|Ethernet|Intel|AA-BB-CC-00-11-22|1 Gbps|192.168.1.1|fe80::1%4/64|WellKnown\r\n\
             NET|Lab|USB|AA-BB-CC-00-11-23|100 Mbps||10.0.0.9/24|Manual\r\n\
             NET|Wi-Fi|Card|AA-BB-CC-00-11-24|1 Gbps||169.254.9.9/16|WellKnown\r\n",
        );
        let ways: Vec<&str> = d.adapters.iter().map(|a| a.addresses[0].1.as_str()).collect();
        assert_eq!(ways, ["Automatic (DHCP)", "Static", "APIPA (no DHCP server answered)"]);
        assert_eq!(d.adapters[0].mac, "AA:BB:CC:00:11:22");
        assert_eq!(d.adapters[0].addresses[1].1, "Link-local");
        assert_eq!((d.cpu.len(), d.uptime_secs), (1, Some(3600)));
        let t = d.text();
        assert!(t.contains("Some GPU") && t.contains("Gateway   192.168.1.1"), "{t}");
    }
    #[test]
    fn linux_adapters_too() {
        let a = parse_ip(
            r#"[{"ifname":"lo","addr_info":[{"family":"inet","local":"127.0.0.1","prefixlen":8}]},
            {"ifname":"eth0","address":"aa:bb","addr_info":[{"family":"inet","local":"10.0.0.2","prefixlen":24,"dynamic":true}]},
            {"ifname":"eth1","address":"aa:cc","addr_info":[{"family":"inet","local":"10.1.0.2","prefixlen":24}]}]"#,
        );
        let got: Vec<_> = a.iter().map(|x| (x.name.as_str(), x.addresses[0].1.as_str())).collect();
        assert_eq!(got, [("eth0", "Automatic (DHCP)"), ("eth1", "Static")]);
        assert!(parse_ip("nonsense").is_empty());
    }
}
